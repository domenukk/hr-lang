//! Call, method-call, and `yeet` consent checking with explicit `@tenure` call-site precision,
//! `&jk me` / mutating-builtin exclusive receiver loans, and explicit mutex lock-order tracking.

use alloc::{string::ToString, vec::Vec};
use core::ops::Range;

use super::{
    attach_closure_captures_to_holders,
    call_escape::{
        collect_value_ref_sources, propagate_arg_into_sink, propagate_sibling_out_params,
        push_unique_path, resolve_mut_arg_holders, upgrade_empty_container_type,
    },
    check_collection_mutation_consent, check_dangling_reference, check_expr_use,
    check_mutating_receiver_only, check_reborrow_at_call, check_thread_spawn_consent,
    closure_consent,
    env::{BorrowPath, ConsentEnv},
    expr_may_carry_ref, extract_borrow_path, infer_consent_expr_type,
    is_readonly_or_remove_builtin_method,
    sig_registry::{ResolvedMethod, SigLookupCtx},
    struct_moves_on_by_val_call, type_has_unknown_slot,
};
use crate::{
    ast::{types::HrType, Expr},
    borrow_checker::place::Projection,
    error::HrError,
    span::Span,
};

/// Single Source of Truth for built-in methods that mutate their receiver in place.
pub(crate) fn is_mutating_builtin_method_for_type(inner_recv_ty: &HrType, method: &str) -> bool {
    match inner_recv_ty {
        HrType::Str => false,
        HrType::Array(_) => matches!(
            method,
            "push" | "pop" | "clear" | "sort" | "reverse" | "insert" | "remove"
        ),
        HrType::HashMap(_, _) => matches!(method, "insert" | "remove" | "clear"),
        _ => matches!(method, "push" | "pop" | "clear" | "insert" | "remove"),
    }
}

fn try_record_explicit_mutex_op(
    env: &mut ConsentEnv,
    func_label: &str,
    args: &[Expr],
    line: usize,
) {
    let is_lock = matches!(func_label, "mutex_lock" | "sync::mutex_lock");
    let is_unlock = matches!(func_label, "mutex_unlock" | "sync::mutex_unlock");
    if !is_lock && !is_unlock {
        return;
    }
    let Some(first_arg) = args.first() else {
        return;
    };
    let Some(path) = extract_borrow_path(env, first_arg) else {
        return;
    };
    if is_lock {
        env.record_mutex_lock(path.root_var(), line);
    } else {
        env.record_mutex_unlock(path.root_var());
    }
}

/// Checks `Expr::Call`, propagating reference-carrying arguments into any `&jk` out-param sinks
/// and honoring explicit `@tenure` parameter-to-return bindings.
pub(crate) fn check_call_consent(
    env: &mut ConsentEnv,
    callee: &Expr,
    args: &[Expr],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Expr::PathExpr { segments, .. } = callee {
        let module = segments.first().map_or("", String::as_str);
        let func = segments.last().map_or("", String::as_str);
        if module == "thread" && func == "spawn" {
            check_thread_spawn_consent(env, args, span, errors);
            return;
        }
    }

    let fling_id_before = env.next_fling_id();
    closure_consent::check_callee_consent(env, callee, span, errors);
    let tables = env.program_tables_rc();
    let cur_mod = env.current_module().map(ToString::to_string);
    let generic_params = env.generic_type_params.clone();
    let sig_ctx = SigLookupCtx {
        aliases: &tables.type_aliases,
        structs: &tables.struct_defs,
        enums: &tables.enum_defs,
        struct_type_params: &tables.struct_type_params,
        enum_type_params: &tables.enum_type_params,
        generic_type_params: &generic_params,
        module_scope: cur_mod.as_deref(),
    };
    let resolved = tables
        .sigs
        .resolve_call(callee, sig_ctx, |n| env.lookup(n).map(|i| i.ty.clone()));
    let func_label = match callee {
        Expr::Ident { name, .. } => name.as_str(),
        Expr::PathExpr { segments, .. } => segments.last().map_or("<call>", String::as_str),
        _ => "<call>",
    };
    let exact_params: Option<Vec<HrType>> = resolved.exact_params().map(<[HrType]>::to_vec);
    let arg_flows_to_ret: Vec<bool> = (0..args.len())
        .map(|i| resolved.arg_flows_to_return(i, sig_ctx))
        .collect();
    let mut arg_ranges: Vec<Range<u64>> = Vec::with_capacity(args.len());

    for (i, arg) in args.iter().enumerate() {
        let a_start = env.next_fling_id();
        let moves_by_val = if let Some(param_ty) = exact_params.as_ref().and_then(|pt| pt.get(i)) {
            check_reborrow_at_call(env, arg, param_ty, span, errors);
            let resolved_param = env.resolve_type(param_ty);
            if matches!(resolved_param, HrType::Ref(..) | HrType::RefMut(..)) {
                false
            } else {
                let struct_move = match &resolved_param {
                    HrType::Named(sname) | HrType::Generic(sname, _) => {
                        struct_moves_on_by_val_call(env, sname, 0)
                    }
                    _ => false,
                };
                struct_move
                    || env.type_is_single_use_or_crashout(&resolved_param)
                    || env.type_is_single_use_or_crashout(&infer_consent_expr_type(env, arg))
            }
        } else {
            env.type_is_single_use_or_crashout(&infer_consent_expr_type(env, arg))
        };
        closure_consent::check_arg_consent_with_once_guard(
            env,
            func_label,
            arg,
            moves_by_val,
            span,
            errors,
        );
        arg_ranges.push(a_start..env.next_fling_id());
    }

    try_record_explicit_mutex_op(env, func_label, args, span.line);

    propagate_sibling_out_params(
        env,
        args,
        |i| resolved.param_sink_pointee(i, sig_ctx),
        &arg_ranges,
        span,
        errors,
    );

    for (i, flows) in arg_flows_to_ret.iter().enumerate() {
        if !*flows {
            env.mark_call_non_returning_flings(arg_ranges[i].clone(), span.line);
        }
    }
    env.expire_anon_flings_from(fling_id_before, span.line);
}

