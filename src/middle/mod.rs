//! Shared middle-end AST preparation, AOP weaving, monomorphization,
//! ownership/ghosting analysis, and import resolution shared across
//! both the GCC (`libgccjit`) and LLVM (`inkwell`) compiler backends.

pub mod desugar;
pub mod free_vars;
pub mod ghosting;
pub mod lookup_cache;
pub mod loop_fast;
pub mod monomorphize;
pub mod prepare;

use std::path::Path;

pub use desugar::{
    desugar_templates_and_normalize_types, infer_program_tagged_return_types,
    infer_tagged_return_type, lower_destructure_stmt, normalize_builtin_generic_type,
    parse_template_interpolation_parts_with_span,
};
pub use ghosting::{analyze_function_ghosting, analyze_function_ghosting_with_enums};
pub use lookup_cache::NamespaceLookupCache;
pub use loop_fast::program_has_exec_top_level_stmts;
pub use prepare::{
    prepare_owned_program_with_options, prepare_program, prepare_program_with_flags,
    prepare_program_with_options, weave_stans_in_items_changed, PrepareOptions, VariantLookupEntry,
};

/// Collects top-level statements across `items` (including inline `Module` items) and runs
/// conditional/closure ghosting analysis so `__hr_main` allocates `baggage_flags` identically to functions.
pub fn analyze_top_level_items_ghosting(
    items: &[Item],
    enums: &HashMap<String, EnumDecl>,
) -> HashSet<String> {
    fn collect_stmts(items: &[Item], out: &mut Vec<Stmt>) {
        for item in items {
            match item {
                Item::Stmt(s) => out.push(s.clone()),
                Item::Module(m) => collect_stmts(&m.items, out),
                _ => {}
            }
        }
    }
    let mut body = Vec::new();
    collect_stmts(items, &mut body);
    if body.is_empty() {
        return HashSet::default();
    }
    let synth = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: true,
        is_plz_follow: false,
        name: "__hr_main".to_string(),
        type_params: Vec::new(),
        lifetime_params: Vec::new(),
        params: Vec::new(),
        return_type: None,
        where_clauses: Vec::new(),
        body,
        is_public: false,
        span: Span::new(0, 0, 1, 1),
    };
    analyze_function_ghosting_with_enums(&synth, enums)
}
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use crate::{
    ast::{
        types::HrType, BinOp, EnumDecl, Expr, FunctionDecl, ImportDecl, Item, ModuleDecl, Stmt,
        UnaryOp,
    },
    error::{ErrorKind, HrError},
    span::Span,
};

/// The current ownership state of a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnershipState {
    /// Variable owns its value — freed at scope exit.
    Owned,
    /// Value was moved (ghosted) to another variable.
    Ghosted,
    /// Value was moved in some branches but not others.
    ConditionallyGhosted,
    /// Value is borrowed from a handle, static literal, etc. — NEVER freed.
    Borrowed,
}

/// Returns true if the type has PlotArmor (Copy semantics — not ghosted on move).
pub fn has_plot_armor(ty: &HrType) -> bool {
    match ty {
        HrType::Int
        | HrType::SizedInt(_)
        | HrType::Float
        | HrType::Bool
        | HrType::Char
        | HrType::Ref(..) => true,
        HrType::Tuple(elems) => elems.iter().all(has_plot_armor),
        _ => false,
    }
}

/// Checks if a `stan` target pattern matches a function name (`"*"`, `"prefix_*"`, or exact).
pub fn stan_pattern_matches(pattern: &str, name: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return name.starts_with(prefix);
    }
    pattern == name
}

/// Prefix for runtime-togglable `stan` aspect active flags (`0 = active`, `1 = ghosted`).
pub const STAN_ACTIVE_PREFIX: &str = "__hr_stan_active_";

/// Prefix for temporary return value variables synthesized during `after` advice weaving.
const RET_TMP_PREFIX: &str = "__hr_ret_tmp_";

/// Self parameter identifier.
pub const PARAM_SELF: &str = "self";

/// Gen-Z `me` self-parameter alias used in typed method signatures (`|Guard me|`).
pub const PARAM_ME: &str = "me";

/// Map from module path prefix to imported declarations.
pub type ModuleImportMap = HashMap<String, Vec<ImportDecl>>;

/// Replaces `SelfType` in a method's parameters with `&mut TargetType` (or `&TargetType`).
pub fn resolve_self_type_in_method(method: &FunctionDecl, target_type: &HrType) -> FunctionDecl {
    let mut resolved = method.clone();
    for param in &mut resolved.params {
        if param.ty == HrType::SelfType {
            param.ty = HrType::RefMut(Box::new(target_type.clone()), None);
        } else if let HrType::Ref(inner, lifetime) = &param.ty {
            if **inner == HrType::SelfType {
                param.ty = HrType::Ref(Box::new(target_type.clone()), lifetime.clone());
            }
        } else if let HrType::RefMut(inner, lifetime) = &param.ty {
            if **inner == HrType::SelfType {
                param.ty = HrType::RefMut(Box::new(target_type.clone()), lifetime.clone());
            }
        }
    }
    resolved
}

