//! Dead Code Detection — HR's most dreaded audit.
//!
//! 💀 "This employee was hired but never showed up to a single meeting!"
//!
//! Detects:
//! - Functions declared but never called (skip main, test_*)
//! - Structs declared but never used
//! - Imports declared but never referenced

use rustc_hash::FxHashSet as HashSet;

use super::{LintDiagnostic, LintSeverity};
use crate::{
    ast::{
        types::HrType, Expr, FunctionDecl, ImportDecl, Item, Pattern, Program, Stmt, StringPart,
    },
    span::Span,
};

/// Program-level dead code detection (resolving `tax` module exports when `resolved` is provided).
pub fn check_dead_code_with_resolved(
    program: &Program,
    resolved: Option<&Program>,
    diags: &mut Vec<LintDiagnostic>,
) {
    let mut declared_fns: Vec<(String, Span)> = Vec::new();
    let mut declared_structs: Vec<(String, Span)> = Vec::new();
    let mut declared_imports: Vec<(String, String, Span)> = Vec::new();

    collect_declarations(
        &program.items,
        &mut declared_fns,
        &mut declared_structs,
        &mut declared_imports,
    );

    let mut referenced: HashSet<String> = HashSet::default();
    for item in &program.items {
        collect_references_in_item(item, &mut referenced);
    }

    emit_dead_functions(&declared_fns, &referenced, diags);
    emit_dead_structs(&declared_structs, &referenced, diags);
    emit_dead_imports(
        &declared_imports,
        &referenced,
        match resolved {
            Some(r) => r,
            None => program,
        },
        diags,
    );
}

fn emit_dead_functions(
    declared: &[(String, Span)],
    referenced: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
) {
    for (name, span) in declared {
        if name == "main"
            || name.starts_with("test_")
            || name.starts_with("probe_")
            || name.starts_with('_')
        {
            continue;
        }
        if !referenced.contains(name.as_str()) {
            diags.push(LintDiagnostic {
                severity: LintSeverity::Warning,
                message: format!(
                    "💀 Function `{name}` was hired but never showed up to a single meeting! \
                     Consider firing them (removing) or giving them work."
                ),
                span: *span,
                rule_name: "dead-function",
            });
        }
    }
}

fn emit_dead_structs(
    declared: &[(String, Span)],
    referenced: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
) {
    for (name, span) in declared {
        if name.starts_with('_') {
            continue;
        }
        if !referenced.contains(name.as_str()) {
            diags.push(LintDiagnostic {
                severity: LintSeverity::Warning,
                message: format!(
                    "💀 Struct `{name}` was on the org chart but nobody knows what they do! \
                     Consider removing or actually using this type."
                ),
                span: *span,
                rule_name: "dead-struct",
            });
        }
    }
}

fn emit_dead_imports(
    declared: &[(String, String, Span)],
    local_referenced: &HashSet<String>,
    resolved_program: &Program,
    diags: &mut Vec<LintDiagnostic>,
) {
    for (effective_name, raw_mod, span) in declared {
        if effective_name.starts_with('_') {
            continue;
        }
        if local_referenced.contains(effective_name.as_str())
            || is_imported_module_used(raw_mod, *span, local_referenced, &resolved_program.items)
        {
            continue;
        }
        diags.push(LintDiagnostic {
            severity: LintSeverity::Warning,
            message: format!(
                "💀 Import `{effective_name}` got added to the group chat and ghosted literally everyone fr fr — \
                 drop this unused `tax` import bestie!"
            ),
            span: *span,
            rule_name: "dead-import",
        });
    }
}

fn is_imported_module_used(
    raw_mod: &str,
    import_span: Span,
    local_referenced: &HashSet<String>,
    resolved_items: &[Item],
) -> bool {
    let mut exports = HashSet::default();
    let mut other_refs = local_referenced.clone();
    for item in resolved_items {
        if let Item::Module(m) = item {
            if m.name == raw_mod || m.span == import_span {
                collect_module_exported_names(&m.items, &mut exports);
            } else {
                collect_references_in_item(item, &mut other_refs);
            }
        }
    }
    other_refs.contains(raw_mod) || exports.iter().any(|sym| other_refs.contains(sym.as_str()))
}

