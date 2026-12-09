use super::*;

#[test]
fn test_tier1_feat11_constant_folding_basic_arithmetic() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 14,
            span: test_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: 28,
            span: test_span(),
        }),
        span: test_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    assert_int_lit(&expr, 42);
}

#[test]
fn test_tier1_feat11_constant_folding_multiplication_and_subtraction() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 50,
            span: test_span(),
        }),
        op: BinOp::Sub,
        right: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: 3,
                span: test_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: 4,
                span: test_span(),
            }),
            span: test_span(),
        }),
        span: test_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    assert_int_lit(&expr, 38);
}

#[test]
fn test_tier1_feat11_algebraic_identity_addition_zero() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".into(),
            span: test_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: 0,
            span: test_span(),
        }),
        span: test_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    assert_ident(&expr, "x");
}

#[test]
fn test_tier1_feat11_algebraic_identity_multiplication_one() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "y".into(),
            span: test_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::IntLit {
            value: 1,
            span: test_span(),
        }),
        span: test_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    assert_ident(&expr, "y");
}

#[test]
fn test_tier1_feat11_dead_loop_elimination() {
    let mut prog = make_program(vec![make_main_fn(
        vec![Stmt::While {
            condition: Expr::BoolLit {
                value: false,
                span: test_span(),
            },
            body: vec![Stmt::Print {
                expr: Expr::StringLit {
                    value: "unreachable".into(),
                    span: test_span(),
                },
                span: test_span(),
            }],
            span: test_span(),
        }],
        Some(HrType::Void),
    )]);

    optimizer::optimize(&mut prog);
    if let Item::Function(f) = &prog.items[0] {
        assert!(
            f.body.is_empty(),
            "Dead loop `while (nah)` must be completely eliminated"
        );
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// TIER 2: BOUNDARY & CORNER CASES (>=5 tests)
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn test_tier2_cascading_constant_folding() {
    // ((1 + 2) * (3 + 4)) - (5 + 6) -> (3 * 7) - 11 -> 21 - 11 -> 10
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 1,
                    span: test_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 2,
                    span: test_span(),
                }),
                span: test_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 3,
                    span: test_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 4,
                    span: test_span(),
                }),
                span: test_span(),
            }),
            span: test_span(),
        }),
        op: BinOp::Sub,
        right: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: 5,
                span: test_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 6,
                span: test_span(),
            }),
            span: test_span(),
        }),
        span: test_span(),
    };

    optimizer::optimize_expr_for_test(&mut expr);
    assert_int_lit(&expr, 10);
}

#[test]
fn test_tier2_zero_trip_while_loop_interpreter() {
    let (_, out) = run_interpreted_source(
        "fr d-_-b x ~> 0 >_< doomscroll nah {uwu} x ~> x +_+ 1 >_< {owo} ngl x >_<",
    );
    assert_eq!(out, vec!["0"]);
}

#[test]
#[cfg(feature = "codegen")]
fn test_tier2_zero_trip_while_loop_jit() {
    let prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "x".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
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
                        value: 99,
                        span: test_span(),
                    },
                    span: test_span(),
                }],
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "x".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let res = codegen::jit_run(&prog).expect("LLVM JIT failed");
    assert_eq!(res, 0);
}

#[test]
fn test_tier2_nested_deref_levels_interpreter() {
    let (_, out) = run_interpreted_source(
        "fr d-_-b a ~> 99 >_< fr d-_-b r1 ~> &a >_< fr d-_-b r2 ~> &r1 >_< ngl **r2 >_<",
    );
    assert_eq!(out, vec!["99"]);
}

#[test]
fn test_tier2_strength_reduction_multiplication_by_power_of_two() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "val".into(),
            span: test_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::IntLit {
            value: 8,
            span: test_span(),
        }),
        span: test_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BinaryOp { op, right, .. } => {
            assert_eq!(op, BinOp::Shl);
            assert_int_lit(&right, 3);
        }
        other => panic!("Expected BinaryOp(Shl), found {other:?}"),
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// TIER 3: 3-WAY DIFFERENTIAL EXECUTION HARNESS (Pairwise Parity Coverage)
// ═════════════════════════════════════════════════════════════════════════════