/// Weaves all `stan` aspect declarations into matching `plz_follow` functions and methods.
pub fn weave_stans_in_items(items: &mut [Item]) {
    let mut stans = Vec::new();
    collect_stans_recursive(items, &mut stans);
    if stans.is_empty() {
        return;
    }
    apply_stans_recursive(items, &stans);
}

pub fn collect_stans_recursive(items: &[Item], out: &mut Vec<crate::ast::StanDecl>) {
    for item in items {
        match item {
            Item::Stan(s) => out.push(s.clone()),
            Item::Module(m) => collect_stans_recursive(&m.items, out),
            _ => {}
        }
    }
}

pub fn apply_stans_recursive(items: &mut [Item], stans: &[crate::ast::StanDecl]) {
    for item in items {
        match item {
            Item::Function(f) if f.is_plz_follow => {
                weave_stans_into_fn(f, stans);
            }
            Item::Impl(imp) => {
                for method in &mut imp.methods {
                    if method.is_plz_follow {
                        weave_stans_into_fn(method, stans);
                    }
                }
            }
            Item::Module(m) => {
                apply_stans_recursive(&mut m.items, stans);
            }
            _ => {}
        }
    }
}

pub fn weave_stans_into_fn(f: &mut FunctionDecl, stans: &[crate::ast::StanDecl]) {
    let matching: Vec<&crate::ast::StanDecl> = stans
        .iter()
        .filter(|s| stan_pattern_matches(&s.target_pattern, &f.name))
        .collect();
    if matching.is_empty() {
        return;
    }

    let mut before_stmts = Vec::new();
    let mut after_stmts = Vec::new();
    for s in &matching {
        if !s.before_body.is_empty() {
            before_stmts.push(make_stan_guard_stmt(&s.name, &s.before_body, s.span));
        }
        if !s.after_body.is_empty() {
            after_stmts.push(make_stan_guard_stmt(&s.name, &s.after_body, s.span));
        }
    }

    if !after_stmts.is_empty() {
        let mut counter = 0usize;
        inject_after_advice_in_block(&mut f.body, &after_stmts, &f.return_type, &mut counter);
        let ends_with_return = f
            .body
            .last()
            .is_some_and(|stmt| matches!(stmt, Stmt::Return { .. }));
        if !ends_with_return {
            f.body.extend(after_stmts);
        }
    }

    if !before_stmts.is_empty() {
        before_stmts.append(&mut f.body);
        f.body = before_stmts;
    }
}

pub fn make_stan_guard_stmt(name: &str, body: &[Stmt], span: Span) -> Stmt {
    let flag_ident = Expr::Ident {
        name: format!("{STAN_ACTIVE_PREFIX}{name}"),
        span,
    };
    let cond = Expr::BinaryOp {
        left: Box::new(flag_ident),
        op: BinOp::Eq,
        right: Box::new(Expr::IntLit { value: 0, span }),
        span,
    };
    Stmt::If {
        condition: cond,
        then_body: body.to_vec(),
        else_if_clauses: vec![],
        else_body: None,
        span,
    }
}

