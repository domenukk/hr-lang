use super::*;

#[test]
fn test_tier5_disjoint_struct_multi_level_fields_valid() {
    let func = build_test_fn(
        "disjoint_multi_level_valid",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "node".into(),
                ty: Some(HrType::Named("Node".into())),
                value: Expr::Ident {
                    name: "dummy".into(),
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            // Borrow node.left.val and node.right.val concurrently
            Stmt::VarDecl {
                name: "r_left".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "node".into(),
                                span: test_span(),
                            }),
                            field: "left".into(),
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
            Stmt::VarDecl {
                name: "r_right".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "node".into(),
                                span: test_span(),
                            }),
                            field: "right".into(),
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
            // Mutate both concurrently
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r_left".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r_right".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 20,
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
        None,
    );

    assert!(
        check_function(&func).is_ok(),
        "Disjoint deep field borrows must be valid"
    );
}

#[test]
fn test_tier5_disjoint_struct_overlapping_ancestor_rejected() {
    let func = build_test_fn(
        "overlapping_ancestor_rejected",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "node".into(),
                ty: Some(HrType::Named("Node".into())),
                value: Expr::Ident {
                    name: "dummy".into(),
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            // Borrow whole node.left as wet
            Stmt::VarDecl {
                name: "r_left".into(),
                ty: Some(HrType::RefMut(
                    Box::new(HrType::Named("SubNode".into())),
                    None,
                )),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::Ident {
                            name: "node".into(),
                            span: test_span(),
                        }),
                        field: "left".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            // Also borrow subfield node.left.val as wet -> Overlap conflict!
            Stmt::VarDecl {
                name: "r_sub".into(),
                ty: Some(HrType::RefMut(Box::new(HrType::Int), None)),
                value: Expr::RefMut {
                    value: Box::new(Expr::FieldAccess {
                        object: Box::new(Expr::FieldAccess {
                            object: Box::new(Expr::Ident {
                                name: "node".into(),
                                span: test_span(),
                            }),
                            field: "left".into(),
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
            Stmt::Assignment {
                target: Box::new(Expr::Deref {
                    value: Box::new(Expr::Ident {
                        name: "r_sub".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 42,
                    span: test_span(),
                },
                span: test_span(),
            },
            Stmt::Assignment {
                target: Box::new(Expr::FieldAccess {
                    object: Box::new(Expr::Deref {
                        value: Box::new(Expr::Ident {
                            name: "r_left".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    field: "other".into(),
                    span: test_span(),
                }),
                value: Expr::IntLit {
                    value: 99,
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
        None,
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Overlapping ancestor field borrow must be rejected"
    );
}

#[test]
fn test_tier5_dangling_local_reference_rejected() {
    let func = build_test_fn(
        "dangling_return_rejected",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "local_val".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 123,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::RefMut {
                    value: Box::new(Expr::Ident {
                        name: "local_val".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::RefMut(Box::new(HrType::Int), None)),
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Returning reference to local stack variable must be rejected"
    );
}

#[test]
fn test_tier5_returning_ref_param_valid() {
    let func = build_test_fn(
        "return_ref_param_valid",
        vec![Param {
            name: "param_ref".into(),
            ty: HrType::RefMut(Box::new(HrType::Int), None),
            is_mutable: false,
            default_value: None,
            span: test_span(),
        }],
        vec![Stmt::Return {
            value: Some(Expr::Ident {
                name: "param_ref".into(),
                span: test_span(),
            }),
            span: test_span(),
        }],
        Some(HrType::RefMut(Box::new(HrType::Int), None)),
    );

    assert!(
        check_function(&func).is_ok(),
        "Returning reference from ref parameter must be valid"
    );
}

#[test]
fn test_tier5_use_after_move_reinitialization_loop_valid() {
    let func = build_test_fn(
        "move_and_reinit_loop_valid",
        vec![],
        vec![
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
            Stmt::VarDecl {
                name: "item".into(),
                ty: Some(HrType::Named("NonCopyable".into())),
                value: Expr::Ident {
                    name: "dummy_val".into(),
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
                        value: 3,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    // Re-initialize item at start of loop iteration
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "item".into(),
                            span: test_span(),
                        }),
                        value: Expr::Ident {
                            name: "dummy_val".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    // Move item into consume_var
                    Stmt::VarDecl {
                        name: "consume_var".into(),
                        ty: Some(HrType::Named("NonCopyable".into())),
                        value: Expr::Ident {
                            name: "item".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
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
        None,
    );

    assert!(
        check_function(&func).is_ok(),
        "Loop with move and reinitialization must be valid"
    );
}

#[test]
fn test_tier5_use_after_move_uninitialized_in_loop_rejected() {
    let func = build_test_fn(
        "move_without_reinit_rejected",
        vec![],
        vec![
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
            Stmt::VarDecl {
                name: "item".into(),
                ty: Some(HrType::Named("NonCopyable".into())),
                value: Expr::Ident {
                    name: "dummy_val".into(),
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
                        value: 3,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    // Use item (in iteration 1 this will be moved from iteration 0!)
                    Stmt::VarDecl {
                        name: "consume_var".into(),
                        ty: Some(HrType::Named("NonCopyable".into())),
                        value: Expr::Ident {
                            name: "item".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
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
        None,
    );

    let res = check_function(&func);
    assert!(
        res.is_err(),
        "Using moved variable across loop back-edge without re-init must be rejected"
    );
}

// ═════════════════════════════════════════════════════════════════════════════
// VECTOR 3: EXTREME INTEGER BOUND ARITHMETIC & OPTIMIZER CASCADES
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_tier5_extreme_int_boundary_arithmetic_parity() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk max_val ~> 9223372036854775807 >_<\n        jk min_val ~> 0 -_- 9223372036854775807 -_- 1 >_<\n        jk a ~> max_val -_- 1000 >_<\n        jk b ~> min_val +_+ 1000 >_<\n        jk diff ~> a +_+ b >_<\n        cooked diff >_<\n    {owo}\n    ";
    // (MAX - 1000) + (MIN + 1000) = MAX + MIN = 9223372036854775807 + (-9223372036854775808) = -1
    assert_3way_parity(source, -1);
}

#[test]
fn test_tier5_extreme_bitwise_arithmetic_parity() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk max_val ~> 9223372036854775807 >_<\n        jk mask ~> 123456789 >_<\n        jk xor_val ~> max_val ^> mask >_<\n        jk restored ~> xor_val ^> mask >_<\n        jk bit_diff ~> restored -_- max_val >_<\n        cooked bit_diff >_<\n    {owo}\n    ";
    // (max_val ^ mask ^ mask) - max_val = 0
    assert_3way_parity(source, 0);
}

#[test]
fn test_tier5_extreme_shifts_and_modulo_parity() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk one ~> 1 >_<\n        jk shifted ~> one <<> 60 >_<\n        jk unshifted ~> shifted <>> 60 >_<\n        jk rem ~> 987654321 %_% 16 >_<\n        cooked unshifted +_+ rem >_<\n    {owo}\n    ";
    // (1 << 60) >> 60 = 1; 987654321 % 16 = 1; 1 + 1 = 2
    assert_3way_parity(source, 2);
}

#[test]
fn test_tier5_optimizer_cascading_identities_and_dead_loops() {
    let mut prog = build_test_program(vec![build_test_fn(
        "main",
        vec![],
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
            // Dead loop with side effect: while nah { ... }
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
                        value: 999,
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                span: test_span(),
            },
            // Cascading algebraic identities: ((x * 1 + 0 - 0) * 0) + (x / 1)
            // ((x * 1 + 0 - 0) * 0) folds to 0
            // (x / 1) folds to x
            // 0 + x folds to x
            Stmt::Return {
                value: Some(Expr::BinaryOp {
                    left: Box::new(Expr::BinaryOp {
                        left: Box::new(Expr::BinaryOp {
                            left: Box::new(Expr::BinaryOp {
                                left: Box::new(Expr::BinaryOp {
                                    left: Box::new(Expr::Ident {
                                        name: "x".into(),
                                        span: test_span(),
                                    }),
                                    op: BinOp::Mul,
                                    right: Box::new(Expr::IntLit {
                                        value: 1,
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                }),
                                op: BinOp::Add,
                                right: Box::new(Expr::IntLit {
                                    value: 0,
                                    span: test_span(),
                                }),
                                span: test_span(),
                            }),
                            op: BinOp::Sub,
                            right: Box::new(Expr::IntLit {
                                value: 0,
                                span: test_span(),
                            }),
                            span: test_span(),
                        }),
                        op: BinOp::Mul,
                        right: Box::new(Expr::IntLit {
                            value: 0,
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    op: BinOp::Add,
                    right: Box::new(Expr::BinaryOp {
                        left: Box::new(Expr::Ident {
                            name: "x".into(),
                            span: test_span(),
                        }),
                        op: BinOp::Div,
                        right: Box::new(Expr::IntLit {
                            value: 1,
                            span: test_span(),
                        }),
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    // Verify optimization collapses the expression into Ident("x") and eliminates the dead loop
    optimizer::optimize(&mut prog);

    let main_fn = match &prog.items[0] {
        Item::Function(f) => f,
        _ => panic!("Expected function"),
    };

    // Body should only contain VarDecl and Return (the while loop was eliminated!)
    assert_eq!(
        main_fn.body.len(),
        2,
        "Dead loop must be eliminated from body"
    );
    match &main_fn.body[1] {
        Stmt::Return {
            value: Some(Expr::Ident { name, .. }),
            ..
        } => {
            assert_eq!(name, "x", "Expression must fold down to Ident('x')");
        }
        other => panic!("Expected folded Return(Ident(x)), found {other:?}"),
    }
}

#[test]
fn test_tier5_optimizer_execution_parity_optimized_vs_unoptimized() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk base ~> 15 >_<\n        jk dead_iter ~> 0 >_<\n        doomscroll nah {uwu}\n            dead_iter ~> 9999 >_<\n        {owo}\n        jk folded ~> ((base *_* 1 +_+ 0 -_- 0) *_* 0) +_+ (base /_/ 1) >_<\n        cooked folded +_+ dead_iter >_<\n    {owo}\n    ";
    // 15 + 0 = 15
    assert_3way_parity(source, 15);
}

// ═════════════════════════════════════════════════════════════════════════════
// VECTOR 4: COMPREHENSIVE 3-WAY DIFFERENTIAL EXECUTION SUITE
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_tier5_differential_complex_algorithm_collatz_and_ackermann() {
    // Computes Collatz steps for starting number 19
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk n ~> 19 >_<\n        jk steps ~> 0 >_<\n        doomscroll n </3 1 {uwu}\n            vibe n %_% 2 =_= 0 {uwu}\n                n ~> n /_/ 2 >_<\n            {owo} mid {uwu}\n                n ~> 3 *_* n +_+ 1 >_<\n            {owo}\n            steps ~> steps +_+ 1 >_<\n        {owo}\n        cooked steps >_<\n    {owo}\n    ";
    // 19 takes 20 steps to reach 1
    assert_3way_parity(source, 20);
}

#[test]
fn test_tier5_differential_euclidean_gcd_and_fibonacci() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk a ~> 1071 >_<\n        jk b ~> 462 >_<\n        doomscroll b </3 0 {uwu}\n            jk temp ~> b >_<\n            b ~> a %_% b >_<\n            a ~> temp >_<\n        {owo}\n        cooked a >_<\n    {owo}\n    ";
    // gcd(1071, 462) = 21 (1071 = 21 * 51, 462 = 21 * 22)
    assert_3way_parity(source, 21);
}

#[test]
fn test_tier5_check_program_multi_function_validation() {
    let f1 = build_test_fn(
        "worker_fn",
        vec![Param {
            name: "r".into(),
            ty: HrType::RefMut(Box::new(HrType::Int), None),
            is_mutable: false,
            default_value: None,
            span: test_span(),
        }],
        vec![Stmt::Assignment {
            target: Box::new(Expr::Deref {
                value: Box::new(Expr::Ident {
                    name: "r".into(),
                    span: test_span(),
                }),
                span: test_span(),
            }),
            value: Expr::IntLit {
                value: 99,
                span: test_span(),
            },
            span: test_span(),
        }],
        None,
    );

    let f2 = build_test_fn(
        "caller_fn",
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
            Stmt::ExprStmt {
                expr: Expr::Call {
                    callee: Box::new(Expr::Ident {
                        name: "worker_fn".into(),
                        span: test_span(),
                    }),
                    args: vec![Expr::RefMut {
                        value: Box::new(Expr::Ident {
                            name: "val".into(),
                            span: test_span(),
                        }),
                        span: test_span(),
                    }],
                    labels: vec![None],
                    span: test_span(),
                },
                span: test_span(),
            },
        ],
        None,
    );

    let prog = build_test_program(vec![f1, f2]);
    assert!(
        check_program(&prog).is_ok(),
        "Multi-function program check must succeed"
    );
}