#[test]
#[cfg(feature = "codegen")]
fn test_tier3_differential_iterative_fibonacci() {
    // Fibonacci(10) == 55
    let source = "\n    fr d-_-b n ~> 10 >_<\n    jk a ~> 0 >_<\n    jk b ~> 1 >_<\n    jk i ~> 0 >_<\n    doomscroll i <3 n {uwu}\n        jk temp ~> a +_+ b >_<\n        a ~> b >_<\n        b ~> temp >_<\n        i ~> i +_+ 1 >_<\n    {owo}\n    ngl a >_<\n    ";

    // 1. Run via AST Interpreter
    let (_, interp_out) = run_interpreted_source(source);
    assert_eq!(interp_out, vec!["55"]);

    // 2. Run via LLVM JIT
    let prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "n".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 10,
                    span: test_span(),
                },
                is_mutable: false,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "a".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "b".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 1,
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
                    right: Box::new(Expr::Ident {
                        name: "n".into(),
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "temp".into(),
                        ty: Some(HrType::Int),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "a".into(),
                                span: test_span(),
                            }),
                            op: BinOp::Add,
                            right: Box::new(Expr::Ident {
                                name: "b".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "a".into(),
                            span: test_span(),
                        }),
                        value: Expr::Ident {
                            name: "b".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "b".into(),
                            span: test_span(),
                        }),
                        value: Expr::Ident {
                            name: "temp".into(),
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
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "a".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let jit_res = codegen::jit_run(&prog).expect("JIT failed");
    assert_eq!(jit_res, 55);

    // Differential assertion: Interpreter output parsed == LLVM JIT return
    assert_eq!(interp_out[0].parse::<i64>().unwrap(), jit_res);
}

#[test]
#[cfg(feature = "codegen")]
fn test_tier3_differential_euclidean_gcd() {
    // gcd(48, 18) == 6
    let source = "\n    jk a ~> 48 >_<\n    jk b ~> 18 >_<\n    doomscroll b !_= 0 {uwu}\n        jk t ~> b >_<\n        b ~> a %_% b >_<\n        a ~> t >_<\n    {owo}\n    ngl a >_<\n    ";

    let (_, interp_out) = run_interpreted_source(source);
    assert_eq!(interp_out, vec!["6"]);

    let prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "a".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 48,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "b".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 18,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::While {
                condition: Expr::BinaryOp {
                    left: Box::new(Expr::Ident {
                        name: "b".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Ne,
                    right: Box::new(Expr::IntLit {
                        value: 0,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "t".into(),
                        ty: Some(HrType::Int),
                        value: Expr::Ident {
                            name: "b".into(),
                            span: test_span(),
                        },
                        is_mutable: false,
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "b".into(),
                            span: test_span(),
                        }),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "a".into(),
                                span: test_span(),
                            }),
                            op: BinOp::Mod,
                            right: Box::new(Expr::Ident {
                                name: "b".into(),
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "a".into(),
                            span: test_span(),
                        }),
                        value: Expr::Ident {
                            name: "t".into(),
                            span: test_span(),
                        },
                        span: test_span(),
                    },
                ],
                span: test_span(),
            },
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "a".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let jit_res = codegen::jit_run(&prog).expect("JIT run failed");
    assert_eq!(jit_res, 6);
    assert_eq!(interp_out[0].parse::<i64>().unwrap(), jit_res);
}

