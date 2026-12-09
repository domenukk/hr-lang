//! Variable declaration, assignment, and in-place collection/receiver mutation consent checks.

use alloc::{format, string::ToString, vec::Vec};

use super::{
    attach_closure_captures_to_holders, check_expr_use, check_ident_use, check_move_or_copy,
    check_no_conflicting_flings, check_no_conflicting_flings_path, check_place_index_subexprs,
    closure_consent, collect_call_ref_source_vars, consent_err,
    env::{BorrowPath, ConsentEnv},
    expr_derefs_fr_ref, expr_reads_holder, extract_borrow_path,
    finish_projected_or_deref_assignment, infer_consent_expr_type, lookup_consent_mutability,
};
use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
    span::Span,
};

pub(crate) fn check_var_decl(
    env: &mut ConsentEnv,
    name: &str,
    ty: &Option<HrType>,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let pre_captured_targets =
        closure_consent::collect_and_validate_closure_captures(env, name, value, span, errors);

    let rhs_was_once_var = closure_consent::is_once_closure_ident(env, value);
    env.last_closure_was_single_use = false;
    let fling_id_before = env.next_fling_id();
    check_move_or_copy(env, name, value, span, errors);
    let rhs_inline_once =
        closure_consent::expr_can_yield_once_closure(value) && env.last_closure_was_single_use;

    let resolved_ty = ty
        .as_ref()
        .map(|t| env.resolve_type(t))
        .unwrap_or_else(|| env.resolve_type(&infer_consent_expr_type(env, value)));
    let fling_id_after = env.next_fling_id();
    let can_hold = env.type_can_hold_borrows(&resolved_ty)
        || matches!(value, Expr::Closure { .. } | Expr::Lambda { .. });
    if fling_id_after > fling_id_before && can_hold {
        for id in fling_id_before..fling_id_after {
            env.update_fling_borrower(id, name);
        }
    }
    if can_hold {
        if let Some(src_path) = extract_borrow_path(env, value) {
            env.register_ref_projection_alias(name, src_path.root_var());
        } else {
            let mut srcs = Vec::new();
            collect_call_ref_source_vars(env, value, &mut srcs);
            for s in srcs {
                env.register_ref_projection_alias(name, &s);
            }
        }
    }
    env.define(name, resolved_ty, span.line);
    if !pre_captured_targets.is_empty() {
        env.set_scoped_captures(name, pre_captured_targets);
    }
    if rhs_was_once_var || rhs_inline_once {
        env.mark_single_use_closure_var(name);
    }
    if !matches!(value, Expr::Closure { .. } | Expr::Lambda { .. })
        && closure_consent::expr_may_contain_closure(value)
    {
        let holder = [BorrowPath::var(name)];
        attach_closure_captures_to_holders(env, &holder, name, value, span, errors);
    }
}

pub(crate) fn expr_derefs_jk_ref(env: &ConsentEnv, expr: &Expr) -> bool {
    match expr {
        Expr::Deref { value, .. } => {
            matches!(
                env.resolve_type(&infer_consent_expr_type(env, value)),
                HrType::RefMut(..)
            ) || expr_derefs_jk_ref(env, value)
        }
        Expr::FieldAccess { object, .. } | Expr::Index { object, .. } => {
            matches!(
                env.resolve_type(&infer_consent_expr_type(env, object)),
                HrType::RefMut(..)
            ) || expr_derefs_jk_ref(env, object)
        }
        _ => false,
    }
}

