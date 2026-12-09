//! Free-variable capture scanner for HR-Lang closures and lambdas.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use super::find_enum_variant_in;
use crate::ast::{EnumDecl, Expr, Param, Pattern, Stmt};

/// Collects free outer variable names referenced inside a closure or lambda body in first-use order.
pub fn collect_closure_free_var_names(
    params: &[Param],
    body_expr: Option<&Expr>,
    body_stmts: Option<&[Stmt]>,
    enums: &HashMap<String, EnumDecl>,
) -> Vec<String> {
    fn add_pat(pat: &Pattern, bound: &mut HashSet<String>) {
        match pat {
            Pattern::Ident(n) => {
                bound.insert(n.clone());
            }
            Pattern::Some(i) | Pattern::Ok(i) | Pattern::Err(i) => add_pat(i, bound),
            Pattern::Variant { bindings, .. } | Pattern::Tuple(bindings) => {
                bindings.iter().for_each(|b| add_pat(b, bound));
            }
            Pattern::Struct { fields, .. } => fields.iter().for_each(|(_, b)| add_pat(b, bound)),
            Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
        }
    }
    fn with_params(bound: &HashSet<String>, ps: &[Param]) -> HashSet<String> {
        let mut cb = bound.clone();
        ps.iter().for_each(|p| {
            cb.insert(p.name.clone());
        });
        cb
    }
    struct FreeVarScanner<'a> {
        enums: &'a HashMap<String, EnumDecl>,
        seen: HashSet<String>,
        out: Vec<String>,
    }
    impl<'a> FreeVarScanner<'a> {
        fn record(&mut self, name: &str, bound: &HashSet<String>) {
            if !bound.contains(name)
                && find_enum_variant_in(std::slice::from_ref(&name.to_string()), self.enums)
                    .is_none()
                && self.seen.insert(name.to_string())
            {
                self.out.push(name.to_string());
            }
        }
        fn scan_arms(&mut self, arms: &[crate::ast::MatchArm], bound: &HashSet<String>) {
            for arm in arms {
                let mut ab = bound.clone();
                add_pat(&arm.pattern, &mut ab);
                self.scan_stmts(&arm.body, &mut ab);
            }
        }
        fn scan_stmts(&mut self, stmts: &[Stmt], bound: &mut HashSet<String>) {
            for stmt in stmts {
                match stmt {
                    Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                        self.scan_expr(value, bound);
                        bound.insert(name.clone());
                    }
                    Stmt::Destructure { pattern, value, .. } => {
                        self.scan_expr(value, bound);
                        add_pat(pattern, bound);
                    }
                    Stmt::Assignment { target, value, .. } => {
                        self.scan_expr(target, bound);
                        self.scan_expr(value, bound);
                    }
                    Stmt::ExprStmt { expr, .. }
                    | Stmt::Print { expr, .. }
                    | Stmt::PrintErr { expr, .. } => self.scan_expr(expr, bound),
                    Stmt::ReadIn { target, .. } => {
                        bound.insert(target.clone());
                    }
                    Stmt::Return { value: Some(e), .. } | Stmt::Break { value: Some(e), .. } => {
                        self.scan_expr(e, bound);
                    }
                    Stmt::If {
                        condition,
                        then_body,
                        else_if_clauses,
                        else_body,
                        ..
                    } => {
                        self.scan_expr(condition, bound);
                        self.scan_stmts(then_body, &mut bound.clone());
                        for (c, b) in else_if_clauses {
                            self.scan_expr(c, bound);
                            self.scan_stmts(b, &mut bound.clone());
                        }
                        if let Some(eb) = else_body {
                            self.scan_stmts(eb, &mut bound.clone());
                        }
                    }
                    Stmt::While {
                        condition, body, ..
                    } => {
                        self.scan_expr(condition, bound);
                        self.scan_stmts(body, &mut bound.clone());
                    }
                    Stmt::For {
                        variable,
                        iterable,
                        body,
                        ..
                    } => {
                        self.scan_expr(iterable, bound);
                        let mut fb = bound.clone();
                        fb.insert(variable.clone());
                        self.scan_stmts(body, &mut fb);
                    }
                    Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                        self.scan_stmts(body, &mut bound.clone());
                    }
                    Stmt::Match {
                        scrutinee, arms, ..
                    } => {
                        self.scan_expr(scrutinee, bound);
                        self.scan_arms(arms, bound);
                    }
                    _ => {}
                }
            }
        }
        fn scan_expr(&mut self, expr: &Expr, bound: &HashSet<String>) {
            match expr {
                Expr::Ident { name, .. } => self.record(name, bound),
                Expr::SelfRef { .. } => {
                    self.record(super::PARAM_SELF, bound);
                    self.record(super::PARAM_ME, bound);
                }
                Expr::BinaryOp {
                    left: a, right: b, ..
                }
                | Expr::Index {
                    object: a,
                    index: b,
                    ..
                }
                | Expr::Range {
                    start: a, end: b, ..
                }
                | Expr::RangeInclusive {
                    start: a, end: b, ..
                }
                | Expr::Yeet {
                    collection: a,
                    value: b,
                    ..
                } => {
                    self.scan_expr(a, bound);
                    self.scan_expr(b, bound);
                }
                Expr::UnaryOp { operand: e, .. }
                | Expr::FieldAccess { object: e, .. }
                | Expr::Some { value: e, .. }
                | Expr::Ok { value: e, .. }
                | Expr::Err { value: e, .. }
                | Expr::Ref { value: e, .. }
                | Expr::RefMut { value: e, .. }
                | Expr::Deref { value: e, .. }
                | Expr::Rebound { value: e, .. }
                | Expr::Cast { value: e, .. }
                | Expr::Length { value: e, .. }
                | Expr::TryPropagate { value: e, .. }
                | Expr::Withdraw { collection: e, .. }
                | Expr::Loot { handle: e, .. } => self.scan_expr(e, bound),
                Expr::Call {
                    callee: c, args, ..
                }
                | Expr::MethodCall {
                    receiver: c, args, ..
                } => {
                    self.scan_expr(c, bound);
                    args.iter().for_each(|a| self.scan_expr(a, bound));
                }
                Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                    elements.iter().for_each(|e| self.scan_expr(e, bound));
                }
                Expr::HashMapLit { entries, .. } => entries.iter().for_each(|(k, v)| {
                    self.scan_expr(k, bound);
                    self.scan_expr(v, bound);
                }),
                Expr::StructLit { fields, .. } => {
                    fields.iter().for_each(|(_, v)| self.scan_expr(v, bound));
                }
                Expr::IfExpr {
                    condition,
                    then_body,
                    else_body,
                    ..
                } => {
                    self.scan_expr(condition, bound);
                    self.scan_stmts(then_body, &mut bound.clone());
                    self.scan_stmts(else_body, &mut bound.clone());
                }
                Expr::MatchExpr {
                    scrutinee, arms, ..
                } => {
                    self.scan_expr(scrutinee, bound);
                    self.scan_arms(arms, bound);
                }
                Expr::StringInterpolation { parts, .. } => parts.iter().for_each(|p| {
                    if let crate::ast::StringPart::Expr(e) = p {
                        self.scan_expr(e, bound);
                    }
                }),
                Expr::Closure {
                    params: ps, body, ..
                } => self.scan_expr(body, &with_params(bound, ps)),
                Expr::Lambda {
                    params: ps, body, ..
                } => self.scan_stmts(body, &mut with_params(bound, ps)),
                Expr::SideQuest { body, .. } => self.scan_stmts(body, &mut bound.clone()),
                _ => {}
            }
        }
    }
    let mut bound = with_params(&HashSet::default(), params);
    let mut scanner = FreeVarScanner {
        enums,
        seen: HashSet::default(),
        out: Vec::new(),
    };
    if let Some(e) = body_expr {
        scanner.scan_expr(e, &bound);
    }
    if let Some(s) = body_stmts {
        scanner.scan_stmts(s, &mut bound);
    }
    scanner.out
}