fn collect_module_exported_names(items: &[Item], names: &mut HashSet<String>) {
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
            Item::TypeAlias { name, .. }
            | Item::Stmt(Stmt::ConstDecl { name, .. } | Stmt::VarDecl { name, .. }) => {
                names.insert(name.clone());
            }
            Item::Stan(st) => {
                names.insert(st.name.clone());
            }
            Item::Module(m) => {
                names.insert(m.name.clone());
                collect_module_exported_names(&m.items, names);
            }
            _ => {}
        }
    }
}

// ── Pass 1: Collect declarations ────────────────────────────────

fn collect_declarations(
    items: &[Item],
    fns: &mut Vec<(String, Span)>,
    structs: &mut Vec<(String, Span)>,
    imports: &mut Vec<(String, String, Span)>,
) {
    for item in items {
        match item {
            Item::Function(f) if !f.is_public => fns.push((f.name.clone(), f.span)),
            Item::Struct(s) if !s.is_public => structs.push((s.name.clone(), s.span)),
            Item::Import(i) => {
                let raw_mod = i.path.last().cloned().unwrap_or_else(String::new);
                let name = import_name(i);
                imports.push((name, raw_mod, i.span));
            }
            Item::Module(m) => {
                collect_declarations(&m.items, fns, structs, imports);
            }
            Item::Trait(_) => {
                // Trait (aura) method declarations are interface requirements, never dead functions.
            }
            Item::Impl(imp) => {
                for method in &imp.methods {
                    // Don't mark trait impl methods or public methods as dead code.
                    if imp.trait_name.is_some() || method.is_public {
                        continue;
                    }
                    fns.push((method.name.clone(), method.span));
                }
            }
            _ => {}
        }
    }
}

/// Returns the effective name of an import (alias if present, or last path segment).
fn import_name(i: &ImportDecl) -> String {
    if let Some(alias) = &i.alias {
        alias.clone()
    } else {
        i.path.last().cloned().unwrap_or_else(String::new)
    }
}

// ── Pass 2: Collect references ──────────────────────────────────

fn collect_references_in_item(item: &Item, refs: &mut HashSet<String>) {
    match item {
        Item::Function(f) => collect_refs_in_function(f, refs),
        Item::Impl(imp) => {
            refs.insert(format_type_name(&imp.target_type));
            if let Some(trait_name) = &imp.trait_name {
                refs.insert(trait_name.clone());
            }
            for method in &imp.methods {
                collect_refs_in_function(method, refs);
            }
        }
        Item::Trait(t) => {
            for method in &t.methods {
                collect_refs_in_function(method, refs);
            }
        }
        Item::Module(m) => {
            for child in &m.items {
                collect_references_in_item(child, refs);
            }
        }
        Item::Stmt(s) => collect_refs_in_stmt(s, refs),
        Item::Struct(s) => {
            for field in &s.fields {
                collect_type_refs(&field.ty, refs);
            }
        }
        Item::Stan(stan) => {
            for stmt in &stan.before_body {
                collect_refs_in_stmt(stmt, refs);
            }
            for stmt in &stan.after_body {
                collect_refs_in_stmt(stmt, refs);
            }
        }
        _ => {}
    }
}

fn collect_refs_in_function(f: &FunctionDecl, refs: &mut HashSet<String>) {
    for param in &f.params {
        collect_type_refs(&param.ty, refs);
    }
    if let Some(ret) = &f.return_type {
        collect_type_refs(ret, refs);
    }
    for stmt in &f.body {
        collect_refs_in_stmt(stmt, refs);
    }
}

fn collect_type_refs(ty: &HrType, refs: &mut HashSet<String>) {
    match ty {
        HrType::Named(name) => {
            refs.insert(name.clone());
        }
        HrType::Generic(name, args) => {
            refs.insert(name.clone());
            for arg in args {
                collect_type_refs(arg, refs);
            }
        }
        HrType::Array(inner) | HrType::Option(inner) => collect_type_refs(inner, refs),
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => collect_type_refs(inner, refs),
        HrType::Result(ok, err) => {
            collect_type_refs(ok, refs);
            collect_type_refs(err, refs);
        }
        HrType::HashMap(k, v) => {
            collect_type_refs(k, refs);
            collect_type_refs(v, refs);
        }
        HrType::Tuple(elems) => {
            for elem in elems {
                collect_type_refs(elem, refs);
            }
        }
        HrType::Function(params, ret) => {
            for p in params {
                collect_type_refs(p, refs);
            }
            collect_type_refs(ret, refs);
        }
        _ => {}
    }
}

