pub mod env;
mod patterns;
mod stan_check;
mod stdlib_sigs;
use env::{FunctionSig, TypeEnv, VarInfo};

/// Internal compiler-only sentinel name for dynamically typed runtime stdlib values
/// (e.g. `pipeline::recv`, `filing::from_gossip`). Angle brackets ensure user source
/// code can never spell or construct this type in annotations.
pub(crate) const DYNAMIC_VALUE_TYPE_NAME: &str = "<dynamic>";

/// Constructs the internal compiler/embedder dynamic value sentinel (`<dynamic>`).
/// Unspellable in HR-Lang source code and restricted to non-reference value coercions.
#[must_use]
pub fn internal_dynamic_type() -> HrType {
    HrType::Generic(
        alloc::string::String::from(DYNAMIC_VALUE_TYPE_NAME),
        alloc::vec::Vec::new(),
    )
}
pub(crate) use stan_check::{
    check_call_args_with_labels, compute_shared_stan_params, CallArgCheckSpec,
};

use crate::{
    ast::{
        types::HrType, BinOp, Expr, FunctionDecl, ImplBlock, Item, MatchArm, Pattern, Program, Stmt,
    },
    error::{ErrorKind, HrError, HrResult},
    span::Span,
};

/// Type-checks an entire HR-Lang program.
pub fn check(program: &Program) -> HrResult<()> {
    let mut env = TypeEnv::new();
    register_stdlib_signatures(&mut env);
    let mut errors: Vec<HrError> = Vec::new();

    // Pass 1: register all top-level declarations recursively (ignoring imports)
    register_declarations(&mut env, &program.items, &mut errors);
    patterns::qualify_module_function_signatures(&mut env, &program.items, "");

    // Pass 2: resolve all imports recursively, mirroring their symbols in TypeEnv
    resolve_imports(&mut env, &program.items);

    // Pass 3: type-check function bodies, stan advice blocks, and statements.
    let mut plz_fns = Vec::new();
    stan_check::collect_plz_follow_functions(&program.items, "", &mut plz_fns);
    for item in &program.items {
        check_item_with_stans(&mut env, item, &plz_fns, &mut errors, None);
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub(crate) fn resolve_imports(env: &mut TypeEnv, items: &[Item]) {
    resolve_imports_recursive(env, items, "");
}

pub(crate) fn resolve_imports_recursive(env: &mut TypeEnv, items: &[Item], prefix: &str) {
    for item in items {
        match item {
            Item::Import(imp) => {
                env.register_import(&imp.path, imp.alias.as_deref(), prefix);
            }
            Item::Module(m) => {
                let sub_prefix = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{}::{}", prefix, m.name)
                };
                resolve_imports_recursive(env, &m.items, &sub_prefix);
            }
            _ => {}
        }
    }
}

// ── Declaration Registration ────────────────────────────────────

/// Registers top-level declarations (functions, structs, enums, auras, impls).
pub(crate) fn register_declarations(env: &mut TypeEnv, items: &[Item], errors: &mut Vec<HrError>) {
    register_type_aliases_with_prefix(env, items, "");
    register_declarations_with_prefix(env, items, errors, "");
}

pub(crate) fn register_type_aliases_with_prefix(env: &mut TypeEnv, items: &[Item], prefix: &str) {
    for item in items {
        match item {
            Item::TypeAlias { name, target, .. } => {
                let qualified = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{}::{}", prefix, name)
                };
                let resolved = resolve_alias_target(env, &qualified, target);
                env.define_type_alias(&qualified, resolved);
            }
            Item::Module(m) => {
                let sub_prefix = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{}::{}", prefix, m.name)
                };
                register_type_aliases_with_prefix(env, &m.items, &sub_prefix);
            }
            _ => {}
        }
    }
}

