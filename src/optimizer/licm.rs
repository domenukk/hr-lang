//! Loop-invariant code motion (LICM) and modified-variable analysis for HR-Lang AST.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};

use super::OverflowMode;
use crate::{
    ast::{types::HrType, BinOp, Expr, Pattern, Stmt, UnaryOp},
    rustc_hash::{FxHashMap, FxHashSet},
};

pub(crate) fn collect_destructure_pattern_vars(pattern: &Pattern, out: &mut Vec<String>) {
    match pattern {
        Pattern::Ident(name) => out.push(name.clone()),
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
            collect_destructure_pattern_vars(inner, out);
        }
        Pattern::Tuple(pats) | Pattern::Variant { bindings: pats, .. } => {
            for p in pats {
                collect_destructure_pattern_vars(p, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_destructure_pattern_vars(p, out);
            }
        }
        Pattern::Wildcard | Pattern::Literal(_) | Pattern::None => {}
    }
}

pub(crate) fn insert_destructure_pattern_vars(pattern: &Pattern, set: &mut FxHashSet<String>) {
    let mut bound = Vec::new();
    collect_destructure_pattern_vars(pattern, &mut bound);
    for name in bound {
        set.insert(name);
    }
}

#[inline]
fn is_primitive_copy_type(ty: &HrType) -> bool {
    matches!(
        ty,
        HrType::Int | HrType::Float | HrType::Bool | HrType::Char
    )
}

pub(crate) fn extract_base_var_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::FieldAccess { object, .. }
        | Expr::Index { object, .. }
        | Expr::Deref { value: object, .. } => extract_base_var_name(object),
        _ => None,
    }
}

