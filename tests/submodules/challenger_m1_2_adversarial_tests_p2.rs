use super::*;

#[test]
fn test_adv_loop_continue_skips_reinit_rejected() {
    let func = build_fn(
        "adv_loop_continue_skips_reinit",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                        name: "sink".into(),
                        ty: Some(HrType::Array(Box::new(HrType::Int))),
                        value: Expr::Ident {
                            name: "v".into(),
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
                        vec![make_continue()], // continues without reinitializing v!
                        None,
                    ),
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Continue edge without reassignment must be caught on back-edge"
    );
}

#[test]
fn test_adv_loop_continue_with_reinit_accepted() {
    let func = build_fn(
        "adv_loop_continue_with_reinit",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                        name: "sink".into(),
                        ty: Some(HrType::Array(Box::new(HrType::Int))),
                        value: Expr::Ident {
                            name: "v".into(),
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
                            Stmt::Assignment {
                                target: Box::new(Expr::Ident {
                                    name: "v".into(),
                                    span: test_span(),
                                }),
                                value: Expr::ArrayLit {
                                    elements: vec![],
                                    span: test_span(),
                                },
                                span: test_span(),
                            },
                            make_continue(),
                        ],
                        None,
                    ),
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Both fallthrough and continue reassign v before loop head"
    );
}

#[test]
fn test_adv_loop_break_preserves_unmoved_state_accepted() {
    let func = build_fn(
        "adv_loop_break_unmoved",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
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
                body: vec![make_break()],
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Breaking from loop without move leaves variable owned after loop"
    );
}

#[test]
fn test_adv_loop_break_after_move_causes_exit_to_be_moved() {
    let func = build_fn(
        "adv_loop_break_after_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                        name: "sink".into(),
                        ty: Some(HrType::Array(Box::new(HrType::Int))),
                        value: Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    make_break(),
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "v".into(),
                            span: test_span(),
                        }),
                        value: Expr::ArrayLit {
                            elements: vec![],
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Breaking after move causes exit block to receive moved state"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_adv_loop_nested_inner_loop_moves_outer_var_rejected() {
    let func = build_fn(
        "adv_nested_loop_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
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
                body: vec![Stmt::While {
                    condition: Expr::BoolLit {
                        value: true,
                        span: test_span(),
                    },
                    body: vec![
                        Stmt::VarDecl {
                            name: "sink".into(),
                            ty: Some(HrType::Array(Box::new(HrType::Int))),
                            value: Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            },
                            is_mutable: false,
                            span: test_span(),
                        },
                        make_break(),
                    ],
                    span: test_span(),
                }],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Inner loop moving outer variable invalidates outer loop iteration 2"
    );
}

#[test]
fn test_adv_loop_nested_inner_loop_reassigns_accepted() {
    let func = build_fn(
        "adv_nested_loop_reassigns",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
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
                body: vec![Stmt::While {
                    condition: Expr::BoolLit {
                        value: true,
                        span: test_span(),
                    },
                    body: vec![
                        Stmt::VarDecl {
                            name: "sink".into(),
                            ty: Some(HrType::Array(Box::new(HrType::Int))),
                            value: Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            },
                            is_mutable: false,
                            span: test_span(),
                        },
                        Stmt::Assignment {
                            target: Box::new(Expr::Ident {
                                name: "v".into(),
                                span: test_span(),
                            }),
                            value: Expr::ArrayLit {
                                elements: vec![],
                                span: test_span(),
                            },
                            span: test_span(),
                        },
                        make_break(),
                    ],
                    span: test_span(),
                }],
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Nested loop moving and reassigning leaves variable owned"
    );
}

#[test]
fn test_adv_loop_zero_trip_while_does_not_guarantee_reinit() {
    let func = build_fn(
        "adv_zero_trip_while_reinit",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "v".into(),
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
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BoolLit {
                    value: false,
                    span: test_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(Expr::Ident {
                        name: "v".into(),
                        span: test_span(),
                    }),
                    value: Expr::ArrayLit {
                        elements: vec![],
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "While loop that can execute 0 times cannot guarantee reinitialization"
    );
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

// ═════════════════════════════════════════════════════════════════════════════
// SUITE 3: PARTIAL FIELD MOVES VS FULL STRUCT REASSIGNMENTS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_adv_struct_full_move_prevents_subsequent_field_read() {
    let func = build_fn(
        "adv_struct_field_read_after_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "pt2".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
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
fn test_adv_struct_full_move_prevents_subsequent_field_mutation() {
    let func = build_fn(
        "adv_struct_field_mut_after_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "pt2".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 10,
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
        .any(|e| e.message.contains("Use After Move") && e.message.contains("field")));
}

#[test]
fn test_adv_struct_full_move_prevents_subsequent_field_borrow() {
    let func = build_fn(
        "adv_struct_field_borrow_after_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "pt2".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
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
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Use After Move") && e.message.contains("borrow")));
}

#[test]
fn test_adv_struct_full_move_prevents_subsequent_field_borrow_mut() {
    let func = build_fn(
        "adv_struct_field_borrow_mut_after_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "pt2".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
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
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

#[test]
fn test_adv_struct_reassignment_restores_all_field_accesses() {
    let func = build_fn(
        "adv_struct_reassign_restores_all",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: true,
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
            // Reassign entire struct
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                }),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![],
                    span: test_span(),
                },
                span: test_span(),
            },
            // Field read
            Stmt::Print {
                expr: Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            // Field write
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "y".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 100,
                    span: test_span(),
                },
                span: test_span(),
            },
            // Field borrow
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
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Whole struct reassignment must restore field read, write, and borrow"
    );
}

#[test]
fn test_adv_struct_field_mutation_does_not_reinitialize_moved_struct() {
    let func = build_fn(
        "adv_field_mut_no_reinit",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".into(),
                ty: Some(HrType::Named("Point".into())),
                value: Expr::StructLit {
                    name: "Point".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: true,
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
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "pt".into(),
                        span: test_span(),
                    }),
                    field: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 5,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Mutating field of moved struct is illegal and cannot reinitialize"
    );
}

#[test]
fn test_adv_struct_deep_field_access_on_moved_struct_rejected() {
    let func = build_fn(
        "adv_deep_field_access_moved",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "node".into(),
                ty: Some(HrType::Named("Node".into())),
                value: Expr::StructLit {
                    name: "Node".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Named("Node".into())),
                value: Expr::Ident {
                    name: "node".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::FieldAccess {
                    object: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "node".into(),
                            span: test_span(),
                        }),
                        field: "inner".into(),
                        span: test_span(),
                    }),
                    field: "val".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Deep field access node.inner.val on moved struct must be rejected"
    );
}

#[test]
fn test_adv_struct_nested_reassignment_restores_deep_fields() {
    let func = build_fn(
        "adv_deep_field_access_restored",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "node".into(),
                ty: Some(HrType::Named("Node".into())),
                value: Expr::StructLit {
                    name: "Node".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "sink".into(),
                ty: Some(HrType::Named("Node".into())),
                value: Expr::Ident {
                    name: "node".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "node".into(),
                    span: test_span(),
                }),
                value: Expr::StructLit {
                    name: "Node".into(),
                    fields: vec![],
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::FieldAccess {
                    object: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "node".into(),
                            span: test_span(),
                        }),
                        field: "inner".into(),
                        span: test_span(),
                    }),
                    field: "val".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Reassigning root node restores deep field accesses"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// SUITE 4: COPY STAMINA INVARIANTS: Ref vs RefMut
// ═════════════════════════════════════════════════════════════════════════════
