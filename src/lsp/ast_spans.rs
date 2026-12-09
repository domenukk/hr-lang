//! AST span tagging and unqualified-import reference scanning for the HR-Lang LSP server.

use std::collections::HashSet;

use crate::{
    ast::{
        types::HrType, EnumDecl, EnumVariant, Expr, ExternBlockDecl, ExternDecl, FieldDecl,
        FunctionDecl, ImplBlock, ImportDecl, Item, MatchArm, ModuleDecl, Param, Pattern, Program,
        StanDecl, Stmt, StructDecl, TraitDecl, WhereClause,
    },
    span::Span,
};

/// High-bit marker applied to `Span::start` on AST nodes loaded from external `.hr` modules
/// so diagnostics originating inside imported files are never misattributed to the open buffer.
pub(super) const IMPORTED_SPAN_FLAG: usize = 1usize << (usize::BITS - 2);

#[inline]
pub(super) const fn is_imported_span(span: Span) -> bool {
    (span.start & IMPORTED_SPAN_FLAG) != 0
}

#[inline]
fn mark_span(span: &mut Span) {
    span.start |= IMPORTED_SPAN_FLAG;
}

/// Returns `true` when a `dead-import` lint on `import_span` refers to a `tax`-resolved module
/// whose exported symbols are referenced unqualified in `open_program` (e.g. `tax steps >_<` + `step_one //`).
pub(super) fn is_resolved_import_used(
    open_program: &Program,
    resolved_program: &Program,
    import_span: Span,
) -> bool {
    let mut exported = HashSet::new();
    collect_module_exports_for_import(&resolved_program.items, import_span, &mut exported);
    if exported.is_empty() {
        return false;
    }
    let mut referenced = HashSet::new();
    for item in &open_program.items {
        collect_ident_refs_in_item(item, &mut referenced);
    }
    exported.iter().any(|sym| referenced.contains(sym))
}

fn collect_module_exports_for_import(
    items: &[Item],
    import_span: Span,
    exported: &mut HashSet<String>,
) {
    for item in items {
        if let Item::Module(m) = item {
            if m.span == import_span {
                collect_declared_names(&m.items, exported);
            } else {
                collect_module_exports_for_import(&m.items, import_span, exported);
            }
        }
    }
}

fn collect_declared_names(items: &[Item], names: &mut HashSet<String>) {
    for item in items {
        match item {
            Item::Function(f) => {
                names.insert(f.name.clone());
            }
            Item::Struct(s) => {
                names.insert(s.name.clone());
            }
            Item::Enum(e) => {
                names.insert(e.name.clone());
                for v in &e.variants {
                    names.insert(v.name.clone());
                }
            }
            Item::Trait(t) => {
                names.insert(t.name.clone());
            }
            Item::TypeAlias { name, .. } | Item::Stmt(Stmt::ConstDecl { name, .. }) => {
                names.insert(name.clone());
            }
            Item::Stan(st) => {
                names.insert(st.name.clone());
            }
            Item::ExternBlock(eb) => {
                for decl in &eb.declarations {
                    names.insert(decl.name.clone());
                }
            }
            Item::Module(m) => {
                names.insert(m.name.clone());
                collect_declared_names(&m.items, names);
            }
            Item::Impl(_) | Item::Import(_) | Item::Stmt(_) => {}
        }
    }
}

fn collect_ident_refs_in_item(item: &Item, refs: &mut HashSet<String>) {
    match item {
        Item::Function(f) => collect_ident_refs_in_fn(f, refs),
        Item::Struct(s) => {
            for fld in &s.fields {
                collect_ident_refs_in_type(&fld.ty, refs);
            }
        }
        Item::Enum(e) => {
            for v in &e.variants {
                for ft in &v.fields {
                    collect_ident_refs_in_type(ft, refs);
                }
            }
        }
        Item::Trait(t) => {
            for m in &t.methods {
                collect_ident_refs_in_fn(m, refs);
            }
        }
        Item::Impl(imp) => {
            collect_ident_refs_in_type(&imp.target_type, refs);
            if let Some(tr) = &imp.trait_name {
                refs.insert(tr.clone());
            }
            for m in &imp.methods {
                collect_ident_refs_in_fn(m, refs);
            }
        }
        Item::Module(m) => {
            for sub in &m.items {
                collect_ident_refs_in_item(sub, refs);
            }
        }
        Item::TypeAlias { target, .. } => collect_ident_refs_in_type(target, refs),
        Item::Stan(st) => {
            for s in st.before_body.iter().chain(st.after_body.iter()) {
                collect_ident_refs_in_stmt(s, refs);
            }
        }
        Item::Stmt(s) => collect_ident_refs_in_stmt(s, refs),
        Item::Import(_) | Item::ExternBlock(_) => {}
    }
}

