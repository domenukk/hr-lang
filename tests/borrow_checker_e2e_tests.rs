//! E2E Test Suite: Rust-Grade NLL Borrow Checker, Place Projections & Static Alias Analysis
//!
//! Covers PROJECT.md Features 1–7 across Tiers 1, 2, and 3:
//! - Tier 1: Isolated Happy-Path Feature Coverage (>=5 tests per feature)
//! - Tier 2: Boundary & Corner Cases (>=5 tests per feature)
//! - Tier 3: Cross-Feature Combinations (Pairwise interaction coverage)

use hr_lang::{
    ast::{types::HrType, BinOp, Expr, FunctionDecl, Item, Param, Program, Stmt},
    borrow_checker::{
        cfg::{ControlFlowGraph, Place, PointId, Projection},
        check_function, check_program,
        loan::{LivenessAnalysis, Loan, LoanTable},
    },
    lexer::{token::TokenKind, tokenize},
    optimizer,
    span::Span,
    types::has_plot_armor,
};

pub(crate) fn test_span() -> Span {
    Span::new(1, 1, 0, 0)
}

pub(crate) fn make_param(name: &str, ty: HrType, is_mutable: bool) -> Param {
    Param {
        name: name.to_string(),
        ty,
        is_mutable,
        default_value: None,
        span: test_span(),
    }
}

pub(crate) fn make_if(condition: Expr, then_body: Vec<Stmt>, else_body: Option<Vec<Stmt>>) -> Stmt {
    Stmt::If {
        condition,
        then_body,
        else_if_clauses: vec![],
        else_body,
        span: test_span(),
    }
}

pub(crate) fn make_return(value: Option<Expr>) -> Stmt {
    Stmt::Return {
        value,
        span: test_span(),
    }
}

pub(crate) fn make_break() -> Stmt {
    Stmt::Break {
        value: None,
        span: test_span(),
    }
}

pub(crate) fn build_test_fn(name: &str, params: Vec<Param>, body: Vec<Stmt>) -> FunctionDecl {
    FunctionDecl {
        name: name.to_string(),
        params,
        return_type: None,
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: test_span(),
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
    }
}

