//! Method call checking, receiver mutability verification, closure argument checking,
//! and dereference validation.

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{
    check_call_args_with_labels, env::TypeEnv, eval_place_target_mutability, fmt_type,
    infer_closure_like, infer_expr_type, infer_fn_type_call, is_dynamic_type, is_param_type_var,
    is_type_variable, resolve_type_via_aliases, substitute_type_vars, type_err, type_to_name,
    types_compatible_with_aliases, unify_type_vars, CallArgCheckSpec, PlaceMutFailure,
    DYNAMIC_VALUE_TYPE_NAME,
};
use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
    span::Span,
};

pub(crate) struct ClosureArgCtx<'a> {
    pub expected_param_ty: &'a HrType,
    pub callee_type_params: &'a [String],
    pub func_name: &'a str,
    pub arg_index: usize,
}

pub(crate) fn check_closure_arg(
    env: &mut TypeEnv,
    arg: &Expr,
    ctx: &ClosureArgCtx<'_>,
    type_subst: &mut Vec<(String, HrType)>,
    errors: &mut Vec<HrError>,
) {
    let expected_param_ty = ctx.expected_param_ty;
    let callee_type_params = ctx.callee_type_params;
    let func_name = ctx.func_name;
    let arg_index = ctx.arg_index;
    let (expected_pts, expected_ret_ty) = match expected_param_ty {
        HrType::Function(params, ret) => (Some(params.as_slice()), Some(ret.as_ref())),
        _ => (None, None),
    };
    let (inferred_fn, arg_span, kind_label) = match arg {
        Expr::Closure { params, body, span } => (
            infer_closure_like(env, params, Some(body), None, expected_pts, errors),
            *span,
            "closure",
        ),
        Expr::Lambda { params, body, span } => (
            infer_closure_like(env, params, None, Some(body), expected_pts, errors),
            *span,
            "lambda",
        ),
        _ => {
            infer_expr_type(env, arg, errors);
            return;
        }
    };

    let is_tvar = is_param_type_var(env, expected_param_ty, callee_type_params);
    if !matches!(expected_param_ty, HrType::Function(..))
        && !is_dynamic_type(expected_param_ty)
        && !is_tvar
    {
        errors.push(type_err(
            format!(
                "'{func_name}' arg {} expects {}, got {kind_label}. Wrong type! 🎭",
                arg_index + 1,
                fmt_type(expected_param_ty),
            ),
            Some(arg_span),
        ));
        return;
    }

    if is_tvar {
        if let Some(ref fn_ty) = inferred_fn {
            if !unify_type_vars(
                env,
                expected_param_ty,
                fn_ty,
                callee_type_params,
                type_subst,
            ) {
                errors.push(type_err(
                    format!(
                        "'{func_name}' arg {} expects {}, got {kind_label}. Wrong type! 🎭",
                        arg_index + 1,
                        fmt_type(expected_param_ty),
                    ),
                    Some(arg_span),
                ));
            }
        }
        return;
    }

    if let (Some(HrType::Function(actual_params, actual_ret)), Some(exp_pts), Some(ret_ty)) =
        (inferred_fn, expected_pts, expected_ret_ty)
    {
        if actual_params.len() != exp_pts.len() {
            errors.push(type_err(
                format!(
                    "'{func_name}' arg {} {kind_label} takes {} params, expected {}. Wrong arity! 🎭",
                    arg_index + 1,
                    actual_params.len(),
                    exp_pts.len(),
                ),
                Some(arg_span),
            ));
        } else {
            for (p_idx, (exp_p, act_p)) in exp_pts.iter().zip(actual_params.iter()).enumerate() {
                if *act_p != HrType::Void
                    && *exp_p != HrType::Void
                    && !unify_type_vars(env, exp_p, act_p, callee_type_params, type_subst)
                {
                    errors.push(type_err(
                        format!(
                            "'{func_name}' arg {} {kind_label} param {} has type {}, expected {}. Wrong vibe! 🎭",
                            arg_index + 1,
                            p_idx + 1,
                            fmt_type(act_p),
                            fmt_type(exp_p),
                        ),
                        Some(arg_span),
                    ));
                }
            }
        }
        if *ret_ty != HrType::Void
            && !unify_type_vars(env, ret_ty, &actual_ret, callee_type_params, type_subst)
        {
            errors.push(type_err(
                format!(
                    "'{func_name}' arg {} {kind_label} returns {}, expected {}. Wrong vibe! 🎭",
                    arg_index + 1,
                    fmt_type(&actual_ret),
                    fmt_type(ret_ty)
                ),
                Some(arg_span),
            ));
        }
    }
}

