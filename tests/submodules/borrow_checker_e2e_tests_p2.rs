use super::*;

#[test]
fn test_tier1_feat5_reassignment_after_move_reinitializes() {
    let func = build_test_fn(
        "reassign_restores_ownership",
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
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                }),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(
        check_function(&func).is_ok(),
        "Re-assigning moved variable must restore ownership"
    );
}

#[test]
fn test_tier1_feat5_copy_types_stamina_not_moved() {
    let func = build_test_fn(
        "stamina_no_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "a".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "b".into(),
                ty: Some(HrType::Int),
                value: Expr::Ident {
                    name: "a".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "a".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "b".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier1_feat5_borrow_of_moved_variable_rejected() {
    let func = build_test_fn(
        "borrow_moved_var",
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
            Stmt::VarDecl {
                name: "v2".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "v".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::Ref(
                    Box::new(HrType::Array(Box::new(HrType::Int))),
                    None,
                )),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "v".into(),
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
fn test_tier1_feat5_field_mutation_of_moved_variable_rejected() {
    let func = build_test_fn(
        "field_mut_moved_var",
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
    assert!(errs.iter().any(|e| e.message.contains("Use After Move")));
}

// ── Feature 6: Reborrowing & Parent Loan Suspension ─────────────────────────

#[test]
fn test_tier1_feat6_reborrow_immutable_from_mutable() {
    let func = build_test_fn(
        "reborrow_immut_from_mut",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 50,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rmut".into(),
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
                name: "rchild".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "rmut".into(),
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
                    name: "rchild".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier1_feat6_reborrow_mutable_from_mutable() {
    let func = build_test_fn(
        "reborrow_mut_from_mut",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 50,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rmut".into(),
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
                name: "rchild".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "rmut".into(),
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
                    name: "rchild".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier1_feat6_parent_active_after_child_expires() {
    let func = build_test_fn(
        "parent_resumes_after_child",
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
                name: "rmut".into(),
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
                name: "rchild".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "rmut".into(),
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
                    name: "rchild".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rmut".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier1_feat6_original_mutation_forbidden_while_reborrow_active() {
    let func = build_test_fn(
        "original_mut_forbidden",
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
                name: "rmut".into(),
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
                name: "rchild".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "rmut".into(),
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
                    name: "rchild".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            // Direct mutation of x while rmut is still used downstream:
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 99,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rmut".into(),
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
        .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")));
}

#[test]
fn test_tier1_feat6_loan_table_active_points_check() {
    let mut loan_table = LoanTable::new();
    let place = Place::from_var("my_var");
    let mut active = hr_lang::borrow_checker::loan::BitSet::new(10);
    active.set(3);
    active.set(4);

    let loan = Loan {
        id: 1,
        origin_place: place.clone(),
        is_mutable: true,
        span: test_span(),
        active_points: active,
        assigned_to_var: Some("r".into()),
        parent_loan: None,
    };
    loan_table.register_loan(loan);

    assert_eq!(loan_table.active_loans_at_point(PointId(3)).len(), 1);
    assert_eq!(loan_table.active_loans_at_point(PointId(5)).len(), 0);
    assert_eq!(loan_table.loans_for_var("my_var").len(), 1);
    assert_eq!(loan_table.loans_for_var("other").len(), 0);
}

// ── Feature 7: Lexer & Type System Support ──────────────────────────────────

#[test]
fn test_tier1_feat7_tokenize_ref() {
    let toks = tokenize("&x").expect("Lexer failed on &x");
    let kinds: Vec<TokenKind> = toks.into_iter().map(|t| t.kind).collect();
    assert!(kinds.contains(&TokenKind::Ref));
}

#[test]
fn test_tier1_feat7_tokenize_ref_mut() {
    let toks = tokenize("&jk x").expect("Lexer failed on &jk x");
    let kinds: Vec<TokenKind> = toks.into_iter().map(|t| t.kind).collect();
    assert!(kinds.contains(&TokenKind::RefMut));
}

#[test]
fn test_tier1_feat7_has_stamina_primitives() {
    assert!(has_plot_armor(&HrType::Int));
    assert!(has_plot_armor(&HrType::Float));
    assert!(has_plot_armor(&HrType::Bool));
    assert!(has_plot_armor(&HrType::Char));
}

#[test]
fn test_tier1_feat7_has_stamina_collections_no_stamina() {
    assert!(!has_plot_armor(&HrType::Str));
    assert!(!has_plot_armor(&HrType::Array(Box::new(HrType::Int))));
    assert!(has_plot_armor(&HrType::Tuple(vec![
        HrType::Int,
        HrType::Int
    ])));
    assert!(!has_plot_armor(&HrType::Tuple(vec![
        HrType::Int,
        HrType::Str
    ])));
    assert!(!has_plot_armor(&HrType::Named("Point".into())));
}

#[test]
fn test_tier1_feat7_check_program_entry() {
    let prog = build_test_program(build_test_fn(
        "empty_main",
        vec![],
        vec![Stmt::VarDecl {
            name: "x".into(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 42,
                span: test_span(),
            },
            is_mutable: false,
            span: test_span(),
        }],
    ));
    assert!(check_program(&prog).is_ok());
}

// ═════════════════════════════════════════════════════════════════════════════
// TIER 2: BOUNDARY & CORNER CASES (>=5 tests per feature)
// ═════════════════════════════════════════════════════════════════════════════

// ── Tier 2 Feature 1: Deep Nested Projections (a.b.c.d) ─────────────────────

#[test]
fn test_tier2_feat1_four_level_projection_prefix_conflict() {
    let p_deep = Place::from_var("root")
        .project_field("a")
        .project_field("b")
        .project_field("c")
        .project_field("d");
    let p_prefix = Place::from_var("root")
        .project_field("a")
        .project_field("b");

    assert!(p_deep.conflicts_with(&p_prefix));
    assert!(p_prefix.conflicts_with(&p_deep));
}

#[test]
fn test_tier2_feat1_four_level_projection_leaf_disjoint() {
    let p_leaf1 = Place::from_var("root")
        .project_field("a")
        .project_field("b")
        .project_field("c")
        .project_field("d1");
    let p_leaf2 = Place::from_var("root")
        .project_field("a")
        .project_field("b")
        .project_field("c")
        .project_field("d2");

    assert!(!p_leaf1.conflicts_with(&p_leaf2));
    assert!(!p_leaf2.conflicts_with(&p_leaf1));
}

#[test]
fn test_tier2_feat1_deep_projection_with_deref_chain() {
    let p_complex = Place::from_var("root")
        .project_field("ptr")
        .project_deref()
        .project_field("inner")
        .project_deref();
    assert_eq!(format!("{p_complex}"), "root.ptr.*.inner.*");
}

#[test]
fn test_tier2_feat1_deep_projection_concurrent_borrows() {
    let func = build_test_fn(
        "deep_concurrent_borrows",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "root".into(),
                ty: Some(HrType::Named("Root".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "root".into(),
                                span: test_span(),
                            }),
                            field: "a".into(),
                            span: test_span(),
                        }),
                        field: "d1".into(),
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
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "root".into(),
                                span: test_span(),
                            }),
                            field: "a".into(),
                            span: test_span(),
                        }),
                        field: "d2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r2".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
fn test_tier2_feat1_deep_projection_conflict_at_mid_node() {
    let func = build_test_fn(
        "deep_mid_node_conflict",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "root".into(),
                ty: Some(HrType::Named("Root".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_leaf".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "root".into(),
                                span: test_span(),
                            }),
                            field: "a".into(),
                            span: test_span(),
                        }),
                        field: "d1".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r_mid".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Named("Mid".into())), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "root".into(),
                            span: test_span(),
                        }),
                        field: "a".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r_leaf".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r_mid".into(),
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

// ── Tier 2 Feature 2: Empty/Unit Structs & Field Boundaries ─────────────────

#[test]
fn test_tier2_feat2_empty_struct_borrow() {
    let func = build_test_fn(
        "empty_struct_borrow",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "unit".into(),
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
                name: "r".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Named("Unit".into())), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "unit".into(),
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
fn test_tier2_feat2_empty_struct_double_mutable_borrow_fails() {
    let func = build_test_fn(
        "empty_struct_double_mut",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "unit".into(),
                ty: Some(HrType::Named("Unit".into())),
                value: Expr::StructLit {
                    name: "Unit".into(),
                    fields: vec![],
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Named("Unit".into())), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "unit".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Named("Unit".into())), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "unit".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r2".into(),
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
