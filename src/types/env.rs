use crate::{
    ast::types::HrType,
    rustc_hash::{FxHashMap, FxHashSet},
};

struct ImportedFuncEntry {
    short_name: String,
    sig: alloc::sync::Arc<FunctionSig>,
    vis: Option<bool>,
    is_single_item: bool,
}

struct ImportedStructEntry {
    short_name: String,
    fields: Vec<(String, HrType)>,
    type_params: Option<Vec<String>>,
    vis: Option<bool>,
    origin_qname: String,
    is_single_item: bool,
}

struct ImportedEnumEntry {
    short_name: String,
    variants: Vec<(String, Vec<HrType>)>,
    type_params: Option<Vec<String>>,
    origin_qname: String,
}

struct ImportedAuraEntry {
    short_name: String,
    methods: Vec<FunctionSig>,
}

struct ImportedAliasEntry {
    short_name: String,
    target: HrType,
}

struct PrefixedKeyRef<'a> {
    full_key: &'a str,
    short_name: &'a str,
}

fn index_key_prefixes(index: &mut FxHashMap<String, Vec<String>>, key: &str) {
    let mut search_from = 0usize;
    while let Some(rel) = key[search_from..].find("::") {
        let boundary = search_from + rel;
        if boundary > 0 {
            let pfx = &key[..boundary];
            match index.get_mut(pfx) {
                Some(list) => list.push(alloc::string::String::from(key)),
                None => {
                    index.insert(
                        alloc::string::String::from(pfx),
                        alloc::vec![alloc::string::String::from(key)],
                    );
                }
            }
        }
        search_from = boundary + 2;
    }
}

fn collect_prefixed_keys<'a>(
    index: &'a FxHashMap<String, Vec<String>>,
    full_path: &str,
    scoped_path: Option<&str>,
) -> Vec<PrefixedKeyRef<'a>> {
    let mut out = Vec::new();
    let scoped_prefix_with_sep = scoped_path.map(|sp| alloc::format!("{sp}::"));
    if let (Some(sp), Some(ref sp_sep)) = (scoped_path, &scoped_prefix_with_sep) {
        if let Some(keys) = index.get(sp) {
            for k in keys {
                if let Some(short_name) = k.strip_prefix(sp_sep.as_str()) {
                    out.push(PrefixedKeyRef {
                        full_key: k.as_str(),
                        short_name,
                    });
                }
            }
        }
    }
    let full_prefix_with_sep = alloc::format!("{full_path}::");
    if let Some(keys) = index.get(full_path) {
        for k in keys {
            if let Some(ref sp_sep) = scoped_prefix_with_sep {
                if k.starts_with(sp_sep.as_str()) {
                    continue;
                }
            }
            if let Some(short_name) = k.strip_prefix(full_prefix_with_sep.as_str()) {
                out.push(PrefixedKeyRef {
                    full_key: k.as_str(),
                    short_name,
                });
            }
        }
    }
    out
}

