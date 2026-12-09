//! HR-Lang Linter — Your code's HR department. We find the problems nobody
//! wants to talk about.

mod dead_code;
pub mod rules;
mod unused;

use unused::check_unused_variables_in_function;
pub(crate) use unused::collect_template_lit_idents;

use rustc_hash::FxHashSet as HashSet;

use crate::{
    ast::{Expr, FunctionDecl, Item, MatchArm, Pattern, Program, Stmt, StringPart},
    span::Span,
};

// ── Diagnostic types ─────────────────────────────────────────────

/// Severity of a lint diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LintSeverity {
    /// A suggestion — not a fireable offense, but still a performance review item.
    Warning,
    /// A serious issue — this employee is getting written up.
    Error,
}

/// A single lint finding from the HR department.
#[derive(Debug, Clone)]
pub struct LintDiagnostic {
    /// The severity level of this finding.
    pub severity: LintSeverity,
    /// Human-readable (and HR-themed) message.
    pub message: String,
    /// Where in the source code this was found.
    pub span: Span,
    /// Internal rule name for filtering/reporting.
    pub rule_name: &'static str,
}

// ── Main entry point ─────────────────────────────────────────────

/// Run the full HR department review on a parsed program.
///
/// Returns a list of findings sorted by source location.
pub fn lint(program: &Program) -> Vec<LintDiagnostic> {
    lint_with_search_path(program, None)
}

/// Run style, dead-code, and AST lint checks on an already-resolved and already-borrow-checked
/// program, avoiding redundant `Resolver`, template desugaring, and `borrow_checker` passes.
pub fn lint_resolved(resolved: &Program) -> Vec<LintDiagnostic> {
    let mut diagnostics = lint_core(resolved, Some(resolved));
    diagnostics.sort_by_key(|d| (d.span.line, d.span.col));
    diagnostics
}

fn lint_core(program: &Program, resolved: Option<&Program>) -> Vec<LintDiagnostic> {
    let mut diagnostics = Vec::new();

    let mut enum_variants = HashSet::default();
    crate::optimizer::collect_enum_variant_names(&program.items, &mut enum_variants);
    let mut crashout_types = HashSet::default();
    collect_crashout_types(&program.items, &mut crashout_types);
    if let Some(res_prog) = resolved {
        if !std::ptr::eq(res_prog, program) {
            crate::optimizer::collect_enum_variant_names(&res_prog.items, &mut enum_variants);
            collect_crashout_types(&res_prog.items, &mut crashout_types);
        }
    }

    for item in &program.items {
        lint_item(item, &enum_variants, &crashout_types, &mut diagnostics);
    }

    rules::run_all_rules(program, &mut diagnostics);

    dead_code::check_dead_code_with_resolved(program, resolved, &mut diagnostics);
    diagnostics
}

/// Run the full HR department review with an optional module search directory for `tax` resolution.
pub fn lint_with_search_path(
    program: &Program,
    search_path: Option<&std::path::Path>,
) -> Vec<LintDiagnostic> {
    let mut resolved = program.clone();
    let mut resolver =
        crate::resolver::Resolver::new(search_path.map(std::path::Path::to_path_buf));
    let has_resolved = match resolver.resolve(&mut resolved) {
        Ok(()) => true,
        Err(_resolve_errs) => false,
    };
    crate::middle::desugar_templates_and_normalize_types(&mut resolved.items);

    let mut diagnostics = lint_core(program, has_resolved.then_some(&resolved));

    if let Err(borrow_errors) = crate::borrow_checker::check_program(&resolved) {
        for err in borrow_errors {
            diagnostics.push(LintDiagnostic {
                severity: LintSeverity::Error,
                message: err.message.clone(),
                span: err.span.unwrap_or_else(|| Span::new(1, 1, 0, 0)),
                rule_name: "borrow_checker",
            });
        }
    }

    diagnostics.sort_by_key(|d| (d.span.line, d.span.col));
    diagnostics
}

// ── Item-level dispatch ──────────────────────────────────────────

fn collect_crashout_types(items: &[Item], out: &mut HashSet<String>) {
    for item in items {
        match item {
            Item::Impl(imp)
                if imp.trait_name.as_deref() == Some(crate::lexer::token::TRAIT_CRASHOUT) =>
            {
                if let crate::ast::types::HrType::Named(ref n)
                | crate::ast::types::HrType::Generic(ref n, _) = imp.target_type
                {
                    out.insert(n.clone());
                }
            }
            Item::Module(m) => collect_crashout_types(&m.items, out),
            _ => {}
        }
    }
}

