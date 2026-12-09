//! Shared fail-closed AST eligibility analyses for register-cached loop-body mutation fast paths
//! (owned-string append via `GrowableHeader` and unboxed TLS integer-array push via `FastIntSlot`).
//!
//! Shared between the LLVM and GCC backends as a single source of truth. Both analyses guarantee:
//! - The target variable is write-only inside the loop (only updated via the recognized operation),
//!   never shadowed, never borrowed, never moved, and never read elsewhere in `cond` or `body`.
//! - Control can only exit the loop cleanly through its single loop-exit block (`Stmt::Return`
//!   and `Expr::TryPropagate` are rejected), so flushing cached `len` (and trailing NUL for
//!   strings) at `exit_bb` makes every post-loop observer see exact, valid runtime state.
//! - No thread spawn (`SideQuest`), non-pure call, or `Crashout::on_crashout` destructor (checked
//!   via [`loop_may_invoke_crashout`]) can observe intermediate state, promote the TLS slab, or
//!   relocate the thread-local slab backing vector.
//! - For integer-array push caching, no collection-observing construct (`#x`, indexing, non-range
//!   inner `for`, string concat, or non-scalar cast) may observe stale unflushed `FastIntSlot::len`
//!   through an aliased handle or promote a slab slot via `hr_handle_retain`.

use crate::ast::{types::HrType, BinOp, Expr, Item, Stmt, StringPart};

/// Returns `true` when `items` contains any executable top-level statement (excluding compile-time
/// `og` `ConstDecl`s), recursing into inline `pride` modules.
///
/// Single source of truth shared by the interpreter, CIT JIT, LLVM, and GCC entry-point selection.
pub fn program_has_exec_top_level_stmts(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Stmt(stmt) => !matches!(stmt, Stmt::ConstDecl { .. }),
        Item::Module(m) => program_has_exec_top_level_stmts(&m.items),
        _ => false,
    })
}

/// Byte offset of `GrowableHeader::len` relative to the payload pointer on 64-bit targets.
pub const STR_HDR_LEN_OFFSET: i64 = -16;
/// Byte offset of `GrowableHeader::cap` relative to the payload pointer on 64-bit targets.
pub const STR_HDR_CAP_OFFSET: i64 = -8;
/// Byte offset of `FastIntSlot::ptr` on 64-bit targets.
pub const INT_SLOT_PTR_OFFSET: i64 = 0;
/// Byte offset of `FastIntSlot::len` on 64-bit targets.
pub const INT_SLOT_LEN_OFFSET: i64 = 8;
/// Byte offset of `FastIntSlot::cap` on 64-bit targets.
pub const INT_SLOT_CAP_OFFSET: i64 = 16;

/// Returns `true` when an array element type (already alias-resolved) is stored as an unboxed
/// 64-bit word in `FastIntSlot` (`boxed_elem_size == 0`).
pub fn is_unboxed_push_elem_ty(elem: &HrType) -> bool {
    matches!(
        elem,
        HrType::Int | HrType::SizedInt(_) | HrType::Float | HrType::Bool | HrType::Char
    )
}

/// Returns `true` when `expr` is a non-empty string literal containing no interior NUL byte.
pub fn inline_append_literal_bytes(expr: &Expr) -> Option<&[u8]> {
    match expr {
        Expr::StringLit { value, .. } if !value.is_empty() && !value.as_bytes().contains(&0) => {
            Some(value.as_bytes())
        }
        _ => None,
    }
}

/// Returns `true` when `name` (a local `HrType::Str`) is eligible for register-cached
/// `GrowableHeader` append lowering across a loop with optional `cond` and `body`.
pub fn is_loop_cached_str_append_var(name: &str, cond: Option<&Expr>, body: &[Stmt]) -> bool {
    if let Some(c) = cond {
        if !expr_ok_for_str_loop(c, name) {
            return false;
        }
    }
    let mut saw_inline_lit = false;
    for stmt in body {
        if !stmt_ok_for_str_loop(stmt, name, &mut saw_inline_lit) {
            return false;
        }
    }
    saw_inline_lit
}

/// Returns `true` when `name` (a local unboxed `[T]` integer/word array) is eligible for
/// register-cached `FastIntSlot` `yeet` push lowering across a loop with optional `cond` and `body`.
pub fn is_loop_cached_int_push_var(name: &str, cond: Option<&Expr>, body: &[Stmt]) -> bool {
    if let Some(c) = cond {
        if !expr_ok_for_push_loop(c, name) {
            return false;
        }
    }
    let mut saw_push = false;
    for stmt in body {
        if !stmt_ok_for_push_loop(stmt, name, &mut saw_push) {
            return false;
        }
    }
    saw_push
}