/// Infers the type after dereferencing (`*expr`), rejecting concrete non-reference values.
pub(crate) fn infer_deref(
    env: &mut TypeEnv,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let raw = infer_expr_type(env, value, errors)?;
    let resolved = resolve_type_via_aliases(env, &raw);
    match resolved {
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => Some(*inner),
        other if is_type_variable(env, &other) => Some(other),
        other => {
            errors.push(type_err(
                format!(
                    "Cannot dereference non-reference value of type '{}'. Only `&T` and `&jk T` can be dereferenced! 🎯",
                    fmt_type(&other),
                ),
                Some(*span),
            ));
            None
        }
    }
}

/// Returns true if `method` mutates its built-in receiver in place for `base_recv_ty`.
pub(crate) fn is_mutating_builtin_method(base_recv_ty: Option<&HrType>, method: &str) -> bool {
    match base_recv_ty {
        Some(HrType::Str) => false,
        Some(HrType::Array(_)) => matches!(
            method,
            "push" | "pop" | "clear" | "sort" | "reverse" | "insert" | "remove"
        ),
        Some(HrType::HashMap(_, _)) => matches!(method, "insert" | "remove" | "clear"),
        _ => matches!(method, "push" | "pop" | "clear" | "insert" | "remove"),
    }
}

/// Verifies that `receiver` is mutable when calling a `&jk me` or mutating built-in method.
pub(crate) fn check_receiver_mutability(
    env: &mut TypeEnv,
    receiver: &Expr,
    recv_ty: Option<&HrType>,
    method_label: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let resolved_recv = recv_ty.map(|t| resolve_type_via_aliases(env, t));
    if matches!(resolved_recv, Some(HrType::Ref(..))) {
        errors.push(type_err(
            format!(
                "Cannot call mutating method '{method_label}' through fr (immutable) reference — use `&jk` instead 🧊🙅"
            ),
            Some(*span),
        ));
        return;
    }

    match eval_place_target_mutability(env, receiver) {
        Ok((HrType::Ref(..), _, label)) => {
            errors.push(type_err(
                format!(
                    "Cannot call mutating method '{method_label}' through fr (immutable) reference '{label}' — use `&jk` instead 🧊🙅"
                ),
                Some(*span),
            ));
        }
        Ok((HrType::RefMut(..), _, _)) => {}
        Ok((_, true, _)) => {}
        Ok((_, false, label)) if label == "<temporary>" => {}
        Ok((_, false, label)) => {
            errors.push(type_err(
                format!(
                    "'{label}' is fr (immutable) — cannot call mutating method '{method_label}'. Declare it with `jk` or pass `&jk` 🧊🙅"
                ),
                Some(*span),
            ));
        }
        Err(PlaceMutFailure::SharedRef(label)) => {
            errors.push(type_err(
                format!(
                    "Cannot call mutating method '{method_label}' through fr (immutable) reference '{label}' — use `&jk` instead 🧊🙅"
                ),
                Some(*span),
            ));
        }
        Err(PlaceMutFailure::NotReference | PlaceMutFailure::AlreadyReported) => {}
    }
}

fn lookup_user_method_sig(
    env: &TypeEnv,
    type_name: &str,
    method: &str,
) -> Option<(String, super::env::FunctionSig)> {
    let qualified = format!("{type_name}::{method}");
    if let Some(sig) = env.lookup_function(&qualified) {
        return Some((qualified, sig.clone()));
    }
    if let Some((_, short)) = type_name.rsplit_once("::") {
        let short_q = format!("{short}::{method}");
        if let Some(sig) = env.lookup_function(&short_q) {
            return Some((short_q, sig.clone()));
        }
    }
    if let Some(methods) = env.lookup_aura(type_name) {
        if let Some(sig) = methods.iter().find(|m| m.name == method) {
            return Some((format!("{type_name}::{method}"), sig.clone()));
        }
    }
    if let Some(auras) = env.aura_impls_for_type(type_name) {
        for aura_name in auras {
            if let Some(methods) = env.lookup_aura(aura_name) {
                if let Some(sig) = methods.iter().find(|m| m.name == method) {
                    return Some((format!("{type_name}::{method}"), sig.clone()));
                }
            }
        }
    }
    None
}