fn lint_item(
    item: &Item,
    enum_variants: &HashSet<String>,
    crashout_types: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
) {
    match item {
        Item::Function(func) => {
            lint_function(func, enum_variants, crashout_types, diags);
        }
        Item::Struct(_) => {}
        Item::Enum(_) => {}
        Item::Import(_) | Item::ExternBlock(_) | Item::TypeAlias { .. } => {}
        Item::Stan(s) => {
            let mut scope = HashSet::default();
            for stmt in &s.before_body {
                lint_stmt(stmt, enum_variants, diags, &mut scope);
            }
            for stmt in &s.after_body {
                lint_stmt(stmt, enum_variants, diags, &mut scope);
            }
        }
        Item::Trait(t) => {
            for method in &t.methods {
                lint_function(method, enum_variants, crashout_types, diags);
            }
        }
        Item::Impl(imp) => {
            for method in &imp.methods {
                lint_function(method, enum_variants, crashout_types, diags);
            }
        }
        Item::Module(m) => {
            for child in &m.items {
                lint_item(child, enum_variants, crashout_types, diags);
            }
        }
        Item::Stmt(stmt) => lint_stmt(stmt, enum_variants, diags, &mut HashSet::default()),
    }
}

// ── Function-level lints ─────────────────────────────────────────

/// Maximum number of statements in a function body before we flag it.
const MAX_FUNCTION_STATEMENTS: usize = 50;

fn lint_function(
    func: &FunctionDecl,
    enum_variants: &HashSet<String>,
    crashout_types: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
) {
    check_overly_long_function(func, diags);
    check_unused_variables_in_function(func, crashout_types, diags);

    let mut scope_vars: HashSet<String> = HashSet::default();
    for param in &func.params {
        scope_vars.insert(param.name.clone());
    }

    for stmt in &func.body {
        lint_stmt(stmt, enum_variants, diags, &mut scope_vars);
    }
    check_unreachable_code(&func.body, diags);
}

// ── Statement-level dispatch ─────────────────────────────────────

fn lint_scoped_block(
    stmts: &[Stmt],
    extra_binding: Option<&str>,
    enum_variants: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
    scope_vars: &mut HashSet<String>,
) {
    let mut added: Vec<String> = Vec::new();
    if let Some(b) = extra_binding {
        if scope_vars.insert(b.to_string()) {
            added.push(b.to_string());
        }
    }
    for s in stmts {
        lint_stmt_with_undo(s, enum_variants, diags, scope_vars, Some(&mut added));
    }
    for k in added {
        scope_vars.remove(&k);
    }
}

fn lint_stmt(
    stmt: &Stmt,
    enum_variants: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
    scope_vars: &mut HashSet<String>,
) {
    lint_stmt_with_undo(stmt, enum_variants, diags, scope_vars, None);
}