pub(crate) fn collect_modified_vars_in_expr(expr: &Expr, modified: &mut FxHashSet<String>) {
    match expr {
        Expr::RefMut { value, .. } => {
            if let Some(name) = extract_base_var_name(value) {
                modified.insert(name);
            }
            collect_modified_vars_in_expr(value, modified);
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_modified_vars_in_expr(left, modified);
            collect_modified_vars_in_expr(right, modified);
        }
        Expr::UnaryOp { operand, .. } => collect_modified_vars_in_expr(operand, modified),
        Expr::Call { callee, args, .. } => {
            collect_modified_vars_in_expr(callee, modified);
            for a in args {
                collect_modified_vars_in_expr(a, modified);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            if let Some(name) = extract_base_var_name(receiver) {
                modified.insert(name);
            }
            collect_modified_vars_in_expr(receiver, modified);
            for a in args {
                collect_modified_vars_in_expr(a, modified);
            }
        }
        Expr::FieldAccess { object, .. } => collect_modified_vars_in_expr(object, modified),
        Expr::Index { object, index, .. } => {
            collect_modified_vars_in_expr(object, modified);
            collect_modified_vars_in_expr(index, modified);
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for e in elements {
                collect_modified_vars_in_expr(e, modified);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, fe) in fields {
                collect_modified_vars_in_expr(fe, modified);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_modified_vars_in_expr(k, modified);
                collect_modified_vars_in_expr(v, modified);
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let crate::ast::StringPart::Expr(e) = part {
                    collect_modified_vars_in_expr(e, modified);
                }
            }
        }
        Expr::Closure { body, .. } => {
            collect_modified_vars_in_expr(body, modified);
        }
        Expr::Lambda { body, .. } => {
            for s in body {
                collect_modified_vars_in_stmt(s, modified);
            }
        }
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            collect_modified_vars_in_expr(start, modified);
            collect_modified_vars_in_expr(end, modified);
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_modified_vars_in_expr(condition, modified);
            for s in then_body {
                collect_modified_vars_in_stmt(s, modified);
            }
            for s in else_body {
                collect_modified_vars_in_stmt(s, modified);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_modified_vars_in_expr(scrutinee, modified);
            for arm in arms {
                for s in &arm.body {
                    collect_modified_vars_in_stmt(s, modified);
                }
            }
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            if let Some(name) = extract_base_var_name(collection) {
                modified.insert(name);
            }
            collect_modified_vars_in_expr(collection, modified);
            collect_modified_vars_in_expr(value, modified);
        }
        Expr::Withdraw { collection, .. } => {
            if let Some(name) = extract_base_var_name(collection) {
                modified.insert(name);
            }
            collect_modified_vars_in_expr(collection, modified);
        }
        Expr::SideQuest { body, .. } => {
            for s in body {
                collect_modified_vars_in_stmt(s, modified);
            }
        }
        Expr::Cast { value, .. }
        | Expr::Ref { value, .. }
        | Expr::Deref { value, .. }
        | Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::TryPropagate { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Length { value, .. }
        | Expr::Loot { handle: value, .. } => collect_modified_vars_in_expr(value, modified),
        _ => {}
    }
}

pub(crate) fn collect_modified_vars_in_stmt(stmt: &Stmt, modified: &mut FxHashSet<String>) {
    match stmt {
        Stmt::Assignment { target, value, .. } => {
            if let Some(name) = extract_base_var_name(target) {
                modified.insert(name);
            }
            collect_modified_vars_in_expr(target, modified);
            collect_modified_vars_in_expr(value, modified);
        }
        Stmt::ReadIn { target, .. } => {
            modified.insert(target.clone());
        }
        Stmt::VarDecl { value, .. } | Stmt::ConstDecl { value, .. } => {
            collect_modified_vars_in_expr(value, modified);
        }
        Stmt::Destructure { pattern, value, .. } => {
            collect_modified_vars_in_expr(value, modified);
            insert_destructure_pattern_vars(pattern, modified);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            collect_modified_vars_in_expr(expr, modified);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_modified_vars_in_expr(condition, modified);
            for s in then_body {
                collect_modified_vars_in_stmt(s, modified);
            }
            for (c, b) in else_if_clauses {
                collect_modified_vars_in_expr(c, modified);
                for s in b {
                    collect_modified_vars_in_stmt(s, modified);
                }
            }
            if let Some(eb) = else_body {
                for s in eb {
                    collect_modified_vars_in_stmt(s, modified);
                }
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_modified_vars_in_expr(scrutinee, modified);
            for arm in arms {
                for s in &arm.body {
                    collect_modified_vars_in_stmt(s, modified);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_modified_vars_in_expr(condition, modified);
            for s in body {
                collect_modified_vars_in_stmt(s, modified);
            }
        }
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            modified.insert(variable.clone());
            collect_modified_vars_in_expr(iterable, modified);
            for s in body {
                collect_modified_vars_in_stmt(s, modified);
            }
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            for s in body {
                collect_modified_vars_in_stmt(s, modified);
            }
        }
        Stmt::Break { value: Some(e), .. } | Stmt::Return { value: Some(e), .. } => {
            collect_modified_vars_in_expr(e, modified);
        }
        _ => {}
    }
}

/// Single-pass loop body analysis collecting both modified variables and declaration counts.
fn collect_loop_body_info_in_stmt(
    stmt: &Stmt,
    modified: &mut FxHashSet<String>,
    decl_counts: &mut FxHashMap<String, usize>,
) {
    match stmt {
        Stmt::Assignment { target, value, .. } => {
            if let Some(name) = extract_base_var_name(target) {
                modified.insert(name);
            }
            collect_modified_vars_in_expr(target, modified);
            collect_modified_vars_in_expr(value, modified);
        }
        Stmt::ReadIn { target, .. } => {
            modified.insert(target.clone());
        }
        Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
            *decl_counts.entry(name.clone()).or_insert(0) += 1;
            collect_modified_vars_in_expr(value, modified);
        }
        Stmt::Destructure { pattern, value, .. } => {
            collect_modified_vars_in_expr(value, modified);
            let mut bound = Vec::new();
            collect_destructure_pattern_vars(pattern, &mut bound);
            for name in bound {
                *decl_counts.entry(name.clone()).or_insert(0) += 1;
                modified.insert(name);
            }
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            collect_modified_vars_in_expr(expr, modified);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_modified_vars_in_expr(condition, modified);
            for s in then_body {
                collect_loop_body_info_in_stmt(s, modified, decl_counts);
            }
            for (c, b) in else_if_clauses {
                collect_modified_vars_in_expr(c, modified);
                for s in b {
                    collect_loop_body_info_in_stmt(s, modified, decl_counts);
                }
            }
            if let Some(eb) = else_body {
                for s in eb {
                    collect_loop_body_info_in_stmt(s, modified, decl_counts);
                }
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_modified_vars_in_expr(scrutinee, modified);
            for arm in arms {
                for s in &arm.body {
                    collect_loop_body_info_in_stmt(s, modified, decl_counts);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_modified_vars_in_expr(condition, modified);
            for s in body {
                collect_loop_body_info_in_stmt(s, modified, decl_counts);
            }
        }
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            modified.insert(variable.clone());
            collect_modified_vars_in_expr(iterable, modified);
            for s in body {
                collect_loop_body_info_in_stmt(s, modified, decl_counts);
            }
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            for s in body {
                collect_loop_body_info_in_stmt(s, modified, decl_counts);
            }
        }
        Stmt::Break { value: Some(e), .. } | Stmt::Return { value: Some(e), .. } => {
            collect_modified_vars_in_expr(e, modified);
        }
        _ => {}
    }
}

fn is_safe_licm_cast(value: &Expr, target_type: &HrType) -> bool {
    match target_type {
        HrType::Int => super::expr_fold::is_provably_numeric_scalar_expr(value),
        HrType::Float => {
            !matches!(value, Expr::CharLit { .. })
                && super::expr_fold::is_provably_numeric_scalar_expr(value)
        }
        HrType::Bool => super::expr_fold::is_provably_bool_expr(value),
        // Never hoist `Str` casts (allocates non-Copy heap string), `Char` casts (may trap on
        // invalid Unicode scalar), or casts from untyped `Ident`/`StringLit` (e.g. `Str -> Int/Float`).
        _ => false,
    }
}

fn is_expr_provably_copy_scalar(
    expr: &Expr,
    declared_ty: Option<&HrType>,
    hoisted_copy_scalars: &FxHashSet<String>,
) -> bool {
    if declared_ty.is_some_and(|t| !is_primitive_copy_type(t)) {
        return false;
    }
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. } => true,
        // Never hoist `StringLit` (non-Copy `Str`) or `None` (may be `Option<NonCopy>`).
        Expr::StringLit { .. } | Expr::None { .. } => false,
        // Never hoist an unannotated `Ident` because it may move a non-Copy outer variable
        // (causing a move on a 0-trip loop or double-use across iterations).
        Expr::Ident { name, .. } => {
            declared_ty.is_some_and(is_primitive_copy_type) || hoisted_copy_scalars.contains(name)
        }
        Expr::UnaryOp { .. } => true,
        // `BinOp::Concat` allocates a non-Copy heap string; all other binary ops yield Copy scalars.
        Expr::BinaryOp { op, .. } => !matches!(op, BinOp::Concat),
        Expr::Cast {
            value, target_type, ..
        } => is_safe_licm_cast(value, target_type),
        _ => false,
    }
}

pub(crate) fn is_expr_loop_invariant_and_safe(
    expr: &Expr,
    modified: &FxHashSet<String>,
    unhoisted_decls: &FxHashSet<String>,
    mode: OverflowMode,
) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::StringLit { .. }
        | Expr::None { .. } => true,
        Expr::Ident { name, .. } => !modified.contains(name) && !unhoisted_decls.contains(name),
        Expr::UnaryOp { op, operand, .. } => {
            let safe_op = match op {
                UnaryOp::Not | UnaryOp::BitNot => true,
                UnaryOp::Neg => mode == OverflowMode::Wrapping,
            };
            safe_op && is_expr_loop_invariant_and_safe(operand, modified, unhoisted_decls, mode)
        }
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            match op {
                // Never hoist string concatenation (allocates non-Copy heap string) or
                // un-folded Div, Mod, or Pow out of a potentially 0-trip loop in any mode.
                BinOp::Concat | BinOp::Div | BinOp::Mod | BinOp::Pow => return false,
                // In Checked mode, Add/Sub/Mul may trap on i64 overflow and must not execute on 0 trips.
                BinOp::Add | BinOp::Sub | BinOp::Mul if mode == OverflowMode::Checked => {
                    return false;
                }
                // Only hoist shifts with a statically validated shift distance in `0..=63`.
                BinOp::Shl | BinOp::Shr if !matches!(right.as_ref(), Expr::IntLit { value, .. } if (0..=63).contains(value)) =>
                {
                    return false;
                }
                _ => {}
            }
            is_expr_loop_invariant_and_safe(left, modified, unhoisted_decls, mode)
                && is_expr_loop_invariant_and_safe(right, modified, unhoisted_decls, mode)
        }
        Expr::Cast {
            value, target_type, ..
        } => {
            is_safe_licm_cast(value, target_type)
                && is_expr_loop_invariant_and_safe(value, modified, unhoisted_decls, mode)
        }
        _ => false,
    }
}

