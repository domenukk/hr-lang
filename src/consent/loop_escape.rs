//! Loop backedge and cross-iteration dangling reference verification for `consent`
//! (`#![no_std]` `core` + `alloc`).

use alloc::{format, string::String, vec::Vec};

use super::{
    consent_err,
    env::{BorrowPath, ConsentEnv},
    extract_borrow_path, is_weak_index_target,
    scope_escape::{
        collect_pat_names, path_overwrites, push_unique_escaped, EscapedBorrow, LoopEscapeState,
    },
};
use crate::{
    ast::{types::HrType, Expr, Stmt},
    borrow_checker::place::Projection,
    error::HrError,
    rustc_hash::FxHashSet,
    span::Span,
};

/// Checks whether `holder` can be read along any path in `condition` or `body` before being
/// overwritten (detecting cross-iteration dangling references inside loops).
pub(crate) fn check_loop_backedge_dangling(
    env: &ConsentEnv,
    condition: Option<&Expr>,
    body: &[Stmt],
    backedge: &[EscapedBorrow],
    errors: &mut Vec<HrError>,
) {
    for eb in backedge {
        if let Some(cond) = condition {
            if let Some(sp) = expr_reads_holder(env, cond, &eb.holder) {
                report_loop_dangling(eb, sp, errors);
                continue;
            }
        }
        let mut shadowed = FxHashSet::default();
        let (_, read_span) = stmts_read_before_overwrite(env, body, &eb.holder, &mut shadowed);
        if let Some(sp) = read_span {
            report_loop_dangling(eb, sp, errors);
        }
    }
}

fn report_loop_dangling(eb: &EscapedBorrow, span: Span, errors: &mut Vec<HrError>) {
    errors.push(consent_err(
        format!(
            "RESTRAINING ORDER: '{}' holds a reference to loop-local '{}' (line {}) which is \
             dropped at the end of the previous loop iteration! 🚷",
            eb.holder, eb.dead_local, eb.line
        ),
        Some(span),
    ));
}

