//! Static type-checking and module-scoped parameter resolution for `stan` (AOP aspect)
//! declarations and labeled call argument validation.

use alloc::boxed::Box;

use super::{
    check_closure_arg, check_stmt, emit_reborrow_info,
    env::{TypeEnv, VarInfo},
    extract_module_prefix, fmt_type, infer_expr_type, is_closure_expr, is_jk_to_fr_reborrow,
    register_type_aliases_with_prefix, resolve_imports, resolve_type_via_aliases, type_err,
    unify_type_vars,
};
use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Item, Param, StanDecl},
    error::HrError,
    middle::stan_pattern_matches,
    span::Span,
};

pub(crate) fn collect_plz_follow_functions<'a>(
    items: &'a [Item],
    module_prefix: &str,
    out: &mut Vec<(String, &'a FunctionDecl)>,
) {
    for item in items {
        match item {
            Item::Function(f) if f.is_plz_follow => out.push((module_prefix.to_string(), f)),
            Item::Impl(imp) => {
                for m in &imp.methods {
                    if m.is_plz_follow {
                        out.push((module_prefix.to_string(), m));
                    }
                }
            }
            Item::Module(m) => {
                let sub = if module_prefix.is_empty() {
                    m.name.clone()
                } else {
                    format!("{module_prefix}::{}", m.name)
                };
                collect_plz_follow_functions(&m.items, &sub, out);
            }
            _ => {}
        }
    }
}

fn resolve_named_alias_in_module<'a>(
    env: &'a TypeEnv,
    name: &str,
    module_prefix: &str,
) -> Option<(String, &'a HrType)> {
    if name.contains("::") {
        return env.resolve_type_alias(name).map(|target| {
            let def_mod = match extract_module_prefix(name) {
                Some(prefix) => prefix,
                None => String::with_capacity(0),
            };
            (def_mod, target)
        });
    }

    let mut cur_mod = module_prefix;
    loop {
        if !cur_mod.is_empty() {
            let scoped = format!("{cur_mod}::{name}");
            if let Some(target) = env.resolve_type_alias(&scoped) {
                return Some((cur_mod.to_string(), target));
            }
            if let Some((parent, _)) = cur_mod.rsplit_once("::") {
                cur_mod = parent;
                continue;
            }
        }
        break;
    }

    env.resolve_type_alias(name)
        .map(|target| (String::new(), target))
}

fn resolve_type_in_module(env: &TypeEnv, ty: &HrType, module_prefix: &str, depth: usize) -> HrType {
    if depth >= 16 {
        return ty.clone();
    }
    match ty {
        HrType::Named(name) => {
            if let Some((target_mod, target)) =
                resolve_named_alias_in_module(env, name, module_prefix)
            {
                resolve_type_in_module(env, target, &target_mod, depth + 1)
            } else {
                resolve_type_via_aliases(env, ty)
            }
        }
        HrType::Array(inner) => HrType::Array(Box::new(resolve_type_in_module(
            env,
            inner,
            module_prefix,
            depth + 1,
        ))),
        HrType::Option(inner) => HrType::Option(Box::new(resolve_type_in_module(
            env,
            inner,
            module_prefix,
            depth + 1,
        ))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(resolve_type_in_module(env, ok, module_prefix, depth + 1)),
            Box::new(resolve_type_in_module(env, err, module_prefix, depth + 1)),
        ),
        HrType::Tuple(elems) => HrType::Tuple(
            elems
                .iter()
                .map(|t| resolve_type_in_module(env, t, module_prefix, depth + 1))
                .collect(),
        ),
        HrType::Ref(inner, lt) => HrType::Ref(
            Box::new(resolve_type_in_module(env, inner, module_prefix, depth + 1)),
            lt.clone(),
        ),
        HrType::RefMut(inner, lt) => HrType::RefMut(
            Box::new(resolve_type_in_module(env, inner, module_prefix, depth + 1)),
            lt.clone(),
        ),
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(resolve_type_in_module(env, k, module_prefix, depth + 1)),
            Box::new(resolve_type_in_module(env, v, module_prefix, depth + 1)),
        ),
        HrType::Generic(gname, args) => {
            let resolved_args: Vec<HrType> = args
                .iter()
                .map(|t| resolve_type_in_module(env, t, module_prefix, depth + 1))
                .collect();
            match gname.as_str() {
                "HashMap" if resolved_args.len() == 2 => HrType::HashMap(
                    Box::new(resolved_args[0].clone()),
                    Box::new(resolved_args[1].clone()),
                ),
                "Option" if resolved_args.len() == 1 => {
                    HrType::Option(Box::new(resolved_args[0].clone()))
                }
                "Result" if resolved_args.len() == 2 => HrType::Result(
                    Box::new(resolved_args[0].clone()),
                    Box::new(resolved_args[1].clone()),
                ),
                _ => HrType::Generic(gname.clone(), resolved_args),
            }
        }
        HrType::Function(params, ret) => HrType::Function(
            params
                .iter()
                .map(|t| resolve_type_in_module(env, t, module_prefix, depth + 1))
                .collect(),
            Box::new(resolve_type_in_module(env, ret, module_prefix, depth + 1)),
        ),
        _ => ty.clone(),
    }
}

