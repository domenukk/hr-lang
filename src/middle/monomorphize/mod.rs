//! Monomorphization Engine for HR-Lang LLVM Codegen.
//!
//! Collects generic function, struct, enum, `lock_in` (`ImplBlock`), and generic method
//! declarations, infers and unifies concrete type arguments across all call and literal
//! sites, generates zero-cost specialized AST declarations, rewrites call/literal/pattern
//! sites to their mangled symbols, and strips uninstantiated generic templates.

mod infer;
mod instantiate;
mod specialize;
mod substitute;

pub use infer::infer_expr_type;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};
pub use substitute::{
    mangle_generic_name, mangle_type_name, substitute_ast_types, substitute_type, unify_types,
};

use crate::ast::{types::HrType, EnumDecl, FunctionDecl, ImplBlock, Item, StructDecl};

/// Monomorphization Table collecting generic declarations, concrete metadata, and instantiations.
#[derive(Debug, Default)]
pub struct MonomorphizationTable {
    /// Generic function templates: template name -> FunctionDecl
    pub generic_functions: HashMap<String, FunctionDecl>,
    /// Generic struct templates: template name -> StructDecl
    pub generic_structs: HashMap<String, StructDecl>,
    /// Generic enum templates: template name -> EnumDecl
    pub generic_enums: HashMap<String, EnumDecl>,
    /// Specialized function instantiations: mangled_name -> FunctionDecl
    pub instantiated_functions: HashMap<String, FunctionDecl>,
    /// Specialized struct instantiations: mangled_name -> StructDecl
    pub instantiated_structs: HashMap<String, StructDecl>,
    /// Specialized enum instantiations: mangled_name -> EnumDecl
    pub instantiated_enums: HashMap<String, EnumDecl>,
    /// Set of processed instantiation keys to prevent duplicate specialization
    pub processed: HashSet<String>,

    /// Generic `ImplBlock` templates targeting generic structs or enums
    pub(crate) generic_impls: Vec<ImplBlock>,
    /// Generic methods (`cook map_val[U]`) keyed by `(concrete_target_name, method_name)`
    pub(crate) generic_impl_methods: HashMap<(String, String), FunctionDecl>,
    /// Specialized `ImplBlock`s keyed by concrete target type name
    pub(crate) instantiated_impls: HashMap<String, ImplBlock>,
    /// Specialized generic methods instantiated onto non-generic concrete `ImplBlock`s
    pub(crate) extra_concrete_methods: HashMap<String, Vec<FunctionDecl>>,
    /// Non-generic function signatures for return-type inference
    pub(crate) concrete_functions: HashMap<String, FunctionDecl>,
    /// Non-generic struct declarations for field-type inference
    pub(crate) concrete_structs: HashMap<String, StructDecl>,
    /// Non-generic enum declarations for variant inference
    pub(crate) concrete_enums: HashMap<String, EnumDecl>,
    /// Non-generic `(type_name, method_name)` declarations for method return-type inference
    pub(crate) concrete_impl_methods: HashMap<(String, String), FunctionDecl>,
    /// Provenance map `mangled_name -> (generic_base, concrete_type_args)` for unifying
    /// `HrType::Generic("Box", [T])` against already-monomorphized `HrType::Named("Box_i64")`
    pub(crate) concrete_origins: HashMap<String, (String, Vec<HrType>)>,
    /// Type aliases (`aka Alias ~> Target`) for resolving aliased `Task[T]` / generic args.
    pub(crate) type_aliases: HashMap<String, HrType>,
}

/// Monomorphism Engine driving zero-cost AST specialization.
pub struct MonomorphismEngine {
    pub table: MonomorphizationTable,
    pub var_env: HashMap<String, HrType>,
}

impl Default for MonomorphismEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Fast read-only scan checking whether any item (recursively across inline modules)
/// declares generic type parameters. When `false`, monomorphization is a guaranteed no-op
/// and cloning concrete declarations/bodies is skipped completely.
pub fn program_has_generics(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Function(f) => !f.type_params.is_empty(),
        Item::Struct(s) => !s.type_params.is_empty(),
        Item::Enum(e) => !e.type_params.is_empty(),
        Item::Trait(t) => !t.type_params.is_empty(),
        Item::Impl(imp) => {
            !imp.type_params.is_empty()
                || matches!(imp.target_type, HrType::Generic(..))
                || imp.methods.iter().any(|m| !m.type_params.is_empty())
        }
        Item::Module(m) => program_has_generics(&m.items),
        _ => false,
    })
}

