//! Template string interpolation lowering (`{{{ ... {{expr}} ... }}}` -> `Expr::StringInterpolation`).

use alloc::{format, string::String, vec::Vec};

use hr_frontend::{
    ast::{Expr, Item, Program, Stmt, StringPart},
    lexer::tokenize,
    parser::parse,
};

pub(crate) fn desugar_program_interpolations(program: &mut Program) {
    for item in &mut program.items {
        desugar_item_interpolations(item);
    }
}

fn desugar_item_interpolations(item: &mut Item) {
    match item {
        Item::Function(fd) => desugar_stmts_interpolations(&mut fd.body),
        Item::Module(m) => {
            for sub in &mut m.items {
                desugar_item_interpolations(sub);
            }
        }
        Item::Stmt(s) => desugar_stmt_interpolations(s),
        _ => {}
    }
}

fn desugar_stmts_interpolations(stmts: &mut [Stmt]) {
    for s in stmts {
        desugar_stmt_interpolations(s);
    }
}

fn desugar_stmt_interpolations(stmt: &mut Stmt) {
    match stmt {
        Stmt::VarDecl { value, .. }
        | Stmt::Destructure { value, .. }
        | Stmt::ConstDecl { value, .. } => {
            desugar_expr_interpolations(value);
        }
        Stmt::Assignment { target, value, .. } => {
            desugar_expr_interpolations(target);
            desugar_expr_interpolations(value);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            desugar_expr_interpolations(expr);
        }
        Stmt::Return {
            value: Some(expr), ..
        }
        | Stmt::Break {
            value: Some(expr), ..
        } => {
            desugar_expr_interpolations(expr);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            desugar_expr_interpolations(condition);
            desugar_stmts_interpolations(then_body);
            for (c, b) in else_if_clauses {
                desugar_expr_interpolations(c);
                desugar_stmts_interpolations(b);
            }
            if let Some(eb) = else_body {
                desugar_stmts_interpolations(eb);
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            desugar_expr_interpolations(condition);
            desugar_stmts_interpolations(body);
        }
        Stmt::For { iterable, body, .. } => {
            desugar_expr_interpolations(iterable);
            desugar_stmts_interpolations(body);
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            desugar_stmts_interpolations(body);
        }
        _ => {}
    }
}

fn desugar_expr_interpolations(expr: &mut Expr) {
    match expr {
        Expr::TemplateLit { source, span } => {
            if let Some(parts) = parse_template_interpolation_parts(source) {
                *expr = Expr::StringInterpolation { parts, span: *span };
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    desugar_expr_interpolations(e);
                }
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
            desugar_expr_interpolations(left);
            desugar_expr_interpolations(right);
        }
        Expr::UnaryOp { operand: inner, .. }
        | Expr::FieldAccess { object: inner, .. }
        | Expr::Ref { value: inner, .. }
        | Expr::RefMut { value: inner, .. }
        | Expr::Deref { value: inner, .. }
        | Expr::Cast { value: inner, .. }
        | Expr::Length { value: inner, .. } => {
            desugar_expr_interpolations(inner);
        }
        Expr::Call { callee, args, .. }
        | Expr::MethodCall {
            receiver: callee,
            args,
            ..
        } => {
            desugar_expr_interpolations(callee);
            for a in args {
                desugar_expr_interpolations(a);
            }
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for e in elements {
                desugar_expr_interpolations(e);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                desugar_expr_interpolations(k);
                desugar_expr_interpolations(v);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                desugar_expr_interpolations(v);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            desugar_expr_interpolations(condition);
            desugar_stmts_interpolations(then_body);
            desugar_stmts_interpolations(else_body);
        }
        _ => {}
    }
}

fn parse_single_expr_snippet(expr_source: &str) -> hr_frontend::error::HrResult<Option<Expr>> {
    let wrapped = format!("{expr_source} >_<");
    let tokens = tokenize(&wrapped)?;
    let mut program = parse(tokens)?;
    if program.items.len() != 1 {
        return Ok(None);
    }
    match program.items.pop() {
        Some(Item::Stmt(Stmt::ExprStmt { expr, .. })) => Ok(Some(expr)),
        _ => Ok(None),
    }
}

fn parse_template_interpolation_parts(source: &str) -> Option<Vec<StringPart>> {
    if source.trim_start().starts_with("---") || !source.contains("{{") {
        return None;
    }
    let mut parts = Vec::new();
    let mut rest = source;
    let mut has_interp = false;

    while let Some(open_idx) = rest.find("{{") {
        if open_idx > 0 {
            parts.push(StringPart::Literal(String::from(&rest[..open_idx])));
        }
        let after_open = &rest[open_idx + 2..];
        let Some(close_idx) = after_open.find("}}") else {
            parts.push(StringPart::Literal(String::from(&rest[open_idx..])));
            rest = "";
            break;
        };
        let expr_source = after_open[..close_idx].trim();
        if expr_source.is_empty() {
            has_interp = true;
            rest = &after_open[close_idx + 2..];
            continue;
        }
        match parse_single_expr_snippet(expr_source) {
            Ok(Some(mut expr_ast)) => {
                desugar_expr_interpolations(&mut expr_ast);
                parts.push(StringPart::Expr(expr_ast));
                has_interp = true;
            }
            Ok(None) => {
                parts.push(StringPart::Literal(format!(
                    "{{{{{}}}}}",
                    &after_open[..close_idx]
                )));
            }
            Err(errs) => {
                debug_assert!(!errs.is_empty());
                parts.push(StringPart::Literal(format!(
                    "{{{{{}}}}}",
                    &after_open[..close_idx]
                )));
            }
        }
        rest = &after_open[close_idx + 2..];
    }
    if !rest.is_empty() {
        parts.push(StringPart::Literal(String::from(rest)));
    }
    has_interp.then_some(parts)
}