pub(crate) fn build_test_program(func: FunctionDecl) -> Program {
    Program {
        items: vec![Item::Function(func)],
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// TIER 1: FEATURE COVERAGE (>=5 tests per feature)
// ═════════════════════════════════════════════════════════════════════════════

// ── Feature 1: Strongly Typed Place & Projections ───────────────────────────

#[test]
pub(crate) fn test_tier1_feat1_place_root_creation() {
    let place = Place::from_var("target_val");
    assert_eq!(place.root_name(), "target_val");
    assert!(place.is_root());
    assert_eq!(format!("{place}"), "target_val");
}

#[test]
pub(crate) fn test_tier1_feat1_place_field_projection() {
    let place = Place::from_field("point", "x");
    assert_eq!(place.root_name(), "point");
    assert!(!place.is_root());
    assert_eq!(place.projections, vec![Projection::Field("x".to_string())]);
    assert_eq!(format!("{place}"), "point.x");
}

#[test]
pub(crate) fn test_tier1_feat1_place_deref_projection() {
    let place = Place::from_var("ref_ptr").project_deref();
    assert_eq!(place.root_name(), "ref_ptr");
    assert_eq!(place.projections, vec![Projection::Deref]);
    assert_eq!(format!("{place}"), "ref_ptr.*");
}

#[test]
pub(crate) fn test_tier1_feat1_place_chained_projection() {
    let place = Place::from_var("node")
        .project_field("next")
        .project_deref()
        .project_field("val");
    assert_eq!(place.root_name(), "node");
    assert_eq!(
        place.projections,
        vec![
            Projection::Field("next".to_string()),
            Projection::Deref,
            Projection::Field("val".to_string()),
        ]
    );
    assert_eq!(format!("{place}"), "node.next.*.val");
}

#[test]
pub(crate) fn test_tier1_feat1_place_conflict_reflexive_and_prefix() {
    let p_root = Place::from_var("record");
    let p_field = Place::from_field("record", "id");
    let p_other = Place::from_var("other");

    // Identical places conflict
    assert!(p_root.conflicts_with(&p_root));
    assert!(p_field.conflicts_with(&p_field));

    // Root conflicts with its own field projection
    assert!(p_root.conflicts_with(&p_field));
    assert!(p_field.conflicts_with(&p_root));

    // Completely different roots never conflict
    assert!(!p_root.conflicts_with(&p_other));
    assert!(!p_field.conflicts_with(&p_other));
}

// ── Feature 2: Disjoint Field Borrowing ──────────────────────────────────────

#[test]
pub(crate) fn test_tier1_feat2_disjoint_field_borrows_concurrent_mutable() {
    // pt.x and pt.y can be mutably borrowed simultaneously!
    let func = build_test_fn(
        "disjoint_mut",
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
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Disjoint struct field mutable borrows must be accepted"
    );
}

#[test]
pub(crate) fn test_tier1_feat2_disjoint_field_borrows_immutable() {
    let func = build_test_fn(
        "disjoint_immut",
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
                name: "ry".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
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
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
pub(crate) fn test_tier1_feat2_disjoint_field_borrows_mixed_dry_and_wet() {
    let func = build_test_fn(
        "disjoint_mixed",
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
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
pub(crate) fn test_tier1_feat2_overlapping_whole_struct_and_field_borrow_rejected() {
    let func = build_test_fn(
        "overlapping_whole_struct",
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
                name: "all".into(),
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
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "all".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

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
pub(crate) fn test_tier1_feat2_double_mutable_borrow_on_same_field_rejected() {
    let func = build_test_fn(
        "double_field_mut",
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
                name: "r1".into(),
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
                name: "r2".into(),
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

// ── Feature 3: Loop Back-Edge Loan Liveness ─────────────────────────────────

#[test]
pub(crate) fn test_tier1_feat3_loan_within_loop_iteration_reusable() {
    let func = build_test_fn(
        "loop_loan_renew",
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
                name: "i".into(),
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
                        name: "i".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Lt,
                    right: Box::new(Expr::IntLit {
                        value: 5,
                        span: test_span(),
                    }),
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
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "i".into(),
                            span: test_span(),
                        }),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "i".into(),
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
                    },
                ],
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Loop-scoped loans must not trigger false positive across back-edges"
    );
}

#[test]
pub(crate) fn test_tier1_feat3_loop_invariant_read_loan_persists() {
    let func = build_test_fn(
        "loop_invariant_read",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "data".into(),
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
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "data".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "c".into(),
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
                        name: "c".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Lt,
                    right: Box::new(Expr::IntLit {
                        value: 3,
                        span: test_span(),
                    }),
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
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "c".into(),
                            span: test_span(),
                        }),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "c".into(),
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
                    },
                ],
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

#[test]
pub(crate) fn test_tier1_feat3_loop_back_edge_mutation_conflict_detected() {
    let func = build_test_fn(
        "loop_mutation_conflict",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "data".into(),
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
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "data".into(),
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
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "data".into(),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 200,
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
    assert!(
        res.is_err(),
        "Mutating borrowed variable inside loop must be caught"
    );
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")));
}

#[test]
pub(crate) fn test_tier1_feat3_loop_cfg_liveness_fixed_point() {
    let func = build_test_fn(
        "loop_liveness_fixed_point",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 1,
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
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "x".into(),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 2,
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
                    name: "x".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let cfg = ControlFlowGraph::build(&func);
    let liveness = LivenessAnalysis::compute(&cfg);
    assert!(liveness.var_live_points.contains_key("x"));
}

#[test]
pub(crate) fn test_tier1_feat3_break_terminates_loop_loan_cleanly() {
    let func = build_test_fn(
        "break_terminates_loan",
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
                    name: "val".into(),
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
                    name: "val".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    assert!(check_function(&func).is_ok());
}

// ── Feature 4: Dangling Local Reference Rejection ───────────────────────────

#[test]
pub(crate) fn test_tier1_feat4_return_local_ref_rejected() {
    let func = build_test_fn(
        "ret_local_ref",
        vec![],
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
            make_return(Some(Expr::Ref {
                value: Box::new(Expr::Ident {
                    name: "local".into(),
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
pub(crate) fn test_tier1_feat4_return_local_ref_mut_rejected() {
    let func = build_test_fn(
        "ret_local_ref_mut",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "local".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            make_return(Some(Expr::RefMut {
                value: Box::new(Expr::Ident {
                    name: "local".into(),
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
pub(crate) fn test_tier1_feat4_return_ref_var_borrowing_local_rejected() {
    let func = build_test_fn(
        "ret_ref_var_local",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "local".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 123,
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
                        name: "local".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            make_return(Some(Expr::Ident {
                name: "r".into(),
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
pub(crate) fn test_tier1_feat4_return_by_value_param_ref_rejected() {
    let func = build_test_fn(
        "ret_by_value_param_ref",
        vec![make_param("param_val", HrType::Int, false)],
        vec![make_return(Some(Expr::Ref {
            value: Box::new(Expr::Ident {
                name: "param_val".into(),
                span: test_span(),
            }),
            span: test_span(),
        }))],
    );

    let res = check_function(&func);
    assert!(res.is_err());
    let errs = res.unwrap_err();
    assert!(errs
        .iter()
        .any(|e| e.message.contains("Dangling Reference")));
}

#[test]
pub(crate) fn test_tier1_feat4_return_ref_param_succeeds() {
    let func = build_test_fn(
        "ret_ref_param_ok",
        vec![make_param(
            "param_ref",
            HrType::Ref(Box::new(HrType::Int), None),
            false,
        )],
        vec![make_return(Some(Expr::Ident {
            name: "param_ref".into(),
            span: test_span(),
        }))],
    );

    assert!(
        check_function(&func).is_ok(),
        "Returning reference parameter must succeed"
    );
}

// ── Feature 5: Use-After-Move & Re-initialization ────────────────────────────

#[test]
pub(crate) fn test_tier1_feat5_move_non_copy_rejected_on_subsequent_use() {
    let func = build_test_fn(
        "use_after_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "arr1".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::ArrayLit {
                    elements: vec![],
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "arr2".into(),
                ty: Some(HrType::Array(Box::new(HrType::Int))),
                value: Expr::Ident {
                    name: "arr1".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "arr1".into(),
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

#[path = "submodules/borrow_checker_e2e_tests_p2.rs"]
mod borrow_checker_e2e_tests_p2;
#[path = "submodules/borrow_checker_e2e_tests_p3.rs"]
mod borrow_checker_e2e_tests_p3;
#[path = "submodules/borrow_checker_e2e_tests_p4.rs"]
mod borrow_checker_e2e_tests_p4;
