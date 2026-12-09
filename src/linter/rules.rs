//! Strongly-typed, modular HR lint rules framework.

use crate::{
    ast::{FunctionDecl, Item, Pattern, Program, Stmt},
    linter::{LintDiagnostic, LintSeverity},
    span::Span,
};

/// Trait for modular HR lint rules.
pub trait LintRule: Send + Sync {
    /// The unique rule identifier (e.g., `"corporate-naming-policy"`).
    fn name(&self) -> &'static str;

    /// Inspect a program and record any HR diagnostics.
    fn check_program(&self, program: &Program, diags: &mut Vec<LintDiagnostic>);
}

/// Rule 1: Corporate Naming Policy
/// Flags banned informal or unprofessional terms in identifiers.
#[derive(Debug, Default)]
pub struct CorporateNamingPolicyRule;

impl LintRule for CorporateNamingPolicyRule {
    fn name(&self) -> &'static str {
        "corporate-naming-policy"
    }

    fn check_program(&self, program: &Program, diags: &mut Vec<LintDiagnostic>) {
        for item in &program.items {
            self.check_item(item, diags);
        }
    }
}

impl CorporateNamingPolicyRule {
    const BANNED_TERMS: &'static [&'static str] =
        &["foo", "bar", "baz", "hack", "dummy", "shit", "fuck", "crap"];

    fn check_name(&self, name: &str, span: Span, kind: &str, diags: &mut Vec<LintDiagnostic>) {
        let segments = split_identifier_segments(name);
        for term in Self::BANNED_TERMS {
            if segments.iter().any(|seg| seg == term) {
                diags.push(LintDiagnostic {
                    severity: LintSeverity::Warning,
                    message: format!(
                        "💅 ick alert bestie: {kind} `{name}` has zero aura (unprofessional language fr fr) — drop the lazy placeholder/chaos name and lock in a real vibe, no cap 🧢"
                    ),
                    span,
                    rule_name: self.name(),
                });
                break;
            }
        }
    }

    fn check_item(&self, item: &Item, diags: &mut Vec<LintDiagnostic>) {
        match item {
            Item::Function(func) => {
                self.check_name(&func.name, func.span, "function", diags);
                self.check_function(func, diags);
            }
            Item::Struct(s) => {
                self.check_name(&s.name, s.span, "struct", diags);
            }
            Item::Enum(e) => {
                self.check_name(&e.name, e.span, "enum", diags);
            }
            Item::Trait(t) => {
                self.check_name(&t.name, t.span, "trait", diags);
                for method in &t.methods {
                    self.check_function(method, diags);
                }
            }
            Item::Impl(imp) => {
                for method in &imp.methods {
                    self.check_function(method, diags);
                }
            }
            _ => {}
        }
    }

    fn check_function(&self, func: &FunctionDecl, diags: &mut Vec<LintDiagnostic>) {
        for param in &func.params {
            self.check_name(&param.name, param.span, "parameter", diags);
        }
        for stmt in &func.body {
            self.check_stmt(stmt, diags);
        }
    }

    fn check_stmt(&self, stmt: &Stmt, diags: &mut Vec<LintDiagnostic>) {
        match stmt {
            Stmt::VarDecl { name, span, .. } => {
                self.check_name(name, *span, "variable", diags);
            }
            Stmt::Block { stmts, .. } => {
                for s in stmts {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                for s in then_body {
                    self.check_stmt(s, diags);
                }
                for (_, body) in else_if_clauses {
                    for s in body {
                        self.check_stmt(s, diags);
                    }
                }
                if let Some(eb) = else_body {
                    for s in eb {
                        self.check_stmt(s, diags);
                    }
                }
            }
            Stmt::While { body, .. } => {
                for s in body {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::For { body, .. } => {
                for s in body {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::Match { arms, .. } => {
                for arm in arms {
                    for s in &arm.body {
                        self.check_stmt(s, diags);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Rule 2: Workload Balance
/// Warns when a struct declares more than 10 fields (overburdened employee).
#[derive(Debug, Default)]
pub struct WorkloadBalanceRule;

impl LintRule for WorkloadBalanceRule {
    fn name(&self) -> &'static str {
        "workload-balance"
    }

    fn check_program(&self, program: &Program, diags: &mut Vec<LintDiagnostic>) {
        for item in &program.items {
            if let Item::Struct(s) = item {
                if s.fields.len() > 10 {
                    diags.push(LintDiagnostic {
                        severity: LintSeverity::Warning,
                        message: format!(
                            "Struct '{}' has {} fields. Struct has too many responsibilities! Consider delegating to smaller structs.",
                            s.name,
                            s.fields.len()
                        ),
                        span: s.span,
                        rule_name: self.name(),
                    });
                }
            }
        }
    }
}

/// Rule 3: Excessive Complaints Threshold
/// Flags structs or routines that accumulate > 3 complaint fields or handlers without mitigation.
#[derive(Debug, Default)]
pub struct ExcessiveComplaintsRule;

impl LintRule for ExcessiveComplaintsRule {
    fn name(&self) -> &'static str {
        "excessive-complaints"
    }

    fn check_program(&self, program: &Program, diags: &mut Vec<LintDiagnostic>) {
        for item in &program.items {
            if let Item::Struct(s) = item {
                let complaint_fields = s
                    .fields
                    .iter()
                    .filter(|f| {
                        f.name.to_lowercase().contains("complaint")
                            || f.name.to_lowercase().contains("grievance")
                    })
                    .count();
                if complaint_fields > 3 {
                    diags.push(LintDiagnostic {
                        severity: LintSeverity::Warning,
                        message: format!(
                            "Struct '{}' tracks {} complaint fields. Excessive grievance tracking detected! Consider HR mediation.",
                            s.name, complaint_fields
                        ),
                        span: s.span,
                        rule_name: self.name(),
                    });
                }
            }
        }
    }
}

/// Rule 4: Unhandled Dang (Err) Diagnostic
/// Flags match patterns matching `dang` (Result::Err) with a wildcard `_` that silently ignores errors.
#[derive(Debug, Default)]
pub struct UnhandledDangRule;

impl LintRule for UnhandledDangRule {
    fn name(&self) -> &'static str {
        "unhandled-dang"
    }

    fn check_program(&self, program: &Program, diags: &mut Vec<LintDiagnostic>) {
        for item in &program.items {
            if let Item::Function(func) = item {
                for stmt in &func.body {
                    self.check_stmt(stmt, diags);
                }
            }
        }
    }
}

impl UnhandledDangRule {
    fn check_stmt(&self, stmt: &Stmt, diags: &mut Vec<LintDiagnostic>) {
        match stmt {
            Stmt::Match { arms, .. } => {
                for arm in arms {
                    if let Pattern::Err(inner) = &arm.pattern {
                        if matches!(**inner, Pattern::Wildcard) {
                            diags.push(LintDiagnostic {
                                severity: LintSeverity::Warning,
                                message: "Unhandled 'dang' result matched with wildcard '_'. Errors should be properly logged or propagated.".to_string(),
                                span: arm.span,
                                rule_name: self.name(),
                            });
                        }
                    }
                    for s in &arm.body {
                        self.check_stmt(s, diags);
                    }
                }
            }
            Stmt::Block { stmts, .. } => {
                for s in stmts {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                for s in then_body {
                    self.check_stmt(s, diags);
                }
                for (_, body) in else_if_clauses {
                    for s in body {
                        self.check_stmt(s, diags);
                    }
                }
                if let Some(eb) = else_body {
                    for s in eb {
                        self.check_stmt(s, diags);
                    }
                }
            }
            Stmt::While { body, .. } => {
                for s in body {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::For { body, .. } => {
                for s in body {
                    self.check_stmt(s, diags);
                }
            }
            _ => {}
        }
    }
}

/// Rule 5: Mandatory Vacation Policy (Unbounded Loop Prevention)
/// Warns when a `yolo` (infinite loop) has no exit path via break (`dip`) or return (`cooked`).
#[derive(Debug, Default)]
pub struct MandatoryVacationPolicyRule;

impl LintRule for MandatoryVacationPolicyRule {
    fn name(&self) -> &'static str {
        "mandatory-vacation-policy"
    }

    fn check_program(&self, program: &Program, diags: &mut Vec<LintDiagnostic>) {
        for item in &program.items {
            if let Item::Function(func) = item {
                for stmt in &func.body {
                    self.check_stmt(stmt, diags);
                }
            }
        }
    }
}

impl MandatoryVacationPolicyRule {
    fn check_stmt(&self, stmt: &Stmt, diags: &mut Vec<LintDiagnostic>) {
        match stmt {
            Stmt::Loop { body, span } => {
                if !Self::has_exit_strategy(body) {
                    diags.push(LintDiagnostic {
                        severity: LintSeverity::Warning,
                        message: "💀 Unbounded shift detected bestie! This `yolo` loop has zero exit path (`dip` or `cooked`) — pure infinite doomscroll energy, let it touch grass fr fr 🌿".to_string(),
                        span: *span,
                        rule_name: self.name(),
                    });
                }
                for s in body {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::Block { stmts, .. } => {
                for s in stmts {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                for s in then_body {
                    self.check_stmt(s, diags);
                }
                for (_, b) in else_if_clauses {
                    for s in b {
                        self.check_stmt(s, diags);
                    }
                }
                if let Some(eb) = else_body {
                    if Self::has_exit_strategy(eb) {
                        // Handled in recursive check
                    }
                    for s in eb {
                        self.check_stmt(s, diags);
                    }
                }
            }
            Stmt::While { body, .. } | Stmt::For { body, .. } => {
                for s in body {
                    self.check_stmt(s, diags);
                }
            }
            Stmt::Match { arms, .. } => {
                for arm in arms {
                    for s in &arm.body {
                        self.check_stmt(s, diags);
                    }
                }
            }
            _ => {}
        }
    }

    fn has_exit_strategy(stmts: &[Stmt]) -> bool {
        for s in stmts {
            match s {
                Stmt::Break { .. } | Stmt::Return { .. } => return true,
                Stmt::Block { stmts, .. } => {
                    if Self::has_exit_strategy(stmts) {
                        return true;
                    }
                }
                Stmt::If {
                    then_body,
                    else_if_clauses,
                    else_body,
                    ..
                } => {
                    if Self::has_exit_strategy(then_body) {
                        return true;
                    }
                    for (_, b) in else_if_clauses {
                        if Self::has_exit_strategy(b) {
                            return true;
                        }
                    }
                    if let Some(eb) = else_body {
                        if Self::has_exit_strategy(eb) {
                            return true;
                        }
                    }
                }
                Stmt::Match { arms, .. } => {
                    for arm in arms {
                        if Self::has_exit_strategy(&arm.body) {
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }
        false
    }
}

fn split_identifier_segments(name: &str) -> Vec<String> {
    let mut segments = Vec::new();
    for part in name.split('_').filter(|p| !p.is_empty()) {
        let chars: Vec<char> = part.chars().collect();
        let mut cur = String::new();
        for i in 0..chars.len() {
            let ch = chars[i];
            if ch.is_ascii_digit() {
                if !cur.is_empty() {
                    segments.push(cur.to_ascii_lowercase());
                    cur.clear();
                }
                continue;
            }
            let prev_lower = i > 0 && chars[i - 1].is_ascii_lowercase();
            let acronym_end = i > 0
                && chars[i - 1].is_ascii_uppercase()
                && ch.is_ascii_uppercase()
                && i + 1 < chars.len()
                && chars[i + 1].is_ascii_lowercase();
            if !cur.is_empty() && ch.is_ascii_uppercase() && (prev_lower || acronym_end) {
                segments.push(cur.to_ascii_lowercase());
                cur.clear();
            }
            cur.push(ch);
        }
        if !cur.is_empty() {
            segments.push(cur.to_ascii_lowercase());
        }
    }
    segments
}

/// Helper function to run all registered lint rules on a program.
pub fn run_all_rules(program: &Program, diags: &mut Vec<LintDiagnostic>) {
    let rules: Vec<Box<dyn LintRule>> = vec![
        Box::new(CorporateNamingPolicyRule),
        Box::new(WorkloadBalanceRule),
        Box::new(ExcessiveComplaintsRule),
        Box::new(UnhandledDangRule),
        Box::new(MandatoryVacationPolicyRule),
    ];

    for rule in rules {
        rule.check_program(program, diags);
    }
}