pub(crate) fn register_declarations_with_prefix(
    env: &mut TypeEnv,
    items: &[Item],
    errors: &mut Vec<HrError>,
    prefix: &str,
) {
    for item in items {
        match item {
            Item::Function(f) => {
                let mut sig = fn_decl_to_sig_with_env(env, f);
                let qualified_name = if !prefix.is_empty() {
                    let q = format!("{}::{}", prefix, sig.name);
                    sig.name = q.clone();
                    q
                } else {
                    sig.name.clone()
                };
                env.define_function(sig);
                // R4: Register function visibility
                env.set_function_visibility(&qualified_name, f.is_public);
            }
            Item::Struct(s) => {
                let qualified = if prefix.is_empty() {
                    s.name.clone()
                } else {
                    format!("{}::{}", prefix, s.name)
                };
                let fields: Vec<(String, HrType)> = s
                    .fields
                    .iter()
                    .map(|f| (f.name.clone(), resolve_type_via_aliases(env, &f.ty)))
                    .collect();
                env.define_struct(&qualified, fields);
                // R2: Register struct type parameters for generic validation
                if !s.type_params.is_empty() {
                    env.define_struct_type_params(&qualified, s.type_params.clone());
                }
                // R4: Register struct and field visibility
                env.set_struct_visibility(&qualified, s.is_public);
                for field in &s.fields {
                    env.set_field_visibility(&qualified, &field.name, field.is_public);
                }
            }
            Item::Enum(e) => {
                let qualified = if prefix.is_empty() {
                    e.name.clone()
                } else {
                    format!("{}::{}", prefix, e.name)
                };
                let variants: Vec<(String, Vec<HrType>)> = e
                    .variants
                    .iter()
                    .map(|v| {
                        (
                            v.name.clone(),
                            v.fields
                                .iter()
                                .map(|ft| resolve_type_via_aliases(env, ft))
                                .collect(),
                        )
                    })
                    .collect();
                env.define_enum(&qualified, variants);
                if !e.type_params.is_empty() {
                    env.define_enum_type_params(&qualified, e.type_params.clone());
                }
            }
            Item::Trait(t) => {
                let methods: Vec<FunctionSig> = t
                    .methods
                    .iter()
                    .map(|m| fn_decl_to_sig_with_env(env, m))
                    .collect();
                let qualified = if prefix.is_empty() {
                    t.name.clone()
                } else {
                    format!("{prefix}::{}", t.name)
                };
                env.define_aura(&qualified, methods);
                if !t.type_params.is_empty() {
                    env.define_aura_type_params(&qualified, t.type_params.clone());
                }
            }
            Item::Impl(imp) => patterns::register_impl_with_prefix(env, imp, errors, prefix),
            Item::Module(m) => {
                let sub_prefix = if prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{}::{}", prefix, m.name)
                };
                register_declarations_with_prefix(env, &m.items, errors, &sub_prefix);
            }
            Item::ExternBlock(eb) => {
                // Register each FFI function declared in jailbreak blocks
                // so the type checker knows about them.
                for decl in &eb.declarations {
                    let params: Vec<(String, HrType, bool, bool)> = decl
                        .params
                        .iter()
                        .map(|p| {
                            (
                                p.name.clone(),
                                resolve_type_via_aliases(env, &p.ty),
                                p.is_mutable,
                                p.default_value.is_some(),
                            )
                        })
                        .collect();
                    let return_type = decl
                        .return_type
                        .as_ref()
                        .map_or(HrType::Void, |t| resolve_type_via_aliases(env, t));
                    env.define_function(FunctionSig {
                        name: decl.name.clone(),
                        params,
                        return_type,
                        type_params: vec![],
                        where_clauses: vec![],
                    });
                }
            }
            Item::Import(_) | Item::Stmt(_) | Item::Stan(_) => {}
            Item::TypeAlias {
                name,
                target,
                span: _span,
            } => {
                let qualified = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{}::{}", prefix, name)
                };
                // Validate the target type is a known type
                let resolved = resolve_alias_target(env, &qualified, target);
                env.define_type_alias(&qualified, resolved);
            }
        }
    }
}

/// Helper to create a simple FunctionSig for stdlib functions.
pub(crate) fn stdlib_sig(name: &str, params: Vec<(&str, HrType)>, ret: HrType) -> FunctionSig {
    let has_v = params
        .iter()
        .any(|(_, t)| matches!(t, HrType::Named(n) if n == "V"))
        || matches!(&ret, HrType::Named(n) if n == "V");
    let type_params = if has_v { vec!["V".to_string()] } else { vec![] };
    FunctionSig {
        name: name.to_string(),
        params: params
            .into_iter()
            .map(|(n, t)| (n.to_string(), t, false, false))
            .collect(),
        return_type: ret,
        type_params,
        where_clauses: vec![],
    }
}

