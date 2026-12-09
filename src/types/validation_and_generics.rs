//! Type annotation validation, generic type-parameter unification/substitution,
//! closure inference, and explicit cast (`~~~>`) type checking.

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    check_stmt,
    env::{TypeEnv, VarInfo},
    extract_module_prefix, find_nested_return_type, fmt_type, infer_block_type, infer_expr_type,
    is_same_or_child_module, resolve_type_via_aliases, type_err, types_compatible,
    types_compatible_with_aliases, types_equal_invariant, types_equal_invariant_with_aliases,
    DYNAMIC_VALUE_TYPE_NAME,
};
use crate::{
    ast::{types::HrType, Expr, Param, Stmt},
    error::HrError,
    rustc_hash::FxHashSet,
    span::Span,
};

/// Built-in type names recognized in annotations without a user `drip`/`mood`/`aka` declaration.
pub(crate) const BUILTIN_NAMED_TYPES: &[&str] = &[
    "Option",
    "Result",
    "HashMap",
    "Array",
    "Task",
    "Mutex",
    "Condvar",
    "Channel",
    "Sender",
    "Receiver",
    "Template",
    "TemplateContext",
];

/// Returns true if `name` is a built-in compiler/stdlib type name.
#[inline]
pub(crate) fn is_builtin_type_name(name: &str) -> bool {
    BUILTIN_NAMED_TYPES.contains(&name)
}

/// Returns true if `ty` is the internal dynamic runtime value sentinel (`<dynamic>`).
#[inline]
pub(crate) fn is_dynamic_type(ty: &HrType) -> bool {
    matches!(
        ty,
        HrType::Generic(name, args) if name == DYNAMIC_VALUE_TYPE_NAME && args.is_empty()
    )
}

/// Returns true if `ty` directly or transitively contains any `&T` or `&jk T` reference.
pub(crate) fn type_contains_reference(env: &TypeEnv, ty: &HrType) -> bool {
    fn visit(env: &TypeEnv, ty: &HrType, seen: &mut FxHashSet<String>) -> bool {
        let resolved = resolve_type_via_aliases(env, ty);
        match &resolved {
            HrType::Ref(..) | HrType::RefMut(..) => true,
            HrType::Array(inner) | HrType::Option(inner) => visit(env, inner, seen),
            HrType::Result(a, b) | HrType::HashMap(a, b) => {
                visit(env, a, seen) || visit(env, b, seen)
            }
            HrType::Tuple(elems) => elems.iter().any(|e| visit(env, e, seen)),
            HrType::Function(params, ret) => {
                params.iter().any(|p| visit(env, p, seen)) || visit(env, ret, seen)
            }
            HrType::Named(name) => {
                if !seen.insert(name.clone()) {
                    return false;
                }
                if let Some(fields) = env.lookup_struct(name) {
                    return fields.iter().any(|(_, ft)| visit(env, ft, seen));
                }
                if let Some(variants) = env.lookup_enum(name) {
                    return variants
                        .iter()
                        .any(|(_, pts)| pts.iter().any(|pt| visit(env, pt, seen)));
                }
                false
            }
            HrType::Generic(name, args) => {
                if args.iter().any(|a| visit(env, a, seen)) {
                    return true;
                }
                if !seen.insert(name.clone()) {
                    return false;
                }
                if let Some(fields) = env.lookup_struct(name) {
                    return fields.iter().any(|(_, ft)| visit(env, ft, seen));
                }
                if let Some(variants) = env.lookup_enum(name) {
                    return variants
                        .iter()
                        .any(|(_, pts)| pts.iter().any(|pt| visit(env, pt, seen)));
                }
                false
            }
            _ => false,
        }
    }
    let mut seen = FxHashSet::default();
    visit(env, ty, &mut seen)
}

