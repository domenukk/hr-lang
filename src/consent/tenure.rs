//! Explicit `@tenure` (lifetime) signature validation and return-body conformance checking.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{
    consent_err, env::ConsentEnv, expr_may_carry_ref, extract_borrow_path, tail_expr_of_stmts,
    type_resolution::collect_type_tenures_with_aliases,
};
use crate::{
    ast::{
        types::{HrType, Lifetime},
        Expr, FunctionDecl,
    },
    error::HrError,
    rustc_hash::FxHashSet,
    span::Span,
};

pub(crate) fn check_missing_input_tenure(
    env: &ConsentEnv,
    f: &FunctionDecl,
    _body_err_start: usize,
    errors: &mut Vec<HrError>,
) {
    if !f.lifetime_params.is_empty() {
        return;
    }
    let Some(ref ret_ty) = f.return_type else {
        return;
    };
    let mut return_tenures = Vec::new();
    collect_type_tenures_with_aliases(
        ret_ty,
        env.type_aliases(),
        env.current_module(),
        &mut return_tenures,
    );
    if !return_tenures.is_empty() {
        return;
    }
    if !(ConsentEnv::type_has_reference(ret_ty) || env.type_has_reference_in_env(ret_ty)) {
        return;
    }
    let input_ref_count = f
        .params
        .iter()
        .filter(|p| ConsentEnv::type_has_reference(&p.ty) || env.type_has_reference_in_env(&p.ty))
        .count();
    if input_ref_count == 0 {
        errors.push(consent_err(
            format!(
                "📋 CASE #T-005 | MISSING INPUT TENURE: Function '{}' returns a reference \
                 without any input reference parameters or explicit tenure annotation. \
                 You can't return a borrowed reference out of thin air! \
                 Filed by: HR Legal",
                f.name
            ),
            Some(f.span),
        ));
    }
}

pub(crate) fn check_function_tenures(
    env: &ConsentEnv,
    f: &FunctionDecl,
    errors: &mut Vec<HrError>,
) {
    let declared: Vec<&Lifetime> = f.lifetime_params.iter().collect();

    let mut param_tenures: Vec<Lifetime> = Vec::new();
    for param in &f.params {
        collect_type_tenures_with_aliases(
            &param.ty,
            env.type_aliases(),
            env.current_module(),
            &mut param_tenures,
        );
    }

    let mut return_tenures: Vec<Lifetime> = Vec::new();
    if let Some(ref ret_ty) = f.return_type {
        collect_type_tenures_with_aliases(
            ret_ty,
            env.type_aliases(),
            env.current_module(),
            &mut return_tenures,
        );
    }

    let all_used: Vec<&Lifetime> = param_tenures.iter().chain(return_tenures.iter()).collect();
    for tenure in &all_used {
        if !declared.iter().any(|d| d.name == tenure.name) && !declared.is_empty() {
            errors.push(consent_err(
                format!(
                    "📋 CASE #T-001 | UNDECLARED TENURE: Employee tenure '@{}' \
                     was referenced in function '{}' but never declared in the \
                     tenure registry. Please file form T-42 to register new tenure \
                     categories before use. Filed by: Compliance Department",
                    tenure.name, f.name
                ),
                Some(f.span),
            ));
        }
    }

    if !declared.is_empty() {
        for decl in &declared {
            let used_anywhere = param_tenures.iter().any(|t| t.name == decl.name)
                || return_tenures.iter().any(|t| t.name == decl.name);
            if !used_anywhere {
                errors.push(consent_err(
                    format!(
                        "📋 CASE #T-002 | UNUSED TENURE: Tenure '@{}' was declared \
                         for function '{}' but never referenced in any parameter or \
                         return type. Phantom employees violate headcount policy. \
                         Filed by: Resource Allocation",
                        decl.name, f.name
                    ),
                    Some(f.span),
                ));
            }
        }
    }

    if !return_tenures.is_empty() && !declared.is_empty() {
        for ret_tenure in &return_tenures {
            let found_in_params = param_tenures.iter().any(|t| t.name == ret_tenure.name);
            if !found_in_params {
                errors.push(consent_err(
                    format!(
                        "📋 CASE #T-003 | TENURE MISMATCH: Return type of '{}' references \
                         tenure '@{}' which doesn't appear in any input parameter. \
                         You can't promise an employee's tenure will outlive the function \
                         if they weren't hired from outside! Filed by: HR Legal",
                        f.name, ret_tenure.name
                    ),
                    Some(f.span),
                ));
            }
        }
    }

    if declared.is_empty() && return_tenures.is_empty() {
        if let Some(ref ret_ty) = f.return_type {
            if ConsentEnv::type_has_reference(ret_ty) || env.type_has_reference_in_env(ret_ty) {
                let input_ref_count = f
                    .params
                    .iter()
                    .filter(|p| {
                        ConsentEnv::type_has_reference(&p.ty)
                            || env.type_has_reference_in_env(&p.ty)
                    })
                    .count();

                if input_ref_count > 1 {
                    errors.push(consent_err(
                        format!(
                            "📋 CASE #T-004 | TENURE AMBIGUITY: Function '{}' returns a \
                             reference but has {} input references without explicit tenure \
                             annotations. HR cannot determine which employee's tenure \
                             guarantees the return value's validity. Please annotate with \
                             explicit @tenure markers. Filed by: Career Services",
                            f.name, input_ref_count
                        ),
                        Some(f.span),
                    ));
                }
            }
        }
    }
}

