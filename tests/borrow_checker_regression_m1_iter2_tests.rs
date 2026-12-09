//! Comprehensive Regression Test Battery: Borrow Checker Soundness & Adversarial Counterexamples
//!
//! Milestone 1 Iteration 2 Explorer 3 Deliverable
//!
//! Integrates all 6 Challenger 1 counterexamples, Auditor reborrow root mutation findings,
//! Reviewer 1 & 2 findings, and Reviewer 2 chained parameter reborrow return requirements.
//!
//! Categories covered:
//! 1. Root Struct Mutation & Aliasing Invariants During Active Reborrows
//! 2. Root Struct Move During Active Child Reborrows
//! 3. Transitive Ancestor Suspension in Multi-Level Reborrows
//! 4. Stack Escape Prevention Across Expression Control Flow (IfExpr, MatchExpr)
//! 5. Chained Reborrows of Reference Parameters Permitted on Return
//! 6. Dual-Layer End-to-End Parsed HR-Lang Source Text Integration Tests

use hr_lang::{
    ast::{types::HrType, Expr, FunctionDecl, MatchArm, Param, Pattern, Program, Stmt},
    borrow_checker::{check_function, check_program},
    lexer, parser,
    span::Span,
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

pub(crate) fn make_test_fn(name: &str, params: Vec<Param>, body: Vec<Stmt>) -> FunctionDecl {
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

pub(crate) fn make_test_fn_with_ret(
    name: &str,
    params: Vec<Param>,
    ret_ty: HrType,
    body: Vec<Stmt>,
) -> FunctionDecl {
    FunctionDecl {
        name: name.to_string(),
        params,
        return_type: Some(ret_ty),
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

pub(crate) fn parse_program(code: &str) -> Program {
    let tokens = lexer::tokenize(code).expect("Tokenization failed");
    parser::parse(tokens).expect("Parsing failed")
}

// ═════════════════════════════════════════════════════════════════════════════
// CATEGORY 1: Root Struct Mutation & Aliasing Invariants During Active Reborrows
// ═════════════════════════════════════════════════════════════════════════════

/// 1.1: Root struct field mutation during active child reborrow without downstream parent use.
/// Auditor Observation 1.4 & Reviewer 1/2 Finding 1.
/// pt = Point { x: 10, y: 20 }; r1 = &jk pt; r2 = &jk *r1; pt.x = 20; print *r2;
#[test]
pub(crate) fn test_regression_root_struct_field_mutation_during_active_reborrow_rejected() {
    let func = make_test_fn(
        "root_struct_field_mut_reborrow",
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
                name: "r2".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Point".into())),
                    None,
                )),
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
                    value: 20,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Mutating root struct field while reborrow is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")),
        "Expected Mutation Error or borrowed diagnostic, got: {errs:?}"
    );
}

/// 1.2: Root struct whole-object mutation during active child reborrow.
/// pt = Point { x: 10, y: 20 }; r1 = &jk pt; r2 = &jk *r1; pt = new_pt; print *r2;
#[test]
pub(crate) fn test_regression_root_struct_whole_mutation_during_active_reborrow_rejected() {
    let func = make_test_fn(
        "root_struct_whole_mut_reborrow",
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
                name: "r2".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Point".into())),
                    None,
                )),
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
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "pt".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Overwriting root struct while reborrow is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")),
        "Expected Mutation Error, got: {errs:?}"
    );
}

/// 1.3: Scalar root variable mutation during active reborrow (Challenger 1 Test 3.1).
/// x = 10; rmut = &jk x; rchild = &jk *rmut; x = 99; print rchild;
#[test]
pub(crate) fn test_regression_scalar_root_mutation_during_active_reborrow_rejected() {
    let func = make_test_fn(
        "reborrow_mutate_original_root",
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
                    name: "rchild".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Mutating scalar root while child reborrow is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")),
        "Expected Mutation Error, got: {errs:?}"
    );
}

/// 1.4: Second concurrent mutable borrow of root struct while reborrow is active.
/// pt = Point { ... }; r1 = &jk pt; r2 = &jk *r1; r3 = &jk pt; print *r2; print *r3;
#[test]
pub(crate) fn test_regression_second_mutable_borrow_of_root_during_reborrow_rejected() {
    let func = make_test_fn(
        "second_mut_borrow_root",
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
                name: "r2".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Point".into())),
                    None,
                )),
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
                expr: Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r3".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Second concurrent mutable borrow while child reborrow is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Aliasing Violation")),
        "Expected Aliasing Violation, got: {errs:?}"
    );
}

/// 1.5: Concurrent immutable borrow of root struct while mutable child reborrow is active.
#[test]
pub(crate) fn test_regression_immutable_borrow_of_root_during_mutable_reborrow_rejected() {
    let func = make_test_fn(
        "immut_borrow_root_during_mut_reborrow",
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
                name: "r2".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Point".into())),
                    None,
                )),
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
                name: "r_immut".into(),
                ty: Some(HrType::Ref(Box::new(HrType::Named("Point".into())), None)),
                value: Expr::Ref {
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
                expr: Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r_immut".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Immutable borrow while exclusive reborrow is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Aliasing Violation")),
        "Expected Aliasing Violation, got: {errs:?}"
    );
}