/// Checks `Expr::MethodCall`, enforcing exclusive receiver loans on `&jk me` and mutating
/// built-ins, propagating reference arguments into mutated receivers & `&jk` args, and honoring
/// explicit `@tenure` parameter-to-return bindings.
pub(crate) fn check_method_call_consent(
    env: &mut ConsentEnv,
    receiver: &Expr,
    method: &str,
    args: &[Expr],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let fling_id_before = env.next_fling_id();
    let recv_ty = env.resolve_type(&infer_consent_expr_type(env, receiver));
    let tables = env.program_tables_rc();
    let cur_mod = env.current_module().map(ToString::to_string);
    let generic_params = env.generic_type_params.clone();
    let sig_ctx = SigLookupCtx {
        aliases: &tables.type_aliases,
        structs: &tables.struct_defs,
        enums: &tables.enum_defs,
        struct_type_params: &tables.struct_type_params,
        enum_type_params: &tables.enum_type_params,
        generic_type_params: &generic_params,
        module_scope: cur_mod.as_deref(),
    };
    let resolved = tables
        .sigs
        .resolve_method_call(receiver, method, &recv_ty, sig_ctx, |n| {
            env.lookup(n).is_some()
        });
    let is_mod_fn = resolved.is_module_fn();
    let exact_arg_params: Option<Vec<HrType>> = resolved.exact_arg_params().map(<[HrType]>::to_vec);
    let self_is_mut = resolved.self_is_mut_ref();
    let is_builtin_or_unknown = matches!(
        resolved,
        ResolvedMethod::Builtin(_) | ResolvedMethod::Unknown
    );
    let arg_flows_to_ret: Vec<bool> = (0..args.len())
        .map(|i| resolved.arg_flows_to_return(i, sig_ctx))
        .collect();

    if !is_mod_fn {
        check_expr_use(env, receiver, errors);
    }
    let mut arg_ranges: Vec<Range<u64>> = Vec::with_capacity(args.len());
    for (i, arg) in args.iter().enumerate() {
        let a_start = env.next_fling_id();
        let moves_by_val =
            if let Some(param_ty) = exact_arg_params.as_ref().and_then(|pt| pt.get(i)) {
                check_reborrow_at_call(env, arg, param_ty, span, errors);
                let resolved_param = env.resolve_type(param_ty);
                if matches!(resolved_param, HrType::Ref(..) | HrType::RefMut(..)) {
                    false
                } else {
                    let struct_move = is_mod_fn
                        && match &resolved_param {
                            HrType::Named(sname) | HrType::Generic(sname, _) => {
                                struct_moves_on_by_val_call(env, sname, 0)
                            }
                            _ => false,
                        };
                    struct_move
                        || env.type_is_single_use_or_crashout(&resolved_param)
                        || env.type_is_single_use_or_crashout(&infer_consent_expr_type(env, arg))
                }
            } else {
                !is_readonly_or_remove_builtin_method(method)
                    && env.type_is_single_use_or_crashout(&infer_consent_expr_type(env, arg))
            };
        closure_consent::check_arg_consent_with_once_guard(
            env,
            method,
            arg,
            moves_by_val,
            span,
            errors,
        );
        arg_ranges.push(a_start..env.next_fling_id());
    }

    if is_mod_fn
        || matches!(receiver, Expr::Ident { name, .. } if name == "sync" && env.lookup(name).is_none())
    {
        try_record_explicit_mutex_op(env, method, args, span.line);
    }

    let mut inner_recv_ty = recv_ty.clone();
    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = inner_recv_ty {
        inner_recv_ty = env.resolve_type(&inner);
    }

    let mutates_receiver = !is_mod_fn
        && (self_is_mut
            || (is_builtin_or_unknown
                && is_mutating_builtin_method_for_type(&inner_recv_ty, method)));
    if mutates_receiver {
        check_mutating_receiver_only(env, receiver, method, span, errors);
    }

    if !is_mod_fn && !args.is_empty() && !is_readonly_or_remove_builtin_method(method) {
        let self_is_shared_ref = resolved.self_is_shared_ref();
        let recv_is_shared_ref = matches!(recv_ty, HrType::Ref(..));

        if !self_is_shared_ref && !recv_is_shared_ref {
            let mut inner_mut_ty = recv_ty.clone();
            while let HrType::RefMut(inner, _) = inner_mut_ty {
                inner_mut_ty = env.resolve_type(&inner);
            }
            let recv_accepts_ref =
                env.type_can_hold_borrows(&inner_mut_ty) || type_has_unknown_slot(&inner_mut_ty);
            if recv_accepts_ref {
                let recv_holders = resolve_receiver_holders(env, receiver, &recv_ty);
                if !recv_holders.is_empty() {
                    let is_map =
                        matches!(inner_mut_ty, HrType::HashMap(..)) || matches!(method, "insert");
                    for (j, arg) in args.iter().enumerate() {
                        propagate_arg_into_sink(
                            env,
                            &recv_holders,
                            &inner_mut_ty,
                            arg,
                            arg_ranges[j].clone(),
                            span,
                            errors,
                        );
                        let aty = infer_consent_expr_type(env, arg);
                        upgrade_empty_container_type(env, &recv_holders, &aty, is_map);
                    }
                }
            }
        }
    }

    propagate_sibling_out_params(
        env,
        args,
        |i| resolved.arg_param_sink_pointee(i, sig_ctx),
        &arg_ranges,
        span,
        errors,
    );

    for (i, flows) in arg_flows_to_ret.iter().enumerate() {
        if !*flows {
            env.mark_call_non_returning_flings(arg_ranges[i].clone(), span.line);
        }
    }
    env.expire_anon_flings_from(fling_id_before, span.line);
}