/// Lazily initialized process-wide table of shared built-in stdlib function signatures.
pub(crate) fn stdlib_signatures_arc(
) -> &'static rustc_hash::FxHashMap<String, alloc::sync::Arc<FunctionSig>> {
    static STDLIB_SIGS_ARC: std::sync::OnceLock<
        rustc_hash::FxHashMap<String, alloc::sync::Arc<FunctionSig>>,
    > = std::sync::OnceLock::new();
    STDLIB_SIGS_ARC.get_or_init(|| {
        let mut env = TypeEnv::new();
        stdlib_sigs::populate_stdlib_signatures(&mut env);
        let mut map = rustc_hash::FxHashMap::default();
        core::mem::swap(&mut map, &mut env.functions);
        map
    })
}

/// Lazily initialized process-wide table of built-in stdlib function signatures (for LSP/tooling).
pub fn stdlib_signatures() -> &'static rustc_hash::FxHashMap<String, FunctionSig> {
    static STDLIB_SIGS: std::sync::OnceLock<rustc_hash::FxHashMap<String, FunctionSig>> =
        std::sync::OnceLock::new();
    STDLIB_SIGS.get_or_init(|| {
        stdlib_signatures_arc()
            .iter()
            .map(|(k, v)| (k.clone(), (**v).clone()))
            .collect()
    })
}

/// Registers type signatures for all known stdlib/runtime module functions.
#[inline(always)]
pub(crate) fn register_stdlib_signatures(env: &mut TypeEnv) {
    env.enable_stdlib();
}

/// Converts a FunctionDecl AST node to a FunctionSig, resolving type aliases via `env`.
pub(crate) fn fn_decl_to_sig_with_env(env: &TypeEnv, f: &FunctionDecl) -> FunctionSig {
    let return_type = crate::middle::infer_tagged_return_type(&f.return_type, &f.body).map_or(
        HrType::Void,
        |t| {
            if t == HrType::SelfType {
                HrType::SelfType
            } else {
                resolve_type_via_aliases(env, &t)
            }
        },
    );
    FunctionSig {
        name: f.name.clone(),
        params: f
            .params
            .iter()
            .map(|p| {
                let p_ty = match &p.ty {
                    HrType::SelfType => HrType::SelfType,
                    HrType::Ref(inner, lt) if **inner == HrType::SelfType => {
                        HrType::Ref(Box::new(HrType::SelfType), lt.clone())
                    }
                    HrType::RefMut(inner, lt) if **inner == HrType::SelfType => {
                        HrType::RefMut(Box::new(HrType::SelfType), lt.clone())
                    }
                    _ => resolve_type_via_aliases(env, &p.ty),
                };
                (
                    p.name.clone(),
                    p_ty,
                    p.is_mutable,
                    p.default_value.is_some(),
                )
            })
            .collect(),
        return_type,
        type_params: f.type_params.clone(),
        where_clauses: f
            .where_clauses
            .iter()
            .map(|w| (w.type_param.clone(), w.bounds.clone()))
            .collect(),
    }
}

// ── Item Checking ───────────────────────────────────────────────

