use super::*;
use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Stmt},
    span::Span,
};

fn sp() -> Span {
    Span::new(1, 1, 0, 0)
}

fn make_fn(body: Vec<Stmt>) -> FunctionDecl {
    FunctionDecl {
        name: "test_fn".into(),
        params: vec![],
        return_type: None,
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: sp(),
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
    }
}

#[test]
fn test_cfg_construction_basic() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "x".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 10,
                span: sp(),
            },
            is_mutable: true,
            span: sp(),
        },
        Stmt::Assignment {
            target: Box::new(Expr::Ident {
                name: "x".into(),
                span: sp(),
            }),
            value: Expr::IntLit {
                value: 20,
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let cfg = ControlFlowGraph::build(&func);
    assert!(cfg.blocks.len() >= 2);
    assert_eq!(cfg.entry, BasicBlockId(0));
    assert_eq!(cfg.exit, BasicBlockId(1));
}

#[test]
fn test_bitset_liveness_nll() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "x".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 10,
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "y".into(),
            ty: Some(HrType::Int),
            value: Expr::Ident {
                name: "x".into(),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
    ]);

    let cfg = ControlFlowGraph::build(&func);
    let liveness = LivenessAnalysis::compute(&cfg);
    assert!(liveness.total_points > 0);
}

#[test]
fn test_aliasing_double_jk_borrow() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "x".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 42,
                span: sp(),
            },
            is_mutable: true,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "r1".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "r2".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "r1".into(),
                span: sp(),
            },
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "r2".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("jk (mutable)") || e.message.contains("Aliasing Violation")));
}

#[test]
fn test_aliasing_jk_and_fr_borrow() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "x".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 100,
                span: sp(),
            },
            is_mutable: true,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "r1".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "r2".into(),
            ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
            value: Expr::Ref {
                value: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "r1".into(),
                span: sp(),
            },
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "r2".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(res.is_err());
}

#[test]
fn test_nll_allows_borrow_after_last_use() {
    // NLL should allow r2 to borrow x mutably after r1's last use!
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "x".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 10,
                span: sp(),
            },
            is_mutable: true,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "r1".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "r1".into(),
                span: sp(),
            },
            span: sp(),
        },
        // r1 is no longer used here!
        Stmt::VarDecl {
            name: "r2".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "r2".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(res.is_ok());
}

#[test]
fn test_use_after_move_string() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "s1".into(),
            ty: Some(HrType::Array(Box::new(HrType::Int))),
            value: Expr::ArrayLit {
                elements: vec![],
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "s2".into(),
            ty: Some(HrType::Array(Box::new(HrType::Int))),
            value: Expr::Ident {
                name: "s1".into(),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        // Use s1 again after move!
        Stmt::Print {
            expr: Expr::Ident {
                name: "s1".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_copy_types_plot_armor_no_move() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "a".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 42,
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "b".into(),
            ty: Some(HrType::Int),
            value: Expr::Ident {
                name: "a".into(),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "a".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(res.is_ok());
}

#[test]
fn test_reassign_after_move() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "s1".into(),
            ty: Some(HrType::Str),
            value: Expr::StringLit {
                value: "first".into(),
                span: sp(),
            },
            is_mutable: true,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "s2".into(),
            ty: Some(HrType::Str),
            value: Expr::Ident {
                name: "s1".into(),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        // Re-assign s1
        Stmt::Assignment {
            target: Box::new(Expr::Ident {
                name: "s1".into(),
                span: sp(),
            }),
            value: Expr::StringLit {
                value: "second".into(),
                span: sp(),
            },
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "s1".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(res.is_ok());
}

#[test]
fn test_disjoint_field_borrows() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "pt".into(),
            ty: Some(HrType::Named("Point".into())),
            value: Expr::StructLit {
                name: "Point".into(),
                fields: vec![
                    (
                        "x".into(),
                        Expr::IntLit {
                            value: 1,
                            span: sp(),
                        },
                    ),
                    (
                        "y".into(),
                        Expr::IntLit {
                            value: 2,
                            span: sp(),
                        },
                    ),
                ],
                span: sp(),
            },
            is_mutable: true,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "rx".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: sp(),
                    }),
                    field: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "ry".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: sp(),
                    }),
                    field: "y".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "rx".into(),
                span: sp(),
            },
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "ry".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Disjoint struct field borrows must be permitted: {:?}",
        res.err()
    );
}