/// Allows coercion involving an internal stdlib/embedder `<dynamic>` runtime value
/// (e.g. `pipeline::recv`, `filing::from_gossip`, `hr-embed` host bridge fns) strictly
/// with non-reference value types; user source code cannot spell `<dynamic>`.
pub(crate) fn is_dynamic_coercible_to(env: &TypeEnv, expected: &HrType, actual: &HrType) -> bool {
    if is_dynamic_type(actual) {
        return !type_contains_reference(env, expected);
    }
    if is_dynamic_type(expected) {
        return !type_contains_reference(env, actual);
    }
    match (expected, actual) {
        (HrType::Option(e), HrType::Option(a)) | (HrType::Array(e), HrType::Array(a)) => {
            is_dynamic_coercible_to(env, e, a)
        }
        (HrType::Result(eo, ee), HrType::Result(ao, ae))
        | (HrType::HashMap(eo, ee), HrType::HashMap(ao, ae)) => {
            (types_compatible_with_aliases(env, eo, ao) || is_dynamic_coercible_to(env, eo, ao))
                && (types_compatible_with_aliases(env, ee, ae)
                    || is_dynamic_coercible_to(env, ee, ae))
                && (is_dynamic_coercible_to(env, eo, ao) || is_dynamic_coercible_to(env, ee, ae))
        }
        _ => false,
    }
}

/// Returns true if `ty` is a known valid type in `env` (without emitting diagnostics).
pub(crate) fn is_known_type(env: &TypeEnv, ty: &HrType) -> bool {
    match ty {
        HrType::Int
        | HrType::SizedInt(_)
        | HrType::Float
        | HrType::Bool
        | HrType::Str
        | HrType::Char
        | HrType::Void => true,
        HrType::SelfType => env.self_type().is_some(),
        HrType::Named(name) => {
            (name == "Self" && env.self_type().is_some())
                || is_builtin_type_name(name)
                || env.is_active_type_param(name)
                || env.lookup_struct(name).is_some()
                || env.lookup_enum(name).is_some()
                || env.lookup_aura(name).is_some()
                || env.resolve_type_alias(name).is_some()
        }
        HrType::Array(inner)
        | HrType::Option(inner)
        | HrType::Ref(inner, _)
        | HrType::RefMut(inner, _) => is_known_type(env, inner),
        HrType::Result(a, b) | HrType::HashMap(a, b) => {
            is_known_type(env, a) && is_known_type(env, b)
        }
        HrType::Tuple(elems) => elems.iter().all(|e| is_known_type(env, e)),
        HrType::Function(params, ret) => {
            params.iter().all(|p| is_known_type(env, p)) && is_known_type(env, ret)
        }
        HrType::Generic(name, args) => {
            if is_dynamic_type(ty) {
                return true;
            }
            if args.is_empty() {
                return false;
            }
            let known_head = is_builtin_type_name(name)
                || env.is_active_type_param(name)
                || env.lookup_struct(name).is_some()
                || env.lookup_enum(name).is_some()
                || env.lookup_aura(name).is_some()
                || env.resolve_type_alias(name).is_some();
            known_head && args.iter().all(|a| is_known_type(env, a))
        }
    }
}