/// Returns `true` if `body` contains any binding, assignment, or non-range `for` loop that could
/// invoke a `Crashout::on_crashout` destructor (which may reallocate `ThreadIntSlab::slots` or
/// promote the TLS slab via `side_quest`, invalidating a cached `*mut FastIntSlot`).
///
/// Fails closed: only bindings and assignment targets proven to hold an unboxed drop-free scalar
/// (`Int`, `SizedInt`, `Float`, `Bool`, `Char`) are accepted.
pub fn loop_may_invoke_crashout(
    body: &[Stmt],
    var_is_scalar: &impl Fn(&str) -> bool,
    ty_is_scalar: &impl Fn(&HrType) -> bool,
) -> bool {
    let mut safe_locals = Vec::new();
    block_may_invoke_crashout(body, &mut safe_locals, var_is_scalar, ty_is_scalar)
}

fn block_may_invoke_crashout<'a>(
    stmts: &'a [Stmt],
    safe_locals: &mut Vec<&'a str>,
    var_is_scalar: &impl Fn(&str) -> bool,
    ty_is_scalar: &impl Fn(&HrType) -> bool,
) -> bool {
    let mark = safe_locals.len();
    let may_drop = stmts.iter().any(|stmt| match stmt {
        Stmt::VarDecl {
            name, ty, value, ..
        } => {
            let ann_safe = ty.as_ref().is_some_and(ty_is_scalar);
            let rhs_safe =
                expr_is_drop_free_scalar(value, safe_locals, var_is_scalar, ty_is_scalar);
            if !(ann_safe || rhs_safe) {
                return true;
            }
            safe_locals.push(name.as_str());
            false
        }
        Stmt::ConstDecl {
            name, ty, value, ..
        } => {
            let ann_safe = ty_is_scalar(ty);
            let rhs_safe =
                expr_is_drop_free_scalar(value, safe_locals, var_is_scalar, ty_is_scalar);
            if !(ann_safe || rhs_safe) {
                return true;
            }
            safe_locals.push(name.as_str());
            false
        }
        Stmt::Assignment { target, .. } => !matches!(
            target.as_ref(),
            Expr::Ident { name, .. }
                if safe_locals.contains(&name.as_str()) || var_is_scalar(name)
        ),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            if !matches!(iterable, Expr::Range { .. } | Expr::RangeInclusive { .. }) {
                return true;
            }
            let inner_mark = safe_locals.len();
            safe_locals.push(variable.as_str());
            let inner = block_may_invoke_crashout(body, safe_locals, var_is_scalar, ty_is_scalar);
            safe_locals.truncate(inner_mark);
            inner
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            block_may_invoke_crashout(then_body, safe_locals, var_is_scalar, ty_is_scalar)
                || else_if_clauses.iter().any(|(_, b)| {
                    block_may_invoke_crashout(b, safe_locals, var_is_scalar, ty_is_scalar)
                })
                || else_body.as_ref().is_some_and(|b| {
                    block_may_invoke_crashout(b, safe_locals, var_is_scalar, ty_is_scalar)
                })
        }
        Stmt::While { body, .. } | Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            block_may_invoke_crashout(body, safe_locals, var_is_scalar, ty_is_scalar)
        }
        Stmt::ExprStmt { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => false,
        Stmt::Return { .. }
        | Stmt::Match { .. }
        | Stmt::Destructure { .. }
        | Stmt::ReadIn { .. }
        | Stmt::Print { .. }
        | Stmt::PrintErr { .. }
        | Stmt::Ghosted { .. } => true,
    });
    safe_locals.truncate(mark);
    may_drop
}

fn expr_is_drop_free_scalar(
    expr: &Expr,
    safe_locals: &[&str],
    var_is_scalar: &impl Fn(&str) -> bool,
    ty_is_scalar: &impl Fn(&HrType) -> bool,
) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::Length { .. }
        | Expr::UnaryOp { .. } => true,
        Expr::BinaryOp { op, .. } => *op != BinOp::Concat,
        Expr::Cast { target_type, .. } => ty_is_scalar(target_type),
        Expr::Ident { name, .. } => safe_locals.contains(&name.as_str()) || var_is_scalar(name),
        Expr::Call { callee, .. } => is_pure_math_call(callee),
        _ => false,
    }
}