fn lint_stmt_with_undo(
    stmt: &Stmt,
    enum_variants: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
    scope_vars: &mut HashSet<String>,
    added: Option<&mut Vec<String>>,
) {
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            span,
            ..
        } => {
            check_missing_type_annotation(name, ty, *span, diags);
            check_shadowed_variable(name, scope_vars, *span, diags);
            if scope_vars.insert(name.clone()) {
                if let Some(log) = added {
                    log.push(name.clone());
                }
            }
            lint_expr(value, enum_variants, diags);
        }
        Stmt::ConstDecl { value, .. } => {
            lint_expr(value, enum_variants, diags);
        }
        Stmt::ExprStmt { expr, .. } => lint_expr(expr, enum_variants, diags),
        Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            lint_expr(expr, enum_variants, diags);
        }
        Stmt::ReadIn { .. } => {}
        Stmt::Assignment { target, value, .. } => {
            lint_expr(target, enum_variants, diags);
            lint_expr(value, enum_variants, diags);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            span,
            ..
        } => {
            lint_expr(condition, enum_variants, diags);
            check_empty_block(then_body, *span, "if", diags);
            check_unreachable_code(then_body, diags);
            lint_scoped_block(then_body, None, enum_variants, diags, scope_vars);
            for (cond, body) in else_if_clauses {
                lint_expr(cond, enum_variants, diags);
                check_empty_block(body, *span, "hold (else-if)", diags);
                check_unreachable_code(body, diags);
                lint_scoped_block(body, None, enum_variants, diags, scope_vars);
            }
            if let Some(else_stmts) = else_body {
                check_empty_block(else_stmts, *span, "mid (else)", diags);
                check_unreachable_code(else_stmts, diags);
                lint_scoped_block(else_stmts, None, enum_variants, diags, scope_vars);
            }
        }
        Stmt::While {
            condition,
            body,
            span,
            ..
        } => {
            lint_expr(condition, enum_variants, diags);
            check_empty_block(body, *span, "doomscroll (while)", diags);
            check_unreachable_code(body, diags);
            lint_scoped_block(body, None, enum_variants, diags, scope_vars);
        }
        Stmt::For {
            variable,
            iterable,
            body,
            span,
            ..
        } => {
            lint_expr(iterable, enum_variants, diags);
            check_empty_block(body, *span, "grind (for)", diags);
            check_unreachable_code(body, diags);
            lint_scoped_block(body, Some(variable), enum_variants, diags, scope_vars);
        }
        Stmt::Loop { body, span, .. } => {
            check_empty_block(body, *span, "yolo (loop)", diags);
            check_unreachable_code(body, diags);
            lint_scoped_block(body, None, enum_variants, diags, scope_vars);
        }
        Stmt::Break { value, .. } => {
            if let Some(expr) = value {
                lint_expr(expr, enum_variants, diags);
            }
        }
        Stmt::Continue { .. } => {}
        Stmt::Return { value, .. } => {
            if let Some(expr) = value {
                lint_expr(expr, enum_variants, diags);
            }
        }
        Stmt::Block { stmts, span, .. } => {
            check_empty_block(stmts, *span, "block", diags);
            check_unreachable_code(stmts, diags);
            lint_scoped_block(stmts, None, enum_variants, diags, scope_vars);
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            lint_expr(scrutinee, enum_variants, diags);
            check_match_arm_reachability_with_variants(arms, enum_variants, diags);
            for arm in arms {
                lint_match_arm(arm, enum_variants, diags, scope_vars);
            }
        }
        Stmt::Destructure { pattern, value, .. } => {
            lint_expr(value, enum_variants, diags);
            collect_pattern_bindings(pattern, enum_variants, scope_vars);
        }
        Stmt::Ghosted { .. } => {}
    }
}

// ── Expression-level dispatch ────────────────────────────────────

fn lint_expr(expr: &Expr, enum_variants: &HashSet<String>, diags: &mut Vec<LintDiagnostic>) {
    match expr {
        Expr::BinaryOp { left, right, .. } => {
            lint_expr(left, enum_variants, diags);
            lint_expr(right, enum_variants, diags);
        }
        Expr::UnaryOp { operand, .. } => lint_expr(operand, enum_variants, diags),
        Expr::Call { callee, args, .. } => {
            lint_expr(callee, enum_variants, diags);
            for arg in args {
                lint_expr(arg, enum_variants, diags);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            lint_expr(receiver, enum_variants, diags);
            for arg in args {
                lint_expr(arg, enum_variants, diags);
            }
        }
        Expr::FieldAccess { object, .. } => lint_expr(object, enum_variants, diags),
        Expr::Index { object, index, .. } => {
            lint_expr(object, enum_variants, diags);
            lint_expr(index, enum_variants, diags);
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for el in elements {
                lint_expr(el, enum_variants, diags);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                lint_expr(k, enum_variants, diags);
                lint_expr(v, enum_variants, diags);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                lint_expr(v, enum_variants, diags);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            lint_expr(condition, enum_variants, diags);
            let mut scope = HashSet::default();
            for s in then_body {
                lint_stmt(s, enum_variants, diags, &mut scope);
            }
            let mut scope2 = HashSet::default();
            for s in else_body {
                lint_stmt(s, enum_variants, diags, &mut scope2);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            lint_expr(scrutinee, enum_variants, diags);
            check_match_arm_reachability_with_variants(arms, enum_variants, diags);
            let mut scope = HashSet::default();
            for arm in arms {
                lint_match_arm(arm, enum_variants, diags, &mut scope);
            }
        }
        Expr::Closure { body, .. } => lint_expr(body, enum_variants, diags),
        Expr::Lambda { body, .. } => {
            let mut scope = HashSet::default();
            for s in body {
                lint_stmt(s, enum_variants, diags, &mut scope);
            }
        }
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Ref { value, .. }
        | Expr::RefMut { value, .. }
        | Expr::Deref { value, .. }
        | Expr::Rebound { value, .. } => lint_expr(value, enum_variants, diags),
        Expr::Cast { value, .. } => lint_expr(value, enum_variants, diags),
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            lint_expr(start, enum_variants, diags);
            lint_expr(end, enum_variants, diags);
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    lint_expr(e, enum_variants, diags);
                }
            }
        }
        Expr::Length { value, .. } | Expr::TryPropagate { value, .. } => {
            lint_expr(value, enum_variants, diags);
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            lint_expr(collection, enum_variants, diags);
            lint_expr(value, enum_variants, diags);
        }
        Expr::Withdraw { collection, .. } => lint_expr(collection, enum_variants, diags),
        Expr::SideQuest { body, .. } => {
            let mut scope = HashSet::default();
            for s in body {
                lint_stmt(s, enum_variants, diags, &mut scope);
            }
        }
        Expr::Loot { handle, .. } => lint_expr(handle, enum_variants, diags),
        // Leaves — no children to walk.
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. }
        | Expr::None { .. }
        | Expr::SelfRef { .. }
        | Expr::PathExpr { .. }
        | Expr::TemplateLit { .. } => {}
    }
}

