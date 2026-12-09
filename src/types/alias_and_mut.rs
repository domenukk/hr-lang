//! Cycle-safe type alias resolution, `Void`-wildcard type refinement, and place mutability helpers.

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    env::{FunctionSig, TypeEnv},
    fmt_type, fn_decl_to_sig_with_env, infer_expr_type, substitute_type_vars, type_err,
    type_to_name, types_compatible, types_compatible_with_aliases,
};
use crate::{
    ast::{types::HrType, Expr, FunctionDecl},
    error::HrError,
    rustc_hash::FxHashSet,
    span::Span,
};

#[inline]
fn type_needs_alias_walk(env: &TypeEnv, ty: &HrType) -> bool {
    match ty {
        HrType::SelfType => env.self_type().is_some(),
        HrType::Named(name) => {
            !env.has_no_aliases_or_self() && env.resolve_type_alias(name).is_some()
        }
        HrType::Generic(name, args) => {
            matches!(name.as_str(), "HashMap" | "Option" | "Result")
                || args.iter().any(|a| type_needs_alias_walk(env, a))
        }
        HrType::Array(inner)
        | HrType::Option(inner)
        | HrType::Ref(inner, _)
        | HrType::RefMut(inner, _) => type_needs_alias_walk(env, inner),
        HrType::Result(a, b) | HrType::HashMap(a, b) => {
            type_needs_alias_walk(env, a) || type_needs_alias_walk(env, b)
        }
        HrType::Tuple(elems) => elems.iter().any(|e| type_needs_alias_walk(env, e)),
        HrType::Function(params, ret) => {
            params.iter().any(|p| type_needs_alias_walk(env, p)) || type_needs_alias_walk(env, ret)
        }
        _ => false,
    }
}

/// Resolves a type through alias chains without overflowing on cyclic `aka` aliases.
#[inline]
pub fn resolve_type_via_aliases(env: &TypeEnv, ty: &HrType) -> HrType {
    if !type_needs_alias_walk(env, ty) {
        return ty.clone();
    }
    let mut visited = FxHashSet::default();
    resolve_type_via_aliases_checked(env, ty, &mut visited)
        .unwrap_or_else(|_cycle_alias| ty.clone())
}

/// Resolves `ty` through `TypeEnv` aliases, returning `Err(cycle_alias)` if a cycle is encountered.
pub fn resolve_type_via_aliases_checked(
    env: &TypeEnv,
    ty: &HrType,
    visited: &mut FxHashSet<String>,
) -> Result<HrType, String> {
    match ty {
        HrType::SelfType => Ok(env.self_type().cloned().unwrap_or_else(|| ty.clone())),
        HrType::Named(name) => {
            let Some(target) = env.resolve_type_alias(name) else {
                return Ok(ty.clone());
            };
            if !visited.insert(name.clone()) {
                return Err(name.clone());
            }
            let res = resolve_type_via_aliases_checked(env, target, visited);
            visited.remove(name);
            res
        }
        HrType::Generic(name, args) => {
            let mut resolved_args = Vec::with_capacity(args.len());
            for arg in args {
                resolved_args.push(resolve_type_via_aliases_checked(env, arg, visited)?);
            }
            Ok(match name.as_str() {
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
                _ => HrType::Generic(name.clone(), resolved_args),
            })
        }
        HrType::Array(inner) => Ok(HrType::Array(Box::new(resolve_type_via_aliases_checked(
            env, inner, visited,
        )?))),
        HrType::Option(inner) => Ok(HrType::Option(Box::new(resolve_type_via_aliases_checked(
            env, inner, visited,
        )?))),
        HrType::Result(ok, err) => Ok(HrType::Result(
            Box::new(resolve_type_via_aliases_checked(env, ok, visited)?),
            Box::new(resolve_type_via_aliases_checked(env, err, visited)?),
        )),
        HrType::HashMap(k, v) => Ok(HrType::HashMap(
            Box::new(resolve_type_via_aliases_checked(env, k, visited)?),
            Box::new(resolve_type_via_aliases_checked(env, v, visited)?),
        )),
        HrType::Tuple(elems) => {
            let mut out = Vec::with_capacity(elems.len());
            for e in elems {
                out.push(resolve_type_via_aliases_checked(env, e, visited)?);
            }
            Ok(HrType::Tuple(out))
        }
        HrType::Function(params, ret) => {
            let mut out_params = Vec::with_capacity(params.len());
            for p in params {
                out_params.push(resolve_type_via_aliases_checked(env, p, visited)?);
            }
            let out_ret = resolve_type_via_aliases_checked(env, ret, visited)?;
            Ok(HrType::Function(out_params, Box::new(out_ret)))
        }
        HrType::Ref(inner, m) => Ok(HrType::Ref(
            Box::new(resolve_type_via_aliases_checked(env, inner, visited)?),
            m.clone(),
        )),
        HrType::RefMut(inner, m) => Ok(HrType::RefMut(
            Box::new(resolve_type_via_aliases_checked(env, inner, visited)?),
            m.clone(),
        )),
        _ => Ok(ty.clone()),
    }
}