/// Infers method call result type using user-defined methods and built-in method signatures.
pub(crate) fn infer_method_call(
    env: &mut TypeEnv,
    receiver: &Expr,
    method: &str,
    args: &[Expr],
    labels: &[Option<String>],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let recv_ty = infer_expr_type(env, receiver, errors);
    let base_rty = recv_ty.as_ref().map(|rty| {
        let mut cur = resolve_type_via_aliases(env, rty);
        while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = cur {
            cur = resolve_type_via_aliases(env, &inner);
        }
        cur
    });

    if let Some(ref rty) = recv_ty {
        let raw_type_name = type_to_name(rty);
        let resolved_type_name = base_rty
            .as_ref()
            .map(type_to_name)
            .unwrap_or_else(|| raw_type_name.clone());

        let found_method = lookup_user_method_sig(env, &raw_type_name, method).or_else(|| {
            if resolved_type_name != raw_type_name {
                lookup_user_method_sig(env, &resolved_type_name, method)
            } else {
                None
            }
        });

        if let Some((qualified, sig)) = found_method {
            let has_self = sig.params.first().is_some_and(|(pname, pty, _, _)| {
                pname == crate::middle::PARAM_SELF
                    || pname == crate::lexer::token::KW_ME
                    || *pty == HrType::SelfType
                    || matches!(pty, HrType::Ref(inner, _) | HrType::RefMut(inner, _) if **inner == HrType::SelfType)
            });
            let requires_mut_self = has_self
                && sig
                    .params
                    .first()
                    .is_some_and(|(_, pty, _, _)| matches!(pty, HrType::RefMut(..)));
            if requires_mut_self {
                check_receiver_mutability(env, receiver, Some(rty), &qualified, span, errors);
            }

            let method_params = if has_self {
                &sig.params[1..]
            } else {
                &sig.params[..]
            };
            let min_args = method_params
                .iter()
                .filter(|(_, _, _, has_default)| !*has_default)
                .count();
            let max_args = method_params.len();
            if args.len() < min_args || args.len() > max_args {
                let expected_str = if min_args == max_args {
                    format!("{max_args}")
                } else {
                    format!("between {min_args} and {max_args}")
                };
                errors.push(type_err(
                    format!(
                        "'{qualified}' wants {expected_str} args, got {}. Read the room! 🧐",
                        args.len()
                    ),
                    Some(*span),
                ));
            }

            let resolved_base = base_rty.clone().unwrap_or_else(|| rty.clone());
            let mut type_subst: Vec<(String, HrType)> = match &resolved_base {
                HrType::Generic(gname, gargs) => env
                    .lookup_struct_type_params(gname)
                    .map_or_else(Vec::new, |tps| {
                        tps.iter().cloned().zip(gargs.iter().cloned()).collect()
                    }),
                _ => Vec::new(),
            };
            let mut callee_tps = sig.type_params.clone();
            if let HrType::Generic(gname, _) | HrType::Named(gname) = &resolved_base {
                if let Some(struct_tps) = env.lookup_struct_type_params(gname) {
                    for tp in struct_tps {
                        if !callee_tps.contains(tp) {
                            callee_tps.push(tp.clone());
                        }
                    }
                }
            }

            check_call_args_with_labels(
                env,
                &CallArgCheckSpec {
                    func_name: &qualified,
                    params: method_params,
                    type_params: &callee_tps,
                    args,
                    labels,
                    is_variadic: false,
                    span,
                },
                &mut type_subst,
                errors,
            );
            if sig.return_type == HrType::SelfType {
                return Some(resolved_base);
            }
            return Some(substitute_type_vars(&sig.return_type, &type_subst));
        }

        // Check if calling a function-typed field on a struct (`obj's callback arg //`).
        if let Some(fields) = env.lookup_struct(&resolved_type_name).cloned() {
            if let Some((_, field_ty)) = fields.iter().find(|(n, _)| n == method) {
                let resolved_fty = resolve_type_via_aliases(env, field_ty);
                if let HrType::Function(param_types, ret_ty) = resolved_fty {
                    return infer_fn_type_call(
                        env,
                        &format!("{resolved_type_name}::{method}"),
                        &param_types,
                        *ret_ty,
                        args,
                        span,
                        errors,
                    );
                }
            }
        }

        // Reject unknown methods on concrete user `drip` structs / `mood` enums.
        let is_user_nominal = matches!(
            &base_rty,
            Some(HrType::Named(n) | HrType::Generic(n, _))
                if env.lookup_struct(n).is_some() || env.lookup_enum(n).is_some()
        );
        if is_user_nominal
            && !matches!(
                method,
                "to_string" | "to_gossip" | "to_gossip_pretty" | "to_policy"
            )
        {
            for a in args {
                infer_expr_type(env, a, errors);
            }
            errors.push(type_err(
                format!(
                    "No method '{method}' found on type '{resolved_type_name}'. Check your `lock_in` impls! 🔍"
                ),
                Some(*span),
            ));
            return None;
        }
    }

    if is_mutating_builtin_method(base_rty.as_ref(), method) {
        check_receiver_mutability(env, receiver, recv_ty.as_ref(), method, span, errors);
    }

    let arg_tys: Vec<Option<HrType>> = args
        .iter()
        .map(|a| infer_expr_type(env, a, errors))
        .collect();

    if let Some(HrType::HashMap(ref k, ref v)) = base_rty {
        let rk = resolve_type_via_aliases(env, k);
        let rv = resolve_type_via_aliases(env, v);
        if method == "insert" {
            if let (Some(Some(kt)), Some(Some(vt))) = (arg_tys.first(), arg_tys.get(1)) {
                if rk == HrType::Void && rv == HrType::Void {
                    if let Expr::Ident { name, .. } = receiver {
                        let rkt = Box::new(resolve_type_via_aliases(env, kt));
                        let rvt = Box::new(resolve_type_via_aliases(env, vt));
                        env.refine_var_type(name, &HrType::HashMap(rkt, rvt));
                    }
                } else {
                    if rk != HrType::Void && !types_compatible_with_aliases(env, &rk, kt) {
                        errors.push(type_err(
                            format!(
                                "HashMap 'insert' key expects {}, got {}. 🗺️",
                                fmt_type(&rk),
                                fmt_type(kt)
                            ),
                            Some(*span),
                        ));
                    }
                    if rv != HrType::Void && !types_compatible_with_aliases(env, &rv, vt) {
                        errors.push(type_err(
                            format!(
                                "HashMap 'insert' value expects {}, got {}. 🗺️",
                                fmt_type(&rv),
                                fmt_type(vt)
                            ),
                            Some(*span),
                        ));
                    }
                }
            }
        } else if matches!(method, "get" | "remove" | "contains") {
            if let Some(Some(kt)) = arg_tys.first() {
                if rk != HrType::Void && !types_compatible_with_aliases(env, &rk, kt) {
                    errors.push(type_err(
                        format!(
                            "HashMap '{method}' key expects {}, got {}. 🗺️",
                            fmt_type(&rk),
                            fmt_type(kt)
                        ),
                        Some(*span),
                    ));
                }
            }
        }
    }

    if method == "map" {
        if let Some(Some(HrType::Function(_, ret_ty))) = arg_tys.first() {
            if **ret_ty != HrType::Void {
                return Some(HrType::Array(ret_ty.clone()));
            }
        }
    }
    infer_builtin_method_type(&recv_ty, method)
}