/// Type-checks a single item within a module context.
pub(crate) fn check_item_with_stans(
    env: &mut TypeEnv,
    item: &Item,
    plz_fns: &[(String, &FunctionDecl)],
    errors: &mut Vec<HrError>,
    module_prefix: Option<&str>,
) {
    match item {
        Item::Function(f) => check_function(env, f, errors),
        Item::Impl(imp) => check_impl_block(env, imp, errors),
        Item::Stan(stan) => stan_check::check_stan_decl(env, stan, plz_fns, errors),
        Item::Module(m) => {
            let sub_prefix = match module_prefix {
                Some(p) => format!("{}::{}", p, m.name),
                None => m.name.clone(),
            };
            let prev_module = env.current_module().map(|s| s.to_string());
            env.set_current_module(Some(sub_prefix.clone()));
            for sub_item in &m.items {
                check_item_with_stans(env, sub_item, plz_fns, errors, Some(&sub_prefix));
            }
            env.set_current_module(prev_module);
        }
        Item::Stmt(s) => check_stmt(env, s, errors),
        Item::Struct(s) => {
            let prev = env.active_type_params();
            if !s.type_params.is_empty() {
                let mut next = prev.clone();
                for tp in &s.type_params {
                    next.insert(tp.clone());
                }
                env.set_active_type_params(next);
            }
            for field in &s.fields {
                validate_type_annotation(env, &field.ty, &field.span, errors);
            }
            if !s.type_params.is_empty() {
                env.set_active_type_params(prev);
            }
        }
        Item::Enum(e) => {
            let prev = env.active_type_params();
            if !e.type_params.is_empty() {
                let mut next = prev.clone();
                for tp in &e.type_params {
                    next.insert(tp.clone());
                }
                env.set_active_type_params(next);
            }
            for variant in &e.variants {
                for ft in &variant.fields {
                    validate_type_annotation(env, ft, &variant.span, errors);
                }
            }
            if !e.type_params.is_empty() {
                env.set_active_type_params(prev);
            }
        }
        Item::Trait(t) => {
            let prev_self = env.self_type().cloned();
            env.set_self_type(Some(HrType::Named(t.name.clone())));
            let prev_tps = env.active_type_params();
            let mut next_tps = prev_tps.clone();
            for tp in &t.type_params {
                next_tps.insert(tp.clone());
            }
            env.set_active_type_params(next_tps.clone());
            for method in &t.methods {
                if !method.type_params.is_empty() {
                    let mut m_tps = next_tps.clone();
                    for tp in &method.type_params {
                        m_tps.insert(tp.clone());
                    }
                    env.set_active_type_params(m_tps);
                }
                for param in &method.params {
                    validate_type_annotation(env, &param.ty, &param.span, errors);
                }
                if let Some(ref rt) = method.return_type {
                    validate_type_annotation(env, rt, &method.span, errors);
                }
                if !method.type_params.is_empty() {
                    env.set_active_type_params(next_tps.clone());
                }
            }
            env.set_active_type_params(prev_tps);
            env.set_self_type(prev_self);
        }
        Item::TypeAlias { name, target, span } => {
            // Validate the target type is a known primitive, struct, enum, or alias
            validate_type_alias_target(env, name, target, span, errors);
        }
        _ => {}
    }
}

pub(crate) fn stmts_definitely_return(stmts: &[Stmt]) -> bool {
    for stmt in stmts {
        if stmt_definitely_returns(stmt) {
            return true;
        }
    }
    false
}

pub(crate) fn stmt_definitely_returns(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Return { .. } => true,
        Stmt::Block { stmts, .. } => stmts_definitely_return(stmts),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            if !stmts_definitely_return(then_body) {
                return false;
            }
            for (_cond, elif_body) in else_if_clauses {
                if !stmts_definitely_return(elif_body) {
                    return false;
                }
            }
            if let Some(else_stmts) = else_body {
                stmts_definitely_return(else_stmts)
            } else {
                false
            }
        }
        Stmt::Match { arms, .. } => {
            if arms.is_empty() {
                false
            } else {
                arms.iter().all(|arm| stmts_definitely_return(&arm.body))
            }
        }
        Stmt::Loop { body, .. } => stmts_definitely_return(body) || !has_break(body),
        _ => false,
    }
}

pub(crate) fn has_break(stmts: &[Stmt]) -> bool {
    for s in stmts {
        match s {
            Stmt::Break { .. } => return true,
            Stmt::Block { stmts, .. } => {
                if has_break(stmts) {
                    return true;
                }
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                if has_break(then_body) {
                    return true;
                }
                for (_cond, elif_body) in else_if_clauses {
                    if has_break(elif_body) {
                        return true;
                    }
                }
                if let Some(else_stmts) = else_body {
                    if has_break(else_stmts) {
                        return true;
                    }
                }
            }
            Stmt::Match { arms, .. } => {
                if arms.iter().any(|a| has_break(&a.body)) {
                    return true;
                }
            }
            Stmt::While { .. } | Stmt::For { .. } | Stmt::Loop { .. } => {}
            _ => {}
        }
    }
    false
}