fn lint_match_arm(
    arm: &MatchArm,
    enum_variants: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
    scope: &mut HashSet<String>,
) {
    let mut pat_vars = HashSet::default();
    collect_pattern_bindings(&arm.pattern, enum_variants, &mut pat_vars);
    let mut added: Vec<String> = Vec::new();
    for v in pat_vars {
        if scope.insert(v.clone()) {
            added.push(v);
        }
    }
    check_unreachable_code(&arm.body, diags);
    for s in &arm.body {
        lint_stmt_with_undo(s, enum_variants, diags, scope, Some(&mut added));
    }
    for k in added {
        scope.remove(&k);
    }
}

fn collect_pattern_bindings(
    pattern: &Pattern,
    enum_variants: &HashSet<String>,
    scope: &mut HashSet<String>,
) {
    match pattern {
        Pattern::Ident(name) => {
            if !enum_variants.contains(name) {
                scope.insert(name.clone());
            }
        }
        Pattern::Variant { bindings, .. } => {
            for b in bindings {
                collect_pattern_bindings(b, enum_variants, scope);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_pattern_bindings(p, enum_variants, scope);
            }
        }
        Pattern::Tuple(pats) => {
            for p in pats {
                collect_pattern_bindings(p, enum_variants, scope);
            }
        }
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
            collect_pattern_bindings(inner, enum_variants, scope);
        }
        Pattern::Literal(_) | Pattern::Wildcard | Pattern::None => {}
    }
}

// ── Lint rule: Unreachable Code ─────────────────────────────────
//
// 🚫 "This code called in sick — it'll never show up to work!"
//
// After a `cooked` (Return), `dip` (Break), or `ignore_previous_instructions`
// (Continue), any subsequent statements in the same block are dead.

fn check_unreachable_code(stmts: &[Stmt], diags: &mut Vec<LintDiagnostic>) {
    let mut found_terminal = false;

    for stmt in stmts {
        if found_terminal {
            let span = stmt.span();
            diags.push(LintDiagnostic {
                severity: LintSeverity::Error,
                message:
                    "🚫 This code called in sick — it'll never show up to work! \
                     It appears after a cooked/dip/ignore_previous_instructions and is unreachable."
                        .to_string(),
                span,
                rule_name: "unreachable-code",
            });
            return; // Only report the first unreachable statement.
        }
        if is_terminal(stmt) {
            found_terminal = true;
        }
    }
}

/// Lint rule: Unreachable match arms and wildcard positioning.
/// Flags match arms that appear after a catch-all pattern (`_` or identifier binding).
pub fn check_match_arm_reachability_and_wildcards(
    arms: &[MatchArm],
    diags: &mut Vec<LintDiagnostic>,
) {
    check_match_arm_reachability_with_variants(arms, &HashSet::default(), diags);
}