/// Checks an assignment for consent violations (mutability through `fr` bindings/refs and active flings).
pub(crate) fn check_assignment(
    env: &mut ConsentEnv,
    target: &Expr,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if expr_derefs_fr_ref(env, target) {
        let target_label = extract_borrow_path(env, target)
            .map(|p| p.to_string())
            .unwrap_or_else(|| "<deref>".to_string());
        errors.push(consent_err(
            format!(
                "🚨 ILLEGAL UPGRADE: Cannot mutate '{target_label}' through a read-only (fr) \
                 reference! Shared flings do not grant exclusive mutation rights — \
                 use a `&jk` reference instead."
            ),
            Some(*span),
        ));
    } else if !expr_derefs_jk_ref(env, target) {
        if let Some(path) = extract_borrow_path(env, target) {
            let root = path.root_var();
            if lookup_consent_mutability(env, root) == Some(false) {
                errors.push(consent_err(
                    format!(
                        "🚨 ILLEGAL MUTATION: Cannot mutate '{path}' because '{root}' is fr (immutable) — \
                         declare '{root}' with `jk` if you want mutation consent! 🧊"
                    ),
                    Some(*span),
                ));
            }
        }
    }

    let fling_id_before = env.next_fling_id();
    if let Expr::Ident { name, .. } = target {
        let has_escape_or_flings = env.has_any_escape_or_fling_state();
        let has_closure_rhs = closure_consent::expr_may_contain_closure(value);
        if !env.flings.is_empty() {
            check_no_conflicting_flings(env, name, span, errors);
        }
        let whole_opt =
            (has_escape_or_flings || has_closure_rhs).then(|| BorrowPath::var(name.as_str()));
        if let Some(ref whole) = whole_opt {
            if has_escape_or_flings && expr_reads_holder(env, value, whole).is_none() {
                env.clear_overwritten_holder(whole);
            }
        }
        let rhs_was_once_var = closure_consent::is_once_closure_ident(env, value);
        env.last_closure_was_single_use = false;
        check_move_or_copy(env, name, value, span, errors);
        if rhs_was_once_var
            || (closure_consent::expr_can_yield_once_closure(value)
                && env.last_closure_was_single_use)
        {
            env.mark_single_use_closure_var(name);
        }
        let fling_id_after = env.next_fling_id();
        if let Some(ref whole) = whole_opt {
            env.clear_overwritten_holder(whole);
        }
        let target_ty = env
            .lookup(name)
            .map_or(HrType::Void, |i| env.resolve_type(&i.ty));
        let can_hold_ref = env.type_can_hold_borrows(&target_ty)
            || matches!(value, Expr::Closure { .. } | Expr::Lambda { .. });
        if can_hold_ref {
            for id in fling_id_before..fling_id_after {
                env.update_fling_borrower(id, name);
            }
            if let Some(src_path) = extract_borrow_path(env, value) {
                env.register_ref_projection_alias(name, src_path.root_var());
            } else {
                let mut srcs = Vec::new();
                collect_call_ref_source_vars(env, value, &mut srcs);
                for s in srcs {
                    env.register_ref_projection_alias(name, &s);
                }
            }
        }
        if has_closure_rhs {
            let whole = whole_opt.unwrap_or_else(|| BorrowPath::var(name.as_str()));
            attach_closure_captures_to_holders(
                env,
                core::slice::from_ref(&whole),
                name,
                value,
                span,
                errors,
            );
        }
    } else if let Some(path) = extract_borrow_path(env, target) {
        check_no_conflicting_flings_path(env, &path, span, errors);
        check_ident_use(env, path.root_var(), span, errors);
        check_place_index_subexprs(env, target, errors);
        closure_consent::check_escaped_value_or_move(env, "<projected>", value, span, errors);
        let fling_id_after = env.next_fling_id();
        finish_projected_or_deref_assignment(
            env,
            target,
            Some(path),
            value,
            fling_id_before..fling_id_after,
            span,
            errors,
        );
    } else {
        check_expr_use(env, target, errors);
        let val_fling_start = env.next_fling_id();
        check_expr_use(env, value, errors);
        let val_fling_end = env.next_fling_id();
        finish_projected_or_deref_assignment(
            env,
            target,
            None,
            value,
            val_fling_start..val_fling_end,
            span,
            errors,
        );
    }
}

/// Checks mutability and conflicting active flings when mutating a receiver or collection in place.
pub(crate) fn check_collection_mutation_consent(
    env: &mut ConsentEnv,
    collection: &Expr,
    op_name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Expr::Ident { name, span: id_sp } = collection {
        if env.flings.is_empty() && env.escaped_dangling.is_empty() {
            check_ident_use(env, name, id_sp, errors);
            if let Some(info) = env.lookup(name) {
                let col_ty = env.resolve_type(&info.ty);
                if matches!(col_ty, HrType::Ref(..)) {
                    errors.push(consent_err(
                        format!(
                            "🚨 ILLEGAL UPGRADE: Cannot `{op_name}` on '{name}' through a read-only (fr) \
                             reference! Use a `&jk` reference instead."
                        ),
                        Some(*span),
                    ));
                } else if !matches!(col_ty, HrType::RefMut(..))
                    && lookup_consent_mutability(env, name) == Some(false)
                {
                    errors.push(consent_err(
                        format!(
                            "🚨 ILLEGAL MUTATION: Cannot `{op_name}` on '{name}' because '{name}' is fr (immutable) — \
                             declare '{name}' with `jk` if you want mutation consent! 🧊"
                        ),
                        Some(*span),
                    ));
                }
                return;
            }
        }
    }

    check_expr_use(env, collection, errors);
    check_mutating_receiver_only(env, collection, op_name, span, errors);
}

/// Checks mutability and conflicting active flings on `receiver` (assuming `receiver` itself
/// has already been checked with `check_expr_use`).
pub(crate) fn check_mutating_receiver_only(
    env: &ConsentEnv,
    receiver: &Expr,
    op_name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let col_ty = env.resolve_type(&infer_consent_expr_type(env, receiver));
    let is_shared_ref = matches!(col_ty, HrType::Ref(..))
        || (matches!(col_ty, HrType::Void)
            && matches!(receiver, Expr::Ident { name, .. } if env.flings_by_borrower_are_fr(name)))
        || expr_derefs_fr_ref(env, receiver);
    let is_mut_ref = matches!(col_ty, HrType::RefMut(..)) || expr_derefs_jk_ref(env, receiver);

    if is_shared_ref {
        let label = extract_borrow_path(env, receiver)
            .map(|p| p.to_string())
            .unwrap_or_else(|| "<ref>".to_string());
        errors.push(consent_err(
            format!(
                "🚨 ILLEGAL UPGRADE: Cannot `{op_name}` on '{label}' through a read-only (fr) \
                 reference! Use a `&jk` reference instead."
            ),
            Some(*span),
        ));
    } else if !is_mut_ref {
        if let Some(path) = extract_borrow_path(env, receiver) {
            let root = path.root_var();
            if lookup_consent_mutability(env, root) == Some(false) {
                errors.push(consent_err(
                    format!(
                        "🚨 ILLEGAL MUTATION: Cannot `{op_name}` on '{path}' because '{root}' is fr (immutable) — \
                         declare '{root}' with `jk` if you want mutation consent! 🧊"
                    ),
                    Some(*span),
                ));
            }
        }
    }

    if let Some(mut path) = extract_borrow_path(env, receiver) {
        if matches!(col_ty, HrType::Ref(..) | HrType::RefMut(..)) {
            path = path.project_deref();
        }
        check_no_conflicting_flings_path(env, &path, span, errors);
    }
}