/// Returns the inferred type for known built-in methods, or None for unknown.
pub(crate) fn infer_builtin_method_type(recv_ty: &Option<HrType>, method: &str) -> Option<HrType> {
    let deref_recv_ty: Option<HrType> = recv_ty.as_ref().map(|mut t| {
        while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = t {
            t = inner.as_ref();
        }
        t.clone()
    });
    match method {
        "len" | "index_of" | "char_code_at" => Some(HrType::Int),
        "contains" | "starts_with" | "ends_with" | "is_empty" => Some(HrType::Bool),
        "to_upper" | "to_lower" | "trim" | "trim_start" | "trim_end" | "slice" | "repeat"
        | "pad_start" | "pad_end" => Some(HrType::Str),
        "join" => Some(HrType::Str),
        "split" => Some(HrType::Array(Box::new(HrType::Str))),
        "replace" => Some(HrType::Str),
        "insert" | "remove" | "clear" | "push" => Some(HrType::Void),
        "pop" => match &deref_recv_ty {
            Some(HrType::Array(elem)) => Some(HrType::Option(elem.clone())),
            _ => Some(HrType::Void),
        },
        "get" => match &deref_recv_ty {
            Some(HrType::HashMap(_, v)) => Some(HrType::Option(v.clone())),
            Some(HrType::Generic(name, args))
                if name == DYNAMIC_VALUE_TYPE_NAME && args.is_empty() =>
            {
                Some(HrType::Option(Box::new(HrType::Generic(
                    DYNAMIC_VALUE_TYPE_NAME.to_string(),
                    vec![],
                ))))
            }
            _ => Some(HrType::Void),
        },
        "keys" => match &deref_recv_ty {
            Some(HrType::HashMap(k, _)) if **k != HrType::Void => Some(HrType::Array(k.clone())),
            _ => Some(HrType::Array(Box::new(HrType::Str))),
        },
        "values" => match &deref_recv_ty {
            Some(HrType::HashMap(_, v)) => Some(HrType::Array(v.clone())),
            _ => Some(HrType::Array(Box::new(HrType::Str))),
        },
        "reverse" | "sort" | "map" | "filter" => deref_recv_ty.or(Some(HrType::Void)),
        "to_string" | "flex" | "flex_raw" | "peek_at" | "to_gossip" | "to_gossip_pretty"
        | "to_policy" => Some(HrType::Str),
        "blank" | "blank_full" => Some(HrType::Int),
        "put_on" | "dump" | "send" => Some(HrType::Void),
        "recv" => Some(HrType::Generic(DYNAMIC_VALUE_TYPE_NAME.to_string(), vec![])),
        "try_recv" => Some(HrType::Option(Box::new(HrType::Generic(
            DYNAMIC_VALUE_TYPE_NAME.to_string(),
            vec![],
        )))),
        "chars" | "bytes" => Some(HrType::Array(Box::new(HrType::Str))),
        "parse" => Some(HrType::Int),
        _ => None,
    }
}
