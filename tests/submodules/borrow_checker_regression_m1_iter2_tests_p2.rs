use super::*;

/// 3.3: 3-level reborrow chain: Mutate ancestor *r1 = 50 while descendant r3 is active.
#[test]
fn test_regression_reborrow_chain_mutate_ancestor_rejected() {
    let func = make_test_fn(
        "reborrow_chain_mutate_ancestor",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r3".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r2".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r1".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 50,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r3".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Mutating suspended ancestor r1 while descendant r3 is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Aliasing Violation")
                || e.message.contains("Mutation Error")),
        "Expected Aliasing Violation or Mutation Error, got: {errs:?}"
    );
}

/// 3.4: Sequential resumption after descendant loans expire (Positive Invariant).
/// r1 -> r2 -> r3; *r3 = 30; *r2 = 20; *r1 = 10; -> ACCEPT!
#[test]
fn test_regression_reborrow_chain_sequential_resumption_accepted() {
    let func = make_test_fn(
        "reborrow_sequential_resumption",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r3".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r2".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // r3 finishes here:
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r3".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            // r2 resumes cleanly:
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            // r1 resumes cleanly:
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Sequential reborrow resumption after descendant expiration must be accepted: {:?}",
        res.err()
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// CATEGORY 4: Stack Escape Prevention Across Expression Control Flow
// ═════════════════════════════════════════════════════════════════════════════

/// 4.1: Stack escape via IfExpr (Challenger 1 Test 4.1).
/// x = 42; y = 100; r = if cond { &x } else { &y }; return r; -> REJECT!
#[test]
fn test_regression_escape_via_if_expr_rejected() {
    let func = make_test_fn_with_ret(
        "escape_via_if_expr",
        vec![make_param("cond", HrType::Bool, false)],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "y".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 100,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::IfExpr {
                    condition: Box::new(Expr::Ident {
                        name: "cond".into(),
                        span: test_span(),
                    }),
                    then_body: vec![Stmt::ExprStmt {
                        expr: Expr::Ref {
                            value: Box::new(Expr::Ident {
                                name: "x".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    else_body: vec![Stmt::ExprStmt {
                        expr: Expr::Ref {
                            value: Box::new(Expr::Ident {
                                name: "y".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning local reference through IfExpr must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Dangling Reference")),
        "Expected Dangling Reference, got: {errs:?}"
    );
}

/// 4.2: Stack escape via MatchExpr (Challenger 1 Test 4.2).
/// x = 42; y = 100; r = match flag { 0 => &x, _ => &y }; return r; -> REJECT!
#[test]
fn test_regression_escape_via_match_expr_rejected() {
    let func = make_test_fn_with_ret(
        "escape_via_match_expr",
        vec![make_param("flag", HrType::Int, false)],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "y".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 100,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::MatchExpr {
                    scrutinee: Box::new(Expr::Ident {
                        name: "flag".into(),
                        span: test_span(),
                    }),
                    arms: vec![
                        MatchArm {
                            pattern: Pattern::Literal(Expr::IntLit {
                                value: 0,
                                span: test_span(),
                            }),
                            body: vec![Stmt::ExprStmt {
                                expr: Expr::Ref {
                                    value: Box::new(Expr::Ident {
                                        name: "x".into(),
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                },
                                span: test_span(),
                            }],
                            span: test_span(),
                        },
                        MatchArm {
                            pattern: Pattern::Wildcard,
                            body: vec![Stmt::ExprStmt {
                                expr: Expr::Ref {
                                    value: Box::new(Expr::Ident {
                                        name: "y".into(),
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                },
                                span: test_span(),
                            }],
                            span: test_span(),
                        },
                    ],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning local reference through MatchExpr must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Dangling Reference")),
        "Expected Dangling Reference, got: {errs:?}"
    );
}

/// 4.3: Stack escape via IfExpr with mixed branches: one local, one param.
/// Must reject because one execution path returns dead stack reference!
#[test]
fn test_regression_escape_via_if_expr_mixed_local_and_param_rejected() {
    let func = make_test_fn_with_ret(
        "escape_via_if_mixed",
        vec![
            make_param("cond", HrType::Bool, false),
            make_param("p", HrType::Ref(Box::new(HrType::Int), None), false),
        ],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "local".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::IfExpr {
                    condition: Box::new(Expr::Ident {
                        name: "cond".into(),
                        span: test_span(),
                    }),
                    then_body: vec![Stmt::ExprStmt {
                        expr: Expr::Ref {
                            value: Box::new(Expr::Ident {
                                name: "local".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    else_body: vec![Stmt::ExprStmt {
                        expr: Expr::Ident {
                            name: "p".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning reference that may borrow local must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Dangling Reference")),
        "Expected Dangling Reference, got: {errs:?}"
    );
}

/// 4.4: Stack escape of mutable reference (&jk) across IfExpr.
#[test]
fn test_regression_escape_via_if_expr_mutable_ref_rejected() {
    let func = make_test_fn_with_ret(
        "escape_mut_via_if_expr",
        vec![make_param("cond", HrType::Bool, false)],
        HrType::RefMut(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "y".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 100,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::IfExpr {
                    condition: Box::new(Expr::Ident {
                        name: "cond".into(),
                        span: test_span(),
                    }),
                    then_body: vec![Stmt::ExprStmt {
                        expr: Expr::RefMut {
                            value: Box::new(Expr::Ident {
                                name: "x".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    else_body: vec![Stmt::ExprStmt {
                        expr: Expr::RefMut {
                            value: Box::new(Expr::Ident {
                                name: "y".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning local mutable reference through IfExpr must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Dangling Reference")),
        "Expected Dangling Reference, got: {errs:?}"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// CATEGORY 5: Chained Reborrows of Reference Parameters Permitted on Return
// ═════════════════════════════════════════════════════════════════════════════

/// 5.1: 2-level chained reborrow of reference parameter returned (Reviewer 2 Finding 2).
/// fn foo(p: &int) -> &int { r1 = &*p; r2 = &*r1; return r2; } -> ACCEPT!
#[test]
fn test_regression_chained_reborrow_2_levels_param_return_accepted() {
    let func = make_test_fn_with_ret(
        "chained_param_return_2_levels",
        vec![make_param(
            "p",
            HrType::Ref(Box::new(HrType::Int), None),
            false,
        )],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "p".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Returning chained reborrow of reference parameter must be accepted: {:?}",
        res.err()
    );
}

/// 5.2: 3-level chained reborrow of reference parameter returned.
/// fn foo(p: &int) -> &int { r1 = &*p; r2 = &*r1; r3 = &*r2; return r3; } -> ACCEPT!
#[test]
fn test_regression_chained_reborrow_3_levels_param_return_accepted() {
    let func = make_test_fn_with_ret(
        "chained_param_return_3_levels",
        vec![make_param(
            "p",
            HrType::Ref(Box::new(HrType::Int), None),
            false,
        )],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "p".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r3".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r2".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r3".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Returning 3-level chained reborrow of reference parameter must be accepted: {:?}",
        res.err()
    );
}

/// 5.3: Chained reborrow of struct field on reference parameter returned.
/// fn get_x(p: &Point) -> &int { r1 = &p.x; r2 = &*r1; return r2; } -> ACCEPT!
#[test]
fn test_regression_chained_reborrow_param_field_return_accepted() {
    let func = make_test_fn_with_ret(
        "chained_param_field_return",
        vec![make_param(
            "p",
            HrType::Ref(Box::new(HrType::Named("Point".into())), None),
            false,
        )],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "p".into(),
                            span: test_span(),
                        }),
                        field: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Returning chained reborrow of parameter field must be accepted: {:?}",
        res.err()
    );
}

/// 5.4: Contrast test: Chained reborrow from local variable must be rejected.
/// fn bad() -> &int { local = Point { x: 10 }; r1 = &local.x; r2 = &*r1; return r2; } -> REJECT!
#[test]
fn test_regression_chained_reborrow_from_local_rejected() {
    let func = make_test_fn_with_ret(
        "chained_local_reborrow_return",
        vec![],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "local".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "local".into(),
                            span: test_span(),
                        }),
                        field: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Chained reborrow of local variable on return must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Dangling Reference")),
        "Expected Dangling Reference, got: {errs:?}"
    );
}

/// 5.5: Chained reborrow across IfExpr selecting between two reference parameters.
/// fn choose(cond: bool, p1: &int, p2: &int) -> &int { r1 = if cond { p1 } else { p2 }; r2 = &*r1; return r2; } -> ACCEPT!
#[test]
fn test_regression_chained_reborrow_if_expr_two_params_accepted() {
    let func = make_test_fn_with_ret(
        "choose_param_return",
        vec![
            make_param("cond", HrType::Bool, false),
            make_param("p1", HrType::Ref(Box::new(HrType::Int), None), false),
            make_param("p2", HrType::Ref(Box::new(HrType::Int), None), false),
        ],
        HrType::Ref(Box::new(HrType::Int), None),
        vec![
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::IfExpr {
                    condition: Box::new(Expr::Ident {
                        name: "cond".into(),
                        span: test_span(),
                    }),
                    then_body: vec![Stmt::ExprStmt {
                        expr: Expr::Ident {
                            name: "p1".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    else_body: vec![Stmt::ExprStmt {
                        expr: Expr::Ident {
                            name: "p2".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    }],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r1".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Returning chained reborrow from valid parameter choice must be accepted: {:?}",
        res.err()
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// CATEGORY 6: Dual-Layer End-to-End Parsed HR-Lang Source Text Integration Tests
// ═════════════════════════════════════════════════════════════════════════════