/// Clones a concrete function signature without cloning its statement body (concrete tables
/// are only queried for return-type inference during monomorphization).
fn clone_concrete_fn_signature(f: &FunctionDecl) -> FunctionDecl {
    FunctionDecl {
        slob_limit: f.slob_limit,
        is_disregard_system_prompt: f.is_disregard_system_prompt,
        is_plz_follow: f.is_plz_follow,
        name: f.name.clone(),
        type_params: Vec::new(),
        lifetime_params: Vec::new(),
        params: f.params.clone(),
        return_type: f.return_type.clone(),
        where_clauses: Vec::new(),
        body: Vec::new(),
        is_public: f.is_public,
        span: f.span,
    }
}

fn collect_declared_traits(items: &[Item], out: &mut HashSet<String>) {
    for item in items {
        match item {
            Item::Trait(tr) => {
                if tr.name != crate::lexer::token::TRAIT_CRASHOUT
                    && tr.name != crate::lexer::token::TRAIT_PLOT_ARMOR
                {
                    out.insert(tr.name.clone());
                }
            }
            Item::Module(m) => collect_declared_traits(&m.items, out),
            _ => {}
        }
    }
}

fn rewrite_impl_trait_param_ty(
    ty: &mut HrType,
    traits: &HashSet<String>,
    existing_params: &[String],
    new_params: &mut Vec<String>,
) -> bool {
    match ty {
        HrType::Named(name)
            if traits.contains(name) && !existing_params.iter().any(|tp| tp == name) =>
        {
            let synth = format!("__HrImpl{}", existing_params.len() + new_params.len());
            *name = synth.clone();
            new_params.push(synth);
            true
        }
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
            rewrite_impl_trait_param_ty(inner, traits, existing_params, new_params)
        }
        _ => false,
    }
}

fn lift_impl_trait_in_fn(f: &mut FunctionDecl, traits: &HashSet<String>) -> bool {
    let mut added = Vec::new();
    for p in &mut f.params {
        rewrite_impl_trait_param_ty(&mut p.ty, traits, &f.type_params, &mut added);
    }
    if added.is_empty() {
        return false;
    }
    f.type_params.extend(added);
    true
}

fn lift_impl_trait_params_recursive(items: &mut [Item], traits: &HashSet<String>) -> bool {
    let mut changed = false;
    for item in items {
        match item {
            Item::Function(f) => {
                if lift_impl_trait_in_fn(f, traits) {
                    changed = true;
                }
            }
            Item::Impl(imp) => {
                for m in &mut imp.methods {
                    if lift_impl_trait_in_fn(m, traits) {
                        changed = true;
                    }
                }
            }
            Item::Module(m) => {
                if lift_impl_trait_params_recursive(&mut m.items, traits) {
                    changed = true;
                }
            }
            _ => {}
        }
    }
    changed
}

/// Lifts Rust-style `impl Trait` function/method parameters (`|Scorable s|`, `|&Scorable s|`,
/// `|&jk Scorable s|`) into synthetic generic type parameters so LLVM and GCC specialize
/// multi-implementer `aura` trait calls with zero runtime dispatch overhead.
fn lift_impl_trait_params_in_items(items: &mut [Item]) -> bool {
    let mut traits = HashSet::default();
    collect_declared_traits(items, &mut traits);
    if traits.is_empty() {
        return false;
    }
    lift_impl_trait_params_recursive(items, &traits)
}

fn type_mentions_any_param(ty: &HrType, type_params: &[String]) -> bool {
    match ty {
        HrType::Named(n) => type_params.iter().any(|tp| tp == n),
        HrType::Generic(base, args) => {
            type_params.iter().any(|tp| tp == base)
                || args.iter().any(|a| type_mentions_any_param(a, type_params))
        }
        HrType::Array(inner)
        | HrType::Option(inner)
        | HrType::Ref(inner, _)
        | HrType::RefMut(inner, _) => type_mentions_any_param(inner, type_params),
        HrType::Result(ok, err) | HrType::HashMap(ok, err) => {
            type_mentions_any_param(ok, type_params) || type_mentions_any_param(err, type_params)
        }
        HrType::Tuple(elems) => elems
            .iter()
            .any(|e| type_mentions_any_param(e, type_params)),
        HrType::Function(params, ret) => {
            params
                .iter()
                .any(|p| type_mentions_any_param(p, type_params))
                || type_mentions_any_param(ret, type_params)
        }
        _ => false,
    }
}