fn collect_ident_refs_in_fn(f: &FunctionDecl, refs: &mut HashSet<String>) {
    for p in &f.params {
        collect_ident_refs_in_type(&p.ty, refs);
        if let Some(def) = p.default_value.as_deref() {
            collect_ident_refs_in_expr(def, refs);
        }
    }
    if let Some(ret) = &f.return_type {
        collect_ident_refs_in_type(ret, refs);
    }
    for wc in &f.where_clauses {
        for b in &wc.bounds {
            refs.insert(b.clone());
        }
    }
    for stmt in &f.body {
        collect_ident_refs_in_stmt(stmt, refs);
    }
}

fn collect_ident_refs_in_type(ty: &HrType, refs: &mut HashSet<String>) {
    match ty {
        HrType::Named(n) => {
            refs.insert(n.clone());
        }
        HrType::Generic(n, args) => {
            refs.insert(n.clone());
            for a in args {
                collect_ident_refs_in_type(a, refs);
            }
        }
        HrType::Array(inner)
        | HrType::Option(inner)
        | HrType::Ref(inner, _)
        | HrType::RefMut(inner, _) => collect_ident_refs_in_type(inner, refs),
        HrType::Result(ok, err) | HrType::HashMap(ok, err) => {
            collect_ident_refs_in_type(ok, refs);
            collect_ident_refs_in_type(err, refs);
        }
        HrType::Tuple(elems) => {
            for e in elems {
                collect_ident_refs_in_type(e, refs);
            }
        }
        HrType::Function(params, ret) => {
            for p in params {
                collect_ident_refs_in_type(p, refs);
            }
            collect_ident_refs_in_type(ret, refs);
        }
        HrType::Int
        | HrType::SizedInt(_)
        | HrType::Float
        | HrType::Bool
        | HrType::Str
        | HrType::Char
        | HrType::Void
        | HrType::SelfType => {}
    }
}