#[test]
fn test_conflicting_whole_struct_and_field_borrow() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "pt".into(),
            ty: Some(HrType::Named("Point".into())),
            value: Expr::StructLit {
                name: "Point".into(),
                fields: vec![
                    (
                        "x".into(),
                        Expr::IntLit {
                            value: 1,
                            span: sp(),
                        },
                    ),
                    (
                        "y".into(),
                        Expr::IntLit {
                            value: 2,
                            span: sp(),
                        },
                    ),
                ],
                span: sp(),
            },
            is_mutable: true,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "rx".into(),
            ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
            value: Expr::RefMut {
                value: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: sp(),
                    }),
                    field: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::VarDecl {
            name: "rpt".into(),
            ty: Some(HrType::RefMut(
                Box::new(HrType::Named("Point".into())),
                None,
            )),
            value: Expr::RefMut {
                value: Box::new(Expr::Ident {
                    name: "pt".into(),
                    span: sp(),
                }),
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "rx".into(),
                span: sp(),
            },
            span: sp(),
        },
        Stmt::Print {
            expr: Expr::Ident {
                name: "rpt".into(),
                span: sp(),
            },
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Borrowing whole struct while field is borrowed must fail"
    );
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Aliasing Violation")));
}

#[test]
fn test_return_dangling_local_reference() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "x".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 42,
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Return {
            value: Some(Expr::Ref {
                value: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: sp(),
                }),
                span: sp(),
            }),
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning reference to local variable must fail"
    );
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
fn test_return_by_value_param_reference_fails() {
    let mut func = make_fn(vec![Stmt::Return {
        value: Some(Expr::Ref {
            value: Box::new(Expr::Ident {
                name: "val".into(),
                span: sp(),
            }),
            span: sp(),
        }),
        span: sp(),
    }]);
    func.params = vec![crate::ast::Param {
        name: "val".into(),
        ty: HrType::Int,
        is_mutable: false,
        default_value: None,
        span: sp(),
    }];

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning reference to by-value parameter must fail"
    );
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
fn test_return_ref_param_reference_succeeds() {
    let mut func = make_fn(vec![Stmt::Return {
        value: Some(Expr::Ident {
            name: "r".into(),
            span: sp(),
        }),
        span: sp(),
    }]);
    func.params = vec![crate::ast::Param {
        name: "r".into(),
        ty: HrType::Ref(Box::new(HrType::Int), None),
        is_mutable: false,
        default_value: None,
        span: sp(),
    }];

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Returning reference parameter must succeed: {:?}",
        res.err()
    );
}

#[test]
fn test_linear_cap_unconsumed_fails() {
    let func = make_fn(vec![Stmt::VarDecl {
        name: "token".into(),
        ty: Some(HrType::Named("LinearCap".into())),
        value: Expr::IntLit {
            value: 42,
            span: sp(),
        },
        is_mutable: false,
        span: sp(),
    }]);

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Unconsumed LinearCap variable must fail borrow check"
    );
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Unconsumed Linear Capability")));
}

#[test]
fn test_linear_cap_consumed_by_return_succeeds() {
    let func = make_fn(vec![
        Stmt::VarDecl {
            name: "token".into(),
            ty: Some(HrType::Named("LinearCap".into())),
            value: Expr::IntLit {
                value: 42,
                span: sp(),
            },
            is_mutable: false,
            span: sp(),
        },
        Stmt::Return {
            value: Some(Expr::Ident {
                name: "token".into(),
                span: sp(),
            }),
            span: sp(),
        },
    ]);

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Consumed LinearCap variable must pass borrow check: {:?}",
        res.err()
    );
}