/// Resolves the immediate target of a type alias without recursing infinitely on cycles.
pub(crate) fn resolve_alias_target(env: &TypeEnv, alias_name: &str, target: &HrType) -> HrType {
    match target {
        HrType::Named(name) if name != alias_name => env
            .resolve_type_alias(name)
            .cloned()
            .unwrap_or_else(|| target.clone()),
        _ => target.clone(),
    }
}

fn is_known_alias_type(env: &TypeEnv, ty: &HrType) -> bool {
    !matches!(ty, HrType::SelfType) && super::is_known_type(env, ty)
}

/// Validates that the target of a type alias is a known non-cyclic type.
pub(crate) fn validate_type_alias_target(
    env: &TypeEnv,
    alias_name: &str,
    target: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let mut visited = FxHashSet::default();
    visited.insert(alias_name.to_string());
    if let Some(mod_prefix) = env.current_module() {
        visited.insert(format!("{mod_prefix}::{alias_name}"));
    }
    if let Err(cycle) = resolve_type_via_aliases_checked(env, target, &mut visited) {
        errors.push(type_err(
            format!(
                "📋 Cyclic type alias detected: '{alias_name}' loops back through '{cycle}'. \
                 Infinite alias recursion is not a vibe, bestie 🌀"
            ),
            Some(*span),
        ));
        return;
    }

    if !is_known_alias_type(env, target) {
        errors.push(type_err(
            format!(
                "📋 Type alias '{alias_name}' points to unknown type {}. \
                 HR can't create a nickname for someone who doesn't exist! \
                 Please check the employee directory. 🔍",
                fmt_type(target)
            ),
            Some(*span),
        ));
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MethodReceiverKind {
    Static,
    ByValue,
    SharedRef,
    MutRef,
}

impl MethodReceiverKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Static => "no `me` receiver (static)",
            Self::ByValue => "`me` (by value)",
            Self::SharedRef => "`&me` (shared ref)",
            Self::MutRef => "`&jk me` (mutable ref)",
        }
    }
}

fn is_method_self_param(name: &str, ty: &HrType) -> bool {
    name == crate::middle::PARAM_SELF
        || name == crate::lexer::token::KW_ME
        || *ty == HrType::SelfType
        || matches!(ty, HrType::Ref(inner, _) | HrType::RefMut(inner, _) if **inner == HrType::SelfType)
}

fn classify_receiver_param(params: &[(String, HrType, bool, bool)]) -> MethodReceiverKind {
    let Some((name, ty, _, _)) = params.first() else {
        return MethodReceiverKind::Static;
    };
    if !is_method_self_param(name, ty) {
        return MethodReceiverKind::Static;
    }
    match ty {
        HrType::Ref(_, _) => MethodReceiverKind::SharedRef,
        HrType::RefMut(_, _) => MethodReceiverKind::MutRef,
        _ => MethodReceiverKind::ByValue,
    }
}

