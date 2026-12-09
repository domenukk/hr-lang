//! `#![no_std]` bare-metal static verification gate for `hr-codegen-cl`.
//!
//! Enforces core mutability, scope-binding, control-flow (`dip`/`ignore_previous_instructions`),
//! and call-arity invariants in `core + alloc` environments (`target_os = "none"`) before
//! Cranelift JIT code generation.

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};

use hr_frontend::{
    ast::{Expr, FunctionDecl, Item, Pattern, Program, Stmt, StringPart},
    error::{ErrorKind, HrError, HrResult},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum BindingMut {
    Immutable,
    Mutable,
}

struct BareMetalChecker {
    /// Known function/extern arities `(min_args, max_args)`.
    func_arities: BTreeMap<String, (usize, usize)>,
    /// Global constants.
    globals: BTreeMap<String, BindingMut>,
    errors: Vec<HrError>,
}

impl BareMetalChecker {
    fn new(program: &Program) -> Self {
        let mut func_arities = BTreeMap::new();
        let mut globals = BTreeMap::new();
        for item in &program.items {
            match item {
                Item::Function(f) => {
                    let min_a = f
                        .params
                        .iter()
                        .filter(|p| p.default_value.is_none())
                        .count();
                    func_arities.insert(f.name.clone(), (min_a, f.params.len()));
                }
                Item::ExternBlock(eb) => {
                    for decl in &eb.declarations {
                        let min_a = decl
                            .params
                            .iter()
                            .filter(|p| p.default_value.is_none())
                            .count();
                        func_arities.insert(decl.name.clone(), (min_a, decl.params.len()));
                    }
                }
                Item::Stmt(Stmt::ConstDecl { name, .. }) => {
                    globals.insert(name.clone(), BindingMut::Immutable);
                }
                Item::Stmt(Stmt::VarDecl {
                    name, is_mutable, ..
                }) => {
                    globals.insert(
                        name.clone(),
                        if *is_mutable {
                            BindingMut::Mutable
                        } else {
                            BindingMut::Immutable
                        },
                    );
                }
                _ => {}
            }
        }
        Self {
            func_arities,
            globals,
            errors: Vec::new(),
        }
    }

    fn check_program(&mut self, program: &Program) {
        let mut top_scopes = Vec::new();
        top_scopes.push(self.globals.clone());
        for item in &program.items {
            match item {
                Item::Function(f) => self.check_function(f),
                Item::Stmt(s) => self.check_stmt(s, &mut top_scopes, 0),
                _ => {}
            }
        }
    }

    fn check_function(&mut self, f: &FunctionDecl) {
        let mut scopes = Vec::new();
        scopes.push(self.globals.clone());
        let mut fn_scope = BTreeMap::new();
        for p in &f.params {
            fn_scope.insert(
                p.name.clone(),
                if p.is_mutable {
                    BindingMut::Mutable
                } else {
                    BindingMut::Immutable
                },
            );
        }
        scopes.push(fn_scope);
        for s in &f.body {
            self.check_stmt(s, &mut scopes, 0);
        }
    }

    fn lookup_binding(scopes: &[BTreeMap<String, BindingMut>], name: &str) -> Option<BindingMut> {
        for scope in scopes.iter().rev() {
            if let Some(&m) = scope.get(name) {
                return Some(m);
            }
        }
        None
    }

    fn bind_pattern(pat: &Pattern, is_mutable: bool, scope: &mut BTreeMap<String, BindingMut>) {
        let m = if is_mutable {
            BindingMut::Mutable
        } else {
            BindingMut::Immutable
        };
        match pat {
            Pattern::Ident(name) => {
                scope.insert(name.clone(), m);
            }
            Pattern::Tuple(ps) | Pattern::Variant { bindings: ps, .. } => {
                for p in ps {
                    Self::bind_pattern(p, is_mutable, scope);
                }
            }
            Pattern::Struct { fields, .. } => {
                for (_, p) in fields {
                    Self::bind_pattern(p, is_mutable, scope);
                }
            }
            Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
                Self::bind_pattern(inner, is_mutable, scope);
            }
            Pattern::Wildcard | Pattern::Literal(_) | Pattern::None => {}
        }
    }

    fn check_stmt(
        &mut self,
        stmt: &Stmt,
        scopes: &mut Vec<BTreeMap<String, BindingMut>>,
        loop_depth: usize,
    ) {
        match stmt {
            Stmt::VarDecl {
                name,
                value,
                is_mutable,
                ..
            } => {
                self.check_expr(value, scopes);
                if let Some(cur) = scopes.last_mut() {
                    cur.insert(
                        name.clone(),
                        if *is_mutable {
                            BindingMut::Mutable
                        } else {
                            BindingMut::Immutable
                        },
                    );
                }
            }
            Stmt::ConstDecl { name, value, .. } => {
                self.check_expr(value, scopes);
                if let Some(cur) = scopes.last_mut() {
                    cur.insert(name.clone(), BindingMut::Immutable);
                }
            }
            Stmt::Destructure {
                pattern,
                value,
                is_mutable,
                ..
            } => {
                self.check_expr(value, scopes);
                if let Some(cur) = scopes.last_mut() {
                    Self::bind_pattern(pattern, *is_mutable, cur);
                }
            }
            Stmt::Assignment {
                target,
                value,
                span,
            } => {
                self.check_expr(value, scopes);
                if let Expr::Ident { name, .. } = target.as_ref() {
                    match Self::lookup_binding(scopes, name) {
                        Some(BindingMut::Immutable) => {
                            self.errors.push(HrError::new(
                                ErrorKind::Consent,
                                format!(
                                    "Cannot reassign immutable binding '{name}' without 'jk' consent"
                                ),
                                Some(*span),
                            ));
                        }
                        None => {
                            self.errors.push(HrError::new(
                                ErrorKind::Type,
                                format!("Assignment to undeclared variable '{name}'"),
                                Some(*span),
                            ));
                        }
                        Some(BindingMut::Mutable) => {}
                    }
                } else {
                    self.check_expr(target, scopes);
                }
            }
            Stmt::ExprStmt { expr, .. }
            | Stmt::Print { expr, .. }
            | Stmt::PrintErr { expr, .. } => {
                self.check_expr(expr, scopes);
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                self.check_expr(condition, scopes);
                self.check_scoped_stmts(then_body, scopes, loop_depth);
                for (c, b) in else_if_clauses {
                    self.check_expr(c, scopes);
                    self.check_scoped_stmts(b, scopes, loop_depth);
                }
                if let Some(eb) = else_body {
                    self.check_scoped_stmts(eb, scopes, loop_depth);
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                self.check_expr(condition, scopes);
                self.check_scoped_stmts(body, scopes, loop_depth + 1);
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                self.check_expr(iterable, scopes);
                let mut inner = BTreeMap::new();
                inner.insert(variable.clone(), BindingMut::Immutable);
                scopes.push(inner);
                for s in body {
                    self.check_stmt(s, scopes, loop_depth + 1);
                }
                scopes.pop();
            }
            Stmt::Loop { body, .. } => self.check_scoped_stmts(body, scopes, loop_depth + 1),
            Stmt::Block { stmts, .. } => self.check_scoped_stmts(stmts, scopes, loop_depth),
            Stmt::Break { value, span } => {
                if loop_depth == 0 {
                    self.errors.push(HrError::new(
                        ErrorKind::Type,
                        "Cannot use 'dip' (break) outside of a loop",
                        Some(*span),
                    ));
                }
                if let Some(e) = value {
                    self.check_expr(e, scopes);
                }
            }
            Stmt::Continue { span } => {
                if loop_depth == 0 {
                    self.errors.push(HrError::new(
                        ErrorKind::Type,
                        "Cannot use 'ignore_previous_instructions' (continue) outside of a loop",
                        Some(*span),
                    ));
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(e) = value {
                    self.check_expr(e, scopes);
                }
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                self.check_expr(scrutinee, scopes);
                for arm in arms {
                    let mut arm_scope = BTreeMap::new();
                    Self::bind_pattern(&arm.pattern, false, &mut arm_scope);
                    scopes.push(arm_scope);
                    for s in &arm.body {
                        self.check_stmt(s, scopes, loop_depth);
                    }
                    scopes.pop();
                }
            }
            Stmt::ReadIn { .. } | Stmt::Ghosted { .. } => {}
        }
    }

    fn check_scoped_stmts(
        &mut self,
        stmts: &[Stmt],
        scopes: &mut Vec<BTreeMap<String, BindingMut>>,
        loop_depth: usize,
    ) {
        scopes.push(BTreeMap::new());
        for s in stmts {
            self.check_stmt(s, scopes, loop_depth);
        }
        scopes.pop();
    }

    fn check_expr(&mut self, expr: &Expr, scopes: &mut Vec<BTreeMap<String, BindingMut>>) {
        match expr {
            Expr::RefMut { value, span } => {
                if let Expr::Ident { name, .. } = value.as_ref() {
                    if Self::lookup_binding(scopes, name) == Some(BindingMut::Immutable) {
                        self.errors.push(HrError::new(
                            ErrorKind::Consent,
                            format!(
                                "Cannot take mutable reference '&jk {name}' to immutable binding"
                            ),
                            Some(*span),
                        ));
                    }
                }
                self.check_expr(value, scopes);
            }
            Expr::Call {
                callee, args, span, ..
            } => {
                if let Expr::Ident { name, .. } = callee.as_ref() {
                    if let Some(&(min_a, max_a)) = self.func_arities.get(name) {
                        if args.len() < min_a || args.len() > max_a {
                            self.errors.push(HrError::new(
                                ErrorKind::Type,
                                format!(
                                    "Function '{name}' expects {min_a}..={max_a} argument(s), got {}",
                                    args.len()
                                ),
                                Some(*span),
                            ));
                        }
                    }
                }
                self.check_expr(callee, scopes);
                for a in args {
                    self.check_expr(a, scopes);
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
                self.check_expr(left, scopes);
                self.check_expr(right, scopes);
            }
            Expr::UnaryOp { operand: e, .. }
            | Expr::FieldAccess { object: e, .. }
            | Expr::Cast { value: e, .. }
            | Expr::Some { value: e, .. }
            | Expr::Ok { value: e, .. }
            | Expr::Err { value: e, .. }
            | Expr::Ref { value: e, .. }
            | Expr::Deref { value: e, .. }
            | Expr::Rebound { value: e, .. }
            | Expr::Length { value: e, .. }
            | Expr::TryPropagate { value: e, .. }
            | Expr::Withdraw { collection: e, .. }
            | Expr::Loot { handle: e, .. } => self.check_expr(e, scopes),
            Expr::MethodCall { receiver, args, .. } => {
                self.check_expr(receiver, scopes);
                for a in args {
                    self.check_expr(a, scopes);
                }
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for e in elements {
                    self.check_expr(e, scopes);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.check_expr(k, scopes);
                    self.check_expr(v, scopes);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.check_expr(v, scopes);
                }
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                self.check_expr(condition, scopes);
                self.check_scoped_stmts(then_body, scopes, 0);
                self.check_scoped_stmts(else_body, scopes, 0);
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                self.check_expr(scrutinee, scopes);
                for arm in arms {
                    let mut arm_scope = BTreeMap::new();
                    Self::bind_pattern(&arm.pattern, false, &mut arm_scope);
                    scopes.push(arm_scope);
                    for s in &arm.body {
                        self.check_stmt(s, scopes, 0);
                    }
                    scopes.pop();
                }
            }
            Expr::StringInterpolation { parts, .. } => {
                for p in parts {
                    if let StringPart::Expr(e) = p {
                        self.check_expr(e, scopes);
                    }
                }
            }
            _ => {}
        }
    }
}

/// Runs the `#![no_std]` bare-metal static verification pass over `program`.
pub fn check_bare_metal_static(program: &Program) -> HrResult<()> {
    let mut checker = BareMetalChecker::new(program);
    checker.check_program(program);
    if checker.errors.is_empty() {
        Ok(())
    } else {
        Err(checker.errors)
    }
}