fn collect_ident_refs_in_stmt(stmt: &Stmt, refs: &mut HashSet<String>) {
    match stmt {
        Stmt::VarDecl { ty, value, .. } => {
            if let Some(t) = ty {
                collect_ident_refs_in_type(t, refs);
            }
            collect_ident_refs_in_expr(value, refs);
        }
        Stmt::ConstDecl { ty, value, .. } => {
            collect_ident_refs_in_type(ty, refs);
            collect_ident_refs_in_expr(value, refs);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            collect_ident_refs_in_expr(expr, refs);
        }
        Stmt::Assignment { target, value, .. } => {
            collect_ident_refs_in_expr(target, refs);
            collect_ident_refs_in_expr(value, refs);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_ident_refs_in_expr(condition, refs);
            for s in then_body {
                collect_ident_refs_in_stmt(s, refs);
            }
            for (c, b) in else_if_clauses {
                collect_ident_refs_in_expr(c, refs);
                for s in b {
                    collect_ident_refs_in_stmt(s, refs);
                }
            }
            if let Some(eb) = else_body {
                for s in eb {
                    collect_ident_refs_in_stmt(s, refs);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_ident_refs_in_expr(condition, refs);
            for s in body {
                collect_ident_refs_in_stmt(s, refs);
            }
        }
        Stmt::For { iterable, body, .. } => {
            collect_ident_refs_in_expr(iterable, refs);
            for s in body {
                collect_ident_refs_in_stmt(s, refs);
            }
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            for s in body {
                collect_ident_refs_in_stmt(s, refs);
            }
        }
        Stmt::Break { value, .. } | Stmt::Return { value, .. } => {
            if let Some(v) = value {
                collect_ident_refs_in_expr(v, refs);
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_ident_refs_in_expr(scrutinee, refs);
            for arm in arms {
                collect_ident_refs_in_pattern(&arm.pattern, refs);
                for s in &arm.body {
                    collect_ident_refs_in_stmt(s, refs);
                }
            }
        }
        Stmt::Destructure { pattern, value, .. } => {
            collect_ident_refs_in_pattern(pattern, refs);
            collect_ident_refs_in_expr(value, refs);
        }
        Stmt::Ghosted { name, .. } => {
            refs.insert(name.clone());
        }
        Stmt::ReadIn { .. } | Stmt::Continue { .. } => {}
    }
}

fn collect_ident_refs_in_pattern(pat: &Pattern, refs: &mut HashSet<String>) {
    match pat {
        Pattern::Literal(e) => collect_ident_refs_in_expr(e, refs),
        Pattern::Variant { path, bindings } => {
            for seg in path {
                refs.insert(seg.clone());
            }
            for b in bindings {
                collect_ident_refs_in_pattern(b, refs);
            }
        }
        Pattern::Struct { path, fields, .. } => {
            for seg in path {
                refs.insert(seg.clone());
            }
            for (_, p) in fields {
                collect_ident_refs_in_pattern(p, refs);
            }
        }
        Pattern::Tuple(elems) => {
            for e in elems {
                collect_ident_refs_in_pattern(e, refs);
            }
        }
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
            collect_ident_refs_in_pattern(inner, refs);
        }
        Pattern::Ident(_) | Pattern::Wildcard | Pattern::None => {}
    }
}

fn collect_ident_refs_in_expr(expr: &Expr, refs: &mut HashSet<String>) {
    match expr {
        Expr::Ident { name, .. } => {
            refs.insert(name.clone());
        }
        Expr::PathExpr { segments, .. } => {
            for seg in segments {
                refs.insert(seg.clone());
            }
        }
        Expr::StructLit { name, fields, .. } => {
            refs.insert(name.clone());
            for (_, val) in fields {
                collect_ident_refs_in_expr(val, refs);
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
            collect_ident_refs_in_expr(left, refs);
            collect_ident_refs_in_expr(right, refs);
        }
        Expr::UnaryOp { operand: inner, .. }
        | Expr::FieldAccess { object: inner, .. }
        | Expr::Some { value: inner, .. }
        | Expr::Ok { value: inner, .. }
        | Expr::Err { value: inner, .. }
        | Expr::Ref { value: inner, .. }
        | Expr::RefMut { value: inner, .. }
        | Expr::Deref { value: inner, .. }
        | Expr::Rebound { value: inner, .. }
        | Expr::Length { value: inner, .. }
        | Expr::TryPropagate { value: inner, .. }
        | Expr::Withdraw {
            collection: inner, ..
        }
        | Expr::Loot { handle: inner, .. } => collect_ident_refs_in_expr(inner, refs),
        Expr::Cast {
            value, target_type, ..
        } => {
            collect_ident_refs_in_expr(value, refs);
            collect_ident_refs_in_type(target_type, refs);
        }
        Expr::Call { callee, args, .. } => {
            collect_ident_refs_in_expr(callee, refs);
            for a in args {
                collect_ident_refs_in_expr(a, refs);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_ident_refs_in_expr(receiver, refs);
            for a in args {
                collect_ident_refs_in_expr(a, refs);
            }
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for e in elements {
                collect_ident_refs_in_expr(e, refs);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_ident_refs_in_expr(k, refs);
                collect_ident_refs_in_expr(v, refs);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_ident_refs_in_expr(condition, refs);
            for s in then_body.iter().chain(else_body.iter()) {
                collect_ident_refs_in_stmt(s, refs);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_ident_refs_in_expr(scrutinee, refs);
            for arm in arms {
                collect_ident_refs_in_pattern(&arm.pattern, refs);
                for s in &arm.body {
                    collect_ident_refs_in_stmt(s, refs);
                }
            }
        }
        Expr::Closure { params, body, .. } => {
            for p in params {
                collect_ident_refs_in_type(&p.ty, refs);
            }
            collect_ident_refs_in_expr(body, refs);
        }
        Expr::Lambda { params, body, .. } => {
            for p in params {
                collect_ident_refs_in_type(&p.ty, refs);
            }
            for s in body {
                collect_ident_refs_in_stmt(s, refs);
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for p in parts {
                if let crate::ast::StringPart::Expr(inner) = p {
                    collect_ident_refs_in_expr(inner, refs);
                }
            }
        }
        Expr::SideQuest { body, .. } => {
            for s in body {
                collect_ident_refs_in_stmt(s, refs);
            }
        }
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::None { .. }
        | Expr::SelfRef { .. }
        | Expr::TemplateLit { .. } => {}
    }
}

// ── Exhaustive AST Span Tagging ─────────────────────────────────

pub(super) fn mark_items_spans_imported(items: &mut [Item]) {
    for item in items {
        mark_item_spans_imported(item);
    }
}

fn mark_item_spans_imported(item: &mut Item) {
    match item {
        Item::Function(FunctionDecl {
            params,
            body,
            where_clauses,
            span,
            ..
        }) => {
            mark_span(span);
            mark_params(params);
            for WhereClause { span: wc_span, .. } in where_clauses {
                mark_span(wc_span);
            }
            mark_stmts(body);
        }
        Item::Struct(StructDecl { fields, span, .. }) => {
            mark_span(span);
            for FieldDecl { span: f_span, .. } in fields {
                mark_span(f_span);
            }
        }
        Item::Enum(EnumDecl { variants, span, .. }) => {
            mark_span(span);
            for EnumVariant { span: v_span, .. } in variants {
                mark_span(v_span);
            }
        }
        Item::Trait(TraitDecl { methods, span, .. }) => {
            mark_span(span);
            for method in methods {
                mark_fn_decl(method);
            }
        }
        Item::Impl(ImplBlock { methods, span, .. }) => {
            mark_span(span);
            for method in methods {
                mark_fn_decl(method);
            }
        }
        Item::Module(ModuleDecl { items, span, .. }) => {
            mark_span(span);
            mark_items_spans_imported(items);
        }
        Item::Import(ImportDecl { span, .. }) => mark_span(span),
        Item::ExternBlock(ExternBlockDecl {
            declarations, span, ..
        }) => {
            mark_span(span);
            for ExternDecl {
                params,
                span: d_span,
                ..
            } in declarations
            {
                mark_span(d_span);
                mark_params(params);
            }
        }
        Item::TypeAlias { span, .. } => mark_span(span),
        Item::Stan(StanDecl {
            before_body,
            after_body,
            span,
            ..
        }) => {
            mark_span(span);
            mark_stmts(before_body);
            mark_stmts(after_body);
        }
        Item::Stmt(stmt) => mark_stmt(stmt),
    }
}

fn mark_fn_decl(f: &mut FunctionDecl) {
    mark_span(&mut f.span);
    mark_params(&mut f.params);
    for wc in &mut f.where_clauses {
        mark_span(&mut wc.span);
    }
    mark_stmts(&mut f.body);
}

fn mark_params(params: &mut [Param]) {
    for param in params {
        mark_span(&mut param.span);
        if let Some(default_expr) = param.default_value.as_deref_mut() {
            mark_expr(default_expr);
        }
    }
}

fn mark_stmts(stmts: &mut [Stmt]) {
    for stmt in stmts {
        mark_stmt(stmt);
    }
}

fn mark_stmt(stmt: &mut Stmt) {
    match stmt {
        Stmt::VarDecl { value, span, .. }
        | Stmt::Destructure { value, span, .. }
        | Stmt::ConstDecl { value, span, .. } => {
            mark_span(span);
            mark_expr(value);
        }
        Stmt::ExprStmt { expr, span }
        | Stmt::Print { expr, span }
        | Stmt::PrintErr { expr, span } => {
            mark_span(span);
            mark_expr(expr);
        }
        Stmt::ReadIn { span, .. } | Stmt::Continue { span } | Stmt::Ghosted { span, .. } => {
            mark_span(span);
        }
        Stmt::Assignment {
            target,
            value,
            span,
        } => {
            mark_span(span);
            mark_expr(target);
            mark_expr(value);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            span,
        } => {
            mark_span(span);
            mark_expr(condition);
            mark_stmts(then_body);
            for (cond, body) in else_if_clauses {
                mark_expr(cond);
                mark_stmts(body);
            }
            if let Some(else_stmts) = else_body {
                mark_stmts(else_stmts);
            }
        }
        Stmt::While {
            condition,
            body,
            span,
        } => {
            mark_span(span);
            mark_expr(condition);
            mark_stmts(body);
        }
        Stmt::For {
            iterable,
            body,
            span,
            ..
        } => {
            mark_span(span);
            mark_expr(iterable);
            mark_stmts(body);
        }
        Stmt::Loop { body, span } | Stmt::Block { stmts: body, span } => {
            mark_span(span);
            mark_stmts(body);
        }
        Stmt::Break { value, span } | Stmt::Return { value, span } => {
            mark_span(span);
            if let Some(expr) = value {
                mark_expr(expr);
            }
        }
        Stmt::Match {
            scrutinee,
            arms,
            span,
        } => {
            mark_span(span);
            mark_expr(scrutinee);
            for arm in arms {
                mark_match_arm(arm);
            }
        }
    }
}

fn mark_match_arm(arm: &mut MatchArm) {
    mark_span(&mut arm.span);
    mark_pattern(&mut arm.pattern);
    mark_stmts(&mut arm.body);
}

fn mark_pattern(pat: &mut Pattern) {
    match pat {
        Pattern::Literal(expr) => mark_expr(expr),
        Pattern::Ident(_) | Pattern::Wildcard | Pattern::None => {}
        Pattern::Variant { bindings, .. } | Pattern::Tuple(bindings) => {
            for b in bindings {
                mark_pattern(b);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                mark_pattern(p);
            }
        }
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => mark_pattern(inner),
    }
}

fn mark_expr(expr: &mut Expr) {
    match expr {
        Expr::IntLit { span, .. }
        | Expr::FloatLit { span, .. }
        | Expr::StringLit { span, .. }
        | Expr::CharLit { span, .. }
        | Expr::BoolLit { span, .. }
        | Expr::Ident { span, .. }
        | Expr::None { span }
        | Expr::PathExpr { span, .. }
        | Expr::SelfRef { span }
        | Expr::TemplateLit { span, .. } => mark_span(span),
        Expr::BinaryOp {
            left, right, span, ..
        } => {
            mark_span(span);
            mark_expr(left);
            mark_expr(right);
        }
        Expr::UnaryOp { operand, span, .. } => {
            mark_span(span);
            mark_expr(operand);
        }
        Expr::Call {
            callee, args, span, ..
        } => {
            mark_span(span);
            mark_expr(callee);
            for arg in args {
                mark_expr(arg);
            }
        }
        Expr::MethodCall {
            receiver,
            args,
            span,
            ..
        } => {
            mark_span(span);
            mark_expr(receiver);
            for arg in args {
                mark_expr(arg);
            }
        }
        Expr::FieldAccess { object, span, .. } => {
            mark_span(span);
            mark_expr(object);
        }
        Expr::Index {
            object,
            index,
            span,
        } => {
            mark_span(span);
            mark_expr(object);
            mark_expr(index);
        }
        Expr::ArrayLit { elements, span } | Expr::TupleLit { elements, span } => {
            mark_span(span);
            for elem in elements {
                mark_expr(elem);
            }
        }
        Expr::HashMapLit { entries, span } => {
            mark_span(span);
            for (k, v) in entries {
                mark_expr(k);
                mark_expr(v);
            }
        }
        Expr::StructLit { fields, span, .. } => {
            mark_span(span);
            for (_, val) in fields {
                mark_expr(val);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            span,
        } => {
            mark_span(span);
            mark_expr(condition);
            mark_stmts(then_body);
            mark_stmts(else_body);
        }
        Expr::MatchExpr {
            scrutinee,
            arms,
            span,
        } => {
            mark_span(span);
            mark_expr(scrutinee);
            for arm in arms {
                mark_match_arm(arm);
            }
        }
        Expr::Closure {
            params, body, span, ..
        } => {
            mark_span(span);
            mark_params(params);
            mark_expr(body);
        }
        Expr::Lambda { params, body, span } => {
            mark_span(span);
            mark_params(params);
            mark_stmts(body);
        }
        Expr::Some { value, span }
        | Expr::Ok { value, span }
        | Expr::Err { value, span }
        | Expr::Ref { value, span }
        | Expr::RefMut { value, span }
        | Expr::Deref { value, span }
        | Expr::Rebound { value, span }
        | Expr::Cast { value, span, .. }
        | Expr::Length { value, span }
        | Expr::TryPropagate { value, span } => {
            mark_span(span);
            mark_expr(value);
        }
        Expr::Range { start, end, span } | Expr::RangeInclusive { start, end, span } => {
            mark_span(span);
            mark_expr(start);
            mark_expr(end);
        }
        Expr::StringInterpolation { parts, span } => {
            mark_span(span);
            for part in parts {
                if let crate::ast::StringPart::Expr(inner) = part {
                    mark_expr(inner);
                }
            }
        }
        Expr::Yeet {
            collection,
            value,
            span,
        } => {
            mark_span(span);
            mark_expr(collection);
            mark_expr(value);
        }
        Expr::Withdraw { collection, span } => {
            mark_span(span);
            mark_expr(collection);
        }
        Expr::SideQuest { body, span } => {
            mark_span(span);
            mark_stmts(body);
        }
        Expr::Loot { handle, span } => {
            mark_span(span);
            mark_expr(handle);
        }
    }
}