fn substitute_self_type(ty: &HrType, target: &HrType) -> HrType {
    match ty {
        HrType::SelfType => target.clone(),
        HrType::Ref(inner, lt) => {
            HrType::Ref(Box::new(substitute_self_type(inner, target)), lt.clone())
        }
        HrType::RefMut(inner, lt) => {
            HrType::RefMut(Box::new(substitute_self_type(inner, target)), lt.clone())
        }
        HrType::Array(inner) => HrType::Array(Box::new(substitute_self_type(inner, target))),
        HrType::Option(inner) => HrType::Option(Box::new(substitute_self_type(inner, target))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(substitute_self_type(ok, target)),
            Box::new(substitute_self_type(err, target)),
        ),
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(substitute_self_type(k, target)),
            Box::new(substitute_self_type(v, target)),
        ),
        HrType::Tuple(elems) => HrType::Tuple(
            elems
                .iter()
                .map(|e| substitute_self_type(e, target))
                .collect(),
        ),
        HrType::Function(params, ret) => HrType::Function(
            params
                .iter()
                .map(|p| substitute_self_type(p, target))
                .collect(),
            Box::new(substitute_self_type(ret, target)),
        ),
        HrType::Generic(name, args) => HrType::Generic(
            name.clone(),
            args.iter()
                .map(|a| substitute_self_type(a, target))
                .collect(),
        ),
        _ => ty.clone(),
    }
}

fn trait_sig_types_match(env: &TypeEnv, req: &HrType, act: &HrType) -> bool {
    let ra = resolve_type_via_aliases(env, req);
    let rb = resolve_type_via_aliases(env, act);
    match (&ra, &rb) {
        (HrType::Ref(a, _), HrType::Ref(b, _)) | (HrType::RefMut(a, _), HrType::RefMut(b, _)) => {
            trait_sig_types_match(env, a, b)
        }
        (HrType::Ref(_, _), HrType::RefMut(_, _)) | (HrType::RefMut(_, _), HrType::Ref(_, _)) => {
            false
        }
        (HrType::Tuple(as_), HrType::Tuple(bs)) => {
            as_.len() == bs.len()
                && as_
                    .iter()
                    .zip(bs.iter())
                    .all(|(x, y)| trait_sig_types_match(env, x, y))
        }
        (HrType::Array(a), HrType::Array(b)) | (HrType::Option(a), HrType::Option(b)) => {
            trait_sig_types_match(env, a, b)
        }
        (HrType::Result(a1, a2), HrType::Result(b1, b2))
        | (HrType::HashMap(a1, a2), HrType::HashMap(b1, b2)) => {
            trait_sig_types_match(env, a1, b1) && trait_sig_types_match(env, a2, b2)
        }
        (HrType::Function(pa, ra_ret), HrType::Function(pb, rb_ret)) => {
            pa.len() == pb.len()
                && pa
                    .iter()
                    .zip(pb.iter())
                    .all(|(x, y)| trait_sig_types_match(env, x, y))
                && trait_sig_types_match(env, ra_ret, rb_ret)
        }
        _ => types_compatible(&ra, &rb) && types_compatible(&rb, &ra),
    }
}

