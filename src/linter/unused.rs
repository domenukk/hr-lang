//! Unused-variable and template-literal identifier analysis for the HR-Lang linter.

use rustc_hash::FxHashSet as HashSet;

use super::{LintDiagnostic, LintSeverity};
use crate::{
    ast::{Expr, FunctionDecl, Pattern, Stmt, StringPart},
    span::Span,
};

fn is_crashout_binding(
    ty: &Option<crate::ast::types::HrType>,
    value: &Expr,
    crashout_types: &HashSet<String>,
) -> bool {
    if crashout_types.is_empty() {
        return false;
    }
    if let Some(
        crate::ast::types::HrType::Named(ref n) | crate::ast::types::HrType::Generic(ref n, _),
    ) = ty
    {
        let short = n.rsplit("::").next().unwrap_or_else(|| n);
        if crashout_types.contains(n.as_str()) || crashout_types.contains(short) {
            return true;
        }
    }
    if let Expr::StructLit { name, .. } = value {
        let short = name.rsplit("::").next().unwrap_or_else(|| name);
        if crashout_types.contains(name.as_str()) || crashout_types.contains(short) {
            return true;
        }
    }
    false
}

pub(super) fn check_unused_variables_in_function(
    func: &FunctionDecl,
    crashout_types: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
) {
    let mut declared: Vec<(String, Span)> = Vec::new();

    for stmt in &func.body {
        collect_declared_vars(stmt, crashout_types, &mut declared);
    }

    let mut used: HashSet<String> = HashSet::default();
    for stmt in &func.body {
        collect_used_idents_in_stmt(stmt, &mut used);
    }

    for (name, span) in &declared {
        if name.starts_with('_') {
            continue;
        }
        if !used.contains(name.as_str()) {
            diags.push(LintDiagnostic {
                severity: LintSeverity::Warning,
                message: format!(
                    "📋 Variable `{name}` is collecting a paycheck but doing nothing! \
                     Consider letting them go (remove or prefix with `_`)."
                ),
                span: *span,
                rule_name: "unused-variable",
            });
        }
    }
}

fn collect_declared_vars(
    stmt: &Stmt,
    crashout_types: &HashSet<String>,
    out: &mut Vec<(String, Span)>,
) {
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            span,
            ..
        } => {
            if !is_crashout_binding(ty, value, crashout_types) {
                out.push((name.clone(), *span));
            }
        }
        Stmt::Destructure { pattern, span, .. } => {
            collect_declared_pattern_vars(pattern, *span, out);
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            for s in then_body {
                collect_declared_vars(s, crashout_types, out);
            }
            for (_, body) in else_if_clauses {
                for s in body {
                    collect_declared_vars(s, crashout_types, out);
                }
            }
            if let Some(else_stmts) = else_body {
                for s in else_stmts {
                    collect_declared_vars(s, crashout_types, out);
                }
            }
        }
        Stmt::While { body, .. }
        | Stmt::For { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::Block { stmts: body, .. } => {
            for s in body {
                collect_declared_vars(s, crashout_types, out);
            }
        }
        Stmt::Match { arms, .. } => {
            for arm in arms {
                for s in &arm.body {
                    collect_declared_vars(s, crashout_types, out);
                }
            }
        }
        _ => {}
    }
}