pub(crate) fn resolve_receiver_holders(
    env: &ConsentEnv,
    receiver: &Expr,
    recv_ty: &HrType,
) -> Vec<BorrowPath> {
    if matches!(recv_ty, HrType::RefMut(..)) {
        return resolve_mut_arg_holders(env, receiver);
    }
    let Some(path) = extract_borrow_path(env, receiver) else {
        return Vec::new();
    };
    let mut holders = env.resolve_mut_target_holders(&path);
    if !path.projections.contains(&Projection::Deref) {
        push_unique_path(&mut holders, path);
    }
    holders
}

/// Checks `Expr::Yeet`, propagating element borrows to direct and transitively reborrowed vectors.
pub(crate) fn check_yeet_consent(
    env: &mut ConsentEnv,
    collection: &Expr,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    check_collection_mutation_consent(env, collection, "yeet", span, errors);
    let fling_id_before = env.next_fling_id();
    closure_consent::check_escaped_value_or_move(env, "<yeet>", value, span, errors);
    let fling_id_after = env.next_fling_id();

    let col_ty = env.resolve_type(&infer_consent_expr_type(env, collection));
    let val_ty = env.resolve_type(&infer_consent_expr_type(env, value));
    let can_hold_ref = env.type_can_hold_borrows(&col_ty)
        || (type_has_unknown_slot(&col_ty)
            && (fling_id_after > fling_id_before
                || env.type_can_hold_borrows(&val_ty)
                || expr_may_carry_ref(env, value)));
    if !can_hold_ref {
        return;
    }

    let holders = resolve_receiver_holders(env, collection, &col_ty);
    if holders.is_empty() {
        return;
    }
    attach_closure_captures_to_holders(env, &holders, "<yeet>", value, span, errors);
    let srcs = collect_value_ref_sources(env, value);
    env.attach_flings_and_sources_to_holders(&holders, fling_id_before..fling_id_after, &srcs);
    upgrade_empty_container_type(env, &holders, &val_ty, false);
    if holders.iter().any(|hp| env.is_ref_out_param(hp.root_var())) {
        check_dangling_reference(env, value, span, errors);
    }
}