pub fn inject_after_advice_in_block(
    stmts: &mut Vec<Stmt>,
    after_stmts: &[Stmt],
    return_type: &Option<HrType>,
    counter: &mut usize,
) {
    let mut new_stmts = Vec::with_capacity(stmts.len());
    for stmt in stmts.drain(..) {
        match stmt {
            Stmt::Return {
                value: Some(expr),
                span,
            } => {
                *counter += 1;
                let tmp_name = format!("{RET_TMP_PREFIX}{}", *counter);
                new_stmts.push(Stmt::VarDecl {
                    name: tmp_name.clone(),
                    ty: return_type.clone(),
                    value: expr,
                    is_mutable: false,
                    span,
                });
                new_stmts.extend_from_slice(after_stmts);
                new_stmts.push(Stmt::Return {
                    value: Some(Expr::Ident {
                        name: tmp_name,
                        span,
                    }),
                    span,
                });
            }
            Stmt::Return { value: None, span } => {
                new_stmts.extend_from_slice(after_stmts);
                new_stmts.push(Stmt::Return { value: None, span });
            }
            Stmt::If {
                condition,
                mut then_body,
                mut else_if_clauses,
                mut else_body,
                span,
            } => {
                inject_after_advice_in_block(&mut then_body, after_stmts, return_type, counter);
                for (_, clause_body) in &mut else_if_clauses {
                    inject_after_advice_in_block(clause_body, after_stmts, return_type, counter);
                }
                if let Some(ref mut eb) = else_body {
                    inject_after_advice_in_block(eb, after_stmts, return_type, counter);
                }
                new_stmts.push(Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body,
                    span,
                });
            }
            Stmt::While {
                condition,
                mut body,
                span,
            } => {
                inject_after_advice_in_block(&mut body, after_stmts, return_type, counter);
                new_stmts.push(Stmt::While {
                    condition,
                    body,
                    span,
                });
            }
            Stmt::Loop { mut body, span } => {
                inject_after_advice_in_block(&mut body, after_stmts, return_type, counter);
                new_stmts.push(Stmt::Loop { body, span });
            }
            Stmt::For {
                variable,
                iterable,
                mut body,
                span,
            } => {
                inject_after_advice_in_block(&mut body, after_stmts, return_type, counter);
                new_stmts.push(Stmt::For {
                    variable,
                    iterable,
                    body,
                    span,
                });
            }
            Stmt::Match {
                scrutinee,
                mut arms,
                span,
            } => {
                for arm in &mut arms {
                    inject_after_advice_in_block(&mut arm.body, after_stmts, return_type, counter);
                }
                new_stmts.push(Stmt::Match {
                    scrutinee,
                    arms,
                    span,
                });
            }
            Stmt::Block { mut stmts, span } => {
                inject_after_advice_in_block(&mut stmts, after_stmts, return_type, counter);
                new_stmts.push(Stmt::Block { stmts, span });
            }
            other => new_stmts.push(other),
        }
    }
    *stmts = new_stmts;
}

