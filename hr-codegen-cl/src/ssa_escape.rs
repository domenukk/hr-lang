//! Function-level address-escape analysis for Cranelift SSA variable promotion.
//!
//! Identifies local variables whose stack address is explicitly taken via `&var` or `&jk var`.
//! All other scalar locals, parameters, constants, and loop cursors stay purely in Cranelift
//! SSA `Variable`s without redundant 8-byte `StackSlot` spilling.

use alloc::{collections::BTreeSet, string::String};

use hr_frontend::ast::{Expr, FunctionDecl, Stmt, StringPart};

pub(crate) fn collect_addr_taken_vars(fd: &FunctionDecl) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for p in &fd.params {
        if let Some(def) = p.default_value.as_deref() {
            collect_in_expr(def, &mut out);
        }
    }
    for s in &fd.body {
        collect_in_stmt(s, &mut out);
    }
    out
}

fn collect_in_stmt(stmt: &Stmt, out: &mut BTreeSet<String>) {
    match stmt {
        Stmt::VarDecl { value, .. }
        | Stmt::ConstDecl { value, .. }
        | Stmt::Destructure { value, .. } => collect_in_expr(value, out),
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            collect_in_expr(expr, out);
        }
        Stmt::Assignment { target, value, .. } => {
            collect_in_expr(target, out);
            collect_in_expr(value, out);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_in_expr(condition, out);
            for s in then_body {
                collect_in_stmt(s, out);
            }
            for (c, b) in else_if_clauses {
                collect_in_expr(c, out);
                for s in b {
                    collect_in_stmt(s, out);
                }
            }
            if let Some(eb) = else_body {
                for s in eb {
                    collect_in_stmt(s, out);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_in_expr(condition, out);
            for s in body {
                collect_in_stmt(s, out);
            }
        }
        Stmt::For { iterable, body, .. } => {
            collect_in_expr(iterable, out);
            for s in body {
                collect_in_stmt(s, out);
            }
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            for s in body {
                collect_in_stmt(s, out);
            }
        }
        Stmt::Break { value, .. } | Stmt::Return { value, .. } => {
            if let Some(e) = value {
                collect_in_expr(e, out);
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_in_expr(scrutinee, out);
            for arm in arms {
                for s in &arm.body {
                    collect_in_stmt(s, out);
                }
            }
        }
        Stmt::ReadIn { .. } | Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
    }
}

fn collect_in_expr(expr: &Expr, out: &mut BTreeSet<String>) {
    match expr {
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            match value.as_ref() {
                Expr::Ident { name, .. } => {
                    out.insert(name.clone());
                }
                Expr::SelfRef { .. } => {
                    out.insert(String::from("self"));
                    out.insert(String::from("me"));
                }
                _ => {}
            }
            collect_in_expr(value, out);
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
            collect_in_expr(left, out);
            collect_in_expr(right, out);
        }
        Expr::UnaryOp { operand: e, .. }
        | Expr::FieldAccess { object: e, .. }
        | Expr::Cast { value: e, .. }
        | Expr::Some { value: e, .. }
        | Expr::Ok { value: e, .. }
        | Expr::Err { value: e, .. }
        | Expr::Deref { value: e, .. }
        | Expr::Rebound { value: e, .. }
        | Expr::Length { value: e, .. }
        | Expr::TryPropagate { value: e, .. }
        | Expr::Withdraw { collection: e, .. }
        | Expr::Loot { handle: e, .. } => collect_in_expr(e, out),
        Expr::Call { callee, args, .. } => {
            collect_in_expr(callee, out);
            for a in args {
                collect_in_expr(a, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_in_expr(receiver, out);
            for a in args {
                collect_in_expr(a, out);
            }
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for e in elements {
                collect_in_expr(e, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_in_expr(k, out);
                collect_in_expr(v, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_in_expr(v, out);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_in_expr(condition, out);
            for s in then_body {
                collect_in_stmt(s, out);
            }
            for s in else_body {
                collect_in_stmt(s, out);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_in_expr(scrutinee, out);
            for arm in arms {
                for s in &arm.body {
                    collect_in_stmt(s, out);
                }
            }
        }
        Expr::Closure { body, .. } => collect_in_expr(body, out),
        Expr::Lambda { body, .. } | Expr::SideQuest { body, .. } => {
            for s in body {
                collect_in_stmt(s, out);
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for p in parts {
                if let StringPart::Expr(e) = p {
                    collect_in_expr(e, out);
                }
            }
        }
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. }
        | Expr::None { .. }
        | Expr::PathExpr { .. }
        | Expr::SelfRef { .. }
        | Expr::TemplateLit { .. } => {}
    }
}
