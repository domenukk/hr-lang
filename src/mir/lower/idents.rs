//! `#![no_std]` + `alloc` AST identifier collectors for MIR closure lifting and loop drop-flag
//! promotion.

use alloc::{collections::BTreeSet, string::String, vec::Vec};

use crate::ast::{Expr, Stmt, StringPart};

/// Collects free variable names referenced in `expr` that are not in `bound`.
pub(super) fn collect_free_in_expr(
    expr: &Expr,
    bound: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Ident { name, .. } => {
            if !bound.contains(name) {
                out.push(name.clone());
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_free_in_expr(left, bound, out);
            collect_free_in_expr(right, bound, out);
        }
        Expr::UnaryOp { operand, .. }
        | Expr::Cast { value: operand, .. }
        | Expr::Ref { value: operand, .. }
        | Expr::RefMut { value: operand, .. }
        | Expr::Deref { value: operand, .. }
        | Expr::Length { value: operand, .. }
        | Expr::Rebound { value: operand, .. }
        | Expr::Some { value: operand, .. }
        | Expr::Ok { value: operand, .. }
        | Expr::Err { value: operand, .. }
        | Expr::TryPropagate { value: operand, .. } => collect_free_in_expr(operand, bound, out),
        Expr::FieldAccess { object, .. } => collect_free_in_expr(object, bound, out),
        Expr::Index { object, index, .. } => {
            collect_free_in_expr(object, bound, out);
            collect_free_in_expr(index, bound, out);
        }
        Expr::Call { callee, args, .. } => {
            collect_free_in_expr(callee, bound, out);
            for a in args {
                collect_free_in_expr(a, bound, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_free_in_expr(receiver, bound, out);
            for a in args {
                collect_free_in_expr(a, bound, out);
            }
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for e in elements {
                collect_free_in_expr(e, bound, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, e) in fields {
                collect_free_in_expr(e, bound, out);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_free_in_expr(condition, bound, out);
            collect_free_in_stmts(then_body, bound, out);
            collect_free_in_stmts(else_body, bound, out);
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_free_in_expr(scrutinee, bound, out);
            for arm in arms {
                collect_free_in_stmts(&arm.body, bound, out);
            }
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            collect_free_in_expr(collection, bound, out);
            collect_free_in_expr(value, bound, out);
        }
        Expr::Withdraw { collection, .. } => {
            collect_free_in_expr(collection, bound, out);
        }
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            collect_free_in_expr(start, bound, out);
            collect_free_in_expr(end, bound, out);
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    collect_free_in_expr(e, bound, out);
                }
            }
        }
        Expr::Closure { params, body, .. } => {
            let mut inner = bound.clone();
            for p in params {
                inner.insert(p.name.clone());
            }
            collect_free_in_expr(body, &mut inner, out);
        }
        Expr::Lambda { params, body, .. } => {
            let mut inner = bound.clone();
            for p in params {
                inner.insert(p.name.clone());
            }
            collect_free_in_stmts(body, &mut inner, out);
        }
        _ => {}
    }
}

/// Collects free variable names referenced in `stmts` that are not in `bound`.
pub(super) fn collect_free_in_stmts(
    stmts: &[Stmt],
    bound: &mut BTreeSet<String>,
    out: &mut Vec<String>,
) {
    let mut inner_bound = bound.clone();
    for s in stmts {
        match s {
            Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                collect_free_in_expr(value, &mut inner_bound, out);
                inner_bound.insert(name.clone());
            }
            Stmt::Destructure { value, .. } => {
                collect_free_in_expr(value, &mut inner_bound, out);
            }
            Stmt::Assignment { target, value, .. } => {
                collect_free_in_expr(target, &mut inner_bound, out);
                collect_free_in_expr(value, &mut inner_bound, out);
            }
            Stmt::ExprStmt { expr, .. }
            | Stmt::Print { expr, .. }
            | Stmt::PrintErr { expr, .. } => collect_free_in_expr(expr, &mut inner_bound, out),
            Stmt::Return { value: Some(e), .. } | Stmt::Break { value: Some(e), .. } => {
                collect_free_in_expr(e, &mut inner_bound, out);
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                collect_free_in_expr(condition, &mut inner_bound, out);
                collect_free_in_stmts(then_body, &mut inner_bound, out);
                for (c, b) in else_if_clauses {
                    collect_free_in_expr(c, &mut inner_bound, out);
                    collect_free_in_stmts(b, &mut inner_bound, out);
                }
                if let Some(eb) = else_body {
                    collect_free_in_stmts(eb, &mut inner_bound, out);
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                collect_free_in_expr(condition, &mut inner_bound, out);
                collect_free_in_stmts(body, &mut inner_bound, out);
            }
            Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                collect_free_in_stmts(body, &mut inner_bound, out);
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                collect_free_in_expr(iterable, &mut inner_bound, out);
                let mut fbound = inner_bound.clone();
                fbound.insert(variable.clone());
                collect_free_in_stmts(body, &mut fbound, out);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                collect_free_in_expr(scrutinee, &mut inner_bound, out);
                for arm in arms {
                    collect_free_in_stmts(&arm.body, &mut inner_bound, out);
                }
            }
            _ => {}
        }
    }
}

/// Collects all identifier names mentioned anywhere in `expr` (conservatively ignoring shadowing).
pub(super) fn collect_mentioned_idents_in_expr(expr: &Expr, out: &mut BTreeSet<String>) {
    let mut empty = BTreeSet::new();
    let mut names = Vec::new();
    collect_free_in_expr(expr, &mut empty, &mut names);
    for name in names {
        out.insert(name);
    }
}

/// Collects all identifier names mentioned anywhere in `stmts` (conservatively ignoring shadowing).
pub(super) fn collect_mentioned_idents_in_stmts(stmts: &[Stmt], out: &mut BTreeSet<String>) {
    let mut empty = BTreeSet::new();
    let mut names = Vec::new();
    collect_free_in_stmts(stmts, &mut empty, &mut names);
    for name in names {
        out.insert(name);
    }
}