#[test]
#[cfg(feature = "codegen")]
fn test_tier3_differential_collatz_conjecture() {
    // Starting with 27, computes stopping time
    let source = "\n    jk n ~> 27 >_<\n    jk steps ~> 0 >_<\n    doomscroll n </3 1 {uwu}\n        vibe n %_% 2 =_= 0 {uwu}\n            n ~> n /_/ 2 >_<\n        {owo} mid {uwu}\n            n ~> 3 *_* n +_+ 1 >_<\n        {owo}\n        steps ~> steps +_+ 1 >_<\n    {owo}\n    ngl steps >_<\n    ";

    let (_, interp_out) = run_interpreted_source(source);
    assert_eq!(interp_out, vec!["111"]);

    let prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "n".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 27,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "steps".into(),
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
                        name: "n".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Gt,
                    right: Box::new(Expr::IntLit {
                        value: 1,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    Stmt::If {
                        condition: Expr::BinaryOp {
                            left: Box::new(Expr::BinaryOp {
                                left: Box::new(Expr::Ident {
                                    name: "n".into(),
                                    span: test_span(),
                                }),
                                op: BinOp::Mod,
                                right: Box::new(Expr::IntLit {
                                    value: 2,
                                    span: test_span(),
                                }),
                                span: test_span(),
                            }),
                            op: BinOp::Eq,
                            right: Box::new(Expr::IntLit {
                                value: 0,
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        then_body: vec![Stmt::Assignment {
                            target: Box::new(Expr::Ident {
                                name: "n".into(),
                                span: test_span(),
                            }),
                            value: Expr::BinaryOp {
                                left: Box::new(Expr::Ident {
                                    name: "n".into(),
                                    span: test_span(),
                                }),
                                op: BinOp::Div,
                                right: Box::new(Expr::IntLit {
                                    value: 2,
                                    span: test_span(),
                                }),
                                span: test_span(),
                            },
                            span: test_span(),
                        }],
                        else_if_clauses: vec![],
                        else_body: Some(vec![Stmt::Assignment {
                            target: Box::new(Expr::Ident {
                                name: "n".into(),
                                span: test_span(),
                            }),
                            value: Expr::BinaryOp {
                                left: Box::new(Expr::BinaryOp {
                                    left: Box::new(Expr::IntLit {
                                        value: 3,
                                        span: test_span(),
                                    }),
                                    op: BinOp::Mul,
                                    right: Box::new(Expr::Ident {
                                        name: "n".into(),
                                        span: test_span(),
                                    }),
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
                        }]),
                        span: test_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(Expr::Ident {
                            name: "steps".into(),
                            span: test_span(),
                        }),
                        value: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "steps".into(),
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
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "steps".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let jit_res = codegen::jit_run(&prog).expect("JIT failed");
    assert_eq!(jit_res, 111);
    assert_eq!(interp_out[0].parse::<i64>().unwrap(), jit_res);
}

#[test]
#[cfg(feature = "codegen")]
fn test_tier3_differential_optimized_vs_unoptimized_parity() {
    let mut prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "base".into(),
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
            Stmt::Return {
                value: Some(Expr::BinaryOp {
                    left: Box::new(Expr::Ident {
                        name: "base".into(),
                        span: test_span(),
                    }),
                    op: BinOp::Mul,
                    right: Box::new(Expr::IntLit {
                        value: 2,
                        span: test_span(),
                    }),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let unopt_jit = codegen::jit_run(&prog).expect("Unoptimized JIT failed");
    assert_eq!(unopt_jit, 60);

    // Optimize and run JIT again
    optimizer::optimize(&mut prog);
    let opt_jit = codegen::jit_run(&prog).expect("Optimized JIT failed");
    assert_eq!(opt_jit, 60);
    assert_eq!(
        unopt_jit, opt_jit,
        "Optimization must preserve execution parity"
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_tier3_differential_nested_loop_multiplication_table() {
    // Sum of i * j for i in 1..=3, j in 1..=3
    // i=1: 1*1 + 1*2 + 1*3 = 6
    // i=2: 2*1 + 2*2 + 2*3 = 12
    // i=3: 3*1 + 3*2 + 3*3 = 18
    // Total = 36
    let source = "\n    jk total ~> 0 >_<\n    jk i ~> 1 >_<\n    doomscroll i <=3 3 {uwu}\n        jk j ~> 1 >_<\n        doomscroll j <=3 3 {uwu}\n            total ~> total +_+ (i *_* j) >_<\n            j ~> j +_+ 1 >_<\n        {owo}\n        i ~> i +_+ 1 >_<\n    {owo}\n    ngl total >_<\n    ";

    let (_, interp_out) = run_interpreted_source(source);
    assert_eq!(interp_out, vec!["36"]);

    let prog = make_program(vec![make_main_fn(
        vec![
            Stmt::VarDecl {
                name: "total".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 0,
                    span: test_span(),
                },
                is_mutable: true,
                span: test_span(),
            },
            Stmt::VarDecl {
                name: "i".into(),
                ty: Some(HrType::Int),
                value: Expr::IntLit {
                    value: 1,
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
                    op: BinOp::Le,
                    right: Box::new(Expr::IntLit {
                        value: 3,
                        span: test_span(),
                    }),
                    span: test_span(),
                },
                body: vec![
                    Stmt::VarDecl {
                        name: "j".into(),
                        ty: Some(HrType::Int),
                        value: Expr::IntLit {
                            value: 1,
                            span: test_span(),
                        },
                        is_mutable: true,
                        span: test_span(),
                    },
                    Stmt::While {
                        condition: Expr::BinaryOp {
                            left: Box::new(Expr::Ident {
                                name: "j".into(),
                                span: test_span(),
                            }),
                            op: BinOp::Le,
                            right: Box::new(Expr::IntLit {
                                value: 3,
                                span: test_span(),
                            }),
                            span: test_span(),
                        },
                        body: vec![
                            Stmt::Assignment {
                                target: Box::new(Expr::Ident {
                                    name: "total".into(),
                                    span: test_span(),
                                }),
                                value: Expr::BinaryOp {
                                    left: Box::new(Expr::Ident {
                                        name: "total".into(),
                                        span: test_span(),
                                    }),
                                    op: BinOp::Add,
                                    right: Box::new(Expr::BinaryOp {
                                        left: Box::new(Expr::Ident {
                                            name: "i".into(),
                                            span: test_span(),
                                        }),
                                        op: BinOp::Mul,
                                        right: Box::new(Expr::Ident {
                                            name: "j".into(),
                                            span: test_span(),
                                        }),
                                        span: test_span(),
                                    }),
                                    span: test_span(),
                                },
                                span: test_span(),
                            },
                            Stmt::Assignment {
                                target: Box::new(Expr::Ident {
                                    name: "j".into(),
                                    span: test_span(),
                                }),
                                value: Expr::BinaryOp {
                                    left: Box::new(Expr::Ident {
                                        name: "j".into(),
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
            Stmt::Return {
                value: Some(Expr::Ident {
                    name: "total".into(),
                    span: test_span(),
                }),
                span: test_span(),
            },
        ],
        Some(HrType::Int),
    )]);

    let jit_res = codegen::jit_run(&prog).expect("JIT failed");
    assert_eq!(jit_res, 36);
    assert_eq!(interp_out[0].parse::<i64>().unwrap(), jit_res);
}