/// 1.6: Disjoint field mutation of root struct during active child field reborrow (Positive Invariant).
/// rx = &jk pt.x; r2 = &jk *rx; pt.y = 50; print *r2; -> ACCEPT!
#[test]
pub(crate) fn test_regression_disjoint_field_root_mutation_during_field_reborrow_accepted() {
    let func = make_test_fn(
        "disjoint_field_root_mut_reborrow",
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
                name: "r2".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "rx".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Mutating disjoint field pt.y while r2 holds loan on pt.x:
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
                    value: 50,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r2".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Mutating disjoint field pt.y while pt.x is reborrowed must be accepted: {:?}",
        res.err()
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// CATEGORY 2: Root Struct Move During Active Child Reborrows
// ═════════════════════════════════════════════════════════════════════════════

/// 2.1: Move root struct while struct field reborrow is active (Challenger 1 Test 3.4).
/// s = Outer { a: 0 }; r = &jk s; ra = &jk (*r).a; s2 = s; print ra;
#[test]
pub(crate) fn test_regression_reborrow_struct_field_move_root_rejected() {
    let func = make_test_fn(
        "reborrow_struct_field_move_root",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Named("Outer".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Outer".into())),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "ra".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Deref {
                            value: Box::new(Expr::Ident {
                                name: "r".into(),
                                span: test_span(),
                            }),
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
            Stmt::VarDecl {
                name: "s2".into(),
                ty: Some(HrType::Named("Outer".into())),
                value: Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "ra".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Moving root struct while field reborrow is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Move Error") || e.message.contains("borrowed")),
        "Expected Move Error, got: {errs:?}"
    );
}

/// 2.2: Mutate root struct while struct field reborrow is active (Challenger 1 Test 3.3).
/// s = Outer { a: 0 }; r = &jk s; ra = &jk (*r).a; s = 99; print ra;
#[test]
pub(crate) fn test_regression_reborrow_struct_field_mutate_root_rejected() {
    let func = make_test_fn(
        "reborrow_struct_field_mutate_root",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Named("Outer".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Outer".into())),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "s".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "ra".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Deref {
                            value: Box::new(Expr::Ident {
                                name: "r".into(),
                                span: test_span(),
                            }),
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
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "s".into(),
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
                    name: "ra".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Mutating root struct while field reborrow is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Mutation Error") || e.message.contains("borrowed")),
        "Expected Mutation Error, got: {errs:?}"
    );
}

/// 2.3: Move root struct while direct field borrow is active.
/// s = Outer { a: 0 }; ra = &jk s.a; s2 = s; print ra;
#[test]
pub(crate) fn test_regression_direct_field_borrow_move_root_rejected() {
    let func = make_test_fn(
        "direct_field_borrow_move_root",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".into(),
                ty: Some(HrType::Named("Outer".into())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "ra".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "s".into(),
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
            Stmt::VarDecl {
                name: "s2".into(),
                ty: Some(HrType::Named("Outer".into())),
                value: Expr::Ident {
                    name: "s".into(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "ra".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Moving struct while direct field borrow is live must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Move Error") || e.message.contains("borrowed")),
        "Expected Move Error, got: {errs:?}"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// CATEGORY 3: Transitive Ancestor Suspension in Multi-Level Reborrows
// ═════════════════════════════════════════════════════════════════════════════

/// 3.1: 4-level reborrow chain: Read ancestor r2 (distance 2) while r4 is active (Challenger 1 Test 3.2).
/// r1 = &jk x; r2 = &jk *r1; r3 = &jk *r2; r4 = &jk *r3; print r2; print r4;
#[test]
pub(crate) fn test_regression_reborrow_chain_4_levels_use_ancestor_distance_2_rejected() {
    let func = make_test_fn(
        "reborrow_chain_4_levels_use_ancestor",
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
            Stmt::VarDecl {
                name: "r4".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r3".into(),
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
                    name: "r2".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r4".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Using suspended ancestor r2 while descendant r4 is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Aliasing Violation")),
        "Expected Aliasing Violation for suspended ancestor, got: {errs:?}"
    );
}

/// 3.2: 4-level reborrow chain: Read root ancestor r1 (distance 3) while r4 is active.
#[test]
pub(crate) fn test_regression_reborrow_chain_4_levels_use_ancestor_distance_3_rejected() {
    let func = make_test_fn(
        "reborrow_chain_4_levels_use_r1",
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
            Stmt::VarDecl {
                name: "r4".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r3".into(),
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
                    name: "r1".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r4".into(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Using root ancestor r1 while descendant r4 is active must be rejected"
    );
    let errs = res.unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.message.contains("Aliasing Violation")),
        "Expected Aliasing Violation, got: {errs:?}"
    );
}

#[path = "submodules/borrow_checker_regression_m1_iter2_tests_p2.rs"]
mod borrow_checker_regression_m1_iter2_tests_p2;
#[path = "submodules/borrow_checker_regression_m1_iter2_tests_p3.rs"]
mod borrow_checker_regression_m1_iter2_tests_p3;