/// Tracks type information across nested scopes.
#[derive(Debug, Clone)]
pub struct TypeEnv {
    /// Stack of scopes, each mapping variable names to their types.
    scopes: Vec<FxHashMap<String, VarInfo>>,
    /// Recycled scope maps to avoid per-block heap allocation in `push_scope`.
    scope_pool: Vec<FxHashMap<String, VarInfo>>,
    /// Registry of function signatures: name → shared immutable `FunctionSig`.
    pub(crate) functions: FxHashMap<String, alloc::sync::Arc<FunctionSig>>,
    /// Module-prefix index of declared functions for O(|mod|) `register_import`.
    functions_by_prefix: FxHashMap<String, Vec<String>>,
    /// Registry of struct definitions: name → field list.
    structs: FxHashMap<String, Vec<(String, HrType)>>,
    /// Module-prefix index of declared structs for O(|mod|) `register_import`.
    structs_by_prefix: FxHashMap<String, Vec<String>>,
    /// Registry of struct type parameters: name → ["T", "U", ...].
    struct_type_params: FxHashMap<String, Vec<String>>,
    aura_type_params: FxHashMap<String, Vec<String>>,
    /// Registry of enum definitions: name → variant list.
    enums: FxHashMap<String, Vec<(String, Vec<HrType>)>>,
    /// Module-prefix index of declared enums for O(|mod|) `register_import`.
    enums_by_prefix: FxHashMap<String, Vec<String>>,
    /// Variant-name index for O(1) `find_enum_by_variant`.
    enums_by_variant: FxHashMap<String, Vec<String>>,
    /// Registry of enum type parameters: name → ["A", "B", ...].
    enum_type_params: FxHashMap<String, Vec<String>>,
    /// Registry of aura (trait) definitions: name → method signatures.
    auras: FxHashMap<String, Vec<FunctionSig>>,
    /// Module-prefix index of declared auras for O(|mod|) `register_import`.
    auras_by_prefix: FxHashMap<String, Vec<String>>,
    /// Registry of aura implementations: type_name → set of aura names.
    aura_impls: FxHashMap<String, FxHashSet<String>>,
    /// Registry of type aliases: alias_name → target type.
    type_aliases: FxHashMap<String, HrType>,
    /// Module-prefix index of declared type aliases for O(|mod|) `register_import`.
    aliases_by_prefix: FxHashMap<String, Vec<String>>,
    /// Current function return type (for checking `cooked` statements).
    current_return_type: Option<HrType>,
    /// Current module context for visibility checking.
    current_module: Option<String>,
    /// Visibility of functions: qualified_name → is_public.
    function_visibility: FxHashMap<String, bool>,
    /// Visibility of struct fields: struct_name → field_name → is_public.
    field_visibility: FxHashMap<String, FxHashMap<String, bool>>,
    /// Visibility of structs: qualified_name → is_public.
    struct_visibility: FxHashMap<String, bool>,
    /// Current self type (for resolving `Self` and `me` inside impl blocks).
    current_self_type: Option<HrType>,
    /// Active generic type parameters in the current function or impl block (`[T, U]`).
    active_type_params: FxHashSet<String>,
    /// Whether built-in stdlib signatures are enabled for lookup.
    include_stdlib: bool,
}

/// Information about a variable in scope.
#[derive(Debug, Clone)]
pub struct VarInfo {
    pub ty: HrType,
    pub is_mutable: bool,
    pub line: usize,
}

/// A function signature.
#[derive(Debug, Clone)]
pub struct FunctionSig {
    pub name: String,
    pub params: Vec<(String, HrType, bool, bool)>,
    pub return_type: HrType,
    pub type_params: Vec<String>,
    pub where_clauses: Vec<(String, Vec<String>)>,
}

impl TypeEnv {
    /// Creates a new type environment with a single global scope.
    pub fn new() -> Self {
        Self {
            scopes: vec![FxHashMap::default()],
            scope_pool: Vec::with_capacity(8),
            functions: FxHashMap::default(),
            functions_by_prefix: FxHashMap::default(),
            structs: FxHashMap::default(),
            structs_by_prefix: FxHashMap::default(),
            struct_type_params: FxHashMap::default(),
            aura_type_params: FxHashMap::default(),
            enums: FxHashMap::default(),
            enums_by_prefix: FxHashMap::default(),
            enums_by_variant: FxHashMap::default(),
            enum_type_params: FxHashMap::default(),
            auras: FxHashMap::default(),
            auras_by_prefix: FxHashMap::default(),
            aura_impls: FxHashMap::default(),
            type_aliases: FxHashMap::default(),
            aliases_by_prefix: FxHashMap::default(),
            current_return_type: None,
            current_module: None,
            function_visibility: FxHashMap::default(),
            field_visibility: FxHashMap::default(),
            struct_visibility: FxHashMap::default(),
            current_self_type: None,
            active_type_params: FxHashSet::default(),
            include_stdlib: false,
        }
    }