fn collect_declared_pattern_vars(pat: &Pattern, span: Span, out: &mut Vec<(String, Span)>) {
    match pat {
        Pattern::Ident(name) => out.push((name.clone(), span)),
        Pattern::Tuple(ps) | Pattern::Variant { bindings: ps, .. } => {
            for p in ps {
                collect_declared_pattern_vars(p, span, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_declared_pattern_vars(p, span, out);
            }
        }
        Pattern::Some(i) | Pattern::Ok(i) | Pattern::Err(i) => {
            collect_declared_pattern_vars(i, span, out);
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}

fn collect_used_idents_in_stmt(stmt: &Stmt, out: &mut HashSet<String>) {
    match stmt {
        Stmt::VarDecl { value, .. } | Stmt::ConstDecl { value, .. } => {
            collect_used_idents_in_expr(value, out);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            collect_used_idents_in_expr(expr, out);
        }
        Stmt::ReadIn { target, .. } => {
            out.insert(target.clone());
        }
        Stmt::Assignment { target, value, .. } => {
            collect_used_idents_in_expr(target, out);
            collect_used_idents_in_expr(value, out);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_used_idents_in_expr(condition, out);
            for s in then_body {
                collect_used_idents_in_stmt(s, out);
            }
            for (cond, body) in else_if_clauses {
                collect_used_idents_in_expr(cond, out);
                for s in body {
                    collect_used_idents_in_stmt(s, out);
                }
            }
            if let Some(else_stmts) = else_body {
                for s in else_stmts {
                    collect_used_idents_in_stmt(s, out);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_used_idents_in_expr(condition, out);
            for s in body {
                collect_used_idents_in_stmt(s, out);
            }
        }
        Stmt::For { iterable, body, .. } => {
            collect_used_idents_in_expr(iterable, out);
            for s in body {
                collect_used_idents_in_stmt(s, out);
            }
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            for s in body {
                collect_used_idents_in_stmt(s, out);
            }
        }
        Stmt::Break { value, .. } | Stmt::Return { value, .. } => {
            if let Some(expr) = value {
                collect_used_idents_in_expr(expr, out);
            }
        }
        Stmt::Continue { .. } => {}
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_used_idents_in_expr(scrutinee, out);
            for arm in arms {
                for s in &arm.body {
                    collect_used_idents_in_stmt(s, out);
                }
            }
        }
        Stmt::Destructure { value, .. } => collect_used_idents_in_expr(value, out),
        Stmt::Ghosted { .. } => {}
    }
}

fn collect_used_idents_in_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Ident { name, .. } => {
            out.insert(name.clone());
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_used_idents_in_expr(left, out);
            collect_used_idents_in_expr(right, out);
        }
        Expr::UnaryOp { operand, .. } => {
            collect_used_idents_in_expr(operand, out);
        }
        Expr::Call { callee, args, .. } => {
            collect_used_idents_in_expr(callee, out);
            for a in args {
                collect_used_idents_in_expr(a, out);
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            collect_used_idents_in_expr(receiver, out);
            out.insert(method.clone());
            for a in args {
                collect_used_idents_in_expr(a, out);
            }
        }
        Expr::FieldAccess { object, .. } => collect_used_idents_in_expr(object, out),
        Expr::Index { object, index, .. } => {
            collect_used_idents_in_expr(object, out);
            collect_used_idents_in_expr(index, out);
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for el in elements {
                collect_used_idents_in_expr(el, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_used_idents_in_expr(k, out);
                collect_used_idents_in_expr(v, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_used_idents_in_expr(v, out);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_used_idents_in_expr(condition, out);
            for s in then_body {
                collect_used_idents_in_stmt(s, out);
            }
            for s in else_body {
                collect_used_idents_in_stmt(s, out);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_used_idents_in_expr(scrutinee, out);
            for arm in arms {
                for s in &arm.body {
                    collect_used_idents_in_stmt(s, out);
                }
            }
        }
        Expr::Closure { body, .. } => collect_used_idents_in_expr(body, out),
        Expr::Lambda { body, .. } => {
            for s in body {
                collect_used_idents_in_stmt(s, out);
            }
        }
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Ref { value, .. }
        | Expr::RefMut { value, .. }
        | Expr::Deref { value, .. }
        | Expr::Rebound { value, .. } => collect_used_idents_in_expr(value, out),
        Expr::Cast { value, .. } => collect_used_idents_in_expr(value, out),
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            collect_used_idents_in_expr(start, out);
            collect_used_idents_in_expr(end, out);
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    collect_used_idents_in_expr(e, out);
                }
            }
        }
        Expr::Length { value, .. } | Expr::TryPropagate { value, .. } => {
            collect_used_idents_in_expr(value, out);
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            collect_used_idents_in_expr(collection, out);
            collect_used_idents_in_expr(value, out);
        }
        Expr::Withdraw { collection, .. } => collect_used_idents_in_expr(collection, out),
        Expr::SideQuest { body, .. } => {
            for s in body {
                collect_used_idents_in_stmt(s, out);
            }
        }
        Expr::Loot { handle, .. } => collect_used_idents_in_expr(handle, out),
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::None { .. }
        | Expr::SelfRef { .. } => {}
        Expr::PathExpr { segments, .. } => {
            for seg in segments {
                out.insert(seg.clone());
            }
        }
        Expr::TemplateLit { source, .. } => collect_template_lit_idents(source, out),
    }
}

pub(crate) fn collect_template_lit_idents(source: &str, out: &mut HashSet<String>) {
    if source.trim_start().starts_with("---") || !source.contains("{{") {
        return;
    }
    let mut rest = source;
    while let Some(open_idx) = rest.find("{{") {
        let after_open = &rest[open_idx + 2..];
        let Some(close_idx) = after_open.find("}}") else {
            break;
        };
        let expr_src = after_open[..close_idx].trim();
        rest = &after_open[close_idx + 2..];
        if expr_src.is_empty() {
            continue;
        }
        let tokens = match crate::lexer::tokenize(expr_src) {
            Ok(tokens) => tokens,
            Err(_lex_errs) => continue,
        };
        let mut parser = crate::parser::Parser::new(tokens);
        match parser.parse_expr() {
            Ok(expr_ast) if parser.at_end() => {
                collect_used_idents_in_expr(&expr_ast, out);
            }
            Ok(_) => continue,
            Err(_parse_errs) => continue,
        }
    }
}