/// Checks that an impl method's signature matches the trait's required signature.
pub(crate) fn check_method_signature_matches(
    env: &TypeEnv,
    target_type: &HrType,
    type_name: &str,
    aura_name: &str,
    required: &FunctionSig,
    actual: &FunctionDecl,
    errors: &mut Vec<HrError>,
) {
    let mut no_self_env = env.clone();
    no_self_env.set_self_type(None);
    let actual_sig = fn_decl_to_sig_with_env(&no_self_env, actual);

    let req_recv = classify_receiver_param(&required.params);
    let act_recv = classify_receiver_param(&actual_sig.params);
    if req_recv != act_recv {
        errors.push(type_err(
            format!(
                "'{type_name}::{}' has receiver {}, but aura '{aura_name}' requires {}. Read the contract! 📝",
                required.name,
                act_recv.label(),
                req_recv.label(),
            ),
            Some(actual.span),
        ));
    }

    let required_non_self: Vec<_> = required
        .params
        .iter()
        .filter(|(n, ty, _, _)| !is_method_self_param(n, ty))
        .collect();
    let actual_non_self: Vec<_> = actual_sig
        .params
        .iter()
        .filter(|(n, ty, _, _)| !is_method_self_param(n, ty))
        .collect();
    if required_non_self.len() != actual_non_self.len() {
        errors.push(type_err(
            format!(
                "'{type_name}::{}' has {} params, aura '{aura_name}' requires {}. Read the contract! 📝",
                required.name,
                actual_non_self.len(),
                required_non_self.len(),
            ),
            Some(actual.span),
        ));
    } else {
        for (idx, ((req_name, req_ty, _, _), (_, act_ty, _, _))) in required_non_self
            .iter()
            .zip(actual_non_self.iter())
            .enumerate()
        {
            let req_sub = substitute_self_type(req_ty, target_type);
            let act_sub = substitute_self_type(act_ty, target_type);
            if !trait_sig_types_match(env, &req_sub, &act_sub) {
                errors.push(type_err(
                    format!(
                        "'{type_name}::{}' parameter {} ('{req_name}') has type {}, aura '{aura_name}' requires {}. Read the contract! 📝",
                        required.name,
                        idx + 1,
                        fmt_type(&act_sub),
                        fmt_type(&req_sub),
                    ),
                    Some(actual.span),
                ));
            }
        }
    }

    let req_ret = substitute_self_type(&required.return_type, target_type);
    let act_ret = substitute_self_type(&actual_sig.return_type, target_type);
    if !types_compatible_with_aliases(env, &req_ret, &act_ret)
        || !trait_sig_types_match(env, &req_ret, &act_ret)
    {
        errors.push(type_err(
            format!(
                "'{type_name}::{}' returns {}, aura '{aura_name}' requires {}. Wrong return vibe! 🔄",
                required.name,
                fmt_type(&act_ret),
                fmt_type(&req_ret),
            ),
            Some(actual.span),
        ));
    }
}

/// Replaces `HrType::Void` wildcard type-parameter slots in `existing` with concrete slots from `incoming`.
pub(crate) fn refine_void_slots(existing: &HrType, incoming: &HrType) -> Option<HrType> {
    match (existing, incoming) {
        (HrType::Void, concrete) if *concrete != HrType::Void => Some(concrete.clone()),
        (HrType::Option(e), HrType::Option(i)) => {
            refine_void_slots(e, i).map(|r| HrType::Option(Box::new(r)))
        }
        (HrType::Array(e), HrType::Array(i)) => {
            refine_void_slots(e, i).map(|r| HrType::Array(Box::new(r)))
        }
        (HrType::Result(eo, ee), HrType::Result(io, ie)) => {
            let ro = refine_void_slots(eo, io);
            let re = refine_void_slots(ee, ie);
            if ro.is_some() || re.is_some() {
                Some(HrType::Result(
                    Box::new(ro.unwrap_or_else(|| (**eo).clone())),
                    Box::new(re.unwrap_or_else(|| (**ee).clone())),
                ))
            } else {
                None
            }
        }
        (HrType::HashMap(ek, ev), HrType::HashMap(ik, iv)) => {
            let rk = refine_void_slots(ek, ik);
            let rv = refine_void_slots(ev, iv);
            if rk.is_some() || rv.is_some() {
                Some(HrType::HashMap(
                    Box::new(rk.unwrap_or_else(|| (**ek).clone())),
                    Box::new(rv.unwrap_or_else(|| (**ev).clone())),
                ))
            } else {
                None
            }
        }
        (HrType::Tuple(es), HrType::Tuple(is)) if es.len() == is.len() => {
            let mut any = false;
            let mut out = Vec::with_capacity(es.len());
            for (e, i) in es.iter().zip(is.iter()) {
                if let Some(r) = refine_void_slots(e, i) {
                    any = true;
                    out.push(r);
                } else {
                    out.push(e.clone());
                }
            }
            any.then_some(HrType::Tuple(out))
        }
        (HrType::Generic(en, ea), HrType::Generic(in_, ia))
            if en == in_ && ea.len() == ia.len() =>
        {
            let mut any = false;
            let mut out = Vec::with_capacity(ea.len());
            for (e, i) in ea.iter().zip(ia.iter()) {
                if let Some(r) = refine_void_slots(e, i) {
                    any = true;
                    out.push(r);
                } else {
                    out.push(e.clone());
                }
            }
            any.then_some(HrType::Generic(en.clone(), out))
        }
        _ => None,
    }
}