/// Returns `(definitely_killed_or_exits, first_read_span_before_kill)`.
fn stmts_read_before_overwrite(
    env: &ConsentEnv,
    stmts: &[Stmt],
    holder: &BorrowPath,
    shadowed: &mut FxHashSet<String>,
) -> (bool, Option<Span>) {
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(sp) = expr_reads_holder(env, value, holder) {
                        return (false, Some(sp));
                    }
                }
                if name == holder.root_var() {
                    shadowed.insert(name.clone());
                }
            }
            Stmt::Assignment { target, value, .. } => {
                if shadowed.contains(holder.root_var()) {
                    continue;
                }
                if let Some(sp) = expr_reads_index_subexprs(env, target, holder) {
                    return (false, Some(sp));
                }
                if let Some(sp) = expr_reads_holder(env, value, holder) {
                    return (false, Some(sp));
                }
                if !is_weak_index_target(target) {
                    if let Some(tp) = extract_borrow_path(env, target) {
                        if !tp.projections.contains(&Projection::Deref)
                            && path_overwrites(&tp, holder)
                        {
                            return (true, None);
                        }
                    }
                }
            }
            Stmt::ReadIn { target, .. } => {
                if !shadowed.contains(holder.root_var()) && target == holder.root_var() {
                    return (true, None);
                }
            }
            Stmt::ExprStmt { expr, .. }
            | Stmt::Print { expr, .. }
            | Stmt::PrintErr { expr, .. } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(sp) = expr_reads_holder(env, expr, holder) {
                        return (false, Some(sp));
                    }
                }
            }
            Stmt::Return { value, .. } | Stmt::Break { value, .. } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(v) = value {
                        if let Some(sp) = expr_reads_holder(env, v, holder) {
                            return (false, Some(sp));
                        }
                    }
                }
                return (true, None);
            }
            Stmt::Continue { .. } => return (false, None),
            Stmt::Block { stmts: inner, .. } => {
                let mut inner_sh = shadowed.clone();
                let (killed, read) = stmts_read_before_overwrite(env, inner, holder, &mut inner_sh);
                if read.is_some() || killed {
                    return (killed, read);
                }
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(sp) = expr_reads_holder(env, condition, holder) {
                        return (false, Some(sp));
                    }
                }
                let (t_kill, t_read) =
                    stmts_read_before_overwrite(env, then_body, holder, &mut shadowed.clone());
                if t_read.is_some() {
                    return (false, t_read);
                }
                let mut all_kill = t_kill;
                for (ec, eb) in else_if_clauses {
                    if !shadowed.contains(holder.root_var()) {
                        if let Some(sp) = expr_reads_holder(env, ec, holder) {
                            return (false, Some(sp));
                        }
                    }
                    let (ek, er) =
                        stmts_read_before_overwrite(env, eb, holder, &mut shadowed.clone());
                    if er.is_some() {
                        return (false, er);
                    }
                    all_kill &= ek;
                }
                if let Some(els) = else_body {
                    let (ek, er) =
                        stmts_read_before_overwrite(env, els, holder, &mut shadowed.clone());
                    if er.is_some() {
                        return (false, er);
                    }
                    all_kill &= ek;
                } else {
                    all_kill = false;
                }
                if all_kill {
                    return (true, None);
                }
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(sp) = expr_reads_holder(env, scrutinee, holder) {
                        return (false, Some(sp));
                    }
                }
                let mut all_kill = !arms.is_empty();
                for arm in arms {
                    let mut arm_sh = shadowed.clone();
                    collect_pat_names(&arm.pattern, &mut arm_sh);
                    let (ak, ar) = stmts_read_before_overwrite(env, &arm.body, holder, &mut arm_sh);
                    if ar.is_some() {
                        return (false, ar);
                    }
                    all_kill &= ak;
                }
                if all_kill {
                    return (true, None);
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(sp) = expr_reads_holder(env, condition, holder) {
                        return (false, Some(sp));
                    }
                }
                let (_, br) = stmts_read_before_overwrite(env, body, holder, &mut shadowed.clone());
                if br.is_some() {
                    return (false, br);
                }
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(sp) = expr_reads_holder(env, iterable, holder) {
                        return (false, Some(sp));
                    }
                }
                let mut f_sh = shadowed.clone();
                f_sh.insert(variable.clone());
                let (_, br) = stmts_read_before_overwrite(env, body, holder, &mut f_sh);
                if br.is_some() {
                    return (false, br);
                }
            }
            Stmt::Loop { body, .. } => {
                let (lk, lr) =
                    stmts_read_before_overwrite(env, body, holder, &mut shadowed.clone());
                if lr.is_some() || lk {
                    return (lk, lr);
                }
            }
            Stmt::Destructure { pattern, value, .. } => {
                if !shadowed.contains(holder.root_var()) {
                    if let Some(sp) = expr_reads_holder(env, value, holder) {
                        return (false, Some(sp));
                    }
                }
                collect_pat_names(pattern, shadowed);
            }
            Stmt::Ghosted { .. } => {}
        }
    }
    (false, None)
}

fn expr_reads_index_subexprs(env: &ConsentEnv, expr: &Expr, holder: &BorrowPath) -> Option<Span> {
    match expr {
        Expr::FieldAccess { object, .. } | Expr::Deref { value: object, .. } => {
            expr_reads_index_subexprs(env, object, holder)
        }
        Expr::Index { object, index, .. } => expr_reads_index_subexprs(env, object, holder)
            .or_else(|| expr_reads_holder(env, index, holder)),
        _ => None,
    }
}

