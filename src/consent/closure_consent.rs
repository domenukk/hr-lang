//! Scoped closure/lambda parameter checking, return-escape verification, and outer capture
//! tenure propagation for `consent` (`#![no_std]` `core` + `alloc`).

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

use super::{
    check_and_merge_branch_bodies, check_and_merge_match_arms, check_expr_escapes_depth,
    check_expr_use, check_move_or_copy, consent_err,
    env::{BorrowPath, ConsentEnv, OwnershipState},
    infer_consent_expr_type, record_consent_mutability, report_dangling_ref,
    trim_consent_mut_scopes,
};
use crate::{
    ast::{types::HrType, Expr, Param, Pattern, Stmt},
    borrow_checker::place::Projection,
    error::HrError,
    rustc_hash::FxHashSet,
    span::Span,
};

/// Collects outer free variables referenced by a `Closure` or `Lambda` (shadowing-aware).
pub(crate) fn collect_closure_free_vars(env: &ConsentEnv, expr: &Expr) -> Vec<String> {
    let mut local_bound = Vec::new();
    let mut free_vars = Vec::new();
    match expr {
        Expr::Closure { params, body, .. } => {
            for p in params {
                local_bound.push(p.name.clone());
            }
            collect_free_vars_scoped_expr(body, &mut local_bound, env, &mut free_vars);
        }
        Expr::Lambda { params, body, .. } => {
            for p in params {
                local_bound.push(p.name.clone());
            }
            for stmt in body {
                collect_free_vars_scoped_stmt(stmt, &mut local_bound, env, &mut free_vars);
            }
        }
        _ => {}
    }
    free_vars
}

pub(crate) fn collect_and_validate_closure_captures(
    env: &ConsentEnv,
    closure_name: &str,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Vec<(usize, String)> {
    if !matches!(value, Expr::Closure { .. } | Expr::Lambda { .. }) {
        return Vec::new();
    }
    let captured = collect_closure_free_vars(env, value);
    if captured.is_empty() {
        return Vec::new();
    }
    validate_captured_vars_tenure(env, closure_name, &captured, span, errors);
    env.resolve_capture_targets(&captured)
}

pub(crate) fn validate_captured_vars_tenure(
    env: &ConsentEnv,
    closure_label: &str,
    captured: &[String],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    for var_name in captured {
        if let Some(info) = env.get_ownership(var_name) {
            if info.state == OwnershipState::Ghosted {
                let ghosted_line = info.ghosted_line_or_zero();
                let to_name = info.ghosted_target_or("someone");
                errors.push(consent_err(
                    format!(
                        "📋 CASE #C-001 | CAPTURE VIOLATION: Closure '{closure_label}' captures \
                         variable '{var_name}', but it was already ghosted to '{to_name}' (line {ghosted_line}). \
                         You can't capture a ghost! 👻"
                    ),
                    Some(*span),
                ));
            }
            if env.type_has_reference_in_env(&info.ty) {
                errors.push(consent_err(
                    format!(
                        "📋 CASE #C-002 | CAPTURE TENURE WARNING: Closure '{closure_label}' captures \
                         reference variable '{var_name}'. If this closure escapes the current scope, \
                         the reference may dangle. Handle with care! 📎"
                    ),
                    Some(*span),
                ));
            }
        }
    }
}

/// Fast syntactic guard returning true only if `expr` could contain or evaluate to a closure/lambda
/// that needs holder-attached capture tracking.
#[inline]
pub(crate) fn expr_may_contain_closure(expr: &Expr) -> bool {
    match expr {
        Expr::Closure { .. } | Expr::Lambda { .. } => true,
        Expr::Rebound { value: inner, .. }
        | Expr::Cast { value: inner, .. }
        | Expr::Some { value: inner, .. }
        | Expr::Ok { value: inner, .. }
        | Expr::Err { value: inner, .. }
        | Expr::TryPropagate { value: inner, .. } => expr_may_contain_closure(inner),
        Expr::StructLit { fields, .. } => fields.iter().any(|(_, v)| expr_may_contain_closure(v)),
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            elements.iter().any(expr_may_contain_closure)
        }
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .any(|(k, v)| expr_may_contain_closure(k) || expr_may_contain_closure(v)),
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            super::tail_expr_of_stmts(then_body).is_some_and(expr_may_contain_closure)
                || super::tail_expr_of_stmts(else_body).is_some_and(expr_may_contain_closure)
        }
        Expr::MatchExpr { arms, .. } => arms
            .iter()
            .any(|a| super::tail_expr_of_stmts(&a.body).is_some_and(expr_may_contain_closure)),
        _ => false,
    }
}

