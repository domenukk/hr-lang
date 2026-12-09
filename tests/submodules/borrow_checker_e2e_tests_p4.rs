use super::*;

#[test]
fn test_tier2_feat6_reborrow_multiple_levels() {
    let func = build_test_fn(
        "reborrow_three_levels",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "base".into(),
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
                        name: "base".into(),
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
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r3".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat6_reborrow_inside_conditional_branch() {
    let func = build_test_fn(
        "reborrow_branch",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "val".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "val".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                vec![
                    Stmt::VarDecl {
                        name: "r_sub".into(),
                        ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                        value: Expr::Ref {
                            value: Box::new(Expr::Deref {
                                value: Box::new(Expr::Ident {
                                    name: "r".into(),
                                    span: test_span(),
                                }),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r_sub".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                None,
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat6_reborrow_in_loop_expires_per_iteration() {
    let func = build_test_fn(
        "reborrow_loop_per_iter",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "state".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_parent".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "state".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "r_child".into(),
                        ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                        value: Expr::Ref {
                            value: Box::new(Expr::Deref {
                                value: Box::new(Expr::Ident {
                                    name: "r_parent".into(),
                                    span: test_span(),
                                }),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r_child".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    make_break(),
                ],
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r_parent".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat6_reborrow_parent_use_before_child_expires_conflict() {
    let func = build_test_fn(
        "reborrow_concurrent_parent_borrow",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "val".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_parent".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "val".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_child".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r_parent".into(),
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
                name: "r_conflict".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r_parent".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r_child".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r_conflict".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Aliasing Violation")));
}

#[test]
fn test_tier2_feat6_reborrow_struct_field_target() {
    let func = build_test_fn(
        "reborrow_struct_field",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_pt".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Point".into())),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_x".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "r_pt".into(),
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
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r_x".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

// ═════════════════════════════════════════════════════════════════════════════
// TIER 3: CROSS-FEATURE COMBINATIONS (Pairwise Coverage)
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_tier3_reborrow_across_disjoint_struct_fields() {
    let func = build_test_fn(
        "reborrow_disjoint_fields",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_pt".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Point".into())),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rx".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "r_pt".into(),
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
                name: "ry".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "r_pt".into(),
                            span: test_span(),
                        }),
                        field: "y".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "ry".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier3_borrow_checking_combined_with_ast_optimizer() {
    let mut prog = build_test_program(build_test_fn(
        "opt_and_borrow",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "a".into(),
                ty: Some(HrType::Int),
                value: Expr::BinaryOp {
                    left: Box::new(Expr::IntLit {
                        value: 10,
                        span: test_span(),
                    }),
                    op: BinOp::Add,
                    right: Box::new(Expr::IntLit {
                        value: 20,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "a".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    ));

    optimizer::optimize(&mut prog);
    assert!(check_program(&prog).is_ok());
}

#[test]
fn test_tier3_dead_loop_elimination_preserves_valid_loans() {
    let mut prog = build_test_program(build_test_fn(
        "dead_loop_and_loan",
        vec![],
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
            Stmt::While {
                condition: Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    value: Expr::IntLit {
                        value: 0,
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "x".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    ));

    optimizer::optimize(&mut prog);
    assert!(check_program(&prog).is_ok());
}

#[test]
fn test_tier3_disjoint_field_borrows_in_loop_with_reassignments() {
    let func = build_test_fn(
        "disjoint_loop_reassign",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: true,
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "rx".into(),
                        ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                        value: Expr::RefMut {
                            value: Box::new(Expr::FieldAccess {
                                object: Box::new(Expr::Ident {
                                    name: "pt".into(),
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
                        name: "ry".into(),
                        ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                        value: Expr::RefMut {
                            value: Box::new(Expr::FieldAccess {
                                object: Box::new(Expr::Ident {
                                    name: "pt".into(),
                                    span: test_span(),
                                }),
                                field: "y".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "rx".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "ry".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    make_break(),
                ],
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier3_struct_moves_combined_with_field_borrows() {
    let func = build_test_fn(
        "move_and_field_borrow",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rx".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".into(),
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
                name: "sink".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Moving struct while field is borrowed must fail"
    );
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Move Error") || e.message.contains("borrowed")));
}
