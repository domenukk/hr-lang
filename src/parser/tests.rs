//! Focused unit tests for parser DoS limits and spec compliance (P0-10, P2-1..P2-3, P2-5).

use alloc::{string::String, vec::Vec};

use crate::{
    ast::{Expr, Item, Stmt},
    error::ErrorKind,
    lexer::tokenize,
    parser::parse,
};

fn parse_program_src(src: &str) -> crate::error::HrResult<crate::ast::Program> {
    let tokens = tokenize(src)?;
    parse(tokens)
}

#[test]
fn test_p0_10_flat_infix_and_postfix_chains_fail_cleanly_without_stack_overflow() {
    let mut infix_src = String::from("fr d-_-b x ~> 1");
    for _ in 0..50_000 {
        infix_src.push_str(" +_+ 1");
    }
    infix_src.push_str(" >_<\n");
    let infix_errs =
        parse_program_src(&infix_src).expect_err("50,000-element infix chain must fail parse");
    assert!(
        infix_errs.iter().any(|e| e.kind == ErrorKind::Parse),
        "expected ParseError for long infix chain, got: {infix_errs:?}"
    );

    let mut postfix_src = String::from("fr d-_-b x ~> v");
    for _ in 0..50_000 {
        postfix_src.push_str(" sep");
    }
    postfix_src.push_str(" >_<\n");
    let postfix_errs =
        parse_program_src(&postfix_src).expect_err("50,000-element postfix chain must fail parse");
    assert!(
        postfix_errs.iter().any(|e| e.kind == ErrorKind::Parse),
        "expected ParseError for long postfix chain, got: {postfix_errs:?}"
    );
}

#[test]
fn test_p2_1_67_prefix_peek_skips_1337_and_call_arg_labels() {
    let poke_prog = parse_program_src("67 1337 99 >_<\n").expect("67 1337 99 must parse as poke");
    match &poke_prog.items[0] {
        Item::Stmt(Stmt::ExprStmt {
            expr: Expr::Call { callee, args, .. },
            ..
        }) => {
            assert!(
                matches!(callee.as_ref(), Expr::Ident { name, .. } if name == "hr_memory_write_u16")
            );
            assert_eq!(args.len(), 2);
            assert!(matches!(args[0], Expr::IntLit { value: 67, .. }));
            assert!(matches!(args[1], Expr::IntLit { value: 99, .. }));
        }
        other => panic!("expected hr_memory_write_u16(67, 99), got: {other:?}"),
    }

    let labeled_call = parse_program_src("foo 67 label / 12 other // >_<\n")
        .expect("67 followed by call-arg label must parse as IntLit(67) with label");
    match &labeled_call.items[0] {
        Item::Stmt(Stmt::ExprStmt {
            expr: Expr::Call { args, labels, .. },
            ..
        }) => {
            assert_eq!(args.len(), 2);
            assert!(matches!(args[0], Expr::IntLit { value: 67, .. }));
            assert_eq!(labels[0].as_deref(), Some("label"));
            assert!(matches!(args[1], Expr::IntLit { value: 12, .. }));
            assert_eq!(labels[1].as_deref(), Some("other"));
        }
        other => panic!("expected Call with labeled 67 arg, got: {other:?}"),
    }
}

#[test]
fn test_p2_2_expr_start_typechar_blockopen_and_condition_boundaries() {
    let char_call =
        parse_program_src("take_char ('.') // >_<\n").expect("take_char ('.') // must parse");
    assert!(matches!(
        &char_call.items[0],
        Item::Stmt(Stmt::ExprStmt {
            expr: Expr::Call { args, .. },
            ..
        }) if matches!(args.as_slice(), [Expr::CharLit { value: '.', .. }])
    ));

    let block_call = parse_program_src(
        r#"
take_val {uwu}
    fr d-_-b a ~> 40 >_<
    a +_+ 2 >_<
{owo} // >_<
"#,
    )
    .expect("call with {uwu} block-expr arg must parse");
    assert!(matches!(
        &block_call.items[0],
        Item::Stmt(Stmt::ExprStmt {
            expr: Expr::Call { args, .. },
            ..
        }) if matches!(args.as_slice(), [Expr::IfExpr { .. }])
    ));

    // Condition ending with `67 {uwu}` or empty block followed by a call must still parse cleanly.
    let cond_src = r#"
cook main |d-_-b x, vibes flag| {uwu}
    vibe x =_= 67 {uwu}
        ngl 1 >_<
    {owo}
    vibe flag {uwu} {owo}
    helper // >_<
{owo}
"#;
    assert!(
        parse_program_src(cond_src).is_ok(),
        "conditions with 67 or empty blocks followed by calls must parse"
    );
}

#[test]
fn test_p2_3_uppercase_tuple_possessive_index() {
    let prog = parse_program_src(
        r#"
cook main || {uwu}
    og (d-_-b, d-_-b) P ~> (10, 20) >_<
    ngl P's 0 >_<
    ngl Mod's PAIR's 1 >_<
{owo}
"#,
    )
    .expect("P's 0 and Mod's PAIR's 1 must parse as FieldAccess");
    let Item::Function(f) = &prog.items[0] else {
        panic!("expected function");
    };
    assert!(matches!(
        &f.body[1],
        Stmt::Print {
            expr: Expr::FieldAccess { field, .. },
            ..
        } if field == "0"
    ));
    assert!(matches!(
        &f.body[2],
        Stmt::Print {
            expr: Expr::FieldAccess { field, .. },
            ..
        } if field == "1"
    ));
}

#[test]
fn test_p2_5_ref_param_defaults_and_contextual_named_arg_labels() {
    let def_prog = parse_program_src(
        r#"
cook f |&d-_-b x lowkey &DEF, &jk d-_-b y lowkey &jk BUF| {uwu}
    *y ~> *x >_<
{owo}
"#,
    )
    .expect("lowkey default values on &T and &jk T params must parse");
    let Item::Function(f) = &def_prog.items[0] else {
        panic!("expected function");
    };
    assert_eq!(f.params.len(), 2);
    assert!(f.params[0].default_value.is_some());
    assert!(f.params[1].default_value.is_some());

    let ctx_labels = parse_program_src("foo 1 mid / 2 me / 3 my // >_<\n")
        .expect("contextual keywords mid/me/my must be accepted as named-arg labels");
    match &ctx_labels.items[0] {
        Item::Stmt(Stmt::ExprStmt {
            expr: Expr::Call { labels, .. },
            ..
        }) => {
            let names: Vec<Option<&str>> = labels.iter().map(|l| l.as_deref()).collect();
            assert_eq!(names, alloc::vec![Some("mid"), Some("me"), Some("my")]);
        }
        other => panic!("expected Call with contextual labels, got: {other:?}"),
    }
}