/// Type-checks a function body.
pub(crate) fn check_function(env: &mut TypeEnv, f: &FunctionDecl, errors: &mut Vec<HrError>) {
    env.push_scope();
    let saved_type_params = if f.type_params.is_empty() {
        None
    } else {
        let prev = env.active_type_params();
        let mut next = prev.clone();
        for tp in &f.type_params {
            next.insert(tp.clone());
        }
        env.set_active_type_params(next);
        Some(prev)
    };

    // Validate explicit return type annotation before resolving aliases
    if let Some(ref decl_ret) = f.return_type {
        validate_type_annotation(env, decl_ret, &f.span, errors);
    }

    // Resolve aliases and module-scoped types in the return type
    let ret_ty = HrType::or_void(crate::middle::infer_tagged_return_type(
        &f.return_type,
        &f.body,
    ));
    let mod_prefix = env
        .current_module()
        .map_or_else(String::new, ToString::to_string);
    let resolved_ret =
        patterns::qualify_module_type(env, &resolve_type_via_aliases(env, &ret_ty), &mod_prefix);
    env.set_return_type(Some(resolved_ret.clone()));

    for param in &f.params {
        validate_type_annotation(env, &param.ty, &param.span, errors);
        // Resolve aliases in parameter types and verify optional default expressions.
        let resolved_param_ty = patterns::qualify_module_type(
            env,
            &resolve_type_via_aliases(env, &param.ty),
            &mod_prefix,
        );
        if let Some(ref default_expr) = param.default_value {
            if let Some(def_ty) = infer_expr_type(env, default_expr, errors) {
                if resolved_param_ty != HrType::Void
                    && !types_compatible_with_aliases(env, &resolved_param_ty, &def_ty)
                {
                    errors.push(type_err(
                        format!(
                            "Default value for parameter '{}' in '{}' expected {}, got {}. Wrong default vibe! 🎯",
                            param.name,
                            f.name,
                            fmt_type(&resolved_param_ty),
                            fmt_type(&def_ty)
                        ),
                        Some(param.span),
                    ));
                }
            }
        }
        env.define_var(
            &param.name,
            VarInfo {
                ty: resolved_param_ty,
                is_mutable: param.is_mutable,
                line: param.span.line,
            },
        );
    }

    for stmt in &f.body {
        check_stmt(env, stmt, errors);
    }

    // Verify control-flow return-path for non-void functions
    if resolved_ret != HrType::Void && !stmts_definitely_return(&f.body) {
        errors.push(type_err(
            format!(
                "Function '{}' is declared to return {}, but not all control paths return a value. 🚫",
                f.name,
                fmt_type(&resolved_ret)
            ),
            Some(f.span),
        ));
    }

    env.set_return_type(None);
    if let Some(prev) = saved_type_params {
        env.set_active_type_params(prev);
    }
    env.pop_scope();
}

/// Type-checks methods inside an impl block.
/// T3: If this is a trait impl, verifies that all required trait methods
/// are present and that method signatures match.
pub(crate) fn check_impl_block(env: &mut TypeEnv, imp: &ImplBlock, errors: &mut Vec<HrError>) {
    let mod_prefix = env.current_module_or_empty();
    let self_ty = patterns::qualify_module_type(env, &imp.target_type, mod_prefix);
    env.set_self_type(Some(self_ty));
    let saved_type_params = if imp.type_params.is_empty() {
        None
    } else {
        let prev = env.active_type_params();
        let mut next = prev.clone();
        for tp in &imp.type_params {
            next.insert(tp.clone());
        }
        env.set_active_type_params(next);
        Some(prev)
    };
    validate_type_annotation(env, &imp.target_type, &imp.span, errors);
    for targ in &imp.trait_type_args {
        validate_type_annotation(env, targ, &imp.span, errors);
    }

    for method in &imp.methods {
        check_function(env, method, errors);
    }
    if let Some(prev) = saved_type_params {
        env.set_active_type_params(prev);
    }

    // T3: Trait contract verification.
    if let Some(ref aura_name) = imp.trait_name {
        let resolved_target = resolve_type_via_aliases(env, &imp.target_type);
        let type_name = type_to_name(&resolved_target);
        if aura_name == crate::lexer::token::TRAIT_PLOT_ARMOR {
            alias_and_mut::check_plot_armor_impl(env, &resolved_target, imp.span, errors);
        }
        if let Some(aura_methods) = env.lookup_aura(aura_name).cloned() {
            let impl_method_names: Vec<&str> =
                imp.methods.iter().map(|m| m.name.as_str()).collect();

            let aura_subst: Vec<(String, HrType)> = match env.lookup_aura_type_params(aura_name) {
                Some(tparams) if !imp.trait_type_args.is_empty() => tparams
                    .iter()
                    .cloned()
                    .zip(imp.trait_type_args.iter().cloned())
                    .collect(),
                _ => Vec::new(),
            };

            // Check all required methods are present and signatures match.
            for required_raw in &aura_methods {
                let substituted_req;
                let required = if aura_subst.is_empty() {
                    required_raw
                } else {
                    let mut s = required_raw.clone();
                    s.params = s
                        .params
                        .iter()
                        .map(|(n, ty, m, d)| {
                            (n.clone(), substitute_type_vars(ty, &aura_subst), *m, *d)
                        })
                        .collect();
                    s.return_type = substitute_type_vars(&s.return_type, &aura_subst);
                    substituted_req = s;
                    &substituted_req
                };
                if let Some(impl_method) = imp.methods.iter().find(|m| m.name == required.name) {
                    check_method_signature_matches(
                        env,
                        &imp.target_type,
                        &type_name,
                        aura_name,
                        required,
                        impl_method,
                        errors,
                    );
                } else {
                    errors.push(type_err(
                        format!(
                            "'{type_name}' is missing method '{}' required by aura '{aura_name}'. Lock in your contract! 📝",
                            required.name
                        ),
                        Some(imp.span),
                    ));
                }
            }

            // Check for extra methods not in the trait.
            let aura_method_names: Vec<&str> =
                aura_methods.iter().map(|m| m.name.as_str()).collect();
            for impl_name in &impl_method_names {
                if !aura_method_names.contains(impl_name) {
                    errors.push(type_err(
                        format!(
                            "'{type_name}' has method '{impl_name}' not declared in aura '{aura_name}'. Stay in your lane! 🛣️"
                        ),
                        Some(imp.span),
                    ));
                }
            }
        }
    }

    env.set_self_type(None);
}