/// Returns true if `ty` contains an unspecialized `HrType::Void` container type argument.
pub(crate) fn type_contains_unspecialized_void(ty: &HrType) -> bool {
    match ty {
        HrType::Option(inner) | HrType::Array(inner) => {
            **inner == HrType::Void || type_contains_unspecialized_void(inner)
        }
        HrType::Result(ok, err) | HrType::HashMap(ok, err) => {
            **ok == HrType::Void
                || **err == HrType::Void
                || type_contains_unspecialized_void(ok)
                || type_contains_unspecialized_void(err)
        }
        HrType::Tuple(elems) => elems.iter().any(type_contains_unspecialized_void),
        HrType::Generic(_, args) => args
            .iter()
            .any(|a| *a == HrType::Void || type_contains_unspecialized_void(a)),
        _ => false,
    }
}

/// Checks whether two types are strictly invariant-equal (no `&jk T` → `&T` coercion).
pub fn types_equal_invariant(a: &HrType, b: &HrType) -> bool {
    if a == b {
        return true;
    }
    let inv_or_void = |x: &HrType, y: &HrType| {
        *x == HrType::Void || *y == HrType::Void || types_equal_invariant(x, y)
    };
    match (a, b) {
        (HrType::Int, HrType::Char) | (HrType::Char, HrType::Int) => true,
        (HrType::Named(na), HrType::Named(nb)) if na == nb => true,
        (HrType::Generic(na, args), HrType::Named(nb))
        | (HrType::Named(nb), HrType::Generic(na, args))
            if na == nb && args.is_empty() =>
        {
            true
        }
        (HrType::Generic(g1, a1), HrType::Generic(g2, a2)) if g1 == g2 => {
            a1.len() == a2.len() && a1.iter().zip(a2).all(|(x, y)| inv_or_void(x, y))
        }
        (HrType::Array(a), HrType::Array(b)) | (HrType::Option(a), HrType::Option(b)) => {
            inv_or_void(a, b)
        }
        (HrType::Result(a1, a2), HrType::Result(b1, b2))
        | (HrType::HashMap(a1, a2), HrType::HashMap(b1, b2)) => {
            inv_or_void(a1, b1) && inv_or_void(a2, b2)
        }
        (HrType::Tuple(t1), HrType::Tuple(t2)) => {
            t1.len() == t2.len() && t1.iter().zip(t2).all(|(x, y)| types_equal_invariant(x, y))
        }
        (HrType::Ref(a, _), HrType::Ref(b, _)) | (HrType::RefMut(a, _), HrType::RefMut(b, _)) => {
            types_equal_invariant(a, b)
        }
        (HrType::Function(pa, ra), HrType::Function(pb, rb)) => {
            pa.len() == pb.len()
                && pa.iter().zip(pb).all(|(x, y)| types_equal_invariant(x, y))
                && inv_or_void(ra, rb)
        }
        _ => false,
    }
}

/// Checks whether two types are strictly invariant-equal after resolving `aka` aliases
/// (no `&jk T` → `&T` coercion).
pub fn types_equal_invariant_with_aliases(env: &TypeEnv, a: &HrType, b: &HrType) -> bool {
    let resolved_a = resolve_type_via_aliases(env, a);
    let resolved_b = resolve_type_via_aliases(env, b);
    types_equal_invariant(&resolved_a, &resolved_b)
}