/// Evaluates a compile-time integer constant expression.
pub fn eval_const_int(expr: &Expr) -> Option<i64> {
    match expr {
        Expr::IntLit { value, .. } => Some(*value),
        Expr::CharLit { value, .. } => Some(*value as i64),
        Expr::UnaryOp {
            op: UnaryOp::Neg,
            operand,
            ..
        } => eval_const_int(operand).map(|v| v.wrapping_neg()),
        Expr::UnaryOp {
            op: UnaryOp::BitNot,
            operand,
            ..
        } => eval_const_int(operand).map(|v| !v),
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            let l = eval_const_int(left)?;
            let r = eval_const_int(right)?;
            match op {
                BinOp::Add => Some(l.wrapping_add(r)),
                BinOp::Sub => Some(l.wrapping_sub(r)),
                BinOp::Mul => Some(l.wrapping_mul(r)),
                BinOp::Div if r != 0 => Some(l.wrapping_div(r)),
                BinOp::Mod if r != 0 => Some(l.wrapping_rem(r)),
                BinOp::BitAnd => Some(l & r),
                BinOp::BitOr => Some(l | r),
                BinOp::BitXor => Some(l ^ r),
                BinOp::Shl => Some(l.wrapping_shl(r as u32)),
                BinOp::Shr => Some(l.wrapping_shr(r as u32)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Evaluates a compile-time floating-point constant expression.
pub fn eval_const_float(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::FloatLit { value, .. } => {
            let parsed = match value.parse::<f64>() {
                Ok(v) => v,
                Err(_parse_err) => return None,
            };
            Some(parsed)
        }
        Expr::UnaryOp {
            op: UnaryOp::Neg,
            operand,
            ..
        } => eval_const_float(operand).map(|v| -v),
        _ => None,
    }
}

/// Recursively resolves `tax` module file imports into inline `Item::Module` declarations.
pub fn resolve_imports_recursive(
    items: &mut Vec<Item>,
    current_module_path: &[String],
    search_path: Option<&Path>,
    module_imports: &mut HashMap<String, Vec<ImportDecl>>,
    loaded_files: &mut HashSet<String>,
) -> Result<(), Vec<HrError>> {
    resolve_imports_recursive_with_dir(
        items,
        current_module_path,
        search_path,
        search_path,
        module_imports,
        loaded_files,
    )
}

fn resolve_imports_recursive_with_dir(
    items: &mut Vec<Item>,
    current_module_path: &[String],
    current_dir: Option<&Path>,
    root_search_path: Option<&Path>,
    module_imports: &mut HashMap<String, Vec<ImportDecl>>,
    loaded_files: &mut HashSet<String>,
) -> Result<(), Vec<HrError>> {
    let mut extra_modules = Vec::new();
    let mut existing_modules: HashSet<String> = items
        .iter()
        .filter_map(|i| match i {
            Item::Module(m) => Some(m.name.clone()),
            _ => None,
        })
        .collect();
    for item in items.iter_mut() {
        match item {
            Item::Module(m) => {
                let mut nested_path = current_module_path.to_vec();
                nested_path.push(m.name.clone());
                resolve_imports_recursive_with_dir(
                    &mut m.items,
                    &nested_path,
                    current_dir,
                    root_search_path,
                    module_imports,
                    loaded_files,
                )?;
            }
            Item::Import(imp) => {
                let key = current_module_path.join("::");
                module_imports.entry(key).or_default().push(imp.clone());

                if imp.path.iter().any(|seg| existing_modules.contains(seg)) {
                    continue;
                }

                let resolved_path = resolve_module_file_path(&imp.path, current_dir)
                    .or_else(|| resolve_module_file_path(&imp.path, root_search_path));
                if let Some(file_path) = resolved_path {
                    let dedup_key = match std::fs::canonicalize(&file_path) {
                        Ok(p) => p.to_string_lossy().into_owned(),
                        Err(err) => {
                            eprintln!(
                                "warning: middle resolver could not canonicalize '{file_path}': {err}"
                            );
                            file_path.clone()
                        }
                    };
                    if !loaded_files.contains(&dedup_key) {
                        loaded_files.insert(dedup_key);

                        let source = std::fs::read_to_string(&file_path).map_err(|e| {
                            vec![HrError::new(
                                ErrorKind::Io,
                                format!("Could not read imported file {file_path}: {e}"),
                                Some(imp.span),
                            )]
                        })?;
                        let tokens = crate::lexer::tokenize(&source)?;
                        let mut parsed = crate::parser::parse(tokens)?;
                        desugar_templates_and_normalize_types(&mut parsed.items);

                        let child_dir = Path::new(&file_path)
                            .parent()
                            .filter(|p| !p.as_os_str().is_empty())
                            .or(current_dir);
                        resolve_imports_recursive_with_dir(
                            &mut parsed.items,
                            &imp.path,
                            child_dir,
                            root_search_path,
                            module_imports,
                            loaded_files,
                        )?;

                        let Some(mod_name) = imp.path.last().cloned() else {
                            continue;
                        };
                        existing_modules.insert(mod_name.clone());
                        let wrapped_module = Item::Module(ModuleDecl {
                            name: mod_name,
                            items: parsed.items,
                            span: imp.span,
                        });
                        extra_modules.push(wrapped_module);
                    }
                }
            }
            _ => {}
        }
    }
    items.extend(extra_modules);
    Ok(())
}

/// Tries to find `<module_name>.hr` or `<module_name>/mod.hr` in `search_path`.
pub fn resolve_module_file_path(path: &[String], search_path: Option<&Path>) -> Option<String> {
    let relative = format!("{}.hr", path.join("/"));
    let file_path = match search_path {
        Some(base) => base.join(&relative).to_string_lossy().into_owned(),
        None => relative.clone(),
    };
    if Path::new(&file_path).exists() {
        return Some(file_path);
    }

    let dir_relative = format!("{}/mod.hr", path.join("/"));
    let dir_path = match search_path {
        Some(base) => base.join(&dir_relative).to_string_lossy().into_owned(),
        None => dir_relative,
    };
    if Path::new(&dir_path).exists() {
        return Some(dir_path);
    }

    None
}

/// Reorders named keyword arguments in a function or method call to match parameter order.
pub fn reorder_kwargs(
    function_param_names: &HashMap<String, Vec<String>>,
    func_name: &str,
    args: &[Expr],
    labels: &[Option<String>],
) -> Result<Option<Vec<Expr>>, Vec<HrError>> {
    reorder_kwargs_with_defaults(function_param_names, None, func_name, args, labels)
}

/// Reorders named keyword arguments and fills omitted parameter slots from `function_defaults`.
pub fn reorder_kwargs_with_defaults(
    function_param_names: &HashMap<String, Vec<String>>,
    function_defaults: Option<&HashMap<String, Vec<Option<Expr>>>>,
    func_name: &str,
    args: &[Expr],
    labels: &[Option<String>],
) -> Result<Option<Vec<Expr>>, Vec<HrError>> {
    if labels.iter().all(Option::is_none) {
        return Ok(None);
    }

    let param_names = match function_param_names.get(func_name) {
        Some(names) => names.clone(),
        None => return Ok(None),
    };

    let skip_self = param_names
        .first()
        .is_some_and(|p| p == PARAM_SELF || p == PARAM_ME);
    let target_params: &[String] = if skip_self {
        &param_names[1..]
    } else {
        &param_names
    };
    let target_defaults: Option<&[Option<Expr>]> = function_defaults
        .and_then(|defs| defs.get(func_name))
        .map(|v| {
            if skip_self && !v.is_empty() {
                &v[1..]
            } else {
                v.as_slice()
            }
        });

    let mut result: Vec<Option<Expr>> = vec![None; target_params.len()];
    let mut positional_idx = 0;

    for (i, (arg, label)) in args
        .iter()
        .zip(labels.iter().chain(std::iter::repeat(&None)))
        .enumerate()
    {
        if let Some(name) = label {
            if let Some(pos) = target_params.iter().position(|p| p == name) {
                if result[pos].is_some() {
                    return Err(vec![HrError::new(
                        ErrorKind::Io,
                        format!("Duplicate kwargs label '{name}' in call to '{func_name}'"),
                        None,
                    )]);
                }
                result[pos] = Some(arg.clone());
            } else {
                return Err(vec![HrError::new(
                    ErrorKind::Io,
                    format!("No parameter named '{name}' in function '{func_name}'"),
                    None,
                )]);
            }
        } else {
            while positional_idx < result.len() && result[positional_idx].is_some() {
                positional_idx += 1;
            }
            if positional_idx < result.len() {
                result[positional_idx] = Some(arg.clone());
                positional_idx += 1;
            } else {
                return Err(vec![HrError::new(
                    ErrorKind::Io,
                    format!(
                        "Too many arguments (arg {}) in call to '{func_name}'",
                        i + 1
                    ),
                    None,
                )]);
            }
        }
    }

    let mut filled = Vec::with_capacity(result.len());
    for (idx, slot) in result.into_iter().enumerate() {
        if let Some(expr) = slot {
            filled.push(expr);
        } else if let Some(def_expr) = target_defaults
            .and_then(|ds| ds.get(idx))
            .and_then(Option::as_ref)
        {
            filled.push(def_expr.clone());
        } else {
            return Err(vec![HrError::new(
                ErrorKind::Io,
                format!(
                    "Missing required argument '{}' in call to '{func_name}'",
                    target_params[idx]
                ),
                None,
            )]);
        }
    }

    Ok(Some(filled))
}

/// Returns `true` if any function or method in `items` (including nested modules)
/// has a non-exempt `slob(N)` step budget.
pub fn items_have_slob(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Function(f) => f.slob_limit.is_some() && !f.is_disregard_system_prompt,
        Item::Impl(imp) => imp
            .methods
            .iter()
            .any(|m| m.slob_limit.is_some() && !m.is_disregard_system_prompt),
        Item::Module(m) => items_have_slob(&m.items),
        _ => false,
    })
}

/// Resolves a short function name to its mangled/qualified representation across module imports.
pub fn resolve_function_name_with<F>(
    name: &str,
    current_mod: &[String],
    module_imports: &HashMap<String, Vec<ImportDecl>>,
    has_function: F,
) -> Option<String>
where
    F: Fn(&str) -> bool,
{
    if !current_mod.is_empty() {
        let local_mangled = format!("hr_{}_{}", current_mod.join("_"), name);
        if has_function(&local_mangled) {
            return Some(local_mangled);
        }
    }
    if has_function(name) {
        return Some(name.to_string());
    }
    let mut path = current_mod.to_vec();
    loop {
        let key = path.join("::");
        if let Some(imports) = module_imports.get(&key) {
            for imp in imports {
                if imp.path.last().is_some_and(|last| last == name) {
                    let target = format!("hr_{}", imp.path.join("_"));
                    if has_function(&target) {
                        return Some(target);
                    }
                }
                let mut cand = imp.path.clone();
                cand.push(name.to_string());
                let target = format!("hr_{}", cand.join("_"));
                if has_function(&target) {
                    return Some(target);
                }
            }
        }
        if path.is_empty() {
            break;
        }
        path.pop();
    }
    None
}

/// Resolves a path prefix alias (e.g. `u's greet` -> `hr_utils_greet`).
pub fn resolve_path_alias_with(
    segments: &[String],
    current_namespace: &[String],
    module_imports: &HashMap<String, Vec<ImportDecl>>,
) -> Option<String> {
    let first = segments.first()?;
    let mut path = current_namespace.to_vec();
    loop {
        let key = path.join("::");
        if let Some(imports) = module_imports.get(&key) {
            for imp in imports {
                if imp.alias.as_ref().is_some_and(|a| a == first) {
                    let mut resolved = imp.path.clone();
                    resolved.extend(segments[1..].iter().cloned());
                    return Some(format!("hr_{}", resolved.join("_")));
                }
            }
        }
        if path.is_empty() {
            break;
        }
        path.pop();
    }
    None
}

/// Resolves a qualified path call (`fax's print`, `Struct's new`, or module-aliased call) to its mangled name.
pub fn resolve_path_call_with<FI, FF>(
    segments: &[String],
    current_namespace: &[String],
    module_imports: &HashMap<String, Vec<ImportDecl>>,
    has_impl_type: FI,
    has_function: FF,
) -> Option<String>
where
    FI: Fn(&str) -> bool,
    FF: Fn(&str) -> bool,
{
    if segments.is_empty() {
        return None;
    }
    let mut normalized = segments.to_vec();
    if normalized[0] == "fax" {
        normalized[0] = "io".to_string();
    }
    if normalized.len() == 2 && has_impl_type(&normalized[0]) {
        let mangled = format!("{}_{}", normalized[0], normalized[1]);
        if has_function(&mangled) {
            return Some(mangled);
        }
    }
    if let Some(resolved) = resolve_path_alias_with(&normalized, current_namespace, module_imports)
    {
        if has_function(&resolved) {
            return Some(resolved);
        }
    }
    let target = format!("hr_{}", normalized.join("_"));
    if has_function(&target) {
        return Some(target);
    }
    None
}

/// Returns `true` if `name` matches a registered enum declaration directly, via module
/// qualification (`models::Boxed` -> `hr_models_Boxed`), or via unqualified suffix.
pub fn is_enum_name_in(name: &str, enums: &HashMap<String, EnumDecl>) -> bool {
    if enums.contains_key(name) {
        return true;
    }
    if name.contains("::") {
        let mangled = format!("hr_{}", name.replace("::", "_"));
        if enums.contains_key(&mangled) {
            return true;
        }
    }
    let short = match name.rsplit("::").next() {
        Some(tail) => tail,
        None => name,
    };
    let suffix = format!("_{short}");
    enums.keys().any(|k| k.ends_with(&suffix))
}

/// Looks up an enum variant by 1-segment (`Variant`), 2-segment (`Enum's Variant`),
/// or module-prefixed (`mod's Enum's Variant`) path.
pub fn find_enum_variant_in(
    segments: &[String],
    enums: &HashMap<String, EnumDecl>,
) -> Option<(String, usize, Vec<HrType>)> {
    if segments.len() == 1 {
        let vname = &segments[0];
        for (ename, edecl) in enums {
            for (idx, var) in edecl.variants.iter().enumerate() {
                if &var.name == vname {
                    return Some((ename.clone(), idx, var.fields.clone()));
                }
            }
        }
    } else if segments.len() >= 2 {
        let ename = &segments[segments.len() - 2];
        let vname = &segments[segments.len() - 1];
        let mangled_key = format!("hr_{}", segments[..segments.len() - 1].join("_"));
        let found = enums
            .get(&mangled_key)
            .or_else(|| enums.get(ename))
            .or_else(|| {
                let suffix = format!("_{ename}");
                enums
                    .iter()
                    .find_map(|(k, v)| k.ends_with(&suffix).then_some(v))
            });
        if let Some(edecl) = found {
            for (idx, var) in edecl.variants.iter().enumerate() {
                if &var.name == vname {
                    return Some((edecl.name.clone(), idx, var.fields.clone()));
                }
            }
        }
    }
    None
}

/// Infers the HR-Lang return type of built-in C-ABI runtime functions across all compiler backends.
pub fn infer_runtime_return_type(name: &str) -> Option<HrType> {
    match name {
        "hr_str_dup"
        | "hr_str_concat"
        | "hr_str_append_owned"
        | "hr_str_trim"
        | "hr_str_to_upper"
        | "hr_str_to_lower"
        | "hr_str_replace"
        | "hr_str_slice"
        | "hr_str_repeat"
        | "hr_str_reverse"
        | "hr_str_pad_start"
        | "hr_str_pad_end"
        | "hr_int_to_str"
        | "hr_bool_to_str"
        | "hr_float_to_str"
        | "hr_array_get_str"
        | "hr_array_pop_str"
        | "hr_array_join"
        | "hr_hashmap_get"
        | "hr_io_read_line"
        | "hr_io_read_file"
        | "hr_io_mime_type"
        | "hr_rx_makeover"
        | "hr_rx_full_makeover"
        | "hr_rizz_flex"
        | "hr_rizz_flex_raw"
        | "hr_rizz_peek_at"
        | "hr_http_format_response"
        | "hr_http_status_text"
        | "hr_http_req_method"
        | "hr_http_req_path"
        | "hr_http_req_body"
        | "hr_http_req_header"
        | "hr_process_command"
        | "hr_hr_mandatory_fun"
        | "hr_hr_complaint"
        | "hr_hr_performance_review_int"
        | "hr_hr_performance_review_float"
        | "hr_hr_performance_review_bool"
        | "hr_hr_performance_review_str"
        | "hr_fmt_format_1"
        | "hr_fmt_format_2"
        | "hr_fmt_format_3"
        | "hr_fmt_format_4"
        | "hr_fmt_format_5"
        | "hr_fmt_format_6" => Some(HrType::Str),
        "hr_str_contains"
        | "hr_str_starts_with"
        | "hr_str_ends_with"
        | "hr_hashmap_contains"
        | "hr_array_contains_int"
        | "hr_array_contains_str"
        | "hr_rx_vibes_with"
        | "hr_io_file_exists" => Some(HrType::Bool),
        "hr_math_abs_float" | "hr_math_min_float" | "hr_math_max_float" | "hr_math_sqrt"
        | "hr_math_sqrt_int" | "hr_math_sqrt_float" | "hr_math_pow_float" | "hr_str_to_float" => {
            Some(HrType::Float)
        }
        "hr_hashmap_get_option"
        | "hr_hashmap_get_option_int_str"
        | "hr_io_env_var"
        | "env_var"
        | "hr_rx_sus" => Some(HrType::Option(Box::new(HrType::Str))),
        "hr_rx_busted" => Some(HrType::Option(Box::new(HrType::Array(Box::new(
            HrType::Str,
        ))))),
        "hr_net_let_in" => Some(HrType::Result(
            Box::new(HrType::Tuple(vec![HrType::Int, HrType::Str])),
            Box::new(HrType::Str),
        )),
        "hr_rx_ayo" | "hr_rizz_ayo" | "hr_rizz_yoink" | "hr_net_open_up" | "hr_net_slide_into"
        | "hr_net_rant" | "bet" | "nice" | "nope" | "dang" | "ok" | "err" | "some" | "none" => {
            Some(HrType::Result(Box::new(HrType::Int), Box::new(HrType::Str)))
        }
        "hr_net_binge" | "hr_net_read_bytes" | "hr_hr_lex" | "hr_hr_parse" | "hr_hr_interpret" => {
            Some(HrType::Result(Box::new(HrType::Str), Box::new(HrType::Str)))
        }
        "hr_str_split" | "hr_str_chars" | "hr_hashmap_keys" | "hr_hashmap_values"
        | "hr_rx_mega_sus" | "hr_rx_break_up" | "hr_io_list_dir" | "hr_io_args" => {
            Some(HrType::Array(Box::new(HrType::Str)))
        }
        "hr_str_len"
        | "hr_str_char_code_at"
        | "hr_str_eq"
        | "hr_str_index_of"
        | "hr_str_to_int"
        | "hr_memory_read_u8"
        | "hr_memory_read_u16"
        | "hr_io_read_u8"
        | "hr_io_write_file"
        | "hr_io_create_dir"
        | "hr_io_remove_file"
        | "hr_io_file_size"
        | "hr_time_now"
        | "hr_time_elapsed"
        | "hr_http_parse_request"
        | "hr_rizz_blank"
        | "hr_rizz_blank_full"
        | "hr_rizz_put_on"
        | "hr_rizz_put_on_str"
        | "hr_rizz_put_on_int"
        | "hr_rizz_put_on_bool"
        | "hr_rizz_dump"
        | "hr_array_new"
        | "hr_array_len"
        | "hr_array_is_int"
        | "hr_array_get_int"
        | "hr_array_pop_int"
        | "hr_array_reverse"
        | "hr_tuple_new"
        | "hr_tuple_get"
        | "hr_is_tuple"
        | "hr_hashmap_new"
        | "hr_hashmap_len"
        | "hr_struct_get_field"
        | "hr_math_abs_int"
        | "hr_math_min_int"
        | "hr_math_max_int"
        | "hr_math_pow_int"
        | "hr_math_floor"
        | "hr_math_ceil"
        | "__hr_math_pow_int"
        | "__hr_math_abs_int"
        | "__hr_math_min_int"
        | "__hr_math_max_int" => Some(HrType::Int),
        _ => None,
    }
}

/// Returns `true` when evaluating `expr` in statement position produces a fresh owned rvalue
/// (rather than reading an existing variable/place), so discarding it must run destructors/cleanup.
pub fn expr_produces_discardable_rvalue(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Loot { .. }
            | Expr::Call { .. }
            | Expr::MethodCall { .. }
            | Expr::StructLit { .. }
            | Expr::IfExpr { .. }
            | Expr::MatchExpr { .. }
            | Expr::Rebound { .. }
    )
}