/// Checks that an impl method's signature matches the trait's required signature.
pub(crate) use alias_and_mut::check_method_signature_matches;

// ── Statement Checking ──────────────────────────────────────────

/// Type-checks a single statement.
pub(crate) fn check_stmt(env: &mut TypeEnv, stmt: &Stmt, errors: &mut Vec<HrError>) {
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            is_mutable,
            span,
        } => {
            check_var_decl(env, name, ty, value, *is_mutable, span, errors);
        }
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            span,
        } => {
            for s in crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span) {
                check_stmt(env, &s, errors);
            }
        }
        Stmt::ConstDecl {
            name,
            ty,
            value,
            span,
        } => {
            check_const_decl(env, name, ty, value, span, errors);
        }
        Stmt::Assignment {
            target,
            value,
            span,
        } => {
            check_assignment(env, target, value, span, errors);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            span,
        } => {
            check_if(
                env,
                condition,
                then_body,
                else_if_clauses,
                else_body,
                span,
                errors,
            );
        }
        Stmt::While {
            condition,
            body,
            span,
        } => {
            check_condition_is_bool(env, condition, "doomscroll", span, errors);
            check_block_stmts(env, body, errors);
        }
        Stmt::For {
            variable,
            iterable,
            body,
            span,
        } => {
            check_for_loop(env, variable, iterable, body, span, errors);
        }
        Stmt::Loop { body, .. } => check_block_stmts(env, body, errors),
        Stmt::Return { value, span } => check_return(env, value, span, errors),
        Stmt::Block { stmts, .. } => check_block_stmts(env, stmts, errors),
        Stmt::Match {
            scrutinee,
            arms,
            span,
        } => {
            check_match(env, scrutinee, arms, span, errors);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            infer_expr_type(env, expr, errors);
        }
        Stmt::Break { value, .. } => {
            if let Some(val) = value {
                infer_expr_type(env, val, errors);
            }
        }
        Stmt::ReadIn { target, span } => check_read_in(env, target, span, errors),
        Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
    }
}