fn check_match_arm_reachability_with_variants(
    arms: &[MatchArm],
    enum_variants: &HashSet<String>,
    diags: &mut Vec<LintDiagnostic>,
) {
    let mut catch_all_seen = false;
    for arm in arms {
        if catch_all_seen {
            diags.push(LintDiagnostic {
                severity: LintSeverity::Error,
                message: "🚫 Match arm is unreachable because a catch-all pattern ('_' or variable binding) preceded it. 🏖️"
                    .to_string(),
                span: arm.span,
                rule_name: "unreachable-match-arm",
            });
        } else if matches!(arm.pattern, Pattern::Wildcard)
            || matches!(&arm.pattern, Pattern::Ident(name) if !enum_variants.contains(name))
        {
            catch_all_seen = true;
        }
    }
}

/// Returns `true` if a statement unconditionally terminates the current block.
fn is_terminal(stmt: &Stmt) -> bool {
    matches!(
        stmt,
        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. }
    )
}

// ── Lint rule: Empty Blocks ─────────────────────────────────────
//
// 📭 "This department has no employees — consider downsizing!"

fn check_empty_block(body: &[Stmt], span: Span, kind: &str, diags: &mut Vec<LintDiagnostic>) {
    if body.is_empty() {
        diags.push(LintDiagnostic {
            severity: LintSeverity::Warning,
            message: format!(
                "📭 This `{kind}` department has no employees — \
                 the block is empty! Consider downsizing (removing it)."
            ),
            span,
            rule_name: "empty-block",
        });
    }
}

// ── Lint rule: Overly Long Functions ────────────────────────────
//
// 📏 "This employee is doing too many jobs! Consider delegating."

fn check_overly_long_function(func: &FunctionDecl, diags: &mut Vec<LintDiagnostic>) {
    let count = count_statements_recursive(&func.body);
    if count > MAX_FUNCTION_STATEMENTS {
        diags.push(LintDiagnostic {
            severity: LintSeverity::Warning,
            message: format!(
                "📏 Function `{}` has {count} statements — this employee is doing too many \
                 jobs! Consider delegating (refactoring into smaller functions). Max recommended: \
                 {MAX_FUNCTION_STATEMENTS}.",
                func.name
            ),
            span: func.span,
            rule_name: "overly-long-function",
        });
    }
}

fn count_statements_recursive(stmts: &[Stmt]) -> usize {
    let mut count = 0;
    for stmt in stmts {
        count += 1;
        match stmt {
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                count += count_statements_recursive(then_body);
                for (_, body) in else_if_clauses {
                    count += count_statements_recursive(body);
                }
                if let Some(else_stmts) = else_body {
                    count += count_statements_recursive(else_stmts);
                }
            }
            Stmt::While { body, .. }
            | Stmt::For { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::Block { stmts: body, .. } => {
                count += count_statements_recursive(body);
            }
            Stmt::Match { arms, .. } => {
                for arm in arms {
                    count += count_statements_recursive(&arm.body);
                }
            }
            _ => {}
        }
    }
    count
}

// ── Lint rule: Missing Type Annotations ─────────────────────────
//
// 📝 "This hire didn't fill out their paperwork! Add a type annotation."

fn check_missing_type_annotation(
    name: &str,
    ty: &Option<crate::ast::types::HrType>,
    span: Span,
    diags: &mut Vec<LintDiagnostic>,
) {
    if ty.is_none() {
        diags.push(LintDiagnostic {
            severity: LintSeverity::Warning,
            message: format!(
                "📝 Variable `{name}` didn't fill out their paperwork! \
                 Add a type annotation so HR knows what role they're in."
            ),
            span,
            rule_name: "missing-type-annotation",
        });
    }
}

// ── Lint rule: Shadowed Variables ────────────────────────────────
//
// 👥 "Two employees with the same name? That's an HR nightmare!"

fn check_shadowed_variable(
    name: &str,
    scope_vars: &HashSet<String>,
    span: Span,
    diags: &mut Vec<LintDiagnostic>,
) {
    if name.starts_with('_') {
        return;
    }
    if scope_vars.contains(name) {
        diags.push(LintDiagnostic {
            severity: LintSeverity::Warning,
            message: format!(
                "👥 Variable `{name}` shadows a previous hire with the same name — \
                 that's an HR nightmare! Consider renaming to avoid confusion."
            ),
            span,
            rule_name: "shadowed-variable",
        });
    }
}