fn compute_shared_stan_params_with_env(
    env: &TypeEnv,
    plz_follow_fns: &[(String, &FunctionDecl)],
    stan: &StanDecl,
) -> Vec<Param> {
    let matching: Vec<&(String, &FunctionDecl)> = plz_follow_fns
        .iter()
        .filter(|(_, f)| stan_pattern_matches(&stan.target_pattern, &f.name))
        .collect();
    let Some((first_mod, first_fn)) = matching.first() else {
        return Vec::new();
    };
    first_fn
        .params
        .iter()
        .filter_map(|p| {
            let p_resolved = resolve_type_in_module(env, &p.ty, first_mod, 0);
            let all_match = matching.iter().skip(1).all(|(other_mod, other_fn)| {
                other_fn.params.iter().any(|op| {
                    op.name == p.name
                        && resolve_type_in_module(env, &op.ty, other_mod, 0) == p_resolved
                })
            });
            if !all_match {
                return None;
            }
            let is_mutable = matching.iter().all(|(_, other_fn)| {
                other_fn
                    .params
                    .iter()
                    .find(|op| op.name == p.name)
                    .is_some_and(|op| op.is_mutable)
            });
            Some(Param {
                name: p.name.clone(),
                ty: p_resolved,
                is_mutable,
                default_value: None,
                span: p.span,
            })
        })
        .collect()
}

/// Computes the common parameter signature shared across all `plz_follow` functions
/// matched by `stan.target_pattern`, resolving module-scoped and qualified (`Module::Alias`)
/// `aka` type aliases without cross-module collisions. Used by `types`, `consent`, and `borrow_checker`.
pub(crate) fn compute_shared_stan_params(items: &[Item], stan: &StanDecl) -> Vec<Param> {
    let mut alias_env = TypeEnv::new();
    register_type_aliases_with_prefix(&mut alias_env, items, "");
    resolve_imports(&mut alias_env, items);

    let mut plz_fns = Vec::new();
    collect_plz_follow_functions(items, "", &mut plz_fns);
    compute_shared_stan_params_with_env(&alias_env, &plz_fns, stan)
}

pub(crate) fn check_stan_decl(
    env: &mut TypeEnv,
    stan: &StanDecl,
    plz_follow_fns: &[(String, &FunctionDecl)],
    errors: &mut Vec<HrError>,
) {
    let shared_params = compute_shared_stan_params_with_env(env, plz_follow_fns, stan);

    for advice_body in [&stan.before_body, &stan.after_body] {
        env.push_scope();
        let prev_ret = env.return_type().cloned();
        env.set_return_type(None);
        for p in &shared_params {
            env.define_var(
                &p.name,
                VarInfo {
                    ty: p.ty.clone(),
                    is_mutable: p.is_mutable,
                    line: p.span.line,
                },
            );
        }
        for stmt in advice_body {
            check_stmt(env, stmt, errors);
        }
        env.set_return_type(prev_ret);
        env.pop_scope();
    }
}

pub(crate) struct CallArgCheckSpec<'a> {
    pub func_name: &'a str,
    pub params: &'a [(String, HrType, bool, bool)],
    pub type_params: &'a [String],
    pub args: &'a [Expr],
    pub labels: &'a [Option<String>],
    pub is_variadic: bool,
    pub span: &'a Span,
}