fn is_pure_math_call(callee: &Expr) -> bool {
    matches!(
        callee,
        Expr::PathExpr { segments, .. }
            if segments.len() == 2
                && segments[0] == "math"
                && matches!(
                    segments[1].as_str(),
                    "abs" | "min" | "max" | "sqrt" | "pow" | "floor" | "ceil"
                )
    )
}

fn stmt_ok_for_str_loop(stmt: &Stmt, target: &str, saw_inline_lit: &mut bool) -> bool {
    match stmt {
        Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
            name != target && expr_ok_for_str_loop(value, target)
        }
        Stmt::Assignment {
            target: lhs, value, ..
        } => {
            if matches!(lhs.as_ref(), Expr::Ident { name, .. } if name == target) {
                let Some(terms) = crate::middle::collect_str_append_spine(target, value) else {
                    return false;
                };
                for term in terms {
                    if !expr_ok_for_str_loop(term, target) {
                        return false;
                    }
                    if inline_append_literal_bytes(term).is_some() {
                        *saw_inline_lit = true;
                    }
                }
                return true;
            }
            expr_ok_for_str_loop(lhs, target) && expr_ok_for_str_loop(value, target)
        }
        Stmt::ExprStmt { expr, .. } => expr_ok_for_str_loop(expr, target),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            expr_ok_for_str_loop(condition, target)
                && then_body
                    .iter()
                    .all(|s| stmt_ok_for_str_loop(s, target, saw_inline_lit))
                && else_if_clauses.iter().all(|(c, b)| {
                    expr_ok_for_str_loop(c, target)
                        && b.iter()
                            .all(|s| stmt_ok_for_str_loop(s, target, saw_inline_lit))
                })
                && else_body.as_ref().is_none_or(|b| {
                    b.iter()
                        .all(|s| stmt_ok_for_str_loop(s, target, saw_inline_lit))
                })
        }
        Stmt::While {
            condition, body, ..
        } => {
            expr_ok_for_str_loop(condition, target)
                && body
                    .iter()
                    .all(|s| stmt_ok_for_str_loop(s, target, saw_inline_lit))
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => body
            .iter()
            .all(|s| stmt_ok_for_str_loop(s, target, saw_inline_lit)),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            variable != target
                && expr_ok_for_str_loop(iterable, target)
                && body
                    .iter()
                    .all(|s| stmt_ok_for_str_loop(s, target, saw_inline_lit))
        }
        Stmt::Break { value, .. } => value
            .as_ref()
            .is_none_or(|e| expr_ok_for_str_loop(e, target)),
        Stmt::Continue { .. } => true,
        // Fail closed on Return, Match, Destructure, ReadIn, Print, PrintErr, Ghosted, etc.
        Stmt::Return { .. }
        | Stmt::Match { .. }
        | Stmt::Destructure { .. }
        | Stmt::ReadIn { .. }
        | Stmt::Print { .. }
        | Stmt::PrintErr { .. }
        | Stmt::Ghosted { .. } => false,
    }
}

fn expr_ok_for_str_loop(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::StringLit { .. }
        | Expr::TemplateLit { .. }
        | Expr::PathExpr { .. }
        | Expr::None { .. } => true,
        Expr::Ident { name, .. } => name != target,
        Expr::UnaryOp { operand, .. }
        | Expr::Length { value: operand, .. }
        | Expr::Cast { value: operand, .. }
        | Expr::FieldAccess {
            object: operand, ..
        }
        | Expr::Rebound { value: operand, .. } => expr_ok_for_str_loop(operand, target),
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
        } => expr_ok_for_str_loop(left, target) && expr_ok_for_str_loop(right, target),
        Expr::StringInterpolation { parts, .. } => parts.iter().all(|p| match p {
            StringPart::Literal(_) => true,
            StringPart::Expr(e) => expr_ok_for_str_loop(e, target),
        }),
        Expr::Call { callee, args, .. } => {
            is_pure_math_call(callee) && args.iter().all(|a| expr_ok_for_str_loop(a, target))
        }
        _ => false,
    }
}