/// Captures explicit `@tenure` metadata on `f`'s parameters and return type into `env`
/// so every `cooked` return statement in `f.body` can be verified against `@ret_t`.
pub(crate) fn setup_function_tenure_context(env: &mut ConsentEnv, f: &FunctionDecl) {
    env.current_return_tenures.clear();
    env.current_return_type_raw = f.return_type.clone();
    env.param_tenures.clear();
    env.param_ref_names.clear();

    if let Some(ref ret_ty) = f.return_type {
        let mut rts = Vec::new();
        collect_type_tenures_with_aliases(
            ret_ty,
            env.type_aliases(),
            env.current_module(),
            &mut rts,
        );
        for lt in rts {
            if !env.current_return_tenures.contains(&lt.name) {
                env.current_return_tenures.push(lt.name);
            }
        }
    }

    for param in &f.params {
        let mut pts = Vec::new();
        collect_type_tenures_with_aliases(
            &param.ty,
            env.type_aliases(),
            env.current_module(),
            &mut pts,
        );
        let names: Vec<String> = pts.into_iter().map(|lt| lt.name).collect();
        if !names.is_empty() {
            env.param_tenures.insert(param.name.clone(), names);
        }
        if ConsentEnv::type_has_reference(&param.ty) || env.type_has_reference_in_env(&param.ty) {
            env.param_ref_names.insert(param.name.clone());
        }
    }
}

/// Verifies that a returned reference expression conforms to the function's explicit `@tenure`
/// return annotation (rejecting `cooked y` when `y` carries `@b != @a`).
pub(crate) fn check_return_tenure_conformance(
    env: &ConsentEnv,
    expr: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if env.current_return_tenures.is_empty() {
        return;
    }

    if let (Expr::TupleLit { elements, .. }, Some(HrType::Tuple(ret_elems))) =
        (expr, env.current_return_type_raw.as_ref())
    {
        if elements.len() == ret_elems.len() {
            for (elem, ret_elem_ty) in elements.iter().zip(ret_elems.iter()) {
                let mut slot_tenures = Vec::new();
                collect_type_tenures_with_aliases(
                    ret_elem_ty,
                    env.type_aliases(),
                    env.current_module(),
                    &mut slot_tenures,
                );
                let slot_names: Vec<String> = slot_tenures.into_iter().map(|l| l.name).collect();
                if !slot_names.is_empty() {
                    check_expr_conforms_to_tenures(env, elem, &slot_names, span, errors);
                }
            }
            return;
        }
    }

    let expected = env.current_return_tenures.clone();
    check_expr_conforms_to_tenures(env, expr, &expected, span, errors);
}

