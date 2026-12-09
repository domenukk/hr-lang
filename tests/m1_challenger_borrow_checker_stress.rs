//! Challenger M1 1 Empirical Borrow Checker & NLL Stress Test Suite
//! Target: `tests/m1_challenger_borrow_checker_stress.rs`

use hr_lang::{
    ast::{types::HrType, Expr, FunctionDecl, Param, Stmt},
    borrow_checker::check_function,
    span::Span,
};

fn test_span() -> Span {
    Span::new(1, 1, 0, 0)
}

fn make_param(name: &str, ty: HrType, is_mutable: bool) -> Param {
    Param {
        name: name.to_string(),
        ty,
        is_mutable,
        default_value: None,
        span: test_span(),
    }
}

fn build_fn(name: &str, params: Vec<Param>, body: Vec<Stmt>) -> FunctionDecl {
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

// ═════════════════════════════════════════════════════════════════════════════
// 1. DISJOINT FIELD BORROW STRESS TESTS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_stress_disjoint_fields_two_wet_borrows_accepted() {
    // let wet pt = Point { x: 1, y: 2 };
    // let rx = &wet pt.x;
    // let ry = &wet pt.y;
    // print rx;
    // print ry;
    let func = build_fn(
        "test_disjoint",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".to_string(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rx".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".to_string(),
                            span: test_span(),
                        }),
                        field: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "ry".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".to_string(),
                            span: test_span(),
                        }),
                        field: "y".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "ry".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Disjoint field borrows pt.x and pt.y should be accepted: {:?}",
        res
    );
}

#[test]
fn test_stress_nested_disjoint_fields_three_levels() {
    // let wet node = Node { a: Pair { x: 1, y: 2 } };
    // let rx = &wet node.a.x;
    // let ry = &wet node.a.y;
    // print rx;
    // print ry;
    let func = build_fn(
        "test_nested_disjoint",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "node".to_string(),
                ty: Some(HrType::Named("Node".to_string())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rx".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "node".to_string(),
                                span: test_span(),
                            }),
                            field: "a".to_string(),
                            span: test_span(),
                        }),
                        field: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "ry".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "node".to_string(),
                                span: test_span(),
                            }),
                            field: "a".to_string(),
                            span: test_span(),
                        }),
                        field: "y".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "ry".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Three-level nested disjoint field borrows node.a.x and node.a.y should be accepted: {:?}",
        res
    );
}

#[test]
fn test_stress_overlapping_root_and_field_wet_borrow_rejected() {
    // let wet pt = Point { x: 1, y: 2 };
    // let rx = &wet pt.x;
    // let rp = &wet pt; // Whole struct borrow while pt.x is borrowed!
    // print rx;
    // print rp;
    let func = build_fn(
        "test_overlap",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".to_string(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rx".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".to_string(),
                            span: test_span(),
                        }),
                        field: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rp".to_string(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("Point".to_string())),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "pt".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rp".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Borrowing root struct 'pt' while field 'pt.x' is borrowed must be rejected"
    );
}

