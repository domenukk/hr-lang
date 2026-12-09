use super::*;

#[test]
fn test_jit_call_nested_if_classification() {
    // classify(n): nested if/else for 5-level classification
    let f = make_fn(
        "classify5",
        vec!["n"],
        vec![Stmt::If {
            condition: binop(ident_expr("n"), BinOp::Lt, int_expr(0)),
            then_body: vec![Stmt::Return {
                value: Some(int_expr(-1)),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::If {
                condition: binop(ident_expr("n"), BinOp::Eq, int_expr(0)),
                then_body: vec![Stmt::Return {
                    value: Some(int_expr(0)),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: Some(vec![Stmt::If {
                    condition: binop(ident_expr("n"), BinOp::Lt, int_expr(10)),
                    then_body: vec![Stmt::Return {
                        value: Some(int_expr(1)),
                        span: dummy_span(),
                    }],
                    else_if_clauses: vec![],
                    else_body: Some(vec![Stmt::If {
                        condition: binop(ident_expr("n"), BinOp::Lt, int_expr(100)),
                        then_body: vec![Stmt::Return {
                            value: Some(int_expr(2)),
                            span: dummy_span(),
                        }],
                        else_if_clauses: vec![],
                        else_body: Some(vec![Stmt::Return {
                            value: Some(int_expr(3)),
                            span: dummy_span(),
                        }]),
                        span: dummy_span(),
                    }]),
                    span: dummy_span(),
                }]),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "classify5", &[-5]).unwrap(), -1);
    assert_eq!(codegen::jit_call(&program, "classify5", &[0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "classify5", &[5]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "classify5", &[50]).unwrap(), 2);
    assert_eq!(codegen::jit_call(&program, "classify5", &[500]).unwrap(), 3);
}

// ── If Expression as Value ──────────────────────────────────────

#[test]
fn test_jit_call_if_as_value_positive() {
    // abs(n): if n >= 0 return n else return -n
    let f = make_fn(
        "abs_val",
        vec!["n"],
        vec![Stmt::If {
            condition: binop(ident_expr("n"), BinOp::Ge, int_expr(0)),
            then_body: vec![Stmt::Return {
                value: Some(ident_expr("n")),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Return {
                value: Some(binop(int_expr(0), BinOp::Sub, ident_expr("n"))),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "abs_val", &[42]).unwrap(), 42);
    assert_eq!(codegen::jit_call(&program, "abs_val", &[-42]).unwrap(), 42);
    assert_eq!(codegen::jit_call(&program, "abs_val", &[0]).unwrap(), 0);
}

// ── Mixed-Type Match Arms (database.hr pattern) ─────────────────

#[test]
fn test_jit_call_match_with_computation_in_arms() {
    // f(n) { match n { 1 => return 1*10, 2 => return 2*20, _ => return n*n } }
    let f = make_fn(
        "match_compute",
        vec!["n"],
        vec![Stmt::Match {
            scrutinee: ident_expr("n"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Literal(int_expr(1)),
                    body: vec![Stmt::Return {
                        value: Some(binop(int_expr(1), BinOp::Mul, int_expr(10))),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(2)),
                    body: vec![Stmt::Return {
                        value: Some(binop(int_expr(2), BinOp::Mul, int_expr(20))),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![Stmt::Return {
                        value: Some(binop(ident_expr("n"), BinOp::Mul, ident_expr("n"))),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
            ],
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "match_compute", &[1]).unwrap(),
        10
    );
    assert_eq!(
        codegen::jit_call(&program, "match_compute", &[2]).unwrap(),
        40
    );
    assert_eq!(
        codegen::jit_call(&program, "match_compute", &[7]).unwrap(),
        49
    );
}

// ── Recursive Power Function ────────────────────────────────────

#[test]
fn test_jit_call_recursive_power() {
    // pow(base, exp): if exp == 0 return 1; return base * pow(base, exp - 1)
    let pow_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "rpow".to_string(),
        params: vec![
            Param {
                name: "base".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,
                span: dummy_span(),
            },
            Param {
                name: "exp".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,
                span: dummy_span(),
            },
        ],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::If {
                condition: binop(ident_expr("exp"), BinOp::Eq, int_expr(0)),
                then_body: vec![Stmt::Return {
                    value: Some(int_expr(1)),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    ident_expr("base"),
                    BinOp::Mul,
                    call_expr(
                        "rpow",
                        vec![
                            ident_expr("base"),
                            binop(ident_expr("exp"), BinOp::Sub, int_expr(1)),
                        ],
                    ),
                )),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_function(pow_fn);
    assert_eq!(codegen::jit_call(&program, "rpow", &[2, 10]).unwrap(), 1024);
    assert_eq!(codegen::jit_call(&program, "rpow", &[3, 0]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "rpow", &[5, 3]).unwrap(), 125);
}

// ── Sum of Squares ──────────────────────────────────────────────

#[test]
fn test_jit_call_sum_of_squares() {
    // sum_sq(n): var acc=0; for i in 0..n { acc += i*i }; return acc
    let f = make_fn(
        "sum_sq",
        vec!["n"],
        vec![
            Stmt::VarDecl {
                name: "acc".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::For {
                variable: "i".to_string(),
                iterable: Expr::Range {
                    start: Box::new(int_expr(0)),
                    end: Box::new(ident_expr("n")),
                    span: dummy_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(ident_expr("acc")),
                    value: binop(
                        ident_expr("acc"),
                        BinOp::Add,
                        binop(ident_expr("i"), BinOp::Mul, ident_expr("i")),
                    ),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("acc")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    // 0^2 + 1^2 + 2^2 + 3^2 + 4^2 = 0+1+4+9+16 = 30
    assert_eq!(codegen::jit_call(&program, "sum_sq", &[5]).unwrap(), 30);
    assert_eq!(codegen::jit_call(&program, "sum_sq", &[1]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "sum_sq", &[0]).unwrap(), 0);
}

// ── Collatz Sequence Length ─────────────────────────────────────

#[test]
fn test_jit_call_collatz_length() {
    // collatz(n): var steps=0; while n != 1 { if n%2==0 {n=n/2} else {n=3*n+1}; steps++ }; return steps
    let f = make_fn(
        "collatz",
        vec!["n"],
        vec![
            Stmt::VarDecl {
                name: "steps".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "val".to_string(),
                ty: Some(HrType::Int),
                value: ident_expr("n"),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::While {
                condition: binop(ident_expr("val"), BinOp::Ne, int_expr(1)),
                body: vec![
                    Stmt::If {
                        condition: binop(
                            binop(ident_expr("val"), BinOp::Mod, int_expr(2)),
                            BinOp::Eq,
                            int_expr(0),
                        ),
                        then_body: vec![Stmt::Assignment {
                            target: Box::new(ident_expr("val")),
                            value: binop(ident_expr("val"), BinOp::Div, int_expr(2)),
                            span: dummy_span(),
                        }],
                        else_if_clauses: vec![],
                        else_body: Some(vec![Stmt::Assignment {
                            target: Box::new(ident_expr("val")),
                            value: binop(
                                binop(int_expr(3), BinOp::Mul, ident_expr("val")),
                                BinOp::Add,
                                int_expr(1),
                            ),
                            span: dummy_span(),
                        }]),
                        span: dummy_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(ident_expr("steps")),
                        value: binop(ident_expr("steps"), BinOp::Add, int_expr(1)),
                        span: dummy_span(),
                    },
                ],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("steps")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "collatz", &[1]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "collatz", &[2]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "collatz", &[6]).unwrap(), 8);
    assert_eq!(codegen::jit_call(&program, "collatz", &[27]).unwrap(), 111);
}

// ── Min/Max Functions ───────────────────────────────────────────

#[test]
fn test_jit_call_min_function() {
    let f = make_fn(
        "min",
        vec!["a", "b"],
        vec![Stmt::If {
            condition: binop(ident_expr("a"), BinOp::Lt, ident_expr("b")),
            then_body: vec![Stmt::Return {
                value: Some(ident_expr("a")),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Return {
                value: Some(ident_expr("b")),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "min", &[3, 7]).unwrap(), 3);
    assert_eq!(codegen::jit_call(&program, "min", &[7, 3]).unwrap(), 3);
    assert_eq!(codegen::jit_call(&program, "min", &[5, 5]).unwrap(), 5);
    assert_eq!(codegen::jit_call(&program, "min", &[-3, 3]).unwrap(), -3);
}

#[test]
fn test_jit_call_max_function() {
    let f = make_fn(
        "max",
        vec!["a", "b"],
        vec![Stmt::If {
            condition: binop(ident_expr("a"), BinOp::Gt, ident_expr("b")),
            then_body: vec![Stmt::Return {
                value: Some(ident_expr("a")),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Return {
                value: Some(ident_expr("b")),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "max", &[3, 7]).unwrap(), 7);
    assert_eq!(codegen::jit_call(&program, "max", &[7, 3]).unwrap(), 7);
    assert_eq!(codegen::jit_call(&program, "max", &[-10, -5]).unwrap(), -5);
}

// ── Boolean Logic: Multi-Condition ──────────────────────────────

#[test]
fn test_jit_call_boolean_or() {
    // bool_or(a, b): if a > 0 || b > 0 then 1 else 0
    let f = make_fn(
        "bool_or",
        vec!["a", "b"],
        vec![Stmt::If {
            condition: binop(
                binop(ident_expr("a"), BinOp::Gt, int_expr(0)),
                BinOp::Or,
                binop(ident_expr("b"), BinOp::Gt, int_expr(0)),
            ),
            then_body: vec![Stmt::Return {
                value: Some(int_expr(1)),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Return {
                value: Some(int_expr(0)),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "bool_or", &[1, 0]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "bool_or", &[0, 1]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "bool_or", &[0, 0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "bool_or", &[1, 1]).unwrap(), 1);
}

// ── Edge Cases ──────────────────────────────────────────────────

#[test]
fn test_jit_call_single_iteration_for_range() {
    // for i in 0..1 — should execute body exactly once
    let f = make_fn(
        "single_iter",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "acc".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::For {
                variable: "i".to_string(),
                iterable: Expr::Range {
                    start: Box::new(int_expr(0)),
                    end: Box::new(int_expr(1)),
                    span: dummy_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(ident_expr("acc")),
                    value: binop(ident_expr("acc"), BinOp::Add, int_expr(1)),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("acc")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "single_iter", &[]).unwrap(), 1);
}

#[test]
fn test_jit_call_large_loop_count() {
    // Sum 0..1000
    let f = make_fn(
        "sum_1000",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "acc".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::For {
                variable: "i".to_string(),
                iterable: Expr::Range {
                    start: Box::new(int_expr(0)),
                    end: Box::new(int_expr(1000)),
                    span: dummy_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(ident_expr("acc")),
                    value: binop(ident_expr("acc"), BinOp::Add, ident_expr("i")),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("acc")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    // 0+1+2+...+999 = 999*1000/2 = 499500
    assert_eq!(
        codegen::jit_call(&program, "sum_1000", &[]).unwrap(),
        499500
    );
}

#[test]
fn test_jit_call_identity_function() {
    let f = make_fn(
        "identity",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(ident_expr("x")),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "identity", &[0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "identity", &[42]).unwrap(), 42);
    assert_eq!(
        codegen::jit_call(&program, "identity", &[-100]).unwrap(),
        -100
    );
}

#[test]
fn test_jit_call_constant_function() {
    let f = make_fn(
        "always_42",
        vec![],
        vec![Stmt::Return {
            value: Some(int_expr(42)),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "always_42", &[]).unwrap(), 42);
}

// ── Bitwise Operations ──────────────────────────────────────────

#[test]
fn test_jit_call_bitwise_and() {
    let f = make_fn(
        "bit_and",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::BitAnd, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "bit_and", &[0xFF, 0x0F]).unwrap(),
        0x0F
    );
    assert_eq!(
        codegen::jit_call(&program, "bit_and", &[0, 0xFF]).unwrap(),
        0
    );
}

#[test]
fn test_jit_call_bitwise_or() {
    let f = make_fn(
        "bit_or",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::BitOr, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "bit_or", &[0xF0, 0x0F]).unwrap(),
        0xFF
    );
}

#[test]
fn test_jit_call_bitwise_xor() {
    let f = make_fn(
        "bit_xor",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::BitXor, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "bit_xor", &[0xFF, 0xFF]).unwrap(),
        0
    );
    assert_eq!(
        codegen::jit_call(&program, "bit_xor", &[0xFF, 0x00]).unwrap(),
        0xFF
    );
}

#[test]
fn test_jit_call_shift_left() {
    let f = make_fn(
        "shl_fn",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Shl, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "shl_fn", &[1, 4]).unwrap(), 16);
    assert_eq!(codegen::jit_call(&program, "shl_fn", &[3, 2]).unwrap(), 12);
}

// ── Exponentiation ──────────────────────────────────────────────

#[test]
fn test_jit_call_large_multiplication_chain() {
    // Tests multiply chains: a * a * a (cube)
    let f = make_fn(
        "cube",
        vec!["a"],
        vec![Stmt::Return {
            value: Some(binop(
                binop(ident_expr("a"), BinOp::Mul, ident_expr("a")),
                BinOp::Mul,
                ident_expr("a"),
            )),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "cube", &[10]).unwrap(), 1000);
    assert_eq!(codegen::jit_call(&program, "cube", &[3]).unwrap(), 27);
    assert_eq!(codegen::jit_call(&program, "cube", &[1]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "cube", &[0]).unwrap(), 0);
}

// ── Struct Field Access (via StructLit) ─────────────────────────

#[test]
fn test_codegen_print_integer_variable() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(12345),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::Print {
            expr: ident_expr("x"),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── AOT Compilation at Multiple Opt Levels ──────────────────────

#[test]
fn test_codegen_o2_compiles() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(10), BinOp::Mul, int_expr(20)),
        span: dummy_span(),
    }]);
    let output = "/tmp/hr_test_o2";
    let result = codegen::compile(&program, output, codegen::OptLevel::O2);
    assert!(result.is_ok(), "O2 compile failed: {:?}", result.err());
    std::fs::remove_file(output).expect("cleanup compiled binary");
}

#[test]
fn test_codegen_o3_compiles() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: binop(int_expr(99), BinOp::Add, int_expr(1)),
        span: dummy_span(),
    }]);
    let output = "/tmp/hr_test_o3";
    let result = codegen::compile(&program, output, codegen::OptLevel::O3);
    assert!(result.is_ok(), "O3 compile failed: {:?}", result.err());
    std::fs::remove_file(output).expect("cleanup compiled binary");
}

// ── Match with Ident Binding + Computation ──────────────────────

#[test]
fn test_jit_call_match_ident_with_arithmetic() {
    // f(n) { match n { x => return x * x + 1 } }
    let f = make_fn(
        "square_plus_one",
        vec!["n"],
        vec![Stmt::Match {
            scrutinee: ident_expr("n"),
            arms: vec![MatchArm {
                pattern: Pattern::Ident("x".to_string()),
                body: vec![Stmt::Return {
                    value: Some(binop(
                        binop(ident_expr("x"), BinOp::Mul, ident_expr("x")),
                        BinOp::Add,
                        int_expr(1),
                    )),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            }],
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "square_plus_one", &[5]).unwrap(),
        26
    );
    assert_eq!(
        codegen::jit_call(&program, "square_plus_one", &[0]).unwrap(),
        1
    );
}

// ── While with Multiple Exit Conditions ─────────────────────────

#[test]
fn test_jit_call_while_with_compound_condition() {
    // Find the first number > 100 that is divisible by 7
    let f = make_fn(
        "find_div7",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "n".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(101),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::While {
                condition: binop(
                    binop(ident_expr("n"), BinOp::Mod, int_expr(7)),
                    BinOp::Ne,
                    int_expr(0),
                ),
                body: vec![Stmt::Assignment {
                    target: Box::new(ident_expr("n")),
                    value: binop(ident_expr("n"), BinOp::Add, int_expr(1)),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("n")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "find_div7", &[]).unwrap(), 105);
}

// ── For Range Nested ────────────────────────────────────────────

#[test]
fn test_jit_call_nested_for_range_sum() {
    // sum of i*j for i in 0..n, j in 0..n
    let f = make_fn(
        "nested_sum",
        vec!["n"],
        vec![
            Stmt::VarDecl {
                name: "acc".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::For {
                variable: "i".to_string(),
                iterable: Expr::Range {
                    start: Box::new(int_expr(0)),
                    end: Box::new(ident_expr("n")),
                    span: dummy_span(),
                },
                body: vec![Stmt::For {
                    variable: "j".to_string(),
                    iterable: Expr::Range {
                        start: Box::new(int_expr(0)),
                        end: Box::new(ident_expr("n")),
                        span: dummy_span(),
                    },
                    body: vec![Stmt::Assignment {
                        target: Box::new(ident_expr("acc")),
                        value: binop(
                            ident_expr("acc"),
                            BinOp::Add,
                            binop(ident_expr("i"), BinOp::Mul, ident_expr("j")),
                        ),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                }],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("acc")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    // For n=3: sum of i*j for i,j in 0..3
    // 0*0+0*1+0*2+1*0+1*1+1*2+2*0+2*1+2*2 = 0+0+0+0+1+2+0+2+4 = 9
    assert_eq!(codegen::jit_call(&program, "nested_sum", &[3]).unwrap(), 9);
    assert_eq!(codegen::jit_call(&program, "nested_sum", &[0]).unwrap(), 0);
}

// ── Triangular Number ───────────────────────────────────────────

#[test]
fn test_jit_call_triangular_recursive() {
    // tri(n): if n <= 0 return 0; return n + tri(n-1)
    let tri_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "tri".to_string(),
        params: vec![Param {
            name: "n".to_string(),
            ty: HrType::Int,
            is_mutable: false,
            default_value: None,
            span: dummy_span(),
        }],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::If {
                condition: binop(ident_expr("n"), BinOp::Le, int_expr(0)),
                then_body: vec![Stmt::Return {
                    value: Some(int_expr(0)),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(binop(
                    ident_expr("n"),
                    BinOp::Add,
                    call_expr("tri", vec![binop(ident_expr("n"), BinOp::Sub, int_expr(1))]),
                )),
                span: dummy_span(),
            },
        ],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };

    let program = program_with_function(tri_fn);
    assert_eq!(codegen::jit_call(&program, "tri", &[10]).unwrap(), 55);
    assert_eq!(codegen::jit_call(&program, "tri", &[0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "tri", &[1]).unwrap(), 1);
}

// ── Print Multiple Values ───────────────────────────────────────