/// Checks whether accessing a named struct `name` violates module `out` privacy.
pub(crate) fn check_struct_visibility_access(
    env: &TypeEnv,
    name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> bool {
    let canonical = if !name.contains("::") {
        if let Some(cur_mod) = env.current_module() {
            let scoped = format!("{cur_mod}::{name}");
            if env.is_struct_public(&scoped).is_some() {
                scoped
            } else {
                name.to_string()
            }
        } else {
            name.to_string()
        }
    } else {
        name.to_string()
    };

    if let Some(false) = env.is_struct_public(&canonical) {
        let defining_module = extract_module_prefix(&canonical);
        if !is_same_or_child_module(env.current_module(), defining_module.as_deref()) {
            errors.push(type_err(
                format!("💥 Struct '{name}' is private. You don't have clearance to use it! 🔒"),
                Some(*span),
            ));
            return false;
        }
    }
    true
}

/// Validates that a type annotation references only known, in-scope, and visible types.
/// Returns `true` if the type is valid.
pub(crate) fn validate_type_annotation(
    env: &TypeEnv,
    ty: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> bool {
    match ty {
        HrType::Int
        | HrType::SizedInt(_)
        | HrType::Float
        | HrType::Bool
        | HrType::Str
        | HrType::Char
        | HrType::Void => true,
        HrType::SelfType => {
            if env.self_type().is_some() {
                true
            } else {
                errors.push(type_err(
                    "`me` type can only be used inside `aura` or `lock_in` blocks! 👤".to_string(),
                    Some(*span),
                ));
                false
            }
        }
        HrType::Named(name) => {
            if (name == "Self" && env.self_type().is_some())
                || is_builtin_type_name(name)
                || env.is_active_type_param(name)
                || env.resolve_type_alias(name).is_some()
                || env.lookup_aura(name).is_some()
                || env.lookup_enum(name).is_some()
            {
                if env.lookup_struct(name).is_some() {
                    return check_struct_visibility_access(env, name, span, errors);
                }
                return true;
            }
            if env.lookup_struct(name).is_some() {
                return check_struct_visibility_access(env, name, span, errors);
            }
            errors.push(type_err(
                format!(
                    "Unknown type '{name}'. Declare it with `drip`, `mood`, `aura`, `aka`, or a generic `[T]` parameter! 🔍"
                ),
                Some(*span),
            ));
            false
        }
        HrType::Generic(name, args) => {
            if is_dynamic_type(ty) {
                return true;
            }
            if args.is_empty() {
                errors.push(type_err(
                    format!("Generic type '{name}[]' requires at least one type argument! 🔍"),
                    Some(*span),
                ));
                return false;
            }
            let head_ok = if is_builtin_type_name(name)
                || env.is_active_type_param(name)
                || env.resolve_type_alias(name).is_some()
                || env.lookup_aura(name).is_some()
                || env.lookup_enum(name).is_some()
            {
                if env.lookup_struct(name).is_some() {
                    check_struct_visibility_access(env, name, span, errors)
                } else {
                    true
                }
            } else if env.lookup_struct(name).is_some() {
                check_struct_visibility_access(env, name, span, errors)
            } else {
                errors.push(type_err(
                    format!(
                        "Unknown generic type '{name}'. Declare it with `drip`, `mood`, `aura`, or `aka`! 🔍"
                    ),
                    Some(*span),
                ));
                false
            };
            let mut all_ok = head_ok;
            for arg in args {
                if !validate_type_annotation(env, arg, span, errors) {
                    all_ok = false;
                }
            }
            all_ok
        }
        HrType::Array(inner)
        | HrType::Option(inner)
        | HrType::Ref(inner, _)
        | HrType::RefMut(inner, _) => validate_type_annotation(env, inner, span, errors),
        HrType::Result(a, b) | HrType::HashMap(a, b) => {
            let ok_a = validate_type_annotation(env, a, span, errors);
            let ok_b = validate_type_annotation(env, b, span, errors);
            ok_a && ok_b
        }
        HrType::Tuple(elems) => {
            let mut all_ok = true;
            for elem in elems {
                if !validate_type_annotation(env, elem, span, errors) {
                    all_ok = false;
                }
            }
            all_ok
        }
        HrType::Function(params, ret) => {
            let mut all_ok = true;
            for p in params {
                if !validate_type_annotation(env, p, span, errors) {
                    all_ok = false;
                }
            }
            if !validate_type_annotation(env, ret, span, errors) {
                all_ok = false;
            }
            all_ok
        }
    }
}

/// Checks an explicit cast expression (`value ~~~> target_type`).
pub(crate) fn infer_cast(
    env: &mut TypeEnv,
    value: &Expr,
    target_type: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let target_valid = validate_type_annotation(env, target_type, span, errors);
    let resolved_target = resolve_type_via_aliases(env, target_type);
    if !target_valid {
        let _src_unused = infer_expr_type(env, value, errors);
        return Some(resolved_target);
    }

    // Explicit generic struct literal instantiation: `Box[u32] {| val: 42 |}`
    if let (
        Expr::StructLit {
            name: sname,
            fields,
            ..
        },
        HrType::Generic(gname, gargs),
    ) = (value, &resolved_target)
    {
        if sname == gname {
            if let Some(expected_fields) = env.lookup_struct(sname).cloned() {
                let tparams = env
                    .lookup_struct_type_params(sname)
                    .cloned()
                    .unwrap_or_else(Vec::new);
                let subst: Vec<(String, HrType)> =
                    tparams.into_iter().zip(gargs.iter().cloned()).collect();
                for (fname, fexpr) in fields {
                    let fty_opt = infer_expr_type(env, fexpr, errors);
                    if let (Some(fty), Some((_, raw_expected))) =
                        (fty_opt, expected_fields.iter().find(|(n, _)| n == fname))
                    {
                        let inst_expected = super::substitute_type_vars(raw_expected, &subst);
                        if let Err(false) = super::ops_check::check_expr_assignable_to(
                            env,
                            &inst_expected,
                            fexpr,
                            &fty,
                            span,
                            errors,
                        ) {
                            errors.push(type_err(
                                format!(
                                    "Struct '{sname}' field '{fname}' expects {}, got {}. 🏗️",
                                    fmt_type(&inst_expected),
                                    fmt_type(&fty)
                                ),
                                Some(*span),
                            ));
                        }
                    }
                }
                return Some(resolved_target);
            }
        }
    }

    let src_ty = infer_expr_type(env, value, errors);

    match &resolved_target {
        HrType::Ref(tgt_inner, _) | HrType::RefMut(tgt_inner, _) => {
            let target_is_mut = matches!(resolved_target, HrType::RefMut(_, _));
            let src_allowed = match src_ty.as_ref() {
                Some(st) => match resolve_type_via_aliases(env, st) {
                    HrType::RefMut(src_inner, _) => {
                        if target_is_mut {
                            types_equal_invariant_with_aliases(env, &src_inner, tgt_inner)
                        } else {
                            types_compatible_with_aliases(env, &src_inner, tgt_inner)
                        }
                    }
                    HrType::Ref(src_inner, _) => {
                        !target_is_mut && types_compatible_with_aliases(env, &src_inner, tgt_inner)
                    }
                    _ => false,
                },
                None => false,
            };
            if !src_allowed {
                errors.push(type_err(
                    format!(
                        "Cannot cast to reference type '{}' with `~~~>` 🔒",
                        fmt_type(&resolved_target),
                    ),
                    Some(*span),
                ));
            }
            return Some(resolved_target);
        }
        _ => {}
    }

    if let Some(ref st) = src_ty {
        let resolved_src = resolve_type_via_aliases(env, st);
        let src_is_tvar = is_type_variable(env, &resolved_src);
        let tgt_is_tvar = is_type_variable(env, &resolved_target);
        if src_is_tvar || tgt_is_tvar {
            if resolved_src != resolved_target {
                errors.push(type_err(
                    format!(
                        "Cannot cast unconstrained generic type parameter '{}' to '{}' with `~~~>` 🎯",
                        fmt_type(&resolved_src),
                        fmt_type(&resolved_target),
                    ),
                    Some(*span),
                ));
            }
            return Some(resolved_target);
        }
        let is_scalar_src = matches!(
            resolved_src,
            HrType::Int
                | HrType::SizedInt(_)
                | HrType::Float
                | HrType::Bool
                | HrType::Char
                | HrType::Str
        );
        let is_scalar_tgt = matches!(
            resolved_target,
            HrType::Int | HrType::SizedInt(_) | HrType::Float | HrType::Bool | HrType::Char
        );
        let allowed = resolved_target == HrType::Str
            || (is_scalar_src && is_scalar_tgt)
            || is_dynamic_type(&resolved_src)
            || types_compatible_with_aliases(env, &resolved_src, &resolved_target);
        if !allowed {
            errors.push(type_err(
                format!(
                    "Cannot cast from '{}' to '{}' with `~~~>` 🎯",
                    fmt_type(&resolved_src),
                    fmt_type(&resolved_target),
                ),
                Some(*span),
            ));
        }
    }

    Some(resolved_target)
}

pub(crate) fn is_closure_expr(expr: &Expr) -> bool {
    matches!(expr, Expr::Closure { .. } | Expr::Lambda { .. })
}

/// Returns true ONLY if `ty` is an in-scope declared generic type parameter.
pub(crate) fn is_type_variable(env: &TypeEnv, ty: &HrType) -> bool {
    matches!(ty, HrType::Named(name) if env.is_active_type_param(name))
}

/// Returns true if `ty` is a declared type parameter of the callee or the enclosing scope.
pub(crate) fn is_param_type_var(env: &TypeEnv, ty: &HrType, callee_type_params: &[String]) -> bool {
    matches!(
        ty,
        HrType::Named(name)
            if callee_type_params.iter().any(|tp| tp == name) || env.is_active_type_param(name)
    )
}

pub(crate) fn unify_type_vars(
    env: &TypeEnv,
    pattern_ty: &HrType,
    concrete_ty: &HrType,
    callee_type_params: &[String],
    subst: &mut Vec<(String, HrType)>,
) -> bool {
    unify_type_vars_inner(
        env,
        pattern_ty,
        concrete_ty,
        callee_type_params,
        subst,
        false,
    )
}

fn unify_type_vars_inner(
    env: &TypeEnv,
    pattern_ty: &HrType,
    concrete_ty: &HrType,
    callee_type_params: &[String],
    subst: &mut Vec<(String, HrType)>,
    invariant: bool,
) -> bool {
    if is_param_type_var(env, pattern_ty, callee_type_params) {
        if let HrType::Named(ref tv_name) = pattern_ty {
            return if let Some((_, existing)) = subst.iter_mut().find(|(n, _)| n == tv_name) {
                if *existing == HrType::Void && *concrete_ty != HrType::Void {
                    *existing = concrete_ty.clone();
                    true
                } else {
                    *concrete_ty == HrType::Void
                        || if invariant {
                            types_equal_invariant(existing, concrete_ty)
                        } else {
                            types_compatible(existing, concrete_ty)
                        }
                }
            } else {
                subst.push((tv_name.clone(), concrete_ty.clone()));
                true
            };
        }
    }
    if let HrType::Named(aura_name) = pattern_ty {
        if env.lookup_aura(aura_name).is_some()
            && env.has_aura_impl(&super::type_to_name(concrete_ty), aura_name)
        {
            return true;
        }
    }
    match (pattern_ty, concrete_ty) {
        (HrType::Option(a), HrType::Option(b)) | (HrType::Array(a), HrType::Array(b)) => {
            unify_type_vars_inner(env, a, b, callee_type_params, subst, invariant)
        }
        (HrType::Generic(g, a1), HrType::Option(b)) if g == "Option" && a1.len() == 1 => {
            unify_type_vars_inner(env, &a1[0], b, callee_type_params, subst, invariant)
        }
        (HrType::Generic(g, a1), HrType::Array(b)) if g == "Array" && a1.len() == 1 => {
            unify_type_vars_inner(env, &a1[0], b, callee_type_params, subst, invariant)
        }
        (HrType::Result(ok1, e1), HrType::Result(ok2, e2)) => {
            unify_type_vars_inner(env, ok1, ok2, callee_type_params, subst, invariant)
                && unify_type_vars_inner(env, e1, e2, callee_type_params, subst, invariant)
        }
        (HrType::Generic(g, a1), HrType::Result(ok2, e2)) if g == "Result" && a1.len() == 2 => {
            unify_type_vars_inner(env, &a1[0], ok2, callee_type_params, subst, invariant)
                && unify_type_vars_inner(env, &a1[1], e2, callee_type_params, subst, invariant)
        }
        (HrType::Generic(g, a1), HrType::HashMap(k2, v2)) if g == "HashMap" && a1.len() == 2 => {
            unify_type_vars_inner(env, &a1[0], k2, callee_type_params, subst, invariant)
                && unify_type_vars_inner(env, &a1[1], v2, callee_type_params, subst, invariant)
        }
        (HrType::Generic(g1, a1), HrType::Generic(g2, a2)) if g1 == g2 => {
            a1.len() == a2.len()
                && a1.iter().zip(a2.iter()).all(|(p, c)| {
                    unify_type_vars_inner(env, p, c, callee_type_params, subst, invariant)
                })
        }
        (HrType::Ref(a, _), HrType::Ref(b, _)) => {
            unify_type_vars_inner(env, a, b, callee_type_params, subst, invariant)
        }
        (HrType::RefMut(a, _), HrType::RefMut(b, _)) => {
            unify_type_vars_inner(env, a, b, callee_type_params, subst, true)
        }
        (HrType::Ref(a, _), HrType::RefMut(b, _)) if !invariant => {
            unify_type_vars_inner(env, a, b, callee_type_params, subst, false)
        }
        (HrType::Function(pa, ra), HrType::Function(pb, rb)) => {
            pa.len() == pb.len()
                && pa.iter().zip(pb.iter()).all(|(p, c)| {
                    unify_type_vars_inner(env, p, c, callee_type_params, subst, invariant)
                })
                && unify_type_vars_inner(env, ra, rb, callee_type_params, subst, invariant)
        }
        _ if invariant => types_equal_invariant(pattern_ty, concrete_ty),
        _ => types_compatible(pattern_ty, concrete_ty),
    }
}

fn infer_closure_body_ret(
    env: &mut TypeEnv,
    body_expr: Option<&Expr>,
    body_stmts: Option<&[Stmt]>,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let stmts = match (body_expr, body_stmts) {
        (
            Some(Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            }),
            _,
        ) if else_body.is_empty()
            && matches!(condition.as_ref(), Expr::BoolLit { value: true, .. }) =>
        {
            then_body.as_slice()
        }
        (Some(expr), _) => return infer_expr_type(env, expr, errors),
        (None, Some(stmts)) => stmts,
        (None, None) => return None,
    };
    let (last, prefix) = stmts.split_last()?;
    for stmt in prefix {
        check_stmt(env, stmt, errors);
    }
    let tail_ty = infer_block_type(env, core::slice::from_ref(last), errors);
    find_nested_return_type(env, stmts).or(tail_ty)
}

/// Type-checks a closure or lambda body in a child scope and infers `HrType::Function`.
pub(crate) fn infer_closure_like(
    env: &mut TypeEnv,
    params: &[Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[Stmt]>,
    expected_param_types: Option<&[HrType]>,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    env.push_scope();
    let mut param_types = Vec::with_capacity(params.len());
    for (i, p) in params.iter().enumerate() {
        let raw_ty = if p.ty == HrType::Void {
            HrType::or_void(expected_param_types.and_then(|pts| pts.get(i)).cloned())
        } else {
            validate_type_annotation(env, &p.ty, &p.span, errors);
            p.ty.clone()
        };
        let resolved_pty = resolve_type_via_aliases(env, &raw_ty);
        if let Some(ref def_expr) = p.default_value {
            if let Some(def_ty) = infer_expr_type(env, def_expr, errors) {
                if resolved_pty != HrType::Void
                    && !types_compatible_with_aliases(env, &resolved_pty, &def_ty)
                {
                    errors.push(type_err(
                        format!(
                            "Default value for closure parameter '{}' expected {}, got {}. 🎯",
                            p.name,
                            fmt_type(&resolved_pty),
                            fmt_type(&def_ty)
                        ),
                        Some(p.span),
                    ));
                }
            }
        }
        env.define_var(
            &p.name,
            VarInfo {
                ty: resolved_pty.clone(),
                is_mutable: p.is_mutable,
                line: p.span.line,
            },
        );
        param_types.push(resolved_pty);
    }

    let prev_ret = env.return_type().cloned();
    env.set_return_type(None);
    let ret_ty = HrType::or_void(infer_closure_body_ret(env, body_expr, body_stmts, errors));
    env.set_return_type(prev_ret);
    env.pop_scope();
    Some(HrType::Function(param_types, Box::new(ret_ty)))
}

pub(crate) fn substitute_type_vars(ty: &HrType, subst: &[(String, HrType)]) -> HrType {
    if subst.is_empty() {
        return ty.clone();
    }
    match ty {
        HrType::Named(name) => subst
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, c)| c.clone())
            .unwrap_or_else(|| ty.clone()),
        HrType::Array(i) => HrType::Array(Box::new(substitute_type_vars(i, subst))),
        HrType::Option(i) => HrType::Option(Box::new(substitute_type_vars(i, subst))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(substitute_type_vars(ok, subst)),
            Box::new(substitute_type_vars(err, subst)),
        ),
        HrType::Tuple(ts) => {
            HrType::Tuple(ts.iter().map(|t| substitute_type_vars(t, subst)).collect())
        }
        HrType::Ref(i, lt) => HrType::Ref(Box::new(substitute_type_vars(i, subst)), lt.clone()),
        HrType::RefMut(i, lt) => {
            HrType::RefMut(Box::new(substitute_type_vars(i, subst)), lt.clone())
        }
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(substitute_type_vars(k, subst)),
            Box::new(substitute_type_vars(v, subst)),
        ),
        HrType::Generic(n, ps) => HrType::Generic(
            n.clone(),
            ps.iter().map(|t| substitute_type_vars(t, subst)).collect(),
        ),
        HrType::Function(ps, r) => HrType::Function(
            ps.iter().map(|t| substitute_type_vars(t, subst)).collect(),
            Box::new(substitute_type_vars(r, subst)),
        ),
        _ => ty.clone(),
    }
}