fn stmt_ok_for_push_loop(stmt: &Stmt, target: &str, saw_push: &mut bool) -> bool {
    match stmt {
        Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
            name != target && expr_ok_for_push_loop(value, target)
        }
        Stmt::Assignment {
            target: lhs, value, ..
        } => expr_ok_for_push_loop(lhs, target) && expr_ok_for_push_loop(value, target),
        Stmt::ExprStmt { expr, .. } => {
            if let Expr::Yeet {
                collection, value, ..
            } = expr
            {
                if matches!(collection.as_ref(), Expr::Ident { name, .. } if name == target)
                    && expr_ok_for_push_loop(value, target)
                {
                    *saw_push = true;
                    return true;
                }
                return false;
            }
            expr_ok_for_push_loop(expr, target)
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            expr_ok_for_push_loop(condition, target)
                && then_body
                    .iter()
                    .all(|s| stmt_ok_for_push_loop(s, target, saw_push))
                && else_if_clauses.iter().all(|(c, b)| {
                    expr_ok_for_push_loop(c, target)
                        && b.iter().all(|s| stmt_ok_for_push_loop(s, target, saw_push))
                })
                && else_body
                    .as_ref()
                    .is_none_or(|b| b.iter().all(|s| stmt_ok_for_push_loop(s, target, saw_push)))
        }
        Stmt::While {
            condition, body, ..
        } => {
            expr_ok_for_push_loop(condition, target)
                && body
                    .iter()
                    .all(|s| stmt_ok_for_push_loop(s, target, saw_push))
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => body
            .iter()
            .all(|s| stmt_ok_for_push_loop(s, target, saw_push)),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            variable != target
                && matches!(iterable, Expr::Range { .. } | Expr::RangeInclusive { .. })
                && expr_ok_for_push_loop(iterable, target)
                && body
                    .iter()
                    .all(|s| stmt_ok_for_push_loop(s, target, saw_push))
        }
        Stmt::Break { value, .. } => value
            .as_ref()
            .is_none_or(|e| expr_ok_for_push_loop(e, target)),
        Stmt::Continue { .. } => true,
        Stmt::Return { .. }
        | Stmt::Match { .. }
        | Stmt::Destructure { .. }
        | Stmt::ReadIn { .. }
        | Stmt::Print { .. }
        | Stmt::PrintErr { .. }
        | Stmt::Ghosted { .. } => false,
    }
}

