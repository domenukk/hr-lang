//! Template literal interpolation lowering, built-in generic type normalization,
//! and automatic tagged return type (`bet`/`nope`, `nice`/`dang`) inference.

mod tagged_return;

use alloc::{boxed::Box, format, string::ToString, vec::Vec};

pub use tagged_return::{infer_program_tagged_return_types, lower_destructure_stmt};

use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Item, Stmt, StringPart},
    span::Span,
};

const MAX_TEMPLATE_INTERP_DEPTH: usize = 32;

/// Normalizes built-in generic types and infers tagged (`bet`/`nope`, `nice`/`dang`)
/// return types on functions and methods (including transitive `sep` error propagation),
/// while lowering `Expr::TemplateLit` (`{{{ ... {{expr}} ... }}}`) into `Expr::StringInterpolation`.
pub fn desugar_templates_and_normalize_types(items: &mut [Item]) {
    desugar_items_templates_and_types(items);
    propagate_trait_default_params(items);
    infer_program_tagged_return_types(items);
}

fn collect_trait_method_defaults(
    items: &[Item],
    out: &mut alloc::collections::BTreeMap<
        (alloc::string::String, alloc::string::String),
        Vec<Option<Expr>>,
    >,
) {
    for item in items {
        match item {
            Item::Trait(tr) => {
                for m in &tr.methods {
                    if m.params.iter().any(|p| p.default_value.is_some()) {
                        out.insert(
                            (tr.name.clone(), m.name.clone()),
                            m.params
                                .iter()
                                .map(|p| p.default_value.as_deref().cloned())
                                .collect(),
                        );
                    }
                }
            }
            Item::Module(m) => collect_trait_method_defaults(&m.items, out),
            _ => {}
        }
    }
}