pub(crate) fn expr_reads_holder(
    env: &ConsentEnv,
    expr: &Expr,
    holder: &BorrowPath,
) -> Option<Span> {
    match expr {
        Expr::Ident { .. } | Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => {
            if let Some(p) = extract_borrow_path(env, expr) {
                if p.conflicts_with(holder) {
                    return Some(expr.span());
                }
                return expr_reads_index_subexprs(env, expr, holder);
            }
            match expr {
                Expr::FieldAccess { object: e, .. } | Expr::Deref { value: e, .. } => {
                    expr_reads_holder(env, e, holder)
                }
                Expr::Index { object, index, .. } => expr_reads_holder(env, object, holder)
                    .or_else(|| expr_reads_holder(env, index, holder)),
                _ => None,
            }
        }
        Expr::BinaryOp { left, right, .. }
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
        } => expr_reads_holder(env, left, holder).or_else(|| expr_reads_holder(env, right, holder)),
        Expr::UnaryOp { operand: e, .. }
        | Expr::Ref { value: e, .. }
        | Expr::RefMut { value: e, .. }
        | Expr::Rebound { value: e, .. }
        | Expr::Some { value: e, .. }
        | Expr::Ok { value: e, .. }
        | Expr::Err { value: e, .. }
        | Expr::Cast { value: e, .. }
        | Expr::Length { value: e, .. }
        | Expr::TryPropagate { value: e, .. }
        | Expr::Withdraw { collection: e, .. }
        | Expr::Loot { handle: e, .. } => expr_reads_holder(env, e, holder),
        Expr::Call { callee, args, .. } => expr_reads_holder(env, callee, holder)
            .or_else(|| args.iter().find_map(|a| expr_reads_holder(env, a, holder))),
        Expr::MethodCall { receiver, args, .. } => expr_reads_holder(env, receiver, holder)
            .or_else(|| args.iter().find_map(|a| expr_reads_holder(env, a, holder))),
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => elements
            .iter()
            .find_map(|e| expr_reads_holder(env, e, holder)),
        Expr::StructLit { fields, .. } => fields
            .iter()
            .find_map(|(_, v)| expr_reads_holder(env, v, holder)),
        Expr::HashMapLit { entries, .. } => entries.iter().find_map(|(k, v)| {
            expr_reads_holder(env, k, holder).or_else(|| expr_reads_holder(env, v, holder))
        }),
        Expr::StringInterpolation { parts, .. } => parts.iter().find_map(|part| match part {
            crate::ast::StringPart::Expr(e) => expr_reads_holder(env, e, holder),
            crate::ast::StringPart::Literal(_) => None,
        }),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => expr_reads_holder(env, condition, holder)
            .or_else(|| {
                stmts_read_before_overwrite(env, then_body, holder, &mut FxHashSet::default()).1
            })
            .or_else(|| {
                stmts_read_before_overwrite(env, else_body, holder, &mut FxHashSet::default()).1
            }),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => expr_reads_holder(env, scrutinee, holder).or_else(|| {
            arms.iter().find_map(|arm| {
                let mut sh = FxHashSet::default();
                collect_pat_names(&arm.pattern, &mut sh);
                stmts_read_before_overwrite(env, &arm.body, holder, &mut sh).1
            })
        }),
        Expr::Closure { params, body, .. } => {
            if params.iter().any(|p| p.name == holder.root_var()) {
                None
            } else {
                expr_reads_holder(env, body, holder)
            }
        }
        Expr::Lambda { params, body, .. } => {
            if params.iter().any(|p| p.name == holder.root_var()) {
                None
            } else {
                stmts_read_before_overwrite(env, body, holder, &mut FxHashSet::default()).1
            }
        }
        _ => None,
    }
}

fn stmts_may_continue_current_loop(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Continue { .. } => true,
        Stmt::Block { stmts: inner, .. } => stmts_may_continue_current_loop(inner),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            stmts_may_continue_current_loop(then_body)
                || else_if_clauses
                    .iter()
                    .any(|(_, b)| stmts_may_continue_current_loop(b))
                || else_body
                    .as_deref()
                    .is_some_and(stmts_may_continue_current_loop)
        }
        Stmt::Match { arms, .. } => arms
            .iter()
            .any(|a| stmts_may_continue_current_loop(&a.body)),
        _ => false,
    })
}