#[test]
fn test_s11_4_plot_armor_struct_copy_while_borrowed() {
    let src = r#"
drip Point {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

lock_in Point's PlotArmor {uwu} {owo}

cook main || {uwu}
    fr Point p ~> Point {| x: 10, y: 20 |} >_<
    fr r ~> &p >_<
    fr Point p2 ~> p >_<
    ngl (*r)'s x +_+ p2's y >_<
{owo}
"#;
    let tokens = crate::lexer::tokenize(src).expect("tokenize");
    let program = crate::parser::parse(tokens).expect("parse");
    let res = check_program(&program);
    assert!(
        res.is_ok(),
        "Copying a borrowed PlotArmor struct should succeed without move error, got: {res:?}"
    );
}

#[test]
fn test_s11_4_non_plot_armor_struct_move_while_borrowed_rejected() {
    let src = r#"
drip Resource {uwu}
    d-_-b id >_<
{owo}

cook main || {uwu}
    fr Resource r0 ~> Resource {| id: 1 |} >_<
    fr borrow ~> &r0 >_<
    fr Resource r1 ~> r0 >_<
    ngl (*borrow)'s id >_<
{owo}
"#;
    let tokens = crate::lexer::tokenize(src).expect("tokenize");
    let program = crate::parser::parse(tokens).expect("parse");
    let res = check_program(&program);
    assert!(
        res.is_err(),
        "Moving a borrowed non-PlotArmor struct must still be rejected"
    );
}

#[test]
fn test_p0_5_dangling_rvalue_temp_ref_return_rejected() {
    let direct_temp = r#"
cook bad || ~> &d-_-b {uwu}
    cooked &(1 +_+ 2) >_<
{owo}
"#;
    let prog =
        crate::parser::parse(crate::lexer::tokenize(direct_temp).expect("lex")).expect("parse");
    assert!(
        check_program(&prog).is_err(),
        "borrow_checker must reject returning reference to temporary rvalue"
    );
    assert!(
        crate::consent::check_consent(&prog).is_err(),
        "consent checker must reject returning reference to temporary rvalue"
    );

    let indirect_temp = r#"
cook bad || ~> &d-_-b {uwu}
    fr &d-_-b r ~> &(1 +_+ 2) >_<
    cooked r >_<
{owo}
"#;
    let prog2 =
        crate::parser::parse(crate::lexer::tokenize(indirect_temp).expect("lex")).expect("parse");
    assert!(
        check_program(&prog2).is_err(),
        "borrow_checker must reject returning variable bound to temporary rvalue ref"
    );
    assert!(
        crate::consent::check_consent(&prog2).is_err(),
        "consent checker must reject returning variable bound to temporary rvalue ref"
    );
}

#[test]
fn test_p0_6_side_quest_returning_local_ref_rejected() {
    let trailing_ref = r#"
cook main || {uwu}
    fr t ~> side_quest {uwu}
        fr d-_-b x ~> 42 >_<
        &x >_<
    {owo} >_<
    fr r ~> loot t // >_<
    ngl *r >_<
{owo}
"#;
    let prog_tail =
        crate::parser::parse(crate::lexer::tokenize(trailing_ref).expect("lex")).expect("parse");
    assert!(
        check_program(&prog_tail).is_err(),
        "borrow_checker must reject side_quest returning &local via trailing expr"
    );
    assert!(
        crate::consent::check_consent(&prog_tail).is_err(),
        "consent checker must reject side_quest returning &local via trailing expr"
    );

    let cooked_ref = r#"
cook main || {uwu}
    fr t ~> side_quest {uwu}
        jk d-_-b x ~> 42 >_<
        fr &jk d-_-b r ~> &jk x >_<
        cooked r >_<
    {owo} >_<
    fr r2 ~> loot t // >_<
    ngl *r2 >_<
{owo}
"#;
    let prog_cooked =
        crate::parser::parse(crate::lexer::tokenize(cooked_ref).expect("lex")).expect("parse");
    assert!(
        check_program(&prog_cooked).is_err(),
        "borrow_checker must reject side_quest returning &jk local via cooked"
    );
    assert!(
        crate::consent::check_consent(&prog_cooked).is_err(),
        "consent checker must reject side_quest returning &jk local via cooked"
    );

    let ok_local_deref = r#"
cook main || {uwu}
    fr t ~> side_quest {uwu}
        fr d-_-b x ~> 42 >_<
        fr &d-_-b r ~> &x >_<
        cooked (*r) +_+ 1 >_<
    {owo} >_<
    ngl (loot t //) >_<
{owo}
"#;
    let prog_ok =
        crate::parser::parse(crate::lexer::tokenize(ok_local_deref).expect("lex")).expect("parse");
    assert!(check_program(&prog_ok).is_ok());
    assert!(crate::consent::check_consent(&prog_ok).is_ok());
}

#[test]
fn test_p1_8_destructure_and_hashmap_lit_mutability_and_captures() {
    let immut_destructure = r#"
cook bad || {uwu}
    fr (a, b) ~> (1, 2) >_<
    a ~> 99 >_<
    ngl b >_<
{owo}
"#;
    let prog_destr = crate::parser::parse(crate::lexer::tokenize(immut_destructure).expect("lex"))
        .expect("parse");
    assert!(
        check_program(&prog_destr).is_err(),
        "borrow_checker must reject mutating fr-destructured binding"
    );

    let sq_destructure_ref = r#"
cook bad || {uwu}
    fr d-_-b x ~> 10 >_<
    fr pair ~> (&x, 1) >_<
    fr t ~> side_quest {uwu}
        fr (r, n) ~> pair >_<
        cooked (*r) +_+ n >_<
    {owo} >_<
    ngl (loot t //) >_<
{owo}
"#;
    let prog_sq_destr =
        crate::parser::parse(crate::lexer::tokenize(sq_destructure_ref).expect("lex"))
            .expect("parse");
    assert!(
        check_program(&prog_sq_destr).is_err(),
        "borrow_checker must detect outer reference captured through Stmt::Destructure in side_quest"
    );

    let hashmap_immut_yeet = r#"
cook bad || {uwu}
    fr [d-_-b] arr ~> [1, 2] >_<
    fr m ~> {| {{k}}: yeet arr / 3 // |} >_<
    ngl m >_<
{owo}
"#;
    let prog_map = crate::parser::parse(crate::lexer::tokenize(hashmap_immut_yeet).expect("lex"))
        .expect("parse");
    assert!(
        check_program(&prog_map).is_err(),
        "borrow_checker must check mutability inside Expr::HashMapLit entries"
    );
}