fn field_satisfies_plot_armor(env: &TypeEnv, field_ty: &HrType) -> bool {
    let resolved = resolve_type_via_aliases(env, field_ty);
    let plot_armor = crate::lexer::token::TRAIT_PLOT_ARMOR;
    let crashout = crate::lexer::token::TRAIT_CRASHOUT;
    match &resolved {
        HrType::Int
        | HrType::SizedInt(_)
        | HrType::Float
        | HrType::Bool
        | HrType::Char
        | HrType::Ref(..) => true,
        HrType::Tuple(elems) => elems.iter().all(|e| field_satisfies_plot_armor(env, e)),
        HrType::Named(n) => !env.has_aura_impl(n, crashout) && env.has_aura_impl(n, plot_armor),
        HrType::Generic(n, args) => {
            n != "Task"
                && !env.has_aura_impl(n, crashout)
                && env.has_aura_impl(n, plot_armor)
                && args.iter().all(|a| field_satisfies_plot_armor(env, a))
        }
        _ => false,
    }
}

pub(crate) fn check_plot_armor_impl(
    env: &TypeEnv,
    target_ty: &HrType,
    span: Span,
    errors: &mut Vec<HrError>,
) {
    let trait_name = crate::lexer::token::TRAIT_PLOT_ARMOR;
    let resolved_target = resolve_type_via_aliases(env, target_ty);
    let type_name = type_to_name(&resolved_target);
    let check_field = |label: &str, field_ty: &HrType, errors: &mut Vec<HrError>| {
        let resolved = resolve_type_via_aliases(env, field_ty);
        if !field_satisfies_plot_armor(env, &resolved) {
            errors.push(type_err(
                format!(
                    "🚫 Type '{type_name}' cannot implement {trait_name} (Copy) because {label} of type '{}' does not have {trait_name}. All fields of a PlotArmor type must also have PlotArmor! 🛡️",
                    fmt_type(&resolved),
                ),
                Some(span),
            ));
        }
    };
    let (canonical_opt, type_args): (Option<&str>, &[HrType]) = match &resolved_target {
        HrType::Named(n) => (Some(n.as_str()), &[]),
        HrType::Generic(n, args) => (Some(n.as_str()), args.as_slice()),
        _ => (None, &[]),
    };
    if let Some(canonical) = canonical_opt {
        if let Some(fields) = env.lookup_struct(canonical) {
            let subst: Vec<(String, HrType)> = match env.lookup_struct_type_params(canonical) {
                Some(tparams) if !type_args.is_empty() => tparams
                    .iter()
                    .cloned()
                    .zip(type_args.iter().cloned())
                    .collect(),
                _ => Vec::new(),
            };
            for (field_name, field_ty) in fields {
                let eff_ty = if subst.is_empty() {
                    field_ty.clone()
                } else {
                    substitute_type_vars(field_ty, &subst)
                };
                check_field(&format!("field '{field_name}'"), &eff_ty, errors);
            }
            return;
        }
        if let Some(variants) = env.lookup_enum(canonical) {
            let subst: Vec<(String, HrType)> = match env.lookup_enum_type_params(canonical) {
                Some(tparams) if !type_args.is_empty() => tparams
                    .iter()
                    .cloned()
                    .zip(type_args.iter().cloned())
                    .collect(),
                _ => Vec::new(),
            };
            for (variant_name, payload_tys) in variants {
                for (idx, field_ty) in payload_tys.iter().enumerate() {
                    let eff_ty = if subst.is_empty() {
                        field_ty.clone()
                    } else {
                        substitute_type_vars(field_ty, &subst)
                    };
                    check_field(
                        &format!("variant '{variant_name}' field {idx}"),
                        &eff_ty,
                        errors,
                    );
                }
            }
            return;
        }
    }
    if !super::has_plot_armor(&resolved_target) {
        errors.push(type_err(
            format!(
                "🚫 Type '{type_name}' (resolved as '{}') cannot implement {trait_name} (Copy)! 🛡️",
                fmt_type(&resolved_target),
            ),
            Some(span),
        ));
    }
}