pub(crate) fn run_consent_loop_body(
    env: &mut ConsentEnv,
    condition: Option<&Expr>,
    for_var: Option<(&str, HrType, usize)>,
    body: &[Stmt],
    errors: &mut Vec<HrError>,
) {
    let is_unconditional_loop = condition.is_none() && for_var.is_none();
    let for_var_is_copy = for_var.as_ref().is_none_or(|(_, ty, _)| {
        let rty = env.resolve_type(ty);
        !matches!(rty, HrType::Void)
            && !env.type_can_hold_borrows(&rty)
            && env.type_has_plot_armor(&rty)
    });
    if !is_unconditional_loop
        && for_var_is_copy
        && env.can_check_branches_in_place()
        && condition.is_none_or(|c| !super::expr_contains_borrow_or_closure(c))
        && !body.iter().any(super::stmt_contains_borrow_or_closure)
    {
        if let Some(cond) = condition {
            super::check_expr_use(env, cond, errors);
        }
        env.push_scope();
        if let Some((var, ty, line)) = for_var {
            let rty = env.resolve_type(&ty);
            env.define(var, rty, line);
            super::record_consent_mutability(env, var, false);
        }
        for stmt in body {
            super::check_stmt(env, stmt, errors);
        }
        env.pop_scope();
        super::trim_consent_mut_scopes(env);
        return;
    }

    let pre_escaped = env.escaped_dangling.clone();
    let mut outer_owned_single_use: Vec<(usize, String)> = Vec::new();
    for (s_idx, sc) in env.scopes.iter().enumerate() {
        for (vname, info) in sc {
            if info.state == super::env::OwnershipState::Owned
                && (env.type_is_single_use_or_crashout(&info.ty)
                    || env.is_single_use_closure_var(vname))
            {
                outer_owned_single_use.push((s_idx, vname.clone()));
            }
        }
    }
    let ghost_log_start = env.ghost_events.len();
    if let Some(cond) = condition {
        super::check_expr_use(env, cond, errors);
    }
    let loop_scope_depth = env.scope_depth() + 1;
    env.loop_escape_stack.push(LoopEscapeState {
        loop_scope_depth,
        on_break: Vec::new(),
        on_continue: Vec::new(),
    });

    env.push_scope();
    if let Some((var, ty, line)) = for_var {
        let rty = env.resolve_type(&ty);
        env.define(var, rty, line);
        super::record_consent_mutability(env, var, false);
    }
    for stmt in body {
        super::check_stmt(env, stmt, errors);
    }
    let body_falls_through = !super::block_always_diverges(body);
    let has_loop_backedge = body_falls_through || stmts_may_continue_current_loop(body);
    env.pop_scope();
    super::trim_consent_mut_scopes(env);

    if has_loop_backedge {
        for (s_idx, vname) in outer_owned_single_use {
            let logged = env.ghost_events[ghost_log_start..]
                .iter()
                .any(|(gs, gn)| *gs == s_idx && gn == &vname);
            let still_owned = env
                .scopes
                .get(s_idx)
                .and_then(|sc| sc.get(&vname))
                .is_some_and(|i| i.state == super::env::OwnershipState::Owned);
            if logged || !still_owned {
                errors.push(consent_err(
                    format!(
                        "HR VIOLATION: Single-use or Crashout variable '{vname}' is moved inside \
                         a loop and would already be ghosted on the next iteration!"
                    ),
                    None,
                ));
            }
        }
    }

    let loop_frame = env.loop_escape_stack.pop();
    let fallthrough_escaped = core::mem::take(&mut env.escaped_dangling);

    let mut backedge: Vec<EscapedBorrow> = Vec::new();
    if body_falls_through {
        for eb in &fallthrough_escaped {
            if !pre_escaped.contains(eb) {
                push_unique_escaped(&mut backedge, eb.clone());
            }
        }
    }
    if let Some(ref frame) = loop_frame {
        for eb in &frame.on_continue {
            if !pre_escaped.contains(eb) {
                push_unique_escaped(&mut backedge, eb.clone());
            }
        }
    }
    if !backedge.is_empty() {
        check_loop_backedge_dangling(env, condition, body, &backedge, errors);
    }

    env.escaped_dangling = pre_escaped;
    if !is_unconditional_loop {
        for eb in backedge {
            push_unique_escaped(&mut env.escaped_dangling, eb);
        }
    }
    if let Some(frame) = loop_frame {
        for eb in frame.on_break {
            push_unique_escaped(&mut env.escaped_dangling, eb);
        }
    }
}