fn check_expr_conforms_to_tenures(
    env: &ConsentEnv,
    expr: &Expr,
    expected_tenures: &[String],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let mut origin_params = Vec::new();
    collect_expr_origin_params(env, expr, &mut origin_params);
    let fn_name = env.current_function_name().map_or("<function>", |n| n);
    let expected_display = expected_tenures
        .iter()
        .map(|t| format!("@{t}"))
        .collect::<Vec<_>>()
        .join(" / ");

    for param_name in origin_params {
        let param_ts = env.param_tenures.get(&param_name);
        let matches_expected = param_ts.is_some_and(|pts| {
            pts.iter()
                .any(|pt| expected_tenures.iter().any(|et| et == pt))
        });
        if matches_expected {
            continue;
        }
        let is_mismatched_ref_param = param_ts.is_some_and(|pts| !pts.is_empty())
            || env.param_ref_names.contains(&param_name);
        if is_mismatched_ref_param {
            let actual_display = match param_ts {
                Some(pts) if !pts.is_empty() => pts
                    .iter()
                    .map(|t| format!("@{t}"))
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => "elided/anonymous tenure".to_string(),
            };
            errors.push(consent_err(
                format!(
                    "📋 CASE #T-006 | TENURE BODY MISMATCH: Returning reference derived from \
                     parameter '{param_name}' ({actual_display}), but function '{fn_name}' \
                     declares return tenure {expected_display}. Filed by: HR Legal"
                ),
                Some(*span),
            ));
        }
    }
}

fn trace_var_to_origin_params(env: &ConsentEnv, start: &str, out: &mut Vec<String>) {
    let mut stack = vec![start.to_string()];
    let mut visited = FxHashSet::default();

    while let Some(curr) = stack.pop() {
        if !visited.insert(curr.clone()) {
            continue;
        }
        let mut found_upstream = false;
        for list in env.flings.values() {
            for fling in list {
                if fling.borrower != curr {
                    continue;
                }
                found_upstream = true;
                if let Some(ref parent) = fling.parent_borrower {
                    if !visited.contains(parent) {
                        stack.push(parent.clone());
                    }
                } else {
                    let root = fling.path.root_var();
                    if !visited.contains(root) {
                        stack.push(root.to_string());
                    }
                }
            }
        }
        if let Some(parents) = env.alias_parents.get(&curr) {
            for p in parents {
                found_upstream = true;
                if !visited.contains(p) {
                    stack.push(p.clone());
                }
            }
        }
        if !found_upstream
            && env.param_names.contains(&curr)
            && env.lookup_scope_depth(&curr) == Some(1)
            && !out.contains(&curr)
        {
            out.push(curr);
        }
    }
}

fn collect_expr_origin_params(env: &ConsentEnv, expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Ident { name, .. } => {
            trace_var_to_origin_params(env, name, out);
        }
        Expr::SelfRef { .. } => {
            trace_var_to_origin_params(env, crate::middle::PARAM_SELF, out);
        }
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            if let Some(path) = extract_borrow_path(env, value) {
                trace_var_to_origin_params(env, path.root_var(), out);
            } else {
                collect_expr_origin_params(env, value, out);
            }
        }
        Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => {
            if let Some(path) = extract_borrow_path(env, expr) {
                trace_var_to_origin_params(env, path.root_var(), out);
            }
        }
        Expr::Call { callee, args, .. } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_call(callee);
            if !resolved.is_known_non_ref(sig_ctx) {
                for (i, arg) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, arg) {
                        collect_expr_origin_params(env, arg, out);
                    }
                }
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_method_call(receiver, method);
            if resolved.may_return_ref(sig_ctx, true) {
                if !resolved.is_module_fn() && resolved.self_flows_to_return(sig_ctx) {
                    collect_expr_origin_params(env, receiver, out);
                }
                for (i, arg) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, arg) {
                        collect_expr_origin_params(env, arg, out);
                    }
                }
            }
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            if let Some(tail) = tail_expr_of_stmts(then_body) {
                collect_expr_origin_params(env, tail, out);
            }
            if let Some(tail) = tail_expr_of_stmts(else_body) {
                collect_expr_origin_params(env, tail, out);
            }
        }
        Expr::MatchExpr { arms, .. } => {
            for arm in arms {
                if let Some(tail) = tail_expr_of_stmts(&arm.body) {
                    collect_expr_origin_params(env, tail, out);
                }
            }
        }
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Cast { value, .. }
        | Expr::TryPropagate { value, .. } => {
            collect_expr_origin_params(env, value, out);
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for e in elements {
                collect_expr_origin_params(env, e, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_expr_origin_params(env, v, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_expr_origin_params(env, k, out);
                collect_expr_origin_params(env, v, out);
            }
        }
        _ => {}
    }
}
