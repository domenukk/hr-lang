use super::*;

#[test]
fn test_tier2_feat2_empty_struct_move_and_use_fails() {
    let func = build_test_fn(
        "empty_struct_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "u1".into(),
                ty: Some(HrType::Named("Unit".into())),
                value: Expr::StructLit {
                    name: "Unit".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "u2".into(),
                ty: Some(HrType::Named("Unit".into())),
                value: Expr::Ident {
                    name: "u1".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "u1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_tier2_feat2_single_field_struct_borrow() {
    let func = build_test_fn(
        "single_field_struct",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "w".into(),
                ty: Some(HrType::Named("Wrapper".into())),
                value: Expr::IntLit {
                    value: 1,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "w".into(),
                            span: test_span(),
                        }),
                        field: "val".into(),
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
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat2_many_fields_disjoint_combinations() {
    let fields = ["f0", "f1", "f2", "f3", "f4", "f5", "f6", "f7"];
    for i in 0..fields.len() {
        for j in 0..fields.len() {
            let p1 = Place::from_field("obj", fields[i]);
            let p2 = Place::from_field("obj", fields[j]);
            if i == j {
                assert!(p1.conflicts_with(&p2), "Same field must conflict");
            } else {
                assert!(!p1.conflicts_with(&p2), "Distinct fields must not conflict");
            }
        }
    }
}

// ── Tier 2 Feature 3: Loop-Carried Loans Over Nested Loops ──────────────────

#[test]
fn test_tier2_feat3_nested_loop_inner_loan_isolated() {
    let func = build_test_fn(
        "nested_loop_inner_loan",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "val".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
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
                    Stmt::While {
                        condition: Expr::BoolLit {
                            value: true,
                            span: test_span(),
                        },
                        body: vec![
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
                            Stmt::Print {
                                expr: Expr::Ident {
                                    name: "r".into(),
                                    span: test_span(),
                                },
                                span: test_span(),
                            },
                            make_break(),
                        ],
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
fn test_tier2_feat3_nested_loop_outer_loan_read_inside_inner() {
    let func = build_test_fn(
        "nested_loop_outer_loan",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "val".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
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
                        name: "val".into(),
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
                    Stmt::While {
                        condition: Expr::BoolLit {
                            value: true,
                            span: test_span(),
                        },
                        body: vec![
                            Stmt::Print {
                                expr: Expr::Ident {
                                    name: "r".into(),
                                    span: test_span(),
                                },
                                span: test_span(),
                            },
                            make_break(),
                        ],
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
fn test_tier2_feat3_nested_loop_outer_mutation_while_inner_reads_fails() {
    let func = build_test_fn(
        "nested_loop_conflict",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "val".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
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
                        name: "r".into(),
                        ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                        value: Expr::Ref {
                            value: Box::new(Expr::Ident {
                                name: "val".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "val".into(),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 20,
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r".into(),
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

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")));
}

#[test]
fn test_tier2_feat3_deep_break_terminates_nested_loans() {
    let func = build_test_fn(
        "nested_break_clean",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 5,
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
                        name: "r".into(),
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
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    make_break(),
                ],
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat3_loop_head_back_edge_tracking() {
    let func = build_test_fn(
        "loop_head_back_edge",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "counter".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BinaryOp {
                    left: Box::new(Expr::Ident {
                        name: "counter".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Lt,
                    right: Box::new(Expr::IntLit {
                        value: 10,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "counter".into(),
                        span: test_span(),
                    }),
                    value: Expr::BinaryOp {
                        left: Box::new(Expr::Ident {
                            name: "counter".into(),
                            span: test_span(),
                        }),
                        op: BinOp::Add,
                        right: Box::new(Expr::IntLit {
                            value: 1,
                            span: test_span(),
                        }),
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                span: test_span(),
            },
        ],
    );

    let cfg = ControlFlowGraph::build(&func);
    assert!(cfg.blocks.len() >= 3);
}

// ── Tier 2 Feature 4: Returning References Through Multiple Hops ────────────

#[test]
fn test_tier2_feat4_return_ref_param_through_intermediate_var() {
    let func = build_test_fn(
        "ret_ref_intermediate",
        vec![make_param(
            "param_ref",
            HrType::Ref(Box::new(HrType::Int), None),
            false,
        )],
        vec![
            Stmt::VarDecl {
                name: "alias".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "param_ref".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_return(Some(Expr::Ident {
                name: "alias".into(),
                span: test_span(),
            })),
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat4_return_conditional_ref_params() {
    let func = build_test_fn(
        "ret_conditional_refs",
        vec![
            make_param("r1", HrType::Ref(Box::new(HrType::Int), None), false),
            make_param("r2", HrType::Ref(Box::new(HrType::Int), None), false),
        ],
        vec![make_if(
            Expr::BoolLit {
                value: true,
                span: test_span(),
            },
            vec![make_return(Some(Expr::Ident {
                name: "r1".into(),
                span: test_span(),
            }))],
            Some(vec![make_return(Some(Expr::Ident {
                name: "r2".into(),
                span: test_span(),
            }))]),
        )],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat4_return_local_through_intermediate_var_fails() {
    let func = build_test_fn(
        "ret_local_via_intermediate",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "local".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 77,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Block {
                stmts: vec![
                    Stmt::VarDecl {
                        name: "r".into(),
                        ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                        value: Expr::Ref {
                            value: Box::new(Expr::Ident {
                                name: "local".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    make_return(Some(Expr::Ref {
                        value: Box::new(Expr::Ident {
                            name: "local".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    })),
                ],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
fn test_tier2_feat4_return_field_of_local_ref_fails() {
    let func = build_test_fn(
        "ret_field_of_local",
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
            make_return(Some(Expr::Ref {
                value: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                span: test_span(),
            })),
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
fn test_tier2_feat4_return_field_of_ref_param_succeeds() {
    let func = build_test_fn(
        "ret_field_of_ref_param",
        vec![make_param(
            "param_ref",
            HrType::Ref(Box::new(HrType::Named("Point".into())), None),
            false,
        )],
        vec![make_return(Some(Expr::Ref {
            value: Box::new(Expr::FieldAccess {
                object: Box::new(Expr::Ident {
                    name: "param_ref".into(),
                    span: test_span(),
                }),
                field: "x".into(),
                span: test_span(),
            }),
            span: test_span(),
        }))],
    );

    assert!(check_function(&func).is_ok());
}

// ── Tier 2 Feature 5: Use-After-Move Across Conditional Branches & Back-edges

#[test]
fn test_tier2_feat5_move_in_then_branch_detected_at_join() {
    let func = build_test_fn(
        "move_in_then",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                vec![Stmt::VarDecl {
                    name: "sink".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }],
                None,
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Variable moved in then branch must be rejected at join point"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_tier2_feat5_move_in_else_branch_detected_at_join() {
    let func = build_test_fn(
        "move_in_else",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_if(
                Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                vec![],
                Some(vec![Stmt::VarDecl {
                    name: "sink".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Variable moved in else branch must be rejected at join point"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_tier2_feat5_reassign_in_both_branches_allows_use_at_join() {
    let func = build_test_fn(
        "reassign_both_branches",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "s".into(),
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
                vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                Some(vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat5_reassign_in_only_one_branch_fails_at_join() {
    let func = build_test_fn(
        "reassign_one_branch_fails",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "s".into(),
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
                vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                Some(vec![]),
            ),
            Stmt::Print {
                expr: Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_tier2_feat5_move_in_loop_back_edge_rejected() {
    let func = build_test_fn(
        "move_in_loop_back_edge",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                body: vec![Stmt::VarDecl {
                    name: "sink".into(),
                    ty: Some(HrType::Array(Box::new(HrType::Int))),
                    value: Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    },
                    is_mutable: false,
                    span: test_span(),
                }],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

// ── Tier 2 Feature 6: Reborrowing Edge Cases ────────────────────────────────