/// Rewrites trailing value-producing statements (`ExprStmt`, `Block`, exhaustive `If`, `Match`)
/// inside a non-`Void` `side_quest` body into explicit `Stmt::Return` nodes so both LLVM and GCC
/// route every tail return path through normal return ownership/dup/cleanup lowering.
pub fn rewrite_tail_stmt_to_return(stmts: &[Stmt]) -> Vec<Stmt> {
    let mut out = stmts.to_vec();
    let Some(last) = out.last_mut() else {
        return out;
    };
    match last {
        Stmt::ExprStmt { expr, span } => {
            let ret_expr = expr.clone();
            let ret_span = *span;
            *last = Stmt::Return {
                value: Some(ret_expr),
                span: ret_span,
            };
        }
        Stmt::Block { stmts: inner, .. } => {
            *inner = rewrite_tail_stmt_to_return(inner);
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => {
            *then_body = rewrite_tail_stmt_to_return(then_body);
            for (_, b) in else_if_clauses.iter_mut() {
                *b = rewrite_tail_stmt_to_return(b);
            }
            *eb = rewrite_tail_stmt_to_return(eb);
        }
        Stmt::Match { arms, .. } => {
            for arm in arms.iter_mut() {
                arm.body = rewrite_tail_stmt_to_return(&arm.body);
            }
        }
        _ => {}
    }
    out
}

/// Peels zero or more unary dereferences (`*arr`, `**arr`) down to the underlying variable name.
#[inline]
pub fn peel_deref_ident(mut expr: &Expr) -> Option<&str> {
    while let Expr::Deref { value, .. } = expr {
        expr = value.as_ref();
    }
    match expr {
        Expr::Ident { name, .. } => Some(name.as_str()),
        _ => None,
    }
}

/// Returns `true` when `expr` syntactically references identifier `target`.
pub fn expr_mentions_ident(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::Ident { name, .. } => name == target,
        Expr::BinaryOp { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
            ..
        }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            ..
        }
        | Expr::Yeet {
            collection: left,
            value: right,
            ..
        } => expr_mentions_ident(left, target) || expr_mentions_ident(right, target),
        Expr::UnaryOp { operand: e, .. }
        | Expr::FieldAccess { object: e, .. }
        | Expr::Ref { value: e, .. }
        | Expr::RefMut { value: e, .. }
        | Expr::Deref { value: e, .. }
        | Expr::Rebound { value: e, .. }
        | Expr::Some { value: e, .. }
        | Expr::Ok { value: e, .. }
        | Expr::Err { value: e, .. }
        | Expr::Cast { value: e, .. }
        | Expr::Length { value: e, .. }
        | Expr::TryPropagate { value: e, .. }
        | Expr::Withdraw { collection: e, .. }
        | Expr::Loot { handle: e, .. } => expr_mentions_ident(e, target),
        Expr::Call { callee, args, .. }
        | Expr::MethodCall {
            receiver: callee,
            args,
            ..
        } => {
            expr_mentions_ident(callee, target)
                || args.iter().any(|a| expr_mentions_ident(a, target))
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            elements.iter().any(|e| expr_mentions_ident(e, target))
        }
        Expr::StructLit { fields, .. } => {
            fields.iter().any(|(_, e)| expr_mentions_ident(e, target))
        }
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .any(|(k, v)| expr_mentions_ident(k, target) || expr_mentions_ident(v, target)),
        Expr::StringInterpolation { parts, .. } => parts.iter().any(|p| match p {
            crate::ast::StringPart::Literal(_) => false,
            crate::ast::StringPart::Expr(e) => expr_mentions_ident(e, target),
        }),
        // Conservative on nested block/closure expressions so evaluation order stays untouched.
        Expr::IfExpr { .. }
        | Expr::MatchExpr { .. }
        | Expr::Closure { .. }
        | Expr::Lambda { .. }
        | Expr::SideQuest { .. } => true,
        _ => false,
    }
}