pub(crate) fn infer_ref_mut(
    env: &mut TypeEnv,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let t = infer_expr_type(env, value, errors)?;
    if matches!(
        value,
        Expr::Ident { .. }
            | Expr::SelfRef { .. }
            | Expr::Deref { .. }
            | Expr::FieldAccess { .. }
            | Expr::Index { .. }
    ) {
        match eval_place_target_mutability(env, value) {
            Ok((HrType::RefMut(_, _), false, _)) if matches!(value, Expr::SelfRef { .. }) => {}
            Ok((_, false, label)) => errors.push(type_err(
                format!(
                    "Cannot take `&jk` mutable reference to immutable binding '{label}' — declare it with `jk` instead 🔒"
                ),
                Some(*span),
            )),
            Err(PlaceMutFailure::SharedRef(label)) => errors.push(type_err(
                format!(
                    "Cannot take `&jk` mutable reference through shared `&` reference '{label}' 🔒"
                ),
                Some(*span),
            )),
            Err(PlaceMutFailure::NotReference) => errors.push(type_err(
                "Cannot dereference a non-reference expression inside `&jk` 🎯".to_string(),
                Some(*span),
            )),
            Ok((_, true, _)) | Err(PlaceMutFailure::AlreadyReported) => {}
        }
    }
    if type_contains_unspecialized_void(&t) {
        errors.push(type_err(
            "Cannot take `&jk` mutable reference to an unspecialized wildcard container (`nope` / `[]` / `nice` / `dang`) — annotate its concrete type first 🎯"
                .to_string(),
            Some(*span),
        ));
    }
    Some(HrType::RefMut(Box::new(t), None))
}

/// Type-checks `Stmt::ReadIn` (`<<< target`): requires an existing mutable `jk $_$` variable.
pub(crate) fn check_read_in(env: &TypeEnv, target: &str, span: &Span, errors: &mut Vec<HrError>) {
    match env.lookup_var(target) {
        None => {
            errors.push(type_err(
                format!("'{target}' doesn't exist — `<<<` needs a declared `jk $_$` variable 👻"),
                Some(*span),
            ));
        }
        Some(info) => {
            if !info.is_mutable {
                errors.push(type_err(
                    format!(
                        "'{target}' is fr (immutable) — `<<<` requires a mutable `jk $_$` variable 🧊🙅"
                    ),
                    Some(*span),
                ));
            }
            let resolved = resolve_type_via_aliases(env, &info.ty);
            if resolved != HrType::Str {
                errors.push(type_err(
                    format!(
                        "`<<<` reads text into `$_$`, but '{target}' has type {} 🎤",
                        fmt_type(&resolved)
                    ),
                    Some(*span),
                ));
            }
        }
    }
}

#[derive(Debug)]
pub(crate) enum PlaceMutFailure {
    SharedRef(String),
    NotReference,
    AlreadyReported,
}