fn collect_refs_in_stmt(stmt: &Stmt, refs: &mut HashSet<String>) {
    match stmt {
        Stmt::VarDecl { ty, value, .. } => {
            if let Some(t) = ty {
                collect_type_refs(t, refs);
            }
            collect_refs_in_expr(value, refs);
        }
        Stmt::ConstDecl { ty, value, .. } => {
            collect_type_refs(ty, refs);
            collect_refs_in_expr(value, refs);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            collect_refs_in_expr(expr, refs)
        }
        Stmt::Assignment { target, value, .. } => {
            collect_refs_in_expr(target, refs);
            collect_refs_in_expr(value, refs);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_refs_in_expr(condition, refs);
            for s in then_body {
                collect_refs_in_stmt(s, refs);
            }
            for (cond, body) in else_if_clauses {
                collect_refs_in_expr(cond, refs);
                for s in body {
                    collect_refs_in_stmt(s, refs);
                }
            }
            if let Some(els) = else_body {
                for s in els {
                    collect_refs_in_stmt(s, refs);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_refs_in_expr(condition, refs);
            for s in body {
                collect_refs_in_stmt(s, refs);
            }
        }
        Stmt::For { iterable, body, .. } => {
            collect_refs_in_expr(iterable, refs);
            for s in body {
                collect_refs_in_stmt(s, refs);
            }
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            for s in body {
                collect_refs_in_stmt(s, refs);
            }
        }
        Stmt::Break { value, .. } | Stmt::Return { value, .. } => {
            if let Some(expr) = value {
                collect_refs_in_expr(expr, refs);
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            collect_refs_in_expr(scrutinee, refs);
            for arm in arms {
                collect_pattern_refs(&arm.pattern, refs);
                for s in &arm.body {
                    collect_refs_in_stmt(s, refs);
                }
            }
        }
        Stmt::Destructure {
            pattern, ty, value, ..
        } => {
            if let Some(t) = ty {
                collect_type_refs(t, refs);
            }
            collect_pattern_refs(pattern, refs);
            collect_refs_in_expr(value, refs);
        }
        Stmt::ReadIn { .. } | Stmt::Continue { .. } => {}
        Stmt::Ghosted { name, .. } => {
            refs.insert(name.clone());
        }
    }
}

fn collect_refs_in_expr(expr: &Expr, refs: &mut HashSet<String>) {
    match expr {
        Expr::Ident { name, .. } => {
            refs.insert(name.clone());
        }
        Expr::Call { callee, args, .. } => {
            collect_refs_in_expr(callee, refs);
            for a in args {
                collect_refs_in_expr(a, refs);
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            collect_refs_in_expr(receiver, refs);
            refs.insert(method.clone());
            for a in args {
                collect_refs_in_expr(a, refs);
            }
        }
        Expr::StructLit { name, fields, .. } => {
            refs.insert(name.clone());
            for (_, v) in fields {
                collect_refs_in_expr(v, refs);
            }
        }
        Expr::PathExpr { segments, .. } => {
            for seg in segments {
                refs.insert(seg.clone());
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_refs_in_expr(left, refs);
            collect_refs_in_expr(right, refs);
        }
        Expr::UnaryOp { operand, .. } => collect_refs_in_expr(operand, refs),
        Expr::FieldAccess { object, .. } => collect_refs_in_expr(object, refs),
        Expr::Index { object, index, .. } => {
            collect_refs_in_expr(object, refs);
            collect_refs_in_expr(index, refs);
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for el in elements {
                collect_refs_in_expr(el, refs);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_refs_in_expr(k, refs);
                collect_refs_in_expr(v, refs);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            collect_refs_in_expr(condition, refs);
            for s in then_body {
                collect_refs_in_stmt(s, refs);
            }
            for s in else_body {
                collect_refs_in_stmt(s, refs);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            collect_refs_in_expr(scrutinee, refs);
            for arm in arms {
                collect_pattern_refs(&arm.pattern, refs);
                for s in &arm.body {
                    collect_refs_in_stmt(s, refs);
                }
            }
        }
        Expr::Closure { body, .. } => collect_refs_in_expr(body, refs),
        Expr::Lambda { body, .. } => {
            for s in body {
                collect_refs_in_stmt(s, refs);
            }
        }
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Ref { value, .. }
        | Expr::RefMut { value, .. }
        | Expr::Deref { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Cast { value, .. }
        | Expr::Length { value, .. }
        | Expr::TryPropagate { value, .. } => collect_refs_in_expr(value, refs),
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            collect_refs_in_expr(start, refs);
            collect_refs_in_expr(end, refs);
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    collect_refs_in_expr(e, refs);
                }
            }
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            collect_refs_in_expr(collection, refs);
            collect_refs_in_expr(value, refs);
        }
        Expr::Withdraw { collection, .. } => collect_refs_in_expr(collection, refs),
        Expr::SideQuest { body, .. } => {
            for s in body {
                collect_refs_in_stmt(s, refs);
            }
        }
        Expr::Loot { handle, .. } => collect_refs_in_expr(handle, refs),
        Expr::TemplateLit { source, .. } => super::collect_template_lit_idents(source, refs),
        // Literals and self don't reference other symbols.
        _ => {}
    }
}

fn collect_pattern_refs(pat: &Pattern, refs: &mut HashSet<String>) {
    match pat {
        Pattern::Variant { path, bindings, .. } => {
            for seg in path {
                refs.insert(seg.clone());
            }
            for b in bindings {
                collect_pattern_refs(b, refs);
            }
        }
        Pattern::Struct { path, fields, .. } => {
            for seg in path {
                refs.insert(seg.clone());
            }
            for (_, p) in fields {
                collect_pattern_refs(p, refs);
            }
        }
        Pattern::Tuple(pats) => {
            for p in pats {
                collect_pattern_refs(p, refs);
            }
        }
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
            collect_pattern_refs(inner, refs);
        }
        _ => {}
    }
}

/// Extracts the simple name from a HrType for reference tracking.
fn format_type_name(ty: &HrType) -> String {
    match ty {
        HrType::Named(name) => name.clone(),
        HrType::Generic(name, _) => name.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::linter::lint;

    #[test]
    fn test_s11_4_dead_code_probe_exemption_and_side_quest_loot_stan_refs() {
        let src = r#"
cook helper_in_stan || {uwu}
    ngl {{stan}} >_<
{owo}

cook helper_in_quest || ~> d-_-b {uwu}
    cooked 42 >_<
{owo}

stan Audit for {{*}} {uwu}
    before {uwu}
        helper_in_stan // >_<
    {owo}
{owo}

cook probe_kernel_check || {uwu}
    fr d-_-b h ~> side_quest {uwu}
        cooked helper_in_quest // >_<
    {owo} >_<
    fr d-_-b res ~> loot h // >_<
    ngl res >_<
{owo}
"#;
        let tokens = crate::lexer::tokenize(src).expect("tokenize");
        let program = crate::parser::parse(tokens).expect("parse");
        let diags = lint(&program);
        let dead_fns: Vec<_> = diags
            .iter()
            .filter(|d| d.rule_name == "dead-function")
            .collect();
        assert!(
            dead_fns.is_empty(),
            "Expected no dead-function warnings for probe_*, stan refs, or side_quest/loot refs, got: {dead_fns:?}"
        );
    }

    #[test]
    fn test_s11_4_optimizer_tracks_yeet_withdraw_and_side_quest() {
        let src = r#"
cook main || {uwu}
    og d-_-b LIMIT ~> 5 >_<
    jk items ~> [1, 2] >_<
    yeet items / LIMIT // >_<
    fr d-_-b popped ~> withdraw items // >_<
    fr d-_-b h ~> side_quest {uwu}
        cooked LIMIT >_<
    {owo} >_<
    ngl popped +_+ (loot h //) >_<
{owo}
"#;
        let tokens = crate::lexer::tokenize(src).expect("tokenize");
        let mut program = crate::parser::parse(tokens).expect("parse");
        let mut modified = rustc_hash::FxHashSet::default();
        if let Item::Function(f) = &program.items[0] {
            for s in &f.body {
                crate::optimizer::collect_modified_vars_in_stmt(s, &mut modified);
            }
        }
        assert!(
            modified.contains("items"),
            "Yeet and Withdraw must mark target collection 'items' as modified"
        );
        crate::optimizer::optimize(&mut program);
        if let Item::Function(f) = &program.items[0] {
            let formatted = crate::formatter::Formatter::new("").format(&Program {
                items: vec![Item::Function(f.clone())],
            });
            assert!(
                formatted.contains("cooked 5 >_<"),
                "Constant LIMIT should be substituted inside side_quest body, got:\n{formatted}"
            );
        }
    }
}