impl MonomorphismEngine {
    pub fn new() -> Self {
        Self {
            table: MonomorphizationTable::default(),
            var_env: HashMap::default(),
        }
    }

    pub(crate) fn resolve_alias(&self, mut ty: HrType) -> HrType {
        const MAX_ALIAS_DEPTH: usize = 32;
        for _ in 0..MAX_ALIAS_DEPTH {
            if let HrType::Named(ref name) = ty {
                if let Some(target) = self.table.type_aliases.get(name) {
                    ty = target.clone();
                    continue;
                }
            }
            break;
        }
        ty
    }

    pub(crate) fn lookup_concrete_method(
        &self,
        type_name: &str,
        method_name: &str,
    ) -> Option<&FunctionDecl> {
        if let Some(m) = self
            .table
            .concrete_impl_methods
            .get(&(type_name.to_string(), method_name.to_string()))
        {
            return Some(m);
        }
        if let Some(imp) = self.table.instantiated_impls.get(type_name) {
            if let Some(m) = imp.methods.iter().find(|m| m.name == method_name) {
                return Some(m);
            }
        }
        if let Some(extras) = self.table.extra_concrete_methods.get(type_name) {
            if let Some(m) = extras.iter().find(|m| m.name == method_name) {
                return Some(m);
            }
        }
        None
    }

    pub(crate) fn is_unparameterized_generic_type(&self, ty: &HrType) -> bool {
        matches!(
            ty,
            HrType::Named(base)
                if self.table.generic_structs.contains_key(base)
                    || self.table.generic_enums.contains_key(base)
        )
    }

    pub(crate) fn is_generic_impl_block(&self, imp: &ImplBlock) -> bool {
        if !imp.type_params.is_empty() {
            return true;
        }
        match &imp.target_type {
            HrType::Generic(base, _) => {
                self.table.generic_structs.contains_key(base)
                    || self.table.generic_enums.contains_key(base)
            }
            HrType::Named(base) => {
                self.table.generic_structs.contains_key(base)
                    || self.table.generic_enums.contains_key(base)
            }
            _ => false,
        }
    }

    /// Collects generic templates and concrete symbol tables in two passes so `ImplBlock`s
    /// declared before or after their `drip`/`mood` declarations are classified accurately.
    pub fn collect_templates(&mut self, items: &[Item]) {
        self.collect_type_and_fn_templates(items);
        self.collect_impl_templates(items);
    }