/// Checks a variable declaration.
pub(crate) fn check_var_decl(
    env: &mut TypeEnv,
    name: &str,
    declared_ty: &Option<HrType>,
    value: &Expr,
    is_mutable: bool,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Some(ref decl_ty) = declared_ty {
        validate_type_annotation(env, decl_ty, span, errors);
    }
    let inferred = infer_expr_type(env, value, errors);
    // Resolve type aliases in the declared type
    let resolved_decl = declared_ty
        .as_ref()
        .map(|t| resolve_type_via_aliases(env, t));
    let resolved_ty = match (&resolved_decl, &inferred) {
        (Some(decl), Some(inf)) => {
            if let Err(already_reported) =
                ops_check::check_expr_assignable_to(env, decl, value, inf, span, errors)
            {
                if !already_reported {
                    errors.push(type_err(
                        format!("'{name}' expected type {}, got {}. Mixed signals much? Pick a vibe, bestie 💅", fmt_type(decl), fmt_type(inf)),
                        Some(*span),
                    ));
                }
            } else {
                if is_jk_to_fr_reborrow(decl, inf) {
                    emit_reborrow_info(name, span);
                }
                if let Expr::Ident { name: src_name, .. } = value {
                    env.refine_var_type(src_name, decl);
                }
            }
            decl.clone()
        }
        (Some(decl), None) => decl.clone(),
        (None, Some(inf)) => inf.clone(),
        (None, None) => HrType::Void,
    };

    env.define_var(
        name,
        VarInfo {
            ty: resolved_ty,
            is_mutable,
            line: span.line,
        },
    );
}

/// Checks a constant declaration.
pub(crate) fn check_const_decl(
    env: &mut TypeEnv,
    name: &str,
    ty: &HrType,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    validate_type_annotation(env, ty, span, errors);
    let resolved_ty = resolve_type_via_aliases(env, ty);
    if let Some(inf) = infer_expr_type(env, value, errors) {
        if let Err(false) =
            ops_check::check_expr_assignable_to(env, &resolved_ty, value, &inf, span, errors)
        {
            errors.push(type_err(
                format!(
                    "Constant '{name}' declared as {} but got {}. Pick a lane! 🛣️",
                    fmt_type(&resolved_ty),
                    fmt_type(&inf)
                ),
                Some(*span),
            ));
        }
    }
    env.define_var(
        name,
        VarInfo {
            ty: resolved_ty,
            is_mutable: false,
            line: span.line,
        },
    );
}