    /// Returns true if no type aliases or `Self` type are registered (fast-skip for alias walks).
    #[inline(always)]
    pub fn has_no_aliases_or_self(&self) -> bool {
        self.type_aliases.is_empty() && self.current_self_type.is_none()
    }

    /// Sets the active generic type parameters in scope.
    pub fn set_active_type_params(&mut self, params: FxHashSet<String>) {
        self.active_type_params = params;
    }

    /// Returns a clone of the active generic type parameters in scope.
    pub fn active_type_params(&self) -> FxHashSet<String> {
        self.active_type_params.clone()
    }

    /// Returns true if `name` is an active generic type parameter in the current scope.
    #[inline]
    pub fn is_active_type_param(&self, name: &str) -> bool {
        self.active_type_params.contains(name)
    }

    /// Enables built-in stdlib signature lookups from the static cache.
    #[inline(always)]
    pub fn enable_stdlib(&mut self) {
        self.include_stdlib = true;
    }

    /// Returns the current module path or an empty string if at top-level.
    #[inline(always)]
    pub(crate) fn current_module_or_empty(&self) -> &str {
        if let Some(module) = self.current_module() {
            return module;
        }
        ""
    }

    /// Pushes a new scope onto the stack, reusing a pooled map when available.
    #[inline(always)]
    pub fn push_scope(&mut self) {
        match self.scope_pool.pop() {
            Some(scope) => self.scopes.push(scope),
            None => self.scopes.push(FxHashMap::default()),
        }
    }

    /// Pops the innermost scope and recycles its map into `scope_pool`.
    #[inline(always)]
    pub fn pop_scope(&mut self) {
        if let Some(mut scope) = self.scopes.pop() {
            scope.clear();
            if self.scope_pool.len() < 16 {
                self.scope_pool.push(scope);
            }
        }
    }