fn apply_trait_method_defaults(
    items: &mut [Item],
    defaults: &alloc::collections::BTreeMap<
        (alloc::string::String, alloc::string::String),
        Vec<Option<Expr>>,
    >,
) {
    for item in items {
        match item {
            Item::Impl(imp) => {
                if let Some(ref tr_name) = imp.trait_name {
                    for m in &mut imp.methods {
                        if let Some(tr_defs) = defaults.get(&(tr_name.clone(), m.name.clone())) {
                            for (p, def_opt) in m.params.iter_mut().zip(tr_defs.iter()) {
                                if p.default_value.is_none() {
                                    if let Some(def_expr) = def_opt {
                                        p.default_value = Some(Box::new(def_expr.clone()));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Item::Module(m) => apply_trait_method_defaults(&mut m.items, defaults),
            _ => {}
        }
    }
}

fn propagate_trait_default_params(items: &mut [Item]) {
    let mut defaults = alloc::collections::BTreeMap::new();
    collect_trait_method_defaults(items, &mut defaults);
    if !defaults.is_empty() {
        apply_trait_method_defaults(items, &defaults);
    }
}

fn desugar_items_templates_and_types(items: &mut [Item]) {
    for item in items {
        match item {
            Item::Function(f) => {
                desugar_fn_decl_templates_and_types(f);
            }
            Item::Struct(s) => {
                for field in &mut s.fields {
                    normalize_builtin_generic_type(&mut field.ty);
                }
            }
            Item::Enum(e) => {
                for v in &mut e.variants {
                    for fty in &mut v.fields {
                        normalize_builtin_generic_type(fty);
                    }
                }
            }
            Item::Impl(imp) => {
                normalize_builtin_generic_type(&mut imp.target_type);
                for m in &mut imp.methods {
                    desugar_fn_decl_templates_and_types(m);
                }
            }
            Item::Module(m) => desugar_items_templates_and_types(&mut m.items),
            Item::ExternBlock(eb) => {
                for decl in &mut eb.declarations {
                    for p in &mut decl.params {
                        normalize_builtin_generic_type(&mut p.ty);
                    }
                    if let Some(ref mut ret) = decl.return_type {
                        normalize_builtin_generic_type(ret);
                    }
                }
            }
            Item::TypeAlias { target, .. } => normalize_builtin_generic_type(target),
            Item::Stan(s) => {
                desugar_stmts_templates_and_types(&mut s.before_body);
                desugar_stmts_templates_and_types(&mut s.after_body);
            }
            Item::Stmt(stmt) => desugar_stmt_templates_and_types(stmt),
            Item::Trait(t) => {
                for m in &mut t.methods {
                    desugar_fn_decl_templates_and_types(m);
                }
            }
            Item::Import(_) => {}
        }
    }
}

fn desugar_fn_decl_templates_and_types(f: &mut FunctionDecl) {
    for p in &mut f.params {
        normalize_builtin_generic_type(&mut p.ty);
        if let Some(ref mut def) = p.default_value {
            desugar_expr_templates_and_types(def);
        }
    }
    if let Some(ref mut ret) = f.return_type {
        normalize_builtin_generic_type(ret);
    }
    if !f.body.is_empty() {
        desugar_stmts_templates_and_types(&mut f.body);
    }
}

/// Infers a tagged optional (`bet`/`nope`) or fallible (`nice`/`dang`) return type
/// when a function body returns `Expr::Some`/`Expr::None` or `Expr::Ok`/`Expr::Err`
/// without requiring Rust-style `Option` or `Result` type annotations.
pub fn infer_tagged_return_type(ret_ty: &Option<HrType>, body: &[Stmt]) -> Option<HrType> {
    let mut normalized = ret_ty.clone();
    if let Some(ref mut t) = normalized {
        normalize_builtin_generic_type(t);
    }
    if matches!(
        normalized,
        Some(HrType::Option(_)) | Some(HrType::Result(_, _))
    ) {
        return normalized;
    }

    let mut returns = Vec::new();
    collect_return_exprs(body, &mut returns);

    let has_opt_return = returns
        .iter()
        .any(|e| matches!(e, Expr::Some { .. } | Expr::None { .. }));
    if has_opt_return {
        let inner = match normalized {
            Some(t) if t != HrType::Void => t,
            _ => HrType::or_int(returns.iter().find_map(|e| match e {
                Expr::Some { value, .. } => infer_simple_expr_hr_type(value),
                _ => None,
            })),
        };
        return Some(HrType::Option(Box::new(inner)));
    }

    let has_res_return = returns
        .iter()
        .any(|e| matches!(e, Expr::Ok { .. } | Expr::Err { .. }));
    if has_res_return {
        let ok_ty = match normalized {
            Some(t) if t != HrType::Void => t,
            _ => HrType::or_int(returns.iter().find_map(|e| match e {
                Expr::Ok { value, .. } => infer_simple_expr_hr_type(value),
                _ => None,
            })),
        };
        let err_ty = HrType::or_int(returns.iter().find_map(|e| match e {
            Expr::Err { value, .. } => infer_simple_expr_hr_type(value),
            _ => None,
        }));
        return Some(HrType::Result(Box::new(ok_ty), Box::new(err_ty)));
    }

    normalized
}

pub(super) fn collect_return_exprs<'a>(stmts: &'a [Stmt], out: &mut Vec<&'a Expr>) {
    for stmt in stmts {
        match stmt {
            Stmt::Return {
                value: Some(expr), ..
            } => out.push(expr),
            Stmt::Block { stmts: inner, .. }
            | Stmt::While { body: inner, .. }
            | Stmt::For { body: inner, .. }
            | Stmt::Loop { body: inner, .. } => collect_return_exprs(inner, out),
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                collect_return_exprs(then_body, out);
                for (_, b) in else_if_clauses {
                    collect_return_exprs(b, out);
                }
                if let Some(eb) = else_body {
                    collect_return_exprs(eb, out);
                }
            }
            Stmt::Match { arms, .. } => {
                for arm in arms {
                    collect_return_exprs(&arm.body, out);
                }
            }
            _ => {}
        }
    }
}

fn infer_simple_expr_hr_type(expr: &Expr) -> Option<HrType> {
    match expr {
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::StringInterpolation { .. } => {
            Some(HrType::Str)
        }
        Expr::BoolLit { .. } => Some(HrType::Bool),
        Expr::FloatLit { .. } => Some(HrType::Float),
        Expr::CharLit { .. } => Some(HrType::Char),
        Expr::IntLit { .. } => Some(HrType::Int),
        _ => None,
    }
}

pub fn normalize_builtin_generic_type(ty: &mut HrType) {
    match ty {
        HrType::Generic(name, args) => {
            for arg in args.iter_mut() {
                normalize_builtin_generic_type(arg);
            }
            match (name.as_str(), args.len()) {
                ("Option", 1) => {
                    let inner = args.remove(0);
                    *ty = HrType::Option(Box::new(inner));
                }
                ("Result", 2) => {
                    let err = args.remove(1);
                    let ok = args.remove(0);
                    *ty = HrType::Result(Box::new(ok), Box::new(err));
                }
                ("HashMap", 2) => {
                    let v = args.remove(1);
                    let k = args.remove(0);
                    *ty = HrType::HashMap(Box::new(k), Box::new(v));
                }
                ("Array", 1) => {
                    let inner = args.remove(0);
                    *ty = HrType::Array(Box::new(inner));
                }
                _ => {}
            }
        }
        HrType::Array(inner)
        | HrType::Option(inner)
        | HrType::Ref(inner, _)
        | HrType::RefMut(inner, _) => normalize_builtin_generic_type(inner),
        HrType::Result(a, b) | HrType::HashMap(a, b) => {
            normalize_builtin_generic_type(a);
            normalize_builtin_generic_type(b);
        }
        HrType::Tuple(elems) => {
            for e in elems {
                normalize_builtin_generic_type(e);
            }
        }
        HrType::Function(params, ret) => {
            for p in params {
                normalize_builtin_generic_type(p);
            }
            normalize_builtin_generic_type(ret);
        }
        _ => {}
    }
}

fn desugar_stmts_templates_and_types(stmts: &mut [Stmt]) {
    desugar_stmts_templates_and_types_at_depth(stmts, 0);
}

fn desugar_stmts_templates_and_types_at_depth(stmts: &mut [Stmt], depth: usize) {
    for stmt in stmts {
        desugar_stmt_templates_and_types_at_depth(stmt, depth);
    }
}

fn desugar_stmt_templates_and_types(stmt: &mut Stmt) {
    desugar_stmt_templates_and_types_at_depth(stmt, 0);
}

fn desugar_stmt_templates_and_types_at_depth(stmt: &mut Stmt, depth: usize) {
    match stmt {
        Stmt::VarDecl { ty, value, .. } | Stmt::Destructure { ty, value, .. } => {
            if let Some(ref mut t) = ty {
                normalize_builtin_generic_type(t);
            }
            desugar_expr_templates_and_types_at_depth(value, depth);
        }
        Stmt::ConstDecl { ty, value, .. } => {
            normalize_builtin_generic_type(ty);
            desugar_expr_templates_and_types_at_depth(value, depth);
        }
        Stmt::Assignment { target, value, .. } => {
            desugar_expr_templates_and_types_at_depth(target, depth);
            desugar_expr_templates_and_types_at_depth(value, depth);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            desugar_expr_templates_and_types_at_depth(expr, depth);
        }
        Stmt::Return {
            value: Some(expr), ..
        }
        | Stmt::Break {
            value: Some(expr), ..
        } => {
            desugar_expr_templates_and_types_at_depth(expr, depth);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            desugar_expr_templates_and_types_at_depth(condition, depth);
            desugar_stmts_templates_and_types_at_depth(then_body, depth);
            for (c, b) in else_if_clauses {
                desugar_expr_templates_and_types_at_depth(c, depth);
                desugar_stmts_templates_and_types_at_depth(b, depth);
            }
            if let Some(ref mut eb) = else_body {
                desugar_stmts_templates_and_types_at_depth(eb, depth);
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            desugar_expr_templates_and_types_at_depth(condition, depth);
            desugar_stmts_templates_and_types_at_depth(body, depth);
        }
        Stmt::For { iterable, body, .. } => {
            desugar_expr_templates_and_types_at_depth(iterable, depth);
            desugar_stmts_templates_and_types_at_depth(body, depth);
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            desugar_stmts_templates_and_types_at_depth(body, depth);
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            desugar_expr_templates_and_types_at_depth(scrutinee, depth);
            for arm in arms {
                desugar_stmts_templates_and_types_at_depth(&mut arm.body, depth);
            }
        }
        _ => {}
    }
}

fn desugar_expr_templates_and_types(expr: &mut Expr) {
    desugar_expr_templates_and_types_at_depth(expr, 0);
}

fn desugar_expr_templates_and_types_at_depth(expr: &mut Expr, depth: usize) {
    match expr {
        Expr::TemplateLit { source, span } => {
            if let Some(parts) =
                parse_template_interpolation_parts_at_depth(source, *span, depth + 1)
            {
                *expr = Expr::StringInterpolation { parts, span: *span };
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    desugar_expr_templates_and_types_at_depth(e, depth);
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
            desugar_expr_templates_and_types_at_depth(left, depth);
            desugar_expr_templates_and_types_at_depth(right, depth);
        }
        Expr::UnaryOp { operand: inner, .. }
        | Expr::FieldAccess { object: inner, .. }
        | Expr::Ref { value: inner, .. }
        | Expr::RefMut { value: inner, .. }
        | Expr::Deref { value: inner, .. }
        | Expr::Rebound { value: inner, .. }
        | Expr::Some { value: inner, .. }
        | Expr::Ok { value: inner, .. }
        | Expr::Err { value: inner, .. }
        | Expr::Length { value: inner, .. }
        | Expr::TryPropagate { value: inner, .. }
        | Expr::Withdraw {
            collection: inner, ..
        }
        | Expr::Loot { handle: inner, .. } => {
            desugar_expr_templates_and_types_at_depth(inner, depth);
        }
        Expr::Cast {
            value, target_type, ..
        } => {
            desugar_expr_templates_and_types_at_depth(value, depth);
            normalize_builtin_generic_type(target_type);
        }
        Expr::Call { callee, args, .. }
        | Expr::MethodCall {
            receiver: callee,
            args,
            ..
        } => {
            desugar_expr_templates_and_types_at_depth(callee, depth);
            for arg in args {
                desugar_expr_templates_and_types_at_depth(arg, depth);
            }
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for elem in elements {
                desugar_expr_templates_and_types_at_depth(elem, depth);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                desugar_expr_templates_and_types_at_depth(k, depth);
                desugar_expr_templates_and_types_at_depth(v, depth);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, fexpr) in fields {
                desugar_expr_templates_and_types_at_depth(fexpr, depth);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            desugar_expr_templates_and_types_at_depth(condition, depth);
            desugar_stmts_templates_and_types_at_depth(then_body, depth);
            desugar_stmts_templates_and_types_at_depth(else_body, depth);
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            desugar_expr_templates_and_types_at_depth(scrutinee, depth);
            for arm in arms {
                desugar_stmts_templates_and_types_at_depth(&mut arm.body, depth);
            }
        }
        Expr::Closure { params, body, .. } => {
            for p in params {
                normalize_builtin_generic_type(&mut p.ty);
            }
            desugar_expr_templates_and_types_at_depth(body, depth);
        }
        Expr::Lambda { params, body, .. } => {
            for p in params {
                normalize_builtin_generic_type(&mut p.ty);
            }
            desugar_stmts_templates_and_types_at_depth(body, depth);
        }
        Expr::SideQuest { body, .. } => {
            desugar_stmts_templates_and_types_at_depth(body, depth);
        }
        _ => {}
    }
}

/// Finds the byte offset of the matching `}}` closing an interpolation expression,
/// tracking nested `{{...}}` string literals, `{{{...}}}` template literals, and `\` escapes.
fn find_matching_double_close(after_open: &str) -> Option<usize> {
    let bytes = after_open.as_bytes();
    let mut depth = 1usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        if depth == 1 && bytes[i..].starts_with(b"{{{") {
            let mut open_count = 0usize;
            while i + open_count < bytes.len() && bytes[i + open_count] == b'{' {
                open_count += 1;
            }
            i += open_count;
            let mut closed = false;
            while i < bytes.len() {
                let mut close_count = 0usize;
                while i + close_count < bytes.len() && bytes[i + close_count] == b'}' {
                    close_count += 1;
                }
                if close_count >= open_count {
                    i += open_count;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            continue;
        }
        if bytes[i..].starts_with(b"{{") {
            depth += 1;
            i += 2;
            continue;
        }
        if bytes[i..].starts_with(b"}}") {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    None
}

fn relocate_stmt_spans(stmts: &mut [Stmt], outer: Span) {
    for stmt in stmts {
        match stmt {
            Stmt::VarDecl { value, span, .. }
            | Stmt::Destructure { value, span, .. }
            | Stmt::ConstDecl { value, span, .. }
            | Stmt::ExprStmt { expr: value, span }
            | Stmt::Print { expr: value, span }
            | Stmt::PrintErr { expr: value, span } => {
                *span = outer;
                relocate_expr_spans(value, outer);
            }
            Stmt::Assignment {
                target,
                value,
                span,
            } => {
                *span = outer;
                relocate_expr_spans(target, outer);
                relocate_expr_spans(value, outer);
            }
            Stmt::Return { value, span } | Stmt::Break { value, span } => {
                *span = outer;
                if let Some(ref mut v) = value {
                    relocate_expr_spans(v, outer);
                }
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                span,
            } => {
                *span = outer;
                relocate_expr_spans(condition, outer);
                relocate_stmt_spans(then_body, outer);
                for (c, b) in else_if_clauses {
                    relocate_expr_spans(c, outer);
                    relocate_stmt_spans(b, outer);
                }
                if let Some(ref mut eb) = else_body {
                    relocate_stmt_spans(eb, outer);
                }
            }
            Stmt::While {
                condition,
                body,
                span,
            } => {
                *span = outer;
                relocate_expr_spans(condition, outer);
                relocate_stmt_spans(body, outer);
            }
            Stmt::For {
                iterable,
                body,
                span,
                ..
            } => {
                *span = outer;
                relocate_expr_spans(iterable, outer);
                relocate_stmt_spans(body, outer);
            }
            Stmt::Loop { body, span } | Stmt::Block { stmts: body, span } => {
                *span = outer;
                relocate_stmt_spans(body, outer);
            }
            Stmt::Match {
                scrutinee,
                arms,
                span,
            } => {
                *span = outer;
                relocate_expr_spans(scrutinee, outer);
                for arm in arms {
                    arm.span = outer;
                    relocate_stmt_spans(&mut arm.body, outer);
                }
            }
            Stmt::Continue { span } | Stmt::ReadIn { span, .. } | Stmt::Ghosted { span, .. } => {
                *span = outer;
            }
        }
    }
}

fn relocate_expr_spans(expr: &mut Expr, outer: Span) {
    match expr {
        Expr::IntLit { span, .. }
        | Expr::FloatLit { span, .. }
        | Expr::StringLit { span, .. }
        | Expr::TemplateLit { span, .. }
        | Expr::CharLit { span, .. }
        | Expr::BoolLit { span, .. }
        | Expr::Ident { span, .. }
        | Expr::None { span }
        | Expr::PathExpr { span, .. }
        | Expr::SelfRef { span } => *span = outer,
        Expr::StringInterpolation { parts, span } => {
            *span = outer;
            for part in parts {
                if let StringPart::Expr(e) = part {
                    relocate_expr_spans(e, outer);
                }
            }
        }
        Expr::BinaryOp {
            left, right, span, ..
        }
        | Expr::Index {
            object: left,
            index: right,
            span,
        }
        | Expr::Range {
            start: left,
            end: right,
            span,
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            span,
        }
        | Expr::Yeet {
            collection: left,
            value: right,
            span,
        } => {
            *span = outer;
            relocate_expr_spans(left, outer);
            relocate_expr_spans(right, outer);
        }
        Expr::UnaryOp {
            operand: inner,
            span,
            ..
        }
        | Expr::FieldAccess {
            object: inner,
            span,
            ..
        }
        | Expr::Ref { value: inner, span }
        | Expr::RefMut { value: inner, span }
        | Expr::Deref { value: inner, span }
        | Expr::Rebound { value: inner, span }
        | Expr::Some { value: inner, span }
        | Expr::Ok { value: inner, span }
        | Expr::Err { value: inner, span }
        | Expr::Cast {
            value: inner, span, ..
        }
        | Expr::Length { value: inner, span }
        | Expr::TryPropagate { value: inner, span }
        | Expr::Withdraw {
            collection: inner,
            span,
        }
        | Expr::Loot {
            handle: inner,
            span,
        } => {
            *span = outer;
            relocate_expr_spans(inner, outer);
        }
        Expr::Call {
            callee, args, span, ..
        }
        | Expr::MethodCall {
            receiver: callee,
            args,
            span,
            ..
        } => {
            *span = outer;
            relocate_expr_spans(callee, outer);
            for a in args {
                relocate_expr_spans(a, outer);
            }
        }
        Expr::ArrayLit { elements, span } | Expr::TupleLit { elements, span } => {
            *span = outer;
            for e in elements {
                relocate_expr_spans(e, outer);
            }
        }
        Expr::HashMapLit { entries, span } => {
            *span = outer;
            for (k, v) in entries {
                relocate_expr_spans(k, outer);
                relocate_expr_spans(v, outer);
            }
        }
        Expr::StructLit { fields, span, .. } => {
            *span = outer;
            for (_, v) in fields {
                relocate_expr_spans(v, outer);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            span,
        } => {
            *span = outer;
            relocate_expr_spans(condition, outer);
            relocate_stmt_spans(then_body, outer);
            relocate_stmt_spans(else_body, outer);
        }
        Expr::MatchExpr {
            scrutinee,
            arms,
            span,
        } => {
            *span = outer;
            relocate_expr_spans(scrutinee, outer);
            for arm in arms {
                arm.span = outer;
                relocate_stmt_spans(&mut arm.body, outer);
            }
        }
        Expr::Closure { params, body, span } => {
            *span = outer;
            for p in params {
                p.span = outer;
            }
            relocate_expr_spans(body, outer);
        }
        Expr::Lambda { params, body, span } => {
            *span = outer;
            for p in params {
                p.span = outer;
            }
            relocate_stmt_spans(body, outer);
        }
        Expr::SideQuest { body, span } => {
            *span = outer;
            relocate_stmt_spans(body, outer);
        }
    }
}

/// Parses non-frontmatter `{{{ ... {{expr}} ... }}}` template interpolations, anchoring
/// all parsed subexpression spans to `outer_span` for accurate diagnostics and NLL liveness.
pub fn parse_template_interpolation_parts_with_span(
    source: &str,
    outer_span: Span,
) -> Option<Vec<StringPart>> {
    parse_template_interpolation_parts_at_depth(source, outer_span, 0)
}

fn parse_template_interpolation_parts_at_depth(
    source: &str,
    outer_span: Span,
    depth: usize,
) -> Option<Vec<StringPart>> {
    if depth >= MAX_TEMPLATE_INTERP_DEPTH
        || source.trim_start().starts_with("---")
        || !source.contains("{{")
    {
        return None;
    }
    let mut parts = Vec::new();
    let mut rest = source;
    let mut has_interp = false;

    while let Some(open_idx) = rest.find("{{") {
        if open_idx > 0 {
            parts.push(StringPart::Literal(rest[..open_idx].to_string()));
        }
        let after_open = &rest[open_idx + 2..];
        let Some(close_idx) = find_matching_double_close(after_open) else {
            parts.push(StringPart::Literal(rest[open_idx..].to_string()));
            rest = "";
            break;
        };
        let expr_source = after_open[..close_idx].trim();
        if expr_source.is_empty() {
            has_interp = true;
            rest = &after_open[close_idx + 2..];
            continue;
        }
        let parsed_expr = match crate::lexer::tokenize(expr_source) {
            Ok(tokens) => {
                let mut parser = crate::parser::Parser::new(tokens);
                match parser.parse_expr() {
                    Ok(expr) if parser.at_end() => Some(expr),
                    Ok(_) => None,
                    Err(_parse_errs) => None,
                }
            }
            Err(_lex_errs) => None,
        };
        match parsed_expr {
            Some(mut expr_ast) => {
                desugar_expr_templates_and_types_at_depth(&mut expr_ast, depth + 1);
                if outer_span.line > 0 {
                    relocate_expr_spans(&mut expr_ast, outer_span);
                }
                parts.push(StringPart::Expr(expr_ast));
                has_interp = true;
            }
            None => {
                // Preserve literal `{{...}}` text when not a valid HR-Lang expression
                // (required by 4-brace raw templates such as `{{{{...{{{ triple }}}...}}}}`).
                parts.push(StringPart::Literal(format!(
                    "{{{{{}}}}}",
                    &after_open[..close_idx]
                )));
            }
        }
        rest = &after_open[close_idx + 2..];
    }
    if !rest.is_empty() {
        parts.push(StringPart::Literal(rest.to_string()));
    }
    has_interp.then_some(parts)
}