pub(crate) fn hoist_loop_body(
    condition: Option<&Expr>,
    loop_var: Option<&str>,
    body: Vec<Stmt>,
    outer_declared: &mut FxHashSet<String>,
    mode: OverflowMode,
) -> (Vec<Stmt>, Vec<Stmt>) {
    let has_candidates = body.iter().any(|s| {
        matches!(
            s,
            Stmt::ConstDecl { .. }
                | Stmt::VarDecl {
                    is_mutable: false,
                    ..
                }
        )
    });
    if !has_candidates {
        return (Vec::new(), body);
    }

    let mut modified = FxHashSet::default();
    let mut decl_counts = FxHashMap::default();
    if let Some(v) = loop_var {
        modified.insert(v.to_string());
    }
    if let Some(cond) = condition {
        collect_modified_vars_in_expr(cond, &mut modified);
    }
    for s in &body {
        collect_loop_body_info_in_stmt(s, &mut modified, &mut decl_counts);
    }

    let mut unhoisted_decls = FxHashSet::default();
    let mut hoisted_copy_scalars = FxHashSet::default();
    let mut hoisted = Vec::new();
    let mut remaining_body = Vec::with_capacity(body.len());
    for s in body {
        let can_hoist = match &s {
            Stmt::ConstDecl {
                name, ty, value, ..
            } => {
                !modified.contains(name)
                    && !outer_declared.contains(name)
                    && decl_counts.get(name) == Some(&1)
                    && is_expr_provably_copy_scalar(value, Some(ty), &hoisted_copy_scalars)
                    && is_expr_loop_invariant_and_safe(value, &modified, &unhoisted_decls, mode)
            }
            Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable: false,
                ..
            } => {
                !modified.contains(name)
                    && !outer_declared.contains(name)
                    && decl_counts.get(name) == Some(&1)
                    && is_expr_provably_copy_scalar(value, ty.as_ref(), &hoisted_copy_scalars)
                    && is_expr_loop_invariant_and_safe(value, &modified, &unhoisted_decls, mode)
            }
            _ => false,
        };
        if can_hoist {
            if let Stmt::ConstDecl { name, .. } | Stmt::VarDecl { name, .. } = &s {
                outer_declared.insert(name.clone());
                hoisted_copy_scalars.insert(name.clone());
            }
            hoisted.push(s);
        } else {
            match &s {
                Stmt::ConstDecl { name, .. } | Stmt::VarDecl { name, .. } => {
                    unhoisted_decls.insert(name.clone());
                }
                Stmt::Destructure { pattern, .. } => {
                    insert_destructure_pattern_vars(pattern, &mut unhoisted_decls);
                }
                _ => {}
            }
            remaining_body.push(s);
        }
    }
    (hoisted, remaining_body)
}