#[test]
fn test_stress_same_field_double_wet_borrow_rejected() {
    // let wet pt = Point { x: 1, y: 2 };
    // let rx1 = &wet pt.x;
    // let rx2 = &wet pt.x; // Double wet borrow of same field!
    // print rx1;
    // print rx2;
    let func = build_fn(
        "test_double_wet_field",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "pt".to_string(),
                ty: Some(HrType::Named("Point".to_string())),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rx1".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".to_string(),
                            span: test_span(),
                        }),
                        field: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "rx2".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "pt".to_string(),
                            span: test_span(),
                        }),
                        field: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx1".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "rx2".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Double wet borrow on same field pt.x must be rejected"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// 2. NLL & LOOP BACK-EDGE LIVENESS STRESS TESTS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_stress_loop_carried_loan_back_edge_conflict() {
    // let wet x = 10;
    // let r = &wet x;
    // while true {
    //     let r2 = &wet x; // Active conflict because r is used later in loop!
    //     print r;
    //     print r2;
    // }
    let func = build_fn(
        "test_loop_back_edge",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".to_string(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".to_string(),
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
                        name: "r2".to_string(),
                        ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                        value: Expr::RefMut {
                            value: Box::new(Expr::Ident {
                                name: "x".to_string(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r".to_string(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r2".to_string(),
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
        "Second wet borrow inside loop when outer wet borrow is used inside loop must fail"
    );
}

#[test]
fn test_stress_loop_local_loan_expires_per_iteration() {
    // let wet x = 10;
    // while true {
    //     let r = &wet x;
    //     print r; // Loan r expires here!
    //     x = 20; // Re-assignment of x allowed after r expires in same iteration!
    // }
    let func = build_fn(
        "test_loop_local_expire",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".to_string(),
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
                        name: "r".to_string(),
                        ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                        value: Expr::RefMut {
                            value: Box::new(Expr::Ident {
                                name: "x".to_string(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Print {
                        expr: Expr::Ident {
                            name: "r".to_string(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "x".to_string(),
                            span: test_span(),
                        }),
                        value: Expr::IntLit {
                            value: 20,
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
        "Loop-local borrow expiring before mutation in same iteration must succeed: {:?}",
        res
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// 3. RETURN LIFETIME INVARIANTS & REBORROW CHAINS STRESS TESTS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_stress_return_dangling_local_reference_rejected() {
    // fn bad() {
    //     let x = 42;
    //     return &x;
    // }
    let func = build_fn(
        "bad_return",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".to_string(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning reference to local variable 'x' must be rejected"
    );
}

#[test]
fn test_stress_return_local_via_intermediate_var_rejected() {
    // fn bad_interm() {
    //     let x = 42;
    //     let r = &x;
    //     return r;
    // }
    let func = build_fn(
        "bad_interm_return",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".to_string(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r".to_string(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ref {
                    value: Box::new(Expr::Ident {
                        name: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "r".to_string(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning local reference via intermediate var 'r' must be rejected"
    );
}

#[test]
fn test_stress_return_by_value_param_reference_rejected() {
    // fn bad_param(x: Int) {
    //     return &x;
    // }
    let func = build_fn(
        "bad_param_return",
        vec![make_param("x", HrType::Int, false)],
        vec![Stmt::Return {
            value: Some(Expr::Ref {
                value: Box::new(Expr::Ident {
                    name: "x".to_string(),
                    span: test_span(),
                }),
                span: test_span(),
            }),
            span: test_span(),
        }],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning reference to by-value parameter 'x' must be rejected"
    );
}

#[test]
fn test_stress_return_ref_param_succeeds() {
    // fn good_param(p: &Int) {
    //     return p;
    // }
    let func = build_fn(
        "good_param_return",
        vec![make_param(
            "p",
            HrType::Ref(Box::new(HrType::Int), None),
            false,
        )],
        vec![Stmt::Return {
            value: Some(Expr::Ident {
                name: "p".to_string(),
                span: test_span(),
            }),
            span: test_span(),
        }],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Returning reference parameter 'p' must succeed: {:?}",
        res
    );
}

#[test]
fn test_stress_return_ref_param_field_succeeds() {
    // fn good_field(p: &Point) {
    //     return &p.x;
    // }
    let func = build_fn(
        "good_field_return",
        vec![make_param(
            "p",
            HrType::Ref(Box::new(HrType::Named("Point".to_string())), None),
            false,
        )],
        vec![Stmt::Return {
            value: Some(Expr::Ref {
                value: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Ident {
                        name: "p".to_string(),
                        span: test_span(),
                    }),
                    field: "x".to_string(),
                    span: test_span(),
                }),
                span: test_span(),
            }),
            span: test_span(),
        }],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Returning reference to field of reference parameter 'p.x' must succeed: {:?}",
        res
    );
}

#[test]
fn test_stress_transitive_reborrow_mutation_ancestor_rejected() {
    // let wet x = 100;
    // let r1 = &wet x;
    // let r2 = &wet r1;
    // x = 200; // Mutating root 'x' while child reborrow 'r2' is active!
    // print r2;
    let func = build_fn(
        "test_reborrow_ancestor",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "x".to_string(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 100,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r1".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "x".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".to_string(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "r1".to_string(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::Ident {
                    name: "x".to_string(),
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
                    name: "r2".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Mutating root variable 'x' while transitive reborrow 'r2' is active must be rejected"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// 4. USE-AFTER-MOVE & COPY/STAMINA STRESS TESTS
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_stress_use_after_move_string_rejected() {
    // let s = "hello";
    // let s2 = s; // Move non-copy
    // print s; // Rejected!
    let func = build_fn(
        "test_move",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "s".to_string(),
                ty: Some(HrType::Str),
                value: Expr::StringLit {
                    value: "hello".to_string(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "s2".to_string(),
                ty: Some(HrType::Str),
                value: Expr::Ident {
                    name: "s".to_string(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "s".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(res.is_err(), "Use of moved string 's' must be rejected");
}

#[test]
fn test_stress_ref_type_has_stamina_no_move() {
    // fn test(r: &Int) {
    //     let r1 = r;
    //     let r2 = r; // Copy semantics (stamina) for dry references!
    //     print r1;
    //     print r2;
    //     print r;
    // }
    let func = build_fn(
        "test_ref_stamina",
        vec![make_param(
            "r",
            HrType::Ref(Box::new(HrType::Int), None),
            false,
        )],
        vec![
            Stmt::VarDecl {
                name: "r1".to_string(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r".to_string(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "r2".to_string(),
                ty: Some(HrType::Ref(Box::new(HrType::Int), None)),
                value: Expr::Ident {
                    name: "r".to_string(),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r1".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r2".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Print {
                expr: Expr::Ident {
                    name: "r".to_string(),
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
    );

    let res = check_function(&func);
    assert!(
        res.is_ok(),
        "Dry reference 'r' must have stamina (Copy) semantics and not move: {:?}",
        res
    );
}