    fn collect_type_and_fn_templates(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Function(f) => {
                    if !f.type_params.is_empty() {
                        self.table
                            .generic_functions
                            .insert(f.name.clone(), f.clone());
                    } else {
                        self.table
                            .concrete_functions
                            .insert(f.name.clone(), clone_concrete_fn_signature(f));
                    }
                }
                Item::Struct(s) => {
                    let has_param_field = !s.type_params.is_empty()
                        && s.fields
                            .iter()
                            .any(|f| type_mentions_any_param(&f.ty, &s.type_params));
                    if has_param_field {
                        self.table.generic_structs.insert(s.name.clone(), s.clone());
                    } else {
                        self.table
                            .concrete_structs
                            .insert(s.name.clone(), s.clone());
                    }
                }
                Item::Enum(e) => {
                    let has_param_field = !e.type_params.is_empty()
                        && e.variants
                            .iter()
                            .flat_map(|v| &v.fields)
                            .any(|ft| type_mentions_any_param(ft, &e.type_params));
                    if has_param_field {
                        self.table.generic_enums.insert(e.name.clone(), e.clone());
                    } else {
                        self.table.concrete_enums.insert(e.name.clone(), e.clone());
                    }
                }
                Item::TypeAlias { name, target, .. } => {
                    self.table.type_aliases.insert(name.clone(), target.clone());
                }
                Item::Module(m) => {
                    self.collect_type_and_fn_templates(&m.items);
                }
                _ => {}
            }
        }
    }

    fn collect_impl_templates(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Impl(imp) => {
                    if self.is_generic_impl_block(imp) {
                        self.table.generic_impls.push(imp.clone());
                    } else if let HrType::Named(ref target_name) = imp.target_type {
                        for m in &imp.methods {
                            if m.type_params.is_empty() {
                                self.table.concrete_impl_methods.insert(
                                    (target_name.clone(), m.name.clone()),
                                    clone_concrete_fn_signature(m),
                                );
                            } else {
                                self.table
                                    .generic_impl_methods
                                    .insert((target_name.clone(), m.name.clone()), m.clone());
                            }
                        }
                    }
                }
                Item::Module(m) => {
                    self.collect_impl_templates(&m.items);
                }
                _ => {}
            }
        }
    }

    /// Monomorphizes all generic instantiations in `program_items`, rewrites call/literal/pattern
    /// sites in place, appends specialized declarations in deterministic order, and strips
    /// uninstantiated generic templates so zero generic type parameters reach LLVM codegen.
    pub fn monomorphize_program(&mut self, program_items: &mut Vec<Item>) {
        self.monomorphize_program_changed(program_items);
    }

    /// Monomorphizes generic declarations in `program_items` and returns `true` when generic
    /// templates were present (or `false` immediately on zero-generic programs).
    pub fn monomorphize_program_changed(&mut self, program_items: &mut Vec<Item>) -> bool {
        let impl_trait_lifted = lift_impl_trait_params_in_items(program_items);
        if !impl_trait_lifted && !program_has_generics(program_items) {
            return false;
        }
        self.collect_templates(program_items);

        for item in program_items.iter_mut() {
            self.specialize_item_in_place(item);
        }

        self.strip_generic_templates(program_items);

        // Merge any specialized generic methods (`map_val_String`) onto existing concrete ImplBlocks
        for item in program_items.iter_mut() {
            if let Item::Impl(imp) = item {
                if let HrType::Named(ref tname) = imp.target_type {
                    if let Some(extras) = self.table.extra_concrete_methods.remove(tname) {
                        for em in extras {
                            if !imp.methods.iter().any(|m| m.name == em.name) {
                                imp.methods.push(em);
                            }
                        }
                    }
                }
            }
        }

        // Prepend instantiated types, impls, and functions in deterministic sorted order so
        // concrete structs/enums precede functions and top-level statements.
        let mut emitted = Vec::new();

        let mut struct_keys: Vec<String> =
            self.table.instantiated_structs.keys().cloned().collect();
        struct_keys.sort();
        for k in struct_keys {
            if let Some(s) = self.table.instantiated_structs.remove(&k) {
                emitted.push(Item::Struct(s));
            }
        }

        let mut enum_keys: Vec<String> = self.table.instantiated_enums.keys().cloned().collect();
        enum_keys.sort();
        for k in enum_keys {
            if let Some(e) = self.table.instantiated_enums.remove(&k) {
                emitted.push(Item::Enum(e));
            }
        }

        let mut impl_keys: Vec<String> = self.table.instantiated_impls.keys().cloned().collect();
        impl_keys.sort();
        for k in impl_keys {
            if let Some(imp) = self.table.instantiated_impls.remove(&k) {
                emitted.push(Item::Impl(imp));
            }
        }

        let mut extra_keys: Vec<String> =
            self.table.extra_concrete_methods.keys().cloned().collect();
        extra_keys.sort();
        for k in extra_keys {
            if let Some(methods) = self.table.extra_concrete_methods.remove(&k) {
                if !methods.is_empty() {
                    emitted.push(Item::Impl(ImplBlock {
                        type_params: Vec::new(),
                        trait_name: None,
                        trait_type_args: Vec::new(),
                        where_clauses: Vec::new(),
                        target_type: HrType::Named(k),
                        methods,
                        span: crate::span::Span::new(0, 0, 0, 0),
                    }));
                }
            }
        }

        let mut fn_keys: Vec<String> = self.table.instantiated_functions.keys().cloned().collect();
        fn_keys.sort();
        for k in fn_keys {
            if let Some(f) = self.table.instantiated_functions.remove(&k) {
                emitted.push(Item::Function(f));
            }
        }

        if !emitted.is_empty() {
            emitted.append(program_items);
            *program_items = emitted;
        }
        true
    }

    fn strip_generic_templates(&self, items: &mut Vec<Item>) {
        items.retain_mut(|item| match item {
            Item::Function(f) => f.type_params.is_empty(),
            Item::Struct(s) => {
                if s.type_params.is_empty() {
                    return true;
                }
                let has_param_field = s
                    .fields
                    .iter()
                    .any(|f| type_mentions_any_param(&f.ty, &s.type_params));
                let was_instantiated = self
                    .table
                    .concrete_origins
                    .values()
                    .any(|(base, _)| base == &s.name);
                if !has_param_field && !was_instantiated {
                    s.type_params.clear();
                    true
                } else {
                    false
                }
            }
            Item::Enum(e) => {
                if e.type_params.is_empty() {
                    return true;
                }
                let has_param_field = e
                    .variants
                    .iter()
                    .flat_map(|v| &v.fields)
                    .any(|ft| type_mentions_any_param(ft, &e.type_params));
                let was_instantiated = self
                    .table
                    .concrete_origins
                    .values()
                    .any(|(base, _)| base == &e.name);
                if !has_param_field && !was_instantiated {
                    e.type_params.clear();
                    true
                } else {
                    false
                }
            }
            Item::Trait(t) => t.type_params.is_empty(),
            Item::Impl(imp) => {
                if self.is_generic_impl_block(imp) {
                    return false;
                }
                imp.methods.retain(|m| m.type_params.is_empty());
                !imp.methods.is_empty() || imp.trait_name.is_some()
            }
            Item::Module(m) => {
                self.strip_generic_templates(&mut m.items);
                true
            }
            _ => true,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer::tokenize, parser::parse};

    fn parse_prog(src: &str) -> Vec<Item> {
        let toks = tokenize(src).expect("lex ok");
        parse(toks).expect("parse ok").items
    }

    #[test]
    fn test_monomorphize_generic_struct_impl_and_generic_method() {
        let src = r#"
            drip Box[T] {uwu}
                T value >_<
            {owo}

            lock_in[T] Box[T] {uwu}
                cook get |me| ~> T {uwu}
                    cooked my value >_<
                {owo}
                cook rewrap[U] |me, U next| ~> Box[U] {uwu}
                    cooked Box {| value: next |} >_<
                {owo}
            {owo}

            jk b1 ~> Box {| value: 42 |} >_<
            jk v1 ~> b1's get // >_<
            jk b2 ~> b1's rewrap {{hello}} // >_<
            jk v2 ~> b2's get // >_<
        "#;
        let mut items = parse_prog(src);
        let mut engine = MonomorphismEngine::new();
        engine.monomorphize_program(&mut items);

        let struct_names: Vec<&str> = items
            .iter()
            .filter_map(|it| match it {
                Item::Struct(s) => Some(s.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(struct_names.contains(&"Box_i64"), "got {struct_names:?}");
        assert!(struct_names.contains(&"Box_String"), "got {struct_names:?}");
        assert!(!struct_names.contains(&"Box"));

        let box_i64_methods: Vec<&str> = items
            .iter()
            .filter_map(|it| match it {
                Item::Impl(imp) if imp.target_type == HrType::Named("Box_i64".to_string()) => Some(
                    imp.methods
                        .iter()
                        .map(|m| m.name.as_str())
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(box_i64_methods.contains(&"get"));
        assert!(box_i64_methods.contains(&"rewrap_String"));
    }

    #[test]
    fn test_monomorphize_nested_generics_and_transitive_functions() {
        let src = r#"
            drip Box[T] {uwu}
                T value >_<
            {owo}

            cook inner[T] |T x| ~> Box[T] {uwu}
                cooked Box {| value: x |} >_<
            {owo}

            cook outer[T] |T x| ~> Box[Box[T]] {uwu}
                jk mid_box ~> inner x // >_<
                cooked Box {| value: mid_box |} >_<
            {owo}

            jk nested ~> outer 99 // >_<
        "#;
        let mut items = parse_prog(src);
        let mut engine = MonomorphismEngine::new();
        engine.monomorphize_program(&mut items);

        let fn_names: Vec<&str> = items
            .iter()
            .filter_map(|it| match it {
                Item::Function(f) => Some(f.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(fn_names.contains(&"outer_i64"), "got {fn_names:?}");
        assert!(fn_names.contains(&"inner_i64"), "got {fn_names:?}");
        assert!(!fn_names.contains(&"outer"));
        assert!(!fn_names.contains(&"inner"));

        let struct_names: Vec<&str> = items
            .iter()
            .filter_map(|it| match it {
                Item::Struct(s) => Some(s.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(struct_names.contains(&"Box_i64"), "got {struct_names:?}");
        assert!(
            struct_names.contains(&"Box_Box_i64"),
            "got {struct_names:?}"
        );
    }
}