pub(crate) fn check_call_args_with_labels(
    env: &mut TypeEnv,
    spec: &CallArgCheckSpec<'_>,
    type_subst: &mut Vec<(String, HrType)>,
    errors: &mut Vec<HrError>,
) {
    let has_labels = spec.labels.iter().any(|l| l.is_some());
    if !has_labels {
        for (i, arg) in spec.args.iter().enumerate() {
            if let Some((_, param_ty, _, _)) = spec.params.get(i) {
                check_single_call_arg(env, spec, i, arg, param_ty, type_subst, errors);
            } else {
                infer_expr_type(env, arg, errors);
            }
        }
        return;
    }

    let mut slots: Vec<Option<&Expr>> = alloc::vec![None; spec.params.len()];
    let mut positional_idx = 0;

    for (arg, label) in spec
        .args
        .iter()
        .zip(spec.labels.iter().chain(core::iter::repeat(&None)))
    {
        if let Some(label_name) = label {
            if let Some(pos) = spec
                .params
                .iter()
                .position(|(pname, _, _, _)| pname == label_name)
            {
                if slots[pos].is_some() {
                    errors.push(type_err(
                        format!(
                            "Duplicate argument for parameter '{label_name}' in call to '{}'! 🪑",
                            spec.func_name
                        ),
                        Some(*spec.span),
                    ));
                    infer_expr_type(env, arg, errors);
                } else {
                    slots[pos] = Some(arg);
                }
            } else if spec.is_variadic {
                infer_expr_type(env, arg, errors);
            } else {
                errors.push(type_err(
                    format!(
                        "No parameter named '{label_name}' in '{}'! 📋",
                        spec.func_name
                    ),
                    Some(*spec.span),
                ));
                infer_expr_type(env, arg, errors);
            }
        } else {
            while positional_idx < slots.len() && slots[positional_idx].is_some() {
                positional_idx += 1;
            }
            if positional_idx < slots.len() {
                slots[positional_idx] = Some(arg);
                positional_idx += 1;
            } else {
                infer_expr_type(env, arg, errors);
            }
        }
    }

    for (i, (pname, param_ty, _, has_default)) in spec.params.iter().enumerate() {
        if let Some(arg) = slots[i] {
            check_single_call_arg(env, spec, i, arg, param_ty, type_subst, errors);
        } else if !*has_default
            && !spec.is_variadic
            && spec.args.len() >= spec.params.iter().filter(|(_, _, _, d)| !*d).count()
        {
            errors.push(type_err(
                format!(
                    "Missing required argument '{pname}' in call to '{}'! 🧐",
                    spec.func_name
                ),
                Some(*spec.span),
            ));
        }
    }
}

fn check_single_call_arg(
    env: &mut TypeEnv,
    spec: &CallArgCheckSpec<'_>,
    arg_idx: usize,
    arg: &Expr,
    param_ty: &HrType,
    type_subst: &mut Vec<(String, HrType)>,
    errors: &mut Vec<HrError>,
) {
    let resolved_param_ty = resolve_type_via_aliases(env, param_ty);
    let param_ty_ref = &resolved_param_ty;

    if is_closure_expr(arg) {
        let ctx = super::ClosureArgCtx {
            expected_param_ty: param_ty_ref,
            callee_type_params: spec.type_params,
            func_name: spec.func_name,
            arg_index: arg_idx,
        };
        check_closure_arg(env, arg, &ctx, type_subst, errors);
        return;
    }

    if let Some(arg_ty) = infer_expr_type(env, arg, errors) {
        let mut effective_arg_ty = arg_ty.clone();
        if let HrType::SizedInt(kind) = param_ty_ref {
            if let Some(lit_val) = super::ops_check::int_literal_value_i128(arg) {
                if kind.fits_i128(lit_val) {
                    effective_arg_ty = HrType::SizedInt(*kind);
                } else {
                    errors.push(type_err(
                        format!(
                            "'{}' arg {}: integer literal {lit_val} is out of range for '{}' ({}..={}). 🔢",
                            spec.func_name,
                            arg_idx + 1,
                            kind.as_str(),
                            kind.min_i128(),
                            kind.max_i128()
                        ),
                        Some(*spec.span),
                    ));
                    return;
                }
            }
        }
        if !unify_type_vars(
            env,
            param_ty_ref,
            &effective_arg_ty,
            spec.type_params,
            type_subst,
        ) && !super::is_dynamic_coercible_to(env, param_ty_ref, &effective_arg_ty)
        {
            errors.push(type_err(
                format!(
                    "'{}' arg {} expects {}, got {}. Wrong type! 🎭",
                    spec.func_name,
                    arg_idx + 1,
                    fmt_type(param_ty_ref),
                    fmt_type(&arg_ty)
                ),
                Some(*spec.span),
            ));
        } else if is_jk_to_fr_reborrow(param_ty_ref, &effective_arg_ty) {
            emit_reborrow_info(spec.func_name, spec.span);
        }
    }
}