/// Checks an assignment statement (target must be `jk`-mutable or dereference `&jk`).
pub(crate) fn check_assignment(
    env: &mut TypeEnv,
    target: &Expr,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    match target {
        Expr::Ident { name, .. } => match env.lookup_var(name).cloned() {
            Some(info) => {
                if !info.is_mutable {
                    errors.push(type_err(
                        format!(
                            "'{name}' is fr (immutable) — can't reassign it. Use `jk` if you want to mutate it 🧊🙅"
                        ),
                        Some(*span),
                    ));
                }
                if let Some(val_ty) = infer_expr_type(env, value, errors) {
                    if let Err(false) = ops_check::check_expr_assignable_to(
                        env, &info.ty, value, &val_ty, span, errors,
                    ) {
                        errors.push(type_err(
                            format!(
                                "'{name}' is {}, can't assign {}. That's a type mismatch — feelings and types don't mix, bestie 💔",
                                fmt_type(&info.ty),
                                fmt_type(&val_ty)
                            ),
                            Some(*span),
                        ));
                    } else {
                        let resolved_val = resolve_type_via_aliases(env, &val_ty);
                        env.refine_var_type(name, &resolved_val);
                        if let Expr::Ident { name: src_name, .. } = value {
                            let resolved_info = resolve_type_via_aliases(env, &info.ty);
                            env.refine_var_type(src_name, &resolved_info);
                        }
                    }
                }
            }
            None => {
                infer_expr_type(env, value, errors);
                errors.push(type_err(
                    format!(
                        "'{name}' doesn't exist. Did you manifest it? Because that's not how coding works 👻"
                    ),
                    Some(*span),
                ));
            }
        },
        Expr::SelfRef { .. } => {
            let self_info = env
                .lookup_var(crate::middle::PARAM_SELF)
                .or_else(|| env.lookup_var(crate::lexer::token::KW_ME))
                .cloned();
            let target_ty = infer_expr_type(env, target, errors);
            let val_ty = infer_expr_type(env, value, errors);
            if let Some(info) = self_info {
                if !info.is_mutable {
                    errors.push(type_err(
                        "`me` is fr (immutable) — use `me` by value or `&jk me` to mutate 🧊🙅"
                            .to_string(),
                        Some(*span),
                    ));
                }
            }
            if let (Some(expected), Some(actual)) = (target_ty, val_ty) {
                if !types_compatible_with_aliases(env, &expected, &actual) {
                    errors.push(type_err(
                        format!(
                            "`me` is {}, can't assign {}. Wrong vibe! 💔",
                            fmt_type(&expected),
                            fmt_type(&actual)
                        ),
                        Some(*span),
                    ));
                }
            }
        }
        Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => {
            let target_ty = infer_expr_type(env, target, errors);
            let val_ty = infer_expr_type(env, value, errors);
            match eval_place_target_mutability(env, target) {
                Ok((_, false, label)) => {
                    errors.push(type_err(
                        format!(
                            "'{label}' is fr (immutable) — can't mutate its fields or elements. Use `jk` if you want to mutate it 🧊🙅"
                        ),
                        Some(*span),
                    ));
                }
                Err(PlaceMutFailure::SharedRef(label)) => {
                    errors.push(type_err(
                        format!(
                            "Cannot mutate through fr (immutable) reference '{label}'. Use `&jk` if you want exclusive mutation rights 🧊🙅"
                        ),
                        Some(*span),
                    ));
                }
                Err(PlaceMutFailure::NotReference) => {
                    errors.push(type_err(
                        "Cannot dereference non-reference value in assignment target 🎯"
                            .to_string(),
                        Some(*span),
                    ));
                }
                Ok((_, true, _)) | Err(PlaceMutFailure::AlreadyReported) => {}
            }
            if let (Some(expected), Some(actual)) = (target_ty, val_ty) {
                let skip_unspec =
                    expected == HrType::Void && is_unspecialized_index_target(env, target);
                if !skip_unspec {
                    if let Err(false) = ops_check::check_expr_assignable_to(
                        env, &expected, value, &actual, span, errors,
                    ) {
                        errors.push(type_err(
                            format!(
                                "Assignment target is {}, can't assign {}. That's a type mismatch — feelings and types don't mix, bestie 💔",
                                fmt_type(&expected),
                                fmt_type(&actual)
                            ),
                            Some(*span),
                        ));
                    }
                }
                if skip_unspec || types_compatible_with_aliases(env, &expected, &actual) {
                    if let Expr::FieldAccess { object, field, .. } = target {
                        if let Expr::Ident { name: obj_name, .. } = object.as_ref() {
                            if let (Ok(idx), Some(HrType::Tuple(mut elems))) = (
                                field.parse::<usize>(),
                                env.lookup_var(obj_name).map(|v| v.ty.clone()),
                            ) {
                                if idx < elems.len() {
                                    elems[idx] = resolve_type_via_aliases(env, &actual);
                                    env.refine_var_type(obj_name, &HrType::Tuple(elems));
                                }
                            }
                        }
                    }
                }
            }
        }
        _ => {
            infer_expr_type(env, target, errors);
            infer_expr_type(env, value, errors);
            errors.push(type_err(
                "Invalid assignment target — pick a mutable variable, field, index, or `&jk` dereference 🎯"
                    .to_string(),
                Some(*span),
            ));
        }
    }
}

/// Checks if/else chains.
pub(crate) fn check_if(
    env: &mut TypeEnv,
    condition: &Expr,
    then_body: &[Stmt],
    else_if_clauses: &[(Expr, Vec<Stmt>)],
    else_body: &Option<Vec<Stmt>>,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    check_condition_is_bool(env, condition, "vibe", span, errors);
    check_block_stmts(env, then_body, errors);

    for (cond, body) in else_if_clauses {
        let cond_span = expr_span(cond);
        check_condition_is_bool(env, cond, "hold", &cond_span, errors);
        check_block_stmts(env, body, errors);
    }

    if let Some(else_stmts) = else_body {
        check_block_stmts(env, else_stmts, errors);
    }
}

pub(crate) mod alias_and_mut;
pub use alias_and_mut::*;

pub(crate) mod infer_calls;
pub use infer_calls::*;

pub(crate) mod infer_ext;
pub use infer_ext::*;

pub(crate) mod method_check;
pub(crate) use method_check::*;

pub(crate) mod ops_check;
pub(crate) use ops_check::*;

pub(crate) mod validation_and_generics;
pub(crate) use validation_and_generics::*;

#[cfg(test)]
mod tests;