fn expr_ok_for_push_loop(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::PathExpr { .. }
        | Expr::None { .. } => true,
        Expr::Ident { name, .. } => name != target,
        Expr::UnaryOp { operand, .. }
        | Expr::FieldAccess {
            object: operand, ..
        } => expr_ok_for_push_loop(operand, target),
        Expr::Cast {
            value, target_type, ..
        } => is_unboxed_push_elem_ty(target_type) && expr_ok_for_push_loop(value, target),
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            *op != BinOp::Concat
                && expr_ok_for_push_loop(left, target)
                && expr_ok_for_push_loop(right, target)
        }
        Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            ..
        } => expr_ok_for_push_loop(left, target) && expr_ok_for_push_loop(right, target),
        Expr::Call { callee, args, .. } => {
            is_pure_math_call(callee) && args.iter().all(|a| expr_ok_for_push_loop(a, target))
        }
        // Fail closed on Length, Index (stale-len alias reads, boxed Crashout overwrite, HashMap
        // hr_handle_retain promotion, and inaccessiblemem hr_int_array_slice interaction),
        // BinOp::Concat, non-scalar Cast, ArrayLit, HashMapLit, Rebound, non-target Yeet,
        // Withdraw, SideQuest, and non-math calls.
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ast::Item, lexer::tokenize, parser::parse, span::Span};

    fn parse_body(stmts_src: &str) -> Vec<Stmt> {
        let src = format!("cook __t || {{uwu}}\n{stmts_src}\n{{owo}}\n");
        let tokens = tokenize(&src).expect("tokenize");
        let prog = parse(tokens).expect("parse");
        match prog.items.into_iter().next().expect("fn item") {
            Item::Function(f) => f.body,
            other => panic!("expected function, got {other:?}"),
        }
    }

    #[test]
    fn push_loop_allows_pure_scalar_body_and_range_for() {
        let body = parse_body(
            r#"
grind j <-- 0..4 {uwu}
    fr v ~> j *_* 2 >_<
    yeet xs / v // >_<
{owo}
"#,
        );
        assert!(is_loop_cached_int_push_var("xs", None, &body));
        assert!(!loop_may_invoke_crashout(
            &body,
            &|n| n == "i",
            &is_unboxed_push_elem_ty
        ));
    }

    #[test]
    fn push_loop_rejects_alias_observing_constructs() {
        let len_body = parse_body(
            r#"
yeet a / 1 // >_<
total ~> total +_+ #(w's arr) >_<
"#,
        );
        assert!(!is_loop_cached_int_push_var("a", None, &len_body));

        let idx_read = parse_body(
            r#"
yeet a / 1 // >_<
total ~> total +_+ (w's arr)@0 >_<
"#,
        );
        assert!(!is_loop_cached_int_push_var("a", None, &idx_read));

        let idx_write = parse_body(
            r#"
yeet a / 1 // >_<
m@k ~> b >_<
"#,
        );
        assert!(!is_loop_cached_int_push_var("a", None, &idx_write));

        let inner_for = parse_body(
            r#"
yeet a / 1 // >_<
grind x <-- b {uwu}
    c ~> c +_+ 1 >_<
{owo}
"#,
        );
        assert!(!is_loop_cached_int_push_var("a", None, &inner_for));

        let concat_body = parse_body(
            r#"
yeet a / 1 // >_<
fr s ~> b o_o t >_<
"#,
        );
        assert!(!is_loop_cached_int_push_var("a", None, &concat_body));

        let span = Span::new(1, 1, 0, 0);
        let mut cast_body = parse_body("yeet a / 1 // >_<");
        cast_body.push(Stmt::ExprStmt {
            expr: Expr::Cast {
                value: Box::new(Expr::Ident {
                    name: "b".to_string(),
                    span,
                }),
                target_type: HrType::Str,
                span,
            },
            span,
        });
        assert!(!is_loop_cached_int_push_var("a", None, &cast_body));
    }

    #[test]
    fn crashout_guard_rejects_non_scalar_bindings_assignments_and_outer_shadow_leak() {
        let var_is_scalar = |n: &str| matches!(n, "i" | "sum");
        let assign_bomb = parse_body(
            r#"
yeet xs / 1 // >_<
b1 ~> b2 >_<
"#,
        );
        assert!(loop_may_invoke_crashout(
            &assign_bomb,
            &var_is_scalar,
            &is_unboxed_push_elem_ty
        ));

        let vardecl_bomb = parse_body(
            r#"
yeet xs / 1 // >_<
fr tmp ~> d1 >_<
"#,
        );
        assert!(loop_may_invoke_crashout(
            &vardecl_bomb,
            &var_is_scalar,
            &is_unboxed_push_elem_ty
        ));

        let field_vardecl = parse_body(
            r#"
yeet xs / 1 // >_<
fr tmp ~> w's bomb >_<
"#,
        );
        assert!(loop_may_invoke_crashout(
            &field_vardecl,
            &var_is_scalar,
            &is_unboxed_push_elem_ty
        ));

        let field_assign = parse_body(
            r#"
yeet xs / 1 // >_<
w's bomb ~> b2 >_<
"#,
        );
        assert!(loop_may_invoke_crashout(
            &field_assign,
            &var_is_scalar,
            &is_unboxed_push_elem_ty
        ));

        // Shadowing `b1` with a scalar inside an `if` must not mark outer `b1` safe afterward.
        let shadow_leak = parse_body(
            r#"
vibe i <3 5 {uwu}
    jk b1 ~> 1 >_<
    b1 ~> 2 >_<
{owo}
b1 ~> b2 >_<
"#,
        );
        assert!(loop_may_invoke_crashout(
            &shadow_leak,
            &var_is_scalar,
            &is_unboxed_push_elem_ty
        ));

        let shadow_self = parse_body("fr b1 ~> b1 >_<");
        assert!(loop_may_invoke_crashout(
            &shadow_self,
            &var_is_scalar,
            &is_unboxed_push_elem_ty
        ));

        let non_range_for = parse_body(
            r#"
grind d <-- ds {uwu}
    yeet xs / 1 // >_<
{owo}
"#,
        );
        assert!(loop_may_invoke_crashout(
            &non_range_for,
            &var_is_scalar,
            &is_unboxed_push_elem_ty
        ));
    }

    #[test]
    fn break_value_payload_is_validated_for_str_and_push_loops() {
        let span = Span::new(1, 1, 0, 0);
        let mut push_body = parse_body("yeet xs / 1 // >_<");
        push_body.push(Stmt::Break {
            value: Some(Expr::Ident {
                name: "xs".to_string(),
                span,
            }),
            span,
        });
        assert!(!is_loop_cached_int_push_var("xs", None, &push_body));

        let mut str_body = parse_body("s ~> s o_o {{ab}} >_<");
        str_body.push(Stmt::Break {
            value: Some(Expr::Ident {
                name: "s".to_string(),
                span,
            }),
            span,
        });
        assert!(!is_loop_cached_str_append_var("s", None, &str_body));
    }
}
