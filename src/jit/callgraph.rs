//! Call graph analysis for JIT compilation.
//!
//! Walks the AST to collect transitive callees of a function,
//! then builds a minimal `Program` containing only the required
//! definitions. This keeps JIT compilation focused on the hot
//! function's actual dependency closure instead of the whole program.

use rustc_hash::FxHashSet as HashSet;

use crate::ast::*;

/// Collects the transitive closure of all functions called (directly or
/// indirectly) from the given function body.
///
/// Uses a worklist algorithm: start with direct calls from `body`, then
/// recursively discover their callees until no new names are found.
pub fn transitive_callees(body: &[Stmt], program: &Program) -> HashSet<String> {
    let mut visited = HashSet::default();
    let mut worklist: Vec<String> = calls_in_stmts(body);

    while let Some(name) = worklist.pop() {
        if !visited.insert(name.clone()) {
            continue;
        }
        // If this callee is defined in the program, walk its body too
        if let Some(func) = find_function_in_items(&program.items, &name) {
            worklist.extend(calls_in_stmts(&func.body));
        }
    }
    visited
}

/// Builds a minimal `Program` containing only:
/// - The entry function and its transitive callees
/// - All struct/enum/impl/type-alias/trait definitions (cheap, needed for type resolution)
/// - Extern blocks (needed for FFI resolution)
///
/// Functions NOT in the call graph are excluded.
pub fn build_minimal_program(
    entry: &FunctionDecl,
    callees: &HashSet<String>,
    program: &Program,
) -> Program {
    let items = collect_minimal_items(&program.items, &entry.name, callees);
    Program { items }
}

/// Recursively collects items, including module boundaries.
fn collect_minimal_items(items: &[Item], entry_name: &str, callees: &HashSet<String>) -> Vec<Item> {
    let mut out = Vec::new();
    for item in items {
        match item {
            // Include the entry function and its transitive callees
            Item::Function(f) if f.name == entry_name || callees.contains(&f.name) => {
                out.push(item.clone());
            }
            // Skip functions not in the call graph
            Item::Function(_) => {}
            // Always include type/trait definitions — cheap and may be needed
            Item::Struct(_)
            | Item::Enum(_)
            | Item::Trait(_)
            | Item::Impl(_)
            | Item::TypeAlias { .. }
            | Item::ExternBlock(_) => {
                out.push(item.clone());
            }
            // Recurse into modules
            Item::Module(m) => {
                let sub_items = collect_minimal_items(&m.items, entry_name, callees);
                if !sub_items.is_empty() {
                    out.push(Item::Module(ModuleDecl {
                        name: m.name.clone(),
                        items: sub_items,
                        span: m.span,
                    }));
                }
            }
            // Preserve compile-time `og` constants referenced by JIT-compiled functions.
            Item::Stmt(Stmt::ConstDecl { .. }) => {
                out.push(item.clone());
            }
            // Skip imports, executable top-level statements, and stan aspects.
            Item::Import(_) | Item::Stmt(_) | Item::Stan(_) => {}
        }
    }
    out
}

/// Returns `true` if `func` contains any loop (`doomscroll`/`grind`/`yolo`) or calls itself
/// directly — signaling that Tier-1 CIT compilation pays off immediately even on call #1.
pub fn fn_has_loop_or_self_rec(func: &FunctionDecl) -> bool {
    stmts_have_loop(&func.body) || calls_in_stmts(&func.body).iter().any(|c| c == &func.name)
}

fn stmts_have_loop(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::While { .. } | Stmt::For { .. } | Stmt::Loop { .. } => true,
        Stmt::Block { stmts, .. } => stmts_have_loop(stmts),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            stmts_have_loop(then_body)
                || else_if_clauses.iter().any(|(_, b)| stmts_have_loop(b))
                || else_body.as_ref().is_some_and(|b| stmts_have_loop(b))
        }
        Stmt::Match { arms, .. } => arms.iter().any(|a| stmts_have_loop(&a.body)),
        _ => false,
    })
}

/// Returns `true` if `program` declares any `stan` aspect and `entry` (or any of its
/// transitive `callees`) is marked `plz_follow` or mutates `ghosted` state.
pub fn depends_on_stan_advice(
    entry: &FunctionDecl,
    callees: &HashSet<String>,
    program: &Program,
) -> bool {
    if !items_have_stan(&program.items) {
        return false;
    }
    if entry.is_plz_follow || stmts_have_ghosted(&entry.body) {
        return true;
    }
    callees.iter().any(|name| {
        find_function_in_items(&program.items, name)
            .is_some_and(|f| f.is_plz_follow || stmts_have_ghosted(&f.body))
    })
}