/// Recursively inspects `value` for closures/lambdas (including inside structs, tuples, arrays,
/// options, results, and branch tails), validates capture tenures, and attaches captured borrows
/// or inner-scope capture flings to `holders`.
pub(crate) fn attach_closure_captures_to_holders(
    env: &mut ConsentEnv,
    holders: &[BorrowPath],
    fallback_label: &str,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    match value {
        Expr::Closure { .. } | Expr::Lambda { .. } => {
            let captured = collect_closure_free_vars(env, value);
            if captured.is_empty() {
                return;
            }
            let primary_name = holders
                .first()
                .filter(|hp| !hp.projections.contains(&Projection::Deref))
                .map(|hp| hp.root_var().to_string());
            let label = match primary_name.as_deref() {
                Some(name) => name,
                None => fallback_label,
            };
            if let Some(ref cname) = primary_name {
                let targets = env.resolve_capture_targets(&captured);
                env.set_scoped_captures(cname, targets);
            }
            validate_captured_vars_tenure(env, label, &captured, span, errors);

            let ref_srcs: Vec<String> = captured
                .iter()
                .filter(|v| {
                    env.lookup(v)
                        .is_some_and(|info| env.type_can_hold_borrows(&info.ty))
                })
                .cloned()
                .collect();
            if !ref_srcs.is_empty() && !holders.is_empty() {
                env.attach_fling_ids_and_sources_to_holders(holders, &[], &ref_srcs);
            }

            for cap_var in &captured {
                let cap_depth = env.lookup_scope_depth(cap_var);
                for hp in holders {
                    if env.is_ref_out_param(hp.root_var()) {
                        report_dangling_ref(env, cap_var, span, errors);
                        for (orig, _) in env.borrower_all_local_origins(cap_var) {
                            report_dangling_ref(env, &orig, span, errors);
                        }
                    } else if !hp.projections.contains(&Projection::Deref) {
                        if let (Some(hd), Some(cd)) =
                            (env.lookup_scope_depth(hp.root_var()), cap_depth)
                        {
                            if hd < cd {
                                let fid = env.add_fr_fling_path(
                                    BorrowPath::var(cap_var.as_str()),
                                    hp.root_var(),
                                    span.line,
                                );
                                if !hp.is_whole_var() {
                                    env.set_fling_holder_path(fid, hp.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
        Expr::Rebound { value: inner, .. }
        | Expr::Cast { value: inner, .. }
        | Expr::Some { value: inner, .. }
        | Expr::Ok { value: inner, .. }
        | Expr::Err { value: inner, .. }
        | Expr::TryPropagate { value: inner, .. } => {
            attach_closure_captures_to_holders(env, holders, fallback_label, inner, span, errors);
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                attach_closure_captures_to_holders(env, holders, fallback_label, v, span, errors);
            }
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for el in elements {
                attach_closure_captures_to_holders(env, holders, fallback_label, el, span, errors);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                attach_closure_captures_to_holders(env, holders, fallback_label, k, span, errors);
                attach_closure_captures_to_holders(env, holders, fallback_label, v, span, errors);
            }
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            for body in [then_body.as_slice(), else_body.as_slice()] {
                if let Some(tail) = super::tail_expr_of_stmts(body) {
                    attach_closure_captures_to_holders(
                        env,
                        holders,
                        fallback_label,
                        tail,
                        span,
                        errors,
                    );
                }
            }
        }
        Expr::MatchExpr { arms, .. } => {
            for arm in arms {
                if let Some(tail) = super::tail_expr_of_stmts(&arm.body) {
                    attach_closure_captures_to_holders(
                        env,
                        holders,
                        fallback_label,
                        tail,
                        span,
                        errors,
                    );
                }
            }
        }
        _ => {}
    }
}

impl ConsentEnv {
    pub(crate) fn set_scoped_captures(
        &mut self,
        closure_name: &str,
        targets: Vec<(usize, String)>,
    ) {
        if let Some(info) = self.lookup_mut(closure_name) {
            info.captured_targets = targets;
        }
    }

    pub(crate) fn resolve_capture_targets(&self, var_names: &[String]) -> Vec<(usize, String)> {
        var_names
            .iter()
            .filter_map(|v| self.lookup_scope_depth(v).map(|d| (d, v.clone())))
            .collect()
    }

    pub fn get_captures(&self, closure_name: &str) -> Option<Vec<String>> {
        let info = self.lookup(closure_name)?;
        if info.captured_targets.is_empty() {
            None
        } else {
            Some(
                info.captured_targets
                    .iter()
                    .map(|(_, n)| n.clone())
                    .collect(),
            )
        }
    }

    #[inline]
    pub(crate) fn is_single_use_closure_var(&self, name: &str) -> bool {
        self.lookup(name)
            .is_some_and(|info| info.is_single_use_closure)
    }

    #[inline]
    pub(crate) fn mark_single_use_closure_var(&mut self, name: &str) {
        if let Some(info) = self.lookup_mut(name) {
            info.is_single_use_closure = true;
        }
    }
}

pub(crate) fn is_unconditional_block_if_expr(condition: &Expr, else_body: &[Stmt]) -> bool {
    else_body.is_empty() && matches!(condition, Expr::BoolLit { value: true, .. })
}

pub(crate) fn expr_can_yield_once_closure(expr: &Expr) -> bool {
    match expr {
        Expr::Closure { .. } | Expr::Lambda { .. } => true,
        Expr::Cast { value, .. } => expr_can_yield_once_closure(value),
        Expr::IfExpr {
            condition,
            else_body,
            ..
        } => is_unconditional_block_if_expr(condition, else_body),
        _ => false,
    }
}

pub(crate) fn expr_is_inline_closure(expr: &Expr) -> bool {
    expr_can_yield_once_closure(expr)
}

pub(crate) fn is_once_closure_ident(env: &ConsentEnv, expr: &Expr) -> bool {
    match expr {
        Expr::Ident { name, .. } => env.is_single_use_closure_var(name),
        Expr::Cast { value, .. } => is_once_closure_ident(env, value),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } if is_unconditional_block_if_expr(condition, else_body) => {
            super::tail_expr_of_stmts(then_body).is_some_and(|t| is_once_closure_ident(env, t))
        }
        _ => false,
    }
}

pub(crate) fn check_rebound_consent(
    env: &mut ConsentEnv,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let was_once_var = is_once_closure_ident(env, value);
    env.last_closure_was_single_use = false;
    check_expr_use(env, value, errors);
    let inline_once = expr_is_inline_closure(value) && env.last_closure_was_single_use;
    let val_ty = infer_consent_expr_type(env, value);
    if was_once_var || inline_once || env.type_is_single_use_or_crashout(&val_ty) {
        errors.push(consent_err(
            "HR VIOLATION: Cannot `rebound` (clone) a single-use Task, Crashout resource, or \
             single-use consuming closure — single-consumption resources have no duplicate keys!"
                .to_string(),
            Some(*span),
        ));
    }
}

pub(crate) fn check_scrutinee_extract_move(
    env: &mut ConsentEnv,
    scrutinee: &Expr,
    scrut_ty: &HrType,
    arms: &[crate::ast::MatchArm],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if env.match_arms_extract_single_use(scrut_ty, arms) {
        let resolved = env.resolve_type(scrut_ty);
        if let HrType::Named(ename) | HrType::Generic(ename, _) = &resolved {
            if env.has_crashout_impl(ename) {
                check_expr_use(env, scrutinee, errors);
                errors.push(consent_err(
                    format!(
                        "HR VIOLATION: Cannot destructure single-use or Crashout payload out of \
                         '{ename}' because '{ename}' implements Crashout!"
                    ),
                    Some(*span),
                ));
                return;
            }
        }
        check_move_or_copy(env, "<match>", scrutinee, span, errors);
    } else {
        check_expr_use(env, scrutinee, errors);
    }
}

pub(crate) fn report_once_closure_escape(span: &Span, errors: &mut Vec<HrError>) {
    errors.push(consent_err(
        "HR VIOLATION: Single-use consuming closure moves an outer single-use or Crashout \
         capture and cannot be passed, stored, or returned as a reusable function value — \
         invoke it directly at most once!"
            .to_string(),
        Some(*span),
    ));
}

pub(crate) fn check_callee_consent(
    env: &mut ConsentEnv,
    callee: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if is_once_closure_ident(env, callee) {
        let mut inner = callee;
        while let Expr::Cast { value, .. } | Expr::Rebound { value, .. } = inner {
            inner = value;
        }
        check_move_or_copy(env, "<call_once>", inner, span, errors);
    } else {
        check_expr_use(env, callee, errors);
    }
}

/// Checks a value expression stored into a container/struct/enum/return (`target_label`), moving
/// single-use/`Crashout` values and rejecting single-use consuming closures escaping as `Fn` values.
pub(crate) fn check_escaped_value_or_move(
    env: &mut ConsentEnv,
    target_label: &str,
    expr: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let was_once_var = is_once_closure_ident(env, expr);
    env.last_closure_was_single_use = false;
    if was_once_var || env.type_is_single_use_or_crashout(&infer_consent_expr_type(env, expr)) {
        check_move_or_copy(env, target_label, expr, span, errors);
    } else {
        check_expr_use(env, expr, errors);
    }
    if was_once_var || (expr_is_inline_closure(expr) && env.last_closure_was_single_use) {
        report_once_closure_escape(span, errors);
    }
}

/// Checks an argument expression (`moves_by_val`) while rejecting single-use consuming closures.
pub(crate) fn check_arg_consent_with_once_guard(
    env: &mut ConsentEnv,
    target_label: &str,
    arg: &Expr,
    moves_by_val: bool,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let was_once_var = is_once_closure_ident(env, arg);
    env.last_closure_was_single_use = false;
    if moves_by_val || was_once_var {
        check_move_or_copy(env, target_label, arg, span, errors);
    } else {
        check_expr_use(env, arg, errors);
    }
    if was_once_var || (expr_is_inline_closure(arg) && env.last_closure_was_single_use) {
        report_once_closure_escape(span, errors);
    }
}

/// Checks a `Closure` or `Lambda` in its own lexical parameter scope, rejecting any returned
/// borrow of a closure by-value parameter or closure-local variable while preserving outer flings.
pub(crate) fn check_closure_expr_consent(
    env: &mut ConsentEnv,
    params: &[Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[Stmt]>,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let mut outer_owned_single_use: Vec<(usize, String)> = Vec::new();
    for (s_idx, sc) in env.scopes.iter().enumerate() {
        for (vname, info) in sc {
            if info.state == OwnershipState::Owned
                && (env.type_is_single_use_or_crashout(&info.ty)
                    || env.is_single_use_closure_var(vname))
            {
                outer_owned_single_use.push((s_idx, vname.clone()));
            }
        }
    }

    let ghost_log_start = env.ghost_events.len();
    env.push_scope();
    let cl_depth = env.scope_depth();
    let mut ref_params = FxHashSet::default();
    for p in params {
        let rty = env.resolve_type(&p.ty);
        if matches!(rty, HrType::Ref(..) | HrType::RefMut(..))
            || env.type_has_reference_in_env(&rty)
        {
            ref_params.insert(p.name.clone());
        }
        env.define(&p.name, rty, p.span.line);
        record_consent_mutability(env, &p.name, p.is_mutable);
    }
    env.closure_return_scopes
        .push((cl_depth, ref_params.clone()));

    if let Some(expr) = body_expr {
        check_closure_tail_expr(env, expr, cl_depth, &ref_params, span, errors);
    } else if let Some(stmts) = body_stmts {
        super::scope_escape::run_branch_stmts_with_mode(
            env,
            stmts,
            Some(cl_depth),
            &ref_params,
            super::scope_escape::BranchValueMode::EscapedValue,
            errors,
        );
    }

    env.closure_return_scopes.pop();
    env.preserve_closure_outer_flings(cl_depth);
    env.pop_scope();
    trim_consent_mut_scopes(env);

    let mut consumed_outer = false;
    for (s_idx, vname) in outer_owned_single_use {
        let state_after = env
            .scopes
            .get(s_idx)
            .and_then(|sc| sc.get(&vname))
            .map(|i| i.state.clone());
        let logged_ghost = env.ghost_events[ghost_log_start..]
            .iter()
            .any(|(gs, gn)| *gs == s_idx && gn == &vname);
        if logged_ghost
            || state_after
                .as_ref()
                .is_some_and(|st| *st != OwnershipState::Owned)
        {
            consumed_outer = true;
            env.ghost(&vname, span.line, "<closure>");
        }
    }
    env.last_closure_was_single_use = consumed_outer;
}

fn check_closure_tail_expr(
    env: &mut ConsentEnv,
    expr: &Expr,
    cl_depth: usize,
    ref_params: &FxHashSet<String>,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    match expr {
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            if is_unconditional_block_if_expr(condition, else_body) {
                super::scope_escape::run_branch_stmts_with_mode(
                    env,
                    then_body,
                    Some(cl_depth),
                    ref_params,
                    super::scope_escape::BranchValueMode::EscapedValue,
                    errors,
                );
            } else {
                check_expr_use(env, condition, errors);
                check_and_merge_branch_bodies(
                    env,
                    &[then_body.as_slice(), else_body.as_slice()],
                    Some(cl_depth),
                    ref_params,
                    errors,
                );
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            let scrut_ty = infer_consent_expr_type(env, scrutinee);
            check_scrutinee_extract_move(env, scrutinee, &scrut_ty, arms, span, errors);
            check_and_merge_match_arms(env, scrutinee, arms, Some(cl_depth), ref_params, errors);
        }
        Expr::Some { value: inner, .. }
        | Expr::Ok { value: inner, .. }
        | Expr::Err { value: inner, .. }
        | Expr::Cast { value: inner, .. }
        | Expr::TryPropagate { value: inner, .. } => {
            check_closure_tail_expr(env, inner, cl_depth, ref_params, span, errors);
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for el in elements {
                check_closure_tail_expr(env, el, cl_depth, ref_params, span, errors);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                check_closure_tail_expr(env, v, cl_depth, ref_params, span, errors);
            }
        }
        _ => {
            let was_once = is_once_closure_ident(env, expr);
            env.last_closure_was_single_use = false;
            if was_once || env.type_is_single_use_or_crashout(&infer_consent_expr_type(env, expr)) {
                check_move_or_copy(env, "<closure_ret>", expr, span, errors);
            } else {
                check_expr_use(env, expr, errors);
            }
            if was_once || (expr_is_inline_closure(expr) && env.last_closure_was_single_use) {
                report_once_closure_escape(span, errors);
            }
            let ctx = super::EscapeDepthCtx {
                min_depth: cl_depth,
                max_depth: env.scope_depth(),
                ref_params,
                span,
            };
            check_expr_escapes_depth(env, expr, ctx, &FxHashSet::default(), errors);
        }
    }
}

fn bind_pat_names_vec(pat: &Pattern, bound: &mut Vec<String>) {
    match pat {
        Pattern::Ident(n) => bound.push(n.clone()),
        Pattern::Some(i) | Pattern::Ok(i) | Pattern::Err(i) => bind_pat_names_vec(i, bound),
        Pattern::Tuple(ps) | Pattern::Variant { bindings: ps, .. } => {
            for p in ps {
                bind_pat_names_vec(p, bound);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                bind_pat_names_vec(p, bound);
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}

pub(crate) fn collect_free_vars_scoped_stmt(
    stmt: &Stmt,
    bound: &mut Vec<String>,
    env: &ConsentEnv,
    out: &mut Vec<String>,
) {
    match stmt {
        Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
            collect_free_vars_scoped_expr(value, bound, env, out);
            bound.push(name.clone());
        }
        Stmt::Destructure { pattern, value, .. } => {
            collect_free_vars_scoped_expr(value, bound, env, out);
            bind_pat_names_vec(pattern, bound);
        }
        Stmt::Assignment { target, value, .. } => {
            collect_free_vars_scoped_expr(target, bound, env, out);
            collect_free_vars_scoped_expr(value, bound, env, out);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            collect_free_vars_scoped_expr(expr, bound, env, out);
        }
        Stmt::ReadIn { target, .. } => {
            if !bound.iter().any(|b| b == target)
                && env.lookup(target).is_some()
                && !out.iter().any(|o| o == target)
            {
                out.push(target.clone());
            }
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_free_vars_scoped_expr(condition, bound, env, out);
            let saved = bound.len();
            for s in then_body {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
            for (c, b) in else_if_clauses {
                collect_free_vars_scoped_expr(c, bound, env, out);
                for s in b {
                    collect_free_vars_scoped_stmt(s, bound, env, out);
                }
                bound.truncate(saved);
            }
            if let Some(eb) = else_body {
                for s in eb {
                    collect_free_vars_scoped_stmt(s, bound, env, out);
                }
                bound.truncate(saved);
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_free_vars_scoped_expr(condition, bound, env, out);
            let saved = bound.len();
            for s in body {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
        }
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            collect_free_vars_scoped_expr(iterable, bound, env, out);
            let saved = bound.len();
            bound.push(variable.clone());
            for s in body {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
        }
        Stmt::Loop { body: inner, .. } | Stmt::Block { stmts: inner, .. } => {
            let saved = bound.len();
            for s in inner {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
        }
        Stmt::Return { value: Some(e), .. } | Stmt::Break { value: Some(e), .. } => {
            collect_free_vars_scoped_expr(e, bound, env, out);
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_free_vars_scoped_expr(scrutinee, bound, env, out);
            for arm in arms {
                let saved = bound.len();
                bind_pat_names_vec(&arm.pattern, bound);
                for s in &arm.body {
                    collect_free_vars_scoped_stmt(s, bound, env, out);
                }
                bound.truncate(saved);
            }
        }
        Stmt::Return { value: None, .. }
        | Stmt::Break { value: None, .. }
        | Stmt::Continue { .. }
        | Stmt::Ghosted { .. } => {}
    }
}

pub(crate) fn collect_free_vars_scoped_expr(
    expr: &Expr,
    bound: &mut Vec<String>,
    env: &ConsentEnv,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Ident { name, .. } => {
            if !bound.iter().any(|b| b == name)
                && env.lookup(name).is_some()
                && !out.iter().any(|o| o == name)
            {
                out.push(name.clone());
            }
        }
        Expr::SelfRef { .. } => {
            let me = crate::middle::PARAM_SELF;
            if !bound.iter().any(|b| b == me)
                && env.lookup(me).is_some()
                && !out.iter().any(|o| o == me)
            {
                out.push(me.to_string());
            }
        }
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
        } => {
            collect_free_vars_scoped_expr(left, bound, env, out);
            collect_free_vars_scoped_expr(right, bound, env, out);
        }
        Expr::UnaryOp { operand: e, .. }
        | Expr::FieldAccess { object: e, .. }
        | Expr::Ref { value: e, .. }
        | Expr::RefMut { value: e, .. }
        | Expr::Deref { value: e, .. }
        | Expr::Rebound { value: e, .. }
        | Expr::Cast { value: e, .. }
        | Expr::Length { value: e, .. }
        | Expr::TryPropagate { value: e, .. }
        | Expr::Some { value: e, .. }
        | Expr::Ok { value: e, .. }
        | Expr::Err { value: e, .. }
        | Expr::Withdraw { collection: e, .. }
        | Expr::Loot { handle: e, .. } => collect_free_vars_scoped_expr(e, bound, env, out),
        Expr::Call { callee, args, .. } => {
            collect_free_vars_scoped_expr(callee, bound, env, out);
            for a in args {
                collect_free_vars_scoped_expr(a, bound, env, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_free_vars_scoped_expr(receiver, bound, env, out);
            for a in args {
                collect_free_vars_scoped_expr(a, bound, env, out);
            }
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for el in elements {
                collect_free_vars_scoped_expr(el, bound, env, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_free_vars_scoped_expr(v, bound, env, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_free_vars_scoped_expr(k, bound, env, out);
                collect_free_vars_scoped_expr(v, bound, env, out);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_free_vars_scoped_expr(condition, bound, env, out);
            let saved = bound.len();
            for s in then_body {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
            for s in else_body {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_free_vars_scoped_expr(scrutinee, bound, env, out);
            for arm in arms {
                let saved = bound.len();
                bind_pat_names_vec(&arm.pattern, bound);
                for s in &arm.body {
                    collect_free_vars_scoped_stmt(s, bound, env, out);
                }
                bound.truncate(saved);
            }
        }
        Expr::Closure {
            params: inner_ps,
            body,
            ..
        } => {
            let saved = bound.len();
            for p in inner_ps {
                bound.push(p.name.clone());
            }
            collect_free_vars_scoped_expr(body, bound, env, out);
            bound.truncate(saved);
        }
        Expr::Lambda {
            params: inner_ps,
            body,
            ..
        } => {
            let saved = bound.len();
            for p in inner_ps {
                bound.push(p.name.clone());
            }
            for s in body {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
        }
        Expr::SideQuest { body, .. } => {
            let saved = bound.len();
            for s in body {
                collect_free_vars_scoped_stmt(s, bound, env, out);
            }
            bound.truncate(saved);
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let crate::ast::StringPart::Expr(e) = part {
                    collect_free_vars_scoped_expr(e, bound, env, out);
                }
            }
        }
        Expr::TemplateLit { source, span } => {
            if let Some(parts) =
                crate::middle::parse_template_interpolation_parts_with_span(source, *span)
            {
                for part in &parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        collect_free_vars_scoped_expr(e, bound, env, out);
                    }
                }
            }
        }
        _ => {}
    }
}