    /// Defines a variable in the current (innermost) scope.
    pub fn define_var(&mut self, name: &str, info: VarInfo) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), info);
        }
    }

    /// Looks up a variable by name, searching from innermost scope outward.
    pub fn lookup_var(&self, name: &str) -> Option<&VarInfo> {
        for scope in self.scopes.iter().rev() {
            if let Some(info) = scope.get(name) {
                return Some(info);
            }
        }
        None
    }

    /// Refines any `HrType::Void` wildcard slots in `name`'s declared type using concrete
    /// slots from `incoming` (e.g. `Option[Void]` mutated with `bet({{s}})` becomes `Option[Str]`).
    pub fn refine_var_type(&mut self, name: &str, incoming: &HrType) {
        if matches!(
            incoming,
            HrType::Int | HrType::Float | HrType::Bool | HrType::Str | HrType::Char
        ) {
            for scope in self.scopes.iter_mut().rev() {
                if let Some(info) = scope.get_mut(name) {
                    if info.ty == HrType::Void {
                        info.ty = incoming.clone();
                    }
                    return;
                }
            }
            return;
        }
        for scope in self.scopes.iter_mut().rev() {
            if let Some(info) = scope.get_mut(name) {
                if let Some(refined) = super::refine_void_slots(&info.ty, incoming) {
                    info.ty = refined;
                }
                return;
            }
        }
    }

    /// Registers a function signature.
    pub fn define_function(&mut self, sig: FunctionSig) {
        let key = sig.name.clone();
        let is_new = self
            .functions
            .insert(key.clone(), alloc::sync::Arc::new(sig))
            .is_none();
        if is_new {
            index_key_prefixes(&mut self.functions_by_prefix, &key);
        }
    }

    /// Looks up a shared function signature handle without deep-cloning parameter/return types.
    #[inline(always)]
    pub fn lookup_function_arc(&self, name: &str) -> Option<&alloc::sync::Arc<FunctionSig>> {
        if let Some(ref cur_mod) = self.current_module {
            let scoped = format!("{cur_mod}::{name}");
            if let Some(sig) = self.functions.get(&scoped) {
                return Some(sig);
            }
        }
        if let Some(sig) = self.functions.get(name) {
            return Some(sig);
        }
        if self.include_stdlib {
            return super::stdlib_signatures_arc().get(name);
        }
        None
    }

    /// Looks up a function signature by name (checking the active module scope first).
    #[inline(always)]
    pub fn lookup_function(&self, name: &str) -> Option<&FunctionSig> {
        self.lookup_function_arc(name).map(AsRef::as_ref)
    }

    /// Returns `true` if a user-defined (or module-scoped) function explicitly shadows `name`.
    pub fn has_user_function(&self, name: &str) -> bool {
        if self.functions.contains_key(name) {
            return true;
        }
        if !name.contains("::") {
            if let Some(ref cur_mod) = self.current_module {
                return self.functions.contains_key(&format!("{cur_mod}::{name}"));
            }
        }
        false
    }

    /// Registers a struct definition.
    pub fn define_struct(&mut self, name: &str, fields: Vec<(String, HrType)>) {
        let key = alloc::string::String::from(name);
        let is_new = self.structs.insert(key.clone(), fields).is_none();
        if is_new {
            index_key_prefixes(&mut self.structs_by_prefix, &key);
        }
    }

    /// Registers a struct's generic type parameters.
    pub fn define_struct_type_params(&mut self, name: &str, params: Vec<String>) {
        self.struct_type_params.insert(name.to_string(), params);
    }

    /// Looks up struct fields by name (checking active module scope first).
    pub fn lookup_struct(&self, name: &str) -> Option<&Vec<(String, HrType)>> {
        if !name.contains("::") {
            if let Some(ref cur_mod) = self.current_module {
                let scoped = format!("{cur_mod}::{name}");
                if let Some(s) = self.structs.get(&scoped) {
                    return Some(s);
                }
            }
        }
        self.structs.get(name)
    }

    /// Looks up struct type parameters by name (checking active module scope first).
    pub fn lookup_struct_type_params(&self, name: &str) -> Option<&Vec<String>> {
        if !name.contains("::") {
            if let Some(ref cur_mod) = self.current_module {
                let scoped = format!("{cur_mod}::{name}");
                if let Some(p) = self.struct_type_params.get(&scoped) {
                    return Some(p);
                }
            }
        }
        self.struct_type_params.get(name)
    }

    /// Registers an enum definition.
    pub fn define_enum(&mut self, name: &str, variants: Vec<(String, Vec<HrType>)>) {
        let key = alloc::string::String::from(name);
        self.index_enum_variants(&key, &variants);
        let is_new = self.enums.insert(key.clone(), variants).is_none();
        if is_new {
            index_key_prefixes(&mut self.enums_by_prefix, &key);
        }
    }

    fn index_enum_variants(&mut self, enum_key: &str, variants: &[(String, Vec<HrType>)]) {
        for (vname, _) in variants {
            match self.enums_by_variant.get_mut(vname.as_str()) {
                Some(list) => {
                    if !list.iter().any(|existing| existing == enum_key) {
                        list.push(alloc::string::String::from(enum_key));
                    }
                }
                None => {
                    self.enums_by_variant.insert(
                        vname.clone(),
                        alloc::vec![alloc::string::String::from(enum_key)],
                    );
                }
            }
        }
    }

    /// Registers an enum's generic type parameters.
    pub fn define_enum_type_params(&mut self, name: &str, params: Vec<String>) {
        self.enum_type_params.insert(name.to_string(), params);
    }

    /// Looks up enum type parameters by name (checking active module scope first).
    pub fn lookup_enum_type_params(&self, name: &str) -> Option<&Vec<String>> {
        if !name.contains("::") {
            if let Some(ref cur_mod) = self.current_module {
                let scoped = format!("{cur_mod}::{name}");
                if let Some(p) = self.enum_type_params.get(&scoped) {
                    return Some(p);
                }
            }
        }
        self.enum_type_params.get(name)
    }

    /// Looks up enum variants by name (checking active module scope first).
    pub fn lookup_enum(&self, name: &str) -> Option<&Vec<(String, Vec<HrType>)>> {
        if !name.contains("::") {
            if let Some(ref cur_mod) = self.current_module {
                let scoped = format!("{cur_mod}::{name}");
                if let Some(e) = self.enums.get(&scoped) {
                    return Some(e);
                }
            }
        }
        self.enums.get(name)
    }

    /// Finds the enum name that contains a variant with the given name in O(1).
    /// Returns `Some(enum_name)` if found (preferring the active module).
    pub fn find_enum_by_variant(&self, variant_name: &str) -> Option<String> {
        let candidates = self.enums_by_variant.get(variant_name)?;
        if let Some(ref cur_mod) = self.current_module {
            let pfx = alloc::format!("{cur_mod}::");
            if let Some(local) = candidates.iter().find(|e| e.starts_with(&pfx)) {
                return Some(local.clone());
            }
        }
        candidates.first().cloned()
    }

    /// Registers an aura (trait) definition.
    pub fn define_aura(&mut self, name: &str, methods: Vec<FunctionSig>) {
        let key = alloc::string::String::from(name);
        let is_new = self.auras.insert(key.clone(), methods).is_none();
        if is_new {
            index_key_prefixes(&mut self.auras_by_prefix, &key);
        }
    }

    /// Registers generic type parameter names declared on an `aura` trait.
    pub fn define_aura_type_params(&mut self, name: &str, params: Vec<String>) {
        self.aura_type_params.insert(name.to_string(), params);
    }

    /// Looks up generic type parameter names declared on an `aura` trait.
    pub fn lookup_aura_type_params(&self, name: &str) -> Option<&Vec<String>> {
        if !name.contains("::") {
            if let Some(ref cur_mod) = self.current_module {
                let scoped = format!("{cur_mod}::{name}");
                if let Some(p) = self.aura_type_params.get(&scoped) {
                    return Some(p);
                }
            }
        }
        self.aura_type_params.get(name)
    }

    /// Looks up an aura (trait) definition by name (checking active module scope first).
    pub fn lookup_aura(&self, name: &str) -> Option<&Vec<FunctionSig>> {
        if !name.contains("::") {
            if let Some(ref cur_mod) = self.current_module {
                let scoped = format!("{cur_mod}::{name}");
                if let Some(a) = self.auras.get(&scoped) {
                    return Some(a);
                }
            }
        }
        self.auras.get(name)
    }

    /// Registers an aura implementation for a type.
    pub fn add_aura_impl(&mut self, type_name: &str, aura_name: &str) {
        self.aura_impls
            .entry(type_name.to_string())
            .or_default()
            .insert(aura_name.to_string());
    }

    /// Checks if a type has a specific aura (trait) implementation.
    pub fn has_aura_impl(&self, type_name: &str, aura_name: &str) -> bool {
        self.aura_impls
            .get(type_name)
            .is_some_and(|impls| impls.contains(aura_name))
    }

    /// Returns the set of auras (traits) implemented by `type_name`, if any.
    pub fn aura_impls_for_type(&self, type_name: &str) -> Option<&FxHashSet<String>> {
        self.aura_impls.get(type_name)
    }

    /// Sets the current function's return type.
    pub fn set_return_type(&mut self, ty: Option<HrType>) {
        self.current_return_type = ty;
    }

    /// Gets the current function's expected return type.
    pub fn return_type(&self) -> Option<&HrType> {
        self.current_return_type.as_ref()
    }

    /// Sets the current self type for impl blocks.
    pub fn set_self_type(&mut self, ty: Option<HrType>) {
        self.current_self_type = ty;
    }

    /// Gets the current self type.
    pub fn self_type(&self) -> Option<&HrType> {
        self.current_self_type.as_ref()
    }

    /// Registers a type alias: `aka Name ~> Type`.
    pub fn define_type_alias(&mut self, name: &str, target: HrType) {
        let key = alloc::string::String::from(name);
        let is_new = self.type_aliases.insert(key.clone(), target).is_none();
        if is_new {
            index_key_prefixes(&mut self.aliases_by_prefix, &key);
        }
    }

    /// Resolves a type alias by name. Returns the target type if it's an alias.
    pub fn resolve_type_alias(&self, name: &str) -> Option<&HrType> {
        self.type_aliases.get(name)
    }

    // ── Visibility tracking (R4) ──────────────────────────────

    /// Sets the current module context for visibility checking.
    pub fn set_current_module(&mut self, module: Option<String>) {
        self.current_module = module;
    }

    /// Gets the current module context.
    pub fn current_module(&self) -> Option<&str> {
        self.current_module.as_deref()
    }

    /// Registers the visibility of a function.
    pub fn set_function_visibility(&mut self, name: &str, is_public: bool) {
        self.function_visibility.insert(name.to_string(), is_public);
    }

    /// Returns whether a function is public. Defaults to true for stdlib/unregistered functions.
    pub fn is_function_public(&self, name: &str) -> Option<bool> {
        self.function_visibility.get(name).copied()
    }

    /// Registers the visibility of a struct field.
    pub fn set_field_visibility(&mut self, struct_name: &str, field_name: &str, is_public: bool) {
        self.field_visibility
            .entry(struct_name.to_string())
            .or_default()
            .insert(field_name.to_string(), is_public);
    }

    /// Returns whether a struct field is public. Defaults to None (unknown) for unregistered fields.
    pub fn is_field_public(&self, struct_name: &str, field_name: &str) -> Option<bool> {
        self.field_visibility
            .get(struct_name)
            .and_then(|fields| fields.get(field_name))
            .copied()
    }

    /// Registers the visibility of a struct.
    pub fn set_struct_visibility(&mut self, name: &str, is_public: bool) {
        self.struct_visibility.insert(name.to_string(), is_public);
    }

    /// Returns whether a struct is public. Defaults to None (unknown) for unregistered structs.
    pub fn is_struct_public(&self, name: &str) -> Option<bool> {
        self.struct_visibility.get(name).copied()
    }

    /// Mirrors imported module symbols (functions, structs, enums, auras, aliases) into the
    /// current scope in O(|imported_module|) using module-prefix indexes and `Arc::clone` sharing.
    pub fn register_import(&mut self, path: &[String], alias: Option<&str>, prefix: &str) {
        let full_path = path.join("::");
        let scoped_path = (!prefix.is_empty()).then(|| alloc::format!("{prefix}::{full_path}"));
        let scoped_ref = scoped_path.as_deref();

        let qualify = |name: &str| -> String {
            if prefix.is_empty() {
                alloc::string::String::from(name)
            } else {
                alloc::format!("{prefix}::{name}")
            }
        };

        let importer_mod = (!prefix.is_empty()).then_some(prefix);

        // 1. Mirror functions via module-prefix index + O(1) Arc refcount bump
        let mut matching_funcs: Vec<ImportedFuncEntry> = Vec::new();
        for key_ref in collect_prefixed_keys(&self.functions_by_prefix, &full_path, scoped_ref) {
            let Some(arc_sig) = self.functions.get(key_ref.full_key) else {
                continue;
            };
            let vis = self.is_function_public(key_ref.full_key);
            if vis == Some(false) {
                let def_mod = super::extract_module_prefix(key_ref.full_key);
                if !super::is_same_or_child_module(importer_mod, def_mod.as_deref()) {
                    continue;
                }
            }
            matching_funcs.push(ImportedFuncEntry {
                short_name: alloc::string::String::from(key_ref.short_name),
                sig: alloc::sync::Arc::clone(arc_sig),
                vis,
                is_single_item: false,
            });
        }
        if path.len() >= 2 {
            if let (Some(last), Some(arc_sig)) = (path.last(), self.functions.get(&full_path)) {
                let vis = self.is_function_public(&full_path);
                let allowed = if vis == Some(false) {
                    let def_mod = super::extract_module_prefix(&full_path);
                    super::is_same_or_child_module(importer_mod, def_mod.as_deref())
                } else {
                    true
                };
                if allowed {
                    matching_funcs.push(ImportedFuncEntry {
                        short_name: last.clone(),
                        sig: alloc::sync::Arc::clone(arc_sig),
                        vis,
                        is_single_item: true,
                    });
                }
            }
        }

        for entry in matching_funcs {
            let import_name = match alias {
                Some(a) if entry.is_single_item => alloc::string::String::from(a),
                Some(a) => alloc::format!("{a}::{}", entry.short_name),
                None => entry.short_name,
            };
            let qualified_name = qualify(&import_name);
            self.functions.insert(qualified_name.clone(), entry.sig);
            if let Some(v) = entry.vis {
                self.set_function_visibility(&qualified_name, v);
            }
        }

        // 2. Mirror structs via module-prefix index
        let mut matching_structs: Vec<ImportedStructEntry> = Vec::new();
        for key_ref in collect_prefixed_keys(&self.structs_by_prefix, &full_path, scoped_ref) {
            let Some(fields) = self.structs.get(key_ref.full_key) else {
                continue;
            };
            let vis = self.is_struct_public(key_ref.full_key);
            if vis == Some(false) {
                let def_mod = super::extract_module_prefix(key_ref.full_key);
                if !super::is_same_or_child_module(importer_mod, def_mod.as_deref()) {
                    continue;
                }
            }
            matching_structs.push(ImportedStructEntry {
                short_name: alloc::string::String::from(key_ref.short_name),
                fields: fields.clone(),
                type_params: self.lookup_struct_type_params(key_ref.full_key).cloned(),
                vis,
                origin_qname: alloc::string::String::from(key_ref.full_key),
                is_single_item: false,
            });
        }
        if path.len() >= 2 {
            if let (Some(last), Some(fields)) = (path.last(), self.structs.get(&full_path)) {
                let vis = self.is_struct_public(&full_path);
                let allowed = if vis == Some(false) {
                    let def_mod = super::extract_module_prefix(&full_path);
                    super::is_same_or_child_module(importer_mod, def_mod.as_deref())
                } else {
                    true
                };
                if allowed {
                    matching_structs.push(ImportedStructEntry {
                        short_name: last.clone(),
                        fields: fields.clone(),
                        type_params: self.lookup_struct_type_params(&full_path).cloned(),
                        vis,
                        origin_qname: full_path.clone(),
                        is_single_item: true,
                    });
                }
            }
        }

        for entry in matching_structs {
            let import_name = match alias {
                Some(a) if entry.is_single_item => alloc::string::String::from(a),
                Some(a) => alloc::format!("{a}::{}", entry.short_name),
                None => entry.short_name,
            };
            let qualified_name = qualify(&import_name);
            self.structs.insert(qualified_name.clone(), entry.fields);
            if let Some(params) = entry.type_params {
                self.define_struct_type_params(&qualified_name, params);
            }
            if let Some(v) = entry.vis {
                self.set_struct_visibility(&qualified_name, v);
            }
            if let Some(fields_vis) = self.field_visibility.get(&entry.origin_qname).cloned() {
                for (f_name, f_vis) in fields_vis {
                    self.set_field_visibility(&qualified_name, &f_name, f_vis);
                }
            }
            if let Some(auras) = self.aura_impls.get(&entry.origin_qname).cloned() {
                for aura_name in auras {
                    self.add_aura_impl(&qualified_name, &aura_name);
                }
            }
            if entry.origin_qname != qualified_name
                && !self.type_aliases.contains_key(&qualified_name)
            {
                self.type_aliases
                    .insert(qualified_name, HrType::Named(entry.origin_qname));
            }
        }

        // 3. Mirror enums via module-prefix index (wildcard and single-enum imports)
        let mut matching_enums: Vec<ImportedEnumEntry> = Vec::new();
        for key_ref in collect_prefixed_keys(&self.enums_by_prefix, &full_path, None) {
            let Some(variants) = self.enums.get(key_ref.full_key) else {
                continue;
            };
            matching_enums.push(ImportedEnumEntry {
                short_name: alloc::string::String::from(key_ref.short_name),
                variants: variants.clone(),
                type_params: self.lookup_enum_type_params(key_ref.full_key).cloned(),
                origin_qname: alloc::string::String::from(key_ref.full_key),
            });
        }
        if path.len() >= 2 {
            if let (Some(last), Some(variants)) = (path.last(), self.enums.get(&full_path)) {
                matching_enums.push(ImportedEnumEntry {
                    short_name: last.clone(),
                    variants: variants.clone(),
                    type_params: self.lookup_enum_type_params(&full_path).cloned(),
                    origin_qname: full_path.clone(),
                });
            }
        }

        for entry in matching_enums {
            let import_name = match alias {
                Some(a) if path.len() >= 2 && entry.origin_qname == full_path => {
                    alloc::string::String::from(a)
                }
                Some(a) => alloc::format!("{a}::{}", entry.short_name),
                None => entry.short_name,
            };
            let qualified_name = qualify(&import_name);
            self.index_enum_variants(&qualified_name, &entry.variants);
            self.enums.insert(qualified_name.clone(), entry.variants);
            if let Some(params) = entry.type_params {
                self.define_enum_type_params(&qualified_name, params);
            }
            if entry.origin_qname != qualified_name {
                self.type_aliases
                    .insert(qualified_name, HrType::Named(entry.origin_qname));
            }
        }

        // 4. Mirror auras (traits) via module-prefix index
        let mut matching_auras: Vec<ImportedAuraEntry> = Vec::new();
        for key_ref in collect_prefixed_keys(&self.auras_by_prefix, &full_path, None) {
            if let Some(methods) = self.auras.get(key_ref.full_key) {
                matching_auras.push(ImportedAuraEntry {
                    short_name: alloc::string::String::from(key_ref.short_name),
                    methods: methods.clone(),
                });
            }
        }

        for entry in matching_auras {
            let import_name = match alias {
                Some(a) => alloc::format!("{a}::{}", entry.short_name),
                None => entry.short_name,
            };
            let qualified_name = qualify(&import_name);
            self.auras.insert(qualified_name, entry.methods);
        }

        // 5. Mirror type aliases via module-prefix index
        let mut matching_aliases: Vec<ImportedAliasEntry> = Vec::new();
        for key_ref in collect_prefixed_keys(&self.aliases_by_prefix, &full_path, None) {
            if let Some(target) = self.type_aliases.get(key_ref.full_key) {
                matching_aliases.push(ImportedAliasEntry {
                    short_name: alloc::string::String::from(key_ref.short_name),
                    target: target.clone(),
                });
            }
        }

        for entry in matching_aliases {
            let import_name = match alias {
                Some(a) => alloc::format!("{a}::{}", entry.short_name),
                None => entry.short_name,
            };
            let qualified_name = qualify(&import_name);
            self.type_aliases.insert(qualified_name, entry.target);
        }
    }
}

impl Default for TypeEnv {
    fn default() -> Self {
        Self::new()
    }
}