fn items_have_stan(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Stan(_) => true,
        Item::Module(m) => items_have_stan(&m.items),
        _ => false,
    })
}

fn stmts_have_ghosted(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Ghosted { .. } => true,
        Stmt::Block { stmts, .. } | Stmt::Loop { body: stmts, .. } => stmts_have_ghosted(stmts),
        Stmt::While { body, .. } | Stmt::For { body, .. } => stmts_have_ghosted(body),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            stmts_have_ghosted(then_body)
                || else_if_clauses.iter().any(|(_, b)| stmts_have_ghosted(b))
                || else_body.as_ref().is_some_and(|b| stmts_have_ghosted(b))
        }
        Stmt::Match { arms, .. } => arms.iter().any(|a| stmts_have_ghosted(&a.body)),
        _ => false,
    })
}

// ── AST Call Extraction ─────────────────────────────────────────

/// Finds a function declaration by name in a list of items (recursive).
fn find_function_in_items<'a>(items: &'a [Item], name: &str) -> Option<&'a FunctionDecl> {
    for item in items {
        match item {
            Item::Function(f) if f.name == name => return Some(f),
            Item::Module(m) => {
                if let Some(found) = find_function_in_items(&m.items, name) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

/// Extracts all direct function call names from a slice of statements.
fn calls_in_stmts(stmts: &[Stmt]) -> Vec<String> {
    let mut names = Vec::new();
    for stmt in stmts {
        calls_in_stmt(stmt, &mut names);
    }
    names
}

/// Extracts direct call names from a single statement.
fn calls_in_stmt(stmt: &Stmt, out: &mut Vec<String>) {
    match stmt {
        Stmt::VarDecl { value, .. } | Stmt::ConstDecl { value, .. } => {
            calls_in_expr(value, out);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            calls_in_expr(expr, out);
        }
        Stmt::Assignment { target, value, .. } => {
            calls_in_expr(target, out);
            calls_in_expr(value, out);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            calls_in_expr(condition, out);
            for s in then_body {
                calls_in_stmt(s, out);
            }
            for (cond, body) in else_if_clauses {
                calls_in_expr(cond, out);
                for s in body {
                    calls_in_stmt(s, out);
                }
            }
            if let Some(body) = else_body {
                for s in body {
                    calls_in_stmt(s, out);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            calls_in_expr(condition, out);
            for s in body {
                calls_in_stmt(s, out);
            }
        }
        Stmt::For { iterable, body, .. } => {
            calls_in_expr(iterable, out);
            for s in body {
                calls_in_stmt(s, out);
            }
        }
        Stmt::Loop { body, .. } => {
            for s in body {
                calls_in_stmt(s, out);
            }
        }
        Stmt::Return { value, .. } => {
            if let Some(expr) = value {
                calls_in_expr(expr, out);
            }
        }
        Stmt::Break { value, .. } => {
            if let Some(expr) = value {
                calls_in_expr(expr, out);
            }
        }
        Stmt::Block { stmts, .. } => {
            for s in stmts {
                calls_in_stmt(s, out);
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            calls_in_expr(scrutinee, out);
            for arm in arms {
                for s in &arm.body {
                    calls_in_stmt(s, out);
                }
            }
        }
        Stmt::Destructure { value, .. } => calls_in_expr(value, out),
        Stmt::ReadIn { .. } | Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
    }
}

/// Extracts direct call names from an expression.
fn calls_in_expr(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Call { callee, args, .. } => {
            // Extract the function name from the callee expression
            if let Some(name) = callee_name(callee) {
                out.push(name);
            }
            // Also walk the callee itself (could be a complex expression)
            calls_in_expr(callee, out);
            for arg in args {
                calls_in_expr(arg, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            calls_in_expr(receiver, out);
            for arg in args {
                calls_in_expr(arg, out);
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            calls_in_expr(left, out);
            calls_in_expr(right, out);
        }
        Expr::UnaryOp { operand, .. } => calls_in_expr(operand, out),
        Expr::FieldAccess { object, .. } => calls_in_expr(object, out),
        Expr::Index { object, index, .. } => {
            calls_in_expr(object, out);
            calls_in_expr(index, out);
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for e in elements {
                calls_in_expr(e, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                calls_in_expr(k, out);
                calls_in_expr(v, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                calls_in_expr(v, out);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            calls_in_expr(condition, out);
            for s in then_body {
                calls_in_stmt(s, out);
            }
            for s in else_body {
                calls_in_stmt(s, out);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            calls_in_expr(scrutinee, out);
            for arm in arms {
                for s in &arm.body {
                    calls_in_stmt(s, out);
                }
            }
        }
        Expr::Closure { body, .. } => calls_in_expr(body, out),
        Expr::Lambda { body, .. } => {
            for s in body {
                calls_in_stmt(s, out);
            }
        }
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Ref { value, .. }
        | Expr::RefMut { value, .. }
        | Expr::Deref { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Length { value, .. }
        | Expr::TryPropagate { value, .. }
        | Expr::Cast { value, .. } => {
            calls_in_expr(value, out);
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            calls_in_expr(collection, out);
            calls_in_expr(value, out);
        }
        Expr::Withdraw { collection, .. } => calls_in_expr(collection, out),
        Expr::SideQuest { body, .. } => {
            out.extend(calls_in_stmts(body));
        }
        Expr::Loot { handle, .. } => {
            calls_in_expr(handle, out);
        }
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            calls_in_expr(start, out);
            calls_in_expr(end, out);
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    calls_in_expr(e, out);
                }
            }
        }
        // Leaf nodes — no calls to extract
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

/// Extracts the function name from a callee expression, if it's a simple
/// identifier or path expression.
fn callee_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident { name, .. } => Some(name.clone()),
        Expr::PathExpr { segments, .. } => segments.last().cloned(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ast::types::HrType, span::Span};

    fn span() -> Span {
        Span::new(0, 0, 0, 0)
    }

    fn make_call(name: &str, args: Vec<Expr>) -> Expr {
        Expr::Call {
            callee: Box::new(Expr::Ident {
                name: name.to_string(),
                span: span(),
            }),
            args,
            labels: vec![],
            span: span(),
        }
    }

    fn make_func(name: &str, body: Vec<Stmt>) -> Item {
        Item::Function(FunctionDecl {
            name: name.to_string(),
            params: vec![],
            return_type: Some(HrType::Int),
            body,
            is_public: false,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            slob_limit: None,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: span(),
        })
    }

    #[test]
    fn test_direct_calls_extracted() {
        let body = vec![Stmt::ExprStmt {
            expr: make_call("helper", vec![]),
            span: span(),
        }];
        let names = calls_in_stmts(&body);
        assert!(names.iter().any(|i| i == "helper"));
    }

    #[test]
    fn test_nested_calls_in_args() {
        // foo(bar(42))
        let body = vec![Stmt::ExprStmt {
            expr: make_call(
                "foo",
                vec![make_call(
                    "bar",
                    vec![Expr::IntLit {
                        value: 42,
                        span: span(),
                    }],
                )],
            ),
            span: span(),
        }];
        let names = calls_in_stmts(&body);
        assert!(names.iter().any(|i| i == "foo"));
        assert!(names.iter().any(|i| i == "bar"));
    }

    #[test]
    fn test_transitive_closure() {
        // fib calls add_two; add_two calls nothing
        let fib_body = vec![Stmt::Return {
            value: Some(make_call("add_two", vec![])),
            span: span(),
        }];
        let add_two_body = vec![Stmt::Return {
            value: Some(Expr::IntLit {
                value: 1,
                span: span(),
            }),
            span: span(),
        }];
        let program = Program {
            items: vec![
                make_func("fib", fib_body.clone()),
                make_func("add_two", add_two_body),
            ],
        };
        let callees = transitive_callees(&fib_body, &program);
        assert!(callees.contains("add_two"));
    }

    #[test]
    fn test_mutual_recursion() {
        // is_even calls is_odd; is_odd calls is_even
        let even_body = vec![Stmt::Return {
            value: Some(make_call("is_odd", vec![])),
            span: span(),
        }];
        let odd_body = vec![Stmt::Return {
            value: Some(make_call("is_even", vec![])),
            span: span(),
        }];
        let program = Program {
            items: vec![
                make_func("is_even", even_body.clone()),
                make_func("is_odd", odd_body),
            ],
        };
        let callees = transitive_callees(&even_body, &program);
        assert!(callees.contains("is_odd"));
        assert!(callees.contains("is_even"));
    }

    #[test]
    fn test_minimal_program_excludes_unrelated() {
        let fib_body = vec![Stmt::Return {
            value: Some(make_call("add_two", vec![])),
            span: span(),
        }];
        let program = Program {
            items: vec![
                make_func("fib", fib_body),
                make_func("add_two", vec![]),
                make_func("unrelated", vec![]),
            ],
        };
        let fib_decl = match &program.items[0] {
            Item::Function(f) => f,
            _ => unreachable!(),
        };
        let callees = transitive_callees(&fib_decl.body, &program);
        let minimal = build_minimal_program(fib_decl, &callees, &program);
        let names: Vec<&str> = minimal
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Function(f) => Some(f.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"fib"));
        assert!(names.contains(&"add_two"));
        assert!(
            !names.contains(&"unrelated"),
            "unrelated should be excluded"
        );
    }
}