#[inline]
pub(crate) fn loop_body_has_hoist_candidates(body: &[Stmt]) -> bool {
    body.iter().any(|s| {
        matches!(
            s,
            Stmt::ConstDecl { .. }
                | Stmt::VarDecl {
                    is_mutable: false,
                    ..
                }
        )
    })
}

pub(crate) fn hoist_loop_invariants_in_stmts_with_outer(
    stmts: &mut Vec<Stmt>,
    enclosing_declared: &FxHashSet<String>,
    mode: OverflowMode,
) {
    let any_hoistable = stmts.iter().any(|s| match s {
        Stmt::While { body, .. } | Stmt::For { body, .. } | Stmt::Loop { body, .. } => {
            loop_body_has_hoist_candidates(body)
        }
        _ => false,
    });
    if !any_hoistable {
        return;
    }

    let mut outer_declared = enclosing_declared.clone();
    for s in stmts.iter() {
        match s {
            Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => {
                outer_declared.insert(name.clone());
            }
            Stmt::Destructure { pattern, .. } => {
                insert_destructure_pattern_vars(pattern, &mut outer_declared);
            }
            _ => {}
        }
    }
    let mut new_stmts = Vec::with_capacity(stmts.len());
    for stmt in stmts.drain(..) {
        match stmt {
            Stmt::While {
                condition,
                body,
                span,
            } => {
                let (hoisted, remaining_body) =
                    hoist_loop_body(Some(&condition), None, body, &mut outer_declared, mode);
                new_stmts.extend(hoisted);
                new_stmts.push(Stmt::While {
                    condition,
                    body: remaining_body,
                    span,
                });
            }
            Stmt::For {
                variable,
                iterable,
                body,
                span,
            } => {
                let (hoisted, remaining_body) = hoist_loop_body(
                    Some(&iterable),
                    Some(&variable),
                    body,
                    &mut outer_declared,
                    mode,
                );
                new_stmts.extend(hoisted);
                new_stmts.push(Stmt::For {
                    variable,
                    iterable,
                    body: remaining_body,
                    span,
                });
            }
            Stmt::Loop { body, span } => {
                let (hoisted, remaining_body) =
                    hoist_loop_body(None, None, body, &mut outer_declared, mode);
                new_stmts.extend(hoisted);
                new_stmts.push(Stmt::Loop {
                    body: remaining_body,
                    span,
                });
            }
            other => new_stmts.push(other),
        }
    }
    *stmts = new_stmts;
}