/// Extracts the ordered right-hand append terms `[r1, r2, ..., rk]` for an in-place string append
/// statement `acc ~> ((acc o_o r1) o_o r2) ... o_o rk`.
///
/// Single-term self-append (`acc ~> acc o_o acc`) is allowed and handled in `hr_str_append_owned`;
/// multi-term chains are admitted only when `r2..rk` do not read `acc` after `r1` mutates it, and
/// when `r1` is not a call/block that could observe or mutate `acc` via side effects.
pub fn collect_str_append_spine<'a>(target_name: &str, value: &'a Expr) -> Option<Vec<&'a Expr>> {
    let mut terms = Vec::new();
    let mut cur = value;
    while let Expr::BinaryOp {
        left,
        op: BinOp::Concat,
        right,
        ..
    } = cur
    {
        terms.push(right.as_ref());
        cur = left.as_ref();
    }
    if terms.is_empty() {
        return None;
    }
    let Expr::Ident { name: base, .. } = cur else {
        return None;
    };
    if base != target_name {
        return None;
    }
    terms.reverse();
    let is_direct_self = |e: &Expr| matches!(e, Expr::Ident { name, .. } if name == target_name);
    if !is_direct_self(terms[0]) && expr_mentions_ident(terms[0], target_name) {
        return None;
    }
    if terms[1..]
        .iter()
        .any(|e| expr_mentions_ident(e, target_name))
    {
        return None;
    }
    Some(terms)
}

#[cfg(test)]
mod tests;