pub(crate) fn eval_place_target_mutability(
    env: &mut TypeEnv,
    expr: &Expr,
) -> Result<(HrType, bool, String), PlaceMutFailure> {
    match expr {
        Expr::Ident { name, .. } => {
            let Some(info) = env.lookup_var(name) else {
                return Err(PlaceMutFailure::AlreadyReported);
            };
            let ty = resolve_type_via_aliases(env, &info.ty);
            Ok((ty, info.is_mutable, name.clone()))
        }
        Expr::SelfRef { .. } => {
            if let Some(info) = env
                .lookup_var(crate::middle::PARAM_SELF)
                .or_else(|| env.lookup_var(crate::lexer::token::KW_ME))
            {
                let ty = resolve_type_via_aliases(env, &info.ty);
                return Ok((ty, info.is_mutable, crate::lexer::token::KW_ME.to_string()));
            }
            Err(PlaceMutFailure::AlreadyReported)
        }
        Expr::Deref { value, .. } => {
            let (inner_ty, _, label) = eval_place_target_mutability(env, value)?;
            match resolve_type_via_aliases(env, &inner_ty) {
                HrType::Ref(_, _) => Err(PlaceMutFailure::SharedRef(label)),
                HrType::RefMut(pointee, _) => {
                    Ok((resolve_type_via_aliases(env, &pointee), true, label))
                }
                _ => Err(PlaceMutFailure::NotReference),
            }
        }
        Expr::FieldAccess { object, field, .. } => {
            let (mut obj_ty, mut can_mut, label) = eval_place_target_mutability(env, object)?;
            loop {
                match obj_ty {
                    HrType::Ref(_, _) => return Err(PlaceMutFailure::SharedRef(label)),
                    HrType::RefMut(pointee, _) => {
                        can_mut = true;
                        obj_ty = resolve_type_via_aliases(env, &pointee);
                    }
                    _ => break,
                }
            }
            let field_ty = resolve_projected_field_type(env, &obj_ty, field);
            Ok((field_ty, can_mut, label))
        }
        Expr::Index { object, index, .. } => {
            let (mut obj_ty, mut can_mut, label) = eval_place_target_mutability(env, object)?;
            loop {
                match obj_ty {
                    HrType::Ref(_, _) => return Err(PlaceMutFailure::SharedRef(label)),
                    HrType::RefMut(pointee, _) => {
                        can_mut = true;
                        obj_ty = resolve_type_via_aliases(env, &pointee);
                    }
                    _ => break,
                }
            }
            let elem_ty = match obj_ty {
                HrType::Array(inner) => resolve_type_via_aliases(env, &inner),
                HrType::HashMap(_, val) => resolve_type_via_aliases(env, &val),
                HrType::Tuple(elems) => match index.as_ref() {
                    Expr::IntLit { value, .. } if *value >= 0 => elems
                        .get(*value as usize)
                        .map_or(HrType::Void, |t| resolve_type_via_aliases(env, t)),
                    _ => HrType::Void,
                },
                HrType::Str => HrType::Char,
                _ => HrType::Void,
            };
            Ok((elem_ty, can_mut, label))
        }
        other => {
            let mut silent = Vec::new();
            let ty = infer_expr_type(env, other, &mut silent)
                .map_or(HrType::Void, |t| resolve_type_via_aliases(env, &t));
            Ok((ty, false, "<temporary>".to_string()))
        }
    }
}

pub(crate) fn resolve_projected_field_type(env: &TypeEnv, obj_ty: &HrType, field: &str) -> HrType {
    if let HrType::Tuple(elems) = obj_ty {
        return match field.parse::<usize>() {
            Ok(idx) => elems
                .get(idx)
                .map_or(HrType::Void, |t| resolve_type_via_aliases(env, t)),
            Err(_non_numeric) => HrType::Void,
        };
    }
    let type_name = type_to_name(obj_ty);
    let generic_subst: Vec<(String, HrType)> = match obj_ty {
        HrType::Generic(gname, gargs) => env
            .lookup_struct_type_params(gname)
            .map_or_else(Vec::new, |tps| {
                tps.iter().cloned().zip(gargs.iter().cloned()).collect()
            }),
        _ => Vec::new(),
    };
    env.lookup_struct(&type_name)
        .and_then(|fields| fields.iter().find(|(n, _)| n == field))
        .map_or(HrType::Void, |(_, fty)| {
            let sub = substitute_type_vars(fty, &generic_subst);
            resolve_type_via_aliases(env, &sub)
        })
}

pub(crate) fn is_unspecialized_index_target(env: &mut TypeEnv, target: &Expr) -> bool {
    let Expr::Index { object, index, .. } = target else {
        return false;
    };
    let mut silent = Vec::new();
    let Some(mut obj_ty) = infer_expr_type(env, object, &mut silent) else {
        return false;
    };
    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = obj_ty {
        obj_ty = resolve_type_via_aliases(env, &inner);
    }
    match obj_ty {
        HrType::Array(inner) => *inner == HrType::Void,
        HrType::HashMap(_, val) => *val == HrType::Void,
        HrType::Tuple(_) => !matches!(index.as_ref(), Expr::IntLit { .. }),
        _ => false,
    }
}