/// Collects every outer variable name captured by any closure or lambda anywhere inside `stmts`.
/// Backends heap-box the `baggage_flag` of variables in this set so escaping closures never write
/// through a dangling pointer into an exited stack frame.
pub fn collect_stmts_closure_captured_names(
    stmts: &[Stmt],
    enums: &HashMap<String, EnumDecl>,
) -> HashSet<String> {
    fn walk_expr(expr: &Expr, enums: &HashMap<String, EnumDecl>, out: &mut HashSet<String>) {
        match expr {
            Expr::Closure { params, body, .. } => {
                out.extend(collect_closure_free_var_names(
                    params,
                    Some(body),
                    None,
                    enums,
                ));
                walk_expr(body, enums, out);
            }
            Expr::Lambda { params, body, .. } => {
                out.extend(collect_closure_free_var_names(
                    params,
                    None,
                    Some(body),
                    enums,
                ));
                walk_stmts(body, enums, out);
            }
            Expr::BinaryOp { left, right, .. } => {
                walk_expr(left, enums, out);
                walk_expr(right, enums, out);
            }
            Expr::UnaryOp { operand, .. }
            | Expr::Cast { value: operand, .. }
            | Expr::Ref { value: operand, .. }
            | Expr::RefMut { value: operand, .. }
            | Expr::Deref { value: operand, .. }
            | Expr::Rebound { value: operand, .. }
            | Expr::Length { value: operand, .. }
            | Expr::Some { value: operand, .. }
            | Expr::Ok { value: operand, .. }
            | Expr::Err { value: operand, .. }
            | Expr::TryPropagate { value: operand, .. }
            | Expr::Withdraw {
                collection: operand,
                ..
            }
            | Expr::Loot {
                handle: operand, ..
            }
            | Expr::FieldAccess {
                object: operand, ..
            } => walk_expr(operand, enums, out),
            Expr::Call { callee, args, .. } => {
                walk_expr(callee, enums, out);
                args.iter().for_each(|a| walk_expr(a, enums, out));
            }
            Expr::MethodCall { receiver, args, .. } => {
                walk_expr(receiver, enums, out);
                args.iter().for_each(|a| walk_expr(a, enums, out));
            }
            Expr::Index { object, index, .. } => {
                walk_expr(object, enums, out);
                walk_expr(index, enums, out);
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                elements.iter().for_each(|e| walk_expr(e, enums, out));
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    walk_expr(k, enums, out);
                    walk_expr(v, enums, out);
                }
            }
            Expr::StructLit { fields, .. } => {
                fields.iter().for_each(|(_, v)| walk_expr(v, enums, out));
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                walk_expr(condition, enums, out);
                walk_stmts(then_body, enums, out);
                walk_stmts(else_body, enums, out);
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                walk_expr(scrutinee, enums, out);
                for arm in arms {
                    walk_stmts(&arm.body, enums, out);
                }
            }
            Expr::StringInterpolation { parts, .. } => {
                for part in parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        walk_expr(e, enums, out);
                    }
                }
            }
            Expr::SideQuest { body, .. } => walk_stmts(body, enums, out),
            _ => {}
        }
    }
    fn walk_stmts(stmts: &[Stmt], enums: &HashMap<String, EnumDecl>, out: &mut HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::VarDecl { value, .. }
                | Stmt::ConstDecl { value, .. }
                | Stmt::Destructure { value, .. }
                | Stmt::ExprStmt { expr: value, .. } => walk_expr(value, enums, out),
                Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
                    walk_expr(expr, enums, out);
                }
                Stmt::Assignment { target, value, .. } => {
                    walk_expr(target, enums, out);
                    walk_expr(value, enums, out);
                }
                Stmt::Return { value: Some(v), .. } | Stmt::Break { value: Some(v), .. } => {
                    walk_expr(v, enums, out);
                }
                Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body,
                    ..
                } => {
                    walk_expr(condition, enums, out);
                    walk_stmts(then_body, enums, out);
                    for (cond, body) in else_if_clauses {
                        walk_expr(cond, enums, out);
                        walk_stmts(body, enums, out);
                    }
                    if let Some(eb) = else_body {
                        walk_stmts(eb, enums, out);
                    }
                }
                Stmt::While {
                    condition, body, ..
                } => {
                    walk_expr(condition, enums, out);
                    walk_stmts(body, enums, out);
                }
                Stmt::For { iterable, body, .. } => {
                    walk_expr(iterable, enums, out);
                    walk_stmts(body, enums, out);
                }
                Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                    walk_stmts(body, enums, out);
                }
                Stmt::Match {
                    scrutinee, arms, ..
                } => {
                    walk_expr(scrutinee, enums, out);
                    for arm in arms {
                        walk_stmts(&arm.body, enums, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = HashSet::default();
    walk_stmts(stmts, enums, &mut out);
    out
}

/// Collects outer variable names captured by closures across top-level `Item::Stmt` entries.
pub fn collect_items_closure_captured_names(
    items: &[crate::ast::Item],
    enums: &HashMap<String, EnumDecl>,
) -> HashSet<String> {
    let top_stmts: Vec<Stmt> = items
        .iter()
        .filter_map(|item| match item {
            crate::ast::Item::Stmt(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    collect_stmts_closure_captured_names(&top_stmts, enums)
}
