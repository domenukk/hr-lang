use super::*;

#[test]
fn test_jit_call_negative_number_arithmetic() {
    let f = make_fn(
        "neg_arith",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Add, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "neg_arith", &[-5, 3]).unwrap(),
        -2
    );
    assert_eq!(
        codegen::jit_call(&program, "neg_arith", &[-10, -20]).unwrap(),
        -30
    );
}

#[test]
fn test_jit_call_deeply_nested_expression() {
    // ((((1 + 2) * 3) - 4) / 5) = (9 - 4) / 5 = 1
    let f = make_fn(
        "nested",
        vec![],
        vec![Stmt::Return {
            value: Some(binop(
                binop(
                    binop(
                        binop(int_expr(1), BinOp::Add, int_expr(2)),
                        BinOp::Mul,
                        int_expr(3),
                    ),
                    BinOp::Sub,
                    int_expr(4),
                ),
                BinOp::Div,
                int_expr(5),
            )),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "nested", &[]).unwrap(), 1);
}

#[test]
fn test_jit_call_mutual_recursion() {
    // is_even(n): if n == 0 return 1; return is_odd(n-1)
    // is_odd(n):  if n == 0 return 0; return is_even(n-1)
    let is_even = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "is_even".to_string(),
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
                condition: binop(ident_expr("n"), BinOp::Eq, int_expr(0)),
                then_body: vec![Stmt::Return {
                    value: Some(int_expr(1)),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(call_expr(
                    "is_odd",
                    vec![binop(ident_expr("n"), BinOp::Sub, int_expr(1))],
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

    let is_odd = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "is_odd".to_string(),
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
                condition: binop(ident_expr("n"), BinOp::Eq, int_expr(0)),
                then_body: vec![Stmt::Return {
                    value: Some(int_expr(0)),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(call_expr(
                    "is_even",
                    vec![binop(ident_expr("n"), BinOp::Sub, int_expr(1))],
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

    let program = Program {
        items: vec![
            Item::Function(is_even),
            Item::Function(is_odd),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Void),
                body: vec![],
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: dummy_span(),
            }),
        ],
    };
    assert_eq!(codegen::jit_call(&program, "is_even", &[4]).unwrap(), 1); // 4 is even
    assert_eq!(codegen::jit_call(&program, "is_even", &[5]).unwrap(), 0); // 5 is not even
    assert_eq!(codegen::jit_call(&program, "is_odd", &[3]).unwrap(), 1); // 3 is odd
    assert_eq!(codegen::jit_call(&program, "is_odd", &[0]).unwrap(), 0); // 0 is not odd
}

#[test]
fn test_jit_call_multiple_match_arms_with_fallthrough() {
    // Test that non-matching arms are properly skipped
    // f(n) { match n { 1 => 10, 2 => 20, 3 => 30, 4 => 40, 5 => 50, _ => 0 } }
    let f = make_fn(
        "match_many",
        vec!["n"],
        vec![Stmt::Match {
            scrutinee: ident_expr("n"),
            arms: vec![
                MatchArm {
                    pattern: Pattern::Literal(int_expr(1)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(10)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(2)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(20)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(3)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(30)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(4)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(40)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Literal(int_expr(5)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(50)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![Stmt::Return {
                        value: Some(int_expr(0)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
            ],
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "match_many", &[1]).unwrap(), 10);
    assert_eq!(codegen::jit_call(&program, "match_many", &[3]).unwrap(), 30);
    assert_eq!(codegen::jit_call(&program, "match_many", &[5]).unwrap(), 50);
    assert_eq!(
        codegen::jit_call(&program, "match_many", &[999]).unwrap(),
        0
    );
}

// ── Loop with Continue Tests ────────────────────────────────────

#[test]
fn test_jit_call_loop_with_continue_and_break() {
    // Count from 0, skip even numbers, sum odds until acc >= 25
    // f() { var acc=0, i=0; loop { i=i+1; if i>10 {break} if i%2==0 {continue} acc=acc+i } return acc }
    let f = make_fn(
        "sum_odds_to_10",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "acc".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "i".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::Loop {
                body: vec![
                    Stmt::Assignment {
                        target: Box::new(ident_expr("i")),
                        value: binop(ident_expr("i"), BinOp::Add, int_expr(1)),
                        span: dummy_span(),
                    },
                    Stmt::If {
                        condition: binop(ident_expr("i"), BinOp::Gt, int_expr(10)),
                        then_body: vec![Stmt::Break {
                            value: None,
                            span: dummy_span(),
                        }],
                        else_if_clauses: vec![],
                        else_body: None,
                        span: dummy_span(),
                    },
                    Stmt::If {
                        condition: binop(
                            binop(ident_expr("i"), BinOp::Mod, int_expr(2)),
                            BinOp::Eq,
                            int_expr(0),
                        ),
                        then_body: vec![Stmt::Continue { span: dummy_span() }],
                        else_if_clauses: vec![],
                        else_body: None,
                        span: dummy_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(ident_expr("acc")),
                        value: binop(ident_expr("acc"), BinOp::Add, ident_expr("i")),
                        span: dummy_span(),
                    },
                ],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("acc")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    // 1+3+5+7+9 = 25
    assert_eq!(
        codegen::jit_call(&program, "sum_odds_to_10", &[]).unwrap(),
        25
    );
}

// ── Multiple Variable Mutation Tests ────────────────────────────

#[test]
fn test_jit_call_swap_variables() {
    // Simulate swap: a, b = b, a using a temp
    let f = make_fn(
        "swap_sum",
        vec!["a", "b"],
        vec![
            Stmt::VarDecl {
                name: "x".to_string(),
                ty: Some(HrType::Int),
                value: ident_expr("a"),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "y".to_string(),
                ty: Some(HrType::Int),
                value: ident_expr("b"),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::VarDecl {
                name: "tmp".to_string(),
                ty: Some(HrType::Int),
                value: ident_expr("x"),
                is_mutable: false,
                span: dummy_span(),
            },
            Stmt::Assignment {
                target: Box::new(ident_expr("x")),
                value: ident_expr("y"),
                span: dummy_span(),
            },
            Stmt::Assignment {
                target: Box::new(ident_expr("y")),
                value: ident_expr("tmp"),
                span: dummy_span(),
            },
            // Return x * 10 + y to verify the swap
            Stmt::Return {
                value: Some(binop(
                    binop(ident_expr("x"), BinOp::Mul, int_expr(10)),
                    BinOp::Add,
                    ident_expr("y"),
                )),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    // swap(3, 7) => x=7, y=3, return 7*10+3=73
    assert_eq!(
        codegen::jit_call(&program, "swap_sum", &[3, 7]).unwrap(),
        73
    );
    // swap(1, 2) => x=2, y=1, return 21
    assert_eq!(
        codegen::jit_call(&program, "swap_sum", &[1, 2]).unwrap(),
        21
    );
}

// ── GCD (Euclidean Algorithm) ───────────────────────────────────

#[test]
fn test_jit_call_gcd() {
    let gcd_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "gcd".to_string(),
        params: vec![
            Param {
                name: "a".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,
                span: dummy_span(),
            },
            Param {
                name: "b".to_string(),
                ty: HrType::Int,
                is_mutable: false,
                default_value: None,
                span: dummy_span(),
            },
        ],
        return_type: Some(HrType::Int),
        body: vec![
            Stmt::If {
                condition: binop(ident_expr("b"), BinOp::Eq, int_expr(0)),
                then_body: vec![Stmt::Return {
                    value: Some(ident_expr("a")),
                    span: dummy_span(),
                }],
                else_if_clauses: vec![],
                else_body: None,
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(call_expr(
                    "gcd",
                    vec![
                        ident_expr("b"),
                        binop(ident_expr("a"), BinOp::Mod, ident_expr("b")),
                    ],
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

    let program = program_with_function(gcd_fn);
    assert_eq!(codegen::jit_call(&program, "gcd", &[48, 18]).unwrap(), 6);
    assert_eq!(codegen::jit_call(&program, "gcd", &[100, 10]).unwrap(), 10);
    assert_eq!(codegen::jit_call(&program, "gcd", &[7, 13]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "gcd", &[0, 5]).unwrap(), 5);
}

// ── Power Function (Iterative) ──────────────────────────────────

#[test]
fn test_jit_call_power_iterative() {
    // pow(base, exp): var result=1; for i in 0..exp { result = result * base } return result
    let f = make_fn(
        "power",
        vec!["base", "exp"],
        vec![
            Stmt::VarDecl {
                name: "result".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(1),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::For {
                variable: "i".to_string(),
                iterable: Expr::Range {
                    start: Box::new(int_expr(0)),
                    end: Box::new(ident_expr("exp")),
                    span: dummy_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(ident_expr("result")),
                    value: binop(ident_expr("result"), BinOp::Mul, ident_expr("base")),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("result")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "power", &[2, 10]).unwrap(),
        1024
    );
    assert_eq!(codegen::jit_call(&program, "power", &[3, 3]).unwrap(), 27);
    assert_eq!(codegen::jit_call(&program, "power", &[5, 0]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "power", &[1, 100]).unwrap(), 1);
}

// ── Regression: Bug 2 — And/Or short-circuit evaluation ─────────

#[test]
fn test_jit_call_and_short_circuits_on_false() {
    // `and_test(a, b)`: if a &&> b then return 1 else return 0
    // When a=0 (false), b should NOT be evaluated (short-circuit).
    // We can only test correctness here (value-wise), not side-effect avoidance,
    // but the key thing is the correct result when lhs is false.
    let f = make_fn(
        "and_test",
        vec!["a", "b"],
        vec![Stmt::If {
            condition: binop(
                binop(ident_expr("a"), BinOp::Ne, int_expr(0)),
                BinOp::And,
                binop(ident_expr("b"), BinOp::Ne, int_expr(0)),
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
    // Both true -> 1
    assert_eq!(codegen::jit_call(&program, "and_test", &[1, 1]).unwrap(), 1);
    // First false -> 0 (short-circuit)
    assert_eq!(codegen::jit_call(&program, "and_test", &[0, 1]).unwrap(), 0);
    // Second false -> 0
    assert_eq!(codegen::jit_call(&program, "and_test", &[1, 0]).unwrap(), 0);
    // Both false -> 0
    assert_eq!(codegen::jit_call(&program, "and_test", &[0, 0]).unwrap(), 0);
}

#[test]
fn test_jit_call_or_short_circuits_on_true() {
    // `or_test(a, b)`: if a ||> b then return 1 else return 0
    let f = make_fn(
        "or_test",
        vec!["a", "b"],
        vec![Stmt::If {
            condition: binop(
                binop(ident_expr("a"), BinOp::Ne, int_expr(0)),
                BinOp::Or,
                binop(ident_expr("b"), BinOp::Ne, int_expr(0)),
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
    // Both true -> 1 (short-circuit: only first evaluated)
    assert_eq!(codegen::jit_call(&program, "or_test", &[1, 1]).unwrap(), 1);
    // First true -> 1 (short-circuit)
    assert_eq!(codegen::jit_call(&program, "or_test", &[1, 0]).unwrap(), 1);
    // Second true -> 1
    assert_eq!(codegen::jit_call(&program, "or_test", &[0, 1]).unwrap(), 1);
    // Both false -> 0
    assert_eq!(codegen::jit_call(&program, "or_test", &[0, 0]).unwrap(), 0);
}

// ── Regression: Bug 6 — Arithmetic shift right ──────────────────

#[test]
fn test_jit_call_arithmetic_shift_right_preserves_sign() {
    // -8 >> 1 should be -4 (arithmetic shift), not a large positive number (logical shift)
    let f = make_fn(
        "ashr_test",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Shr, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(
        codegen::jit_call(&program, "ashr_test", &[-8, 1]).unwrap(),
        -4
    );
    assert_eq!(
        codegen::jit_call(&program, "ashr_test", &[-16, 2]).unwrap(),
        -4
    );
    // Positive numbers should still work fine
    assert_eq!(
        codegen::jit_call(&program, "ashr_test", &[16, 2]).unwrap(),
        4
    );
}

// ── Task 1: Compiled Mode Integration Tests ─────────────────────

// ── String Operations in Compiled Mode ──────────────────────────

#[test]
fn test_codegen_string_variable_and_print() {
    // Declare a string variable and print it
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "msg".to_string(),
            ty: Some(HrType::Str),
            value: Expr::StringLit {
                value: "compiled string test".to_string(),
                span: dummy_span(),
            },
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::Print {
            expr: ident_expr("msg"),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String variable + print failed: {:?}",
        result.err()
    );
}

#[test]
fn test_codegen_empty_string_concat() {
    // Concat empty strings: "" o_o ""
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: binop(
                Expr::StringLit {
                    value: String::new(),
                    span: dummy_span(),
                },
                BinOp::Concat,
                Expr::StringLit {
                    value: String::new(),
                    span: dummy_span(),
                },
            ),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::Print {
            expr: ident_expr("s"),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "Empty string concat failed: {:?}",
        result.err()
    );
}

#[test]
fn test_codegen_string_concat_with_variable() {
    // var a = "hello "; var b = "world"; var c = a o_o b; print c;
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "a".to_string(),
            ty: Some(HrType::Str),
            value: Expr::StringLit {
                value: "hello ".to_string(),
                span: dummy_span(),
            },
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::VarDecl {
            name: "b".to_string(),
            ty: Some(HrType::Str),
            value: Expr::StringLit {
                value: "world".to_string(),
                span: dummy_span(),
            },
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::VarDecl {
            name: "c".to_string(),
            ty: Some(HrType::Str),
            value: binop(ident_expr("a"), BinOp::Concat, ident_expr("b")),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::Print {
            expr: ident_expr("c"),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String concat with variable failed: {:?}",
        result.err()
    );
}

// ── Nested Function Calls ───────────────────────────────────────

#[test]
fn test_jit_call_nested_function_calls() {
    // add(a, b) = a + b; call add(add(1, 2), add(3, 4)) => 10
    let add_fn = make_fn(
        "add",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Add, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let outer_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "nested_call".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr(
                "add",
                vec![
                    call_expr("add", vec![int_expr(1), int_expr(2)]),
                    call_expr("add", vec![int_expr(3), int_expr(4)]),
                ],
            )),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = Program {
        items: vec![
            Item::Function(add_fn),
            Item::Function(outer_fn),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Void),
                body: vec![],
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: dummy_span(),
            }),
        ],
    };
    assert_eq!(codegen::jit_call(&program, "nested_call", &[]).unwrap(), 10);
}

#[test]
fn test_jit_call_triple_nested_function_calls() {
    // add(add(add(1, 2), 3), 4) => 10
    let add_fn = make_fn(
        "add",
        vec!["a", "b"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("a"), BinOp::Add, ident_expr("b"))),
            span: dummy_span(),
        }],
    );
    let deep_fn = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: "deep_nest".to_string(),
        params: vec![],
        return_type: Some(HrType::Int),
        body: vec![Stmt::Return {
            value: Some(call_expr(
                "add",
                vec![
                    call_expr(
                        "add",
                        vec![
                            call_expr("add", vec![int_expr(1), int_expr(2)]),
                            int_expr(3),
                        ],
                    ),
                    int_expr(4),
                ],
            )),
            span: dummy_span(),
        }],
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: dummy_span(),
    };
    let program = Program {
        items: vec![
            Item::Function(add_fn),
            Item::Function(deep_fn),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Void),
                body: vec![],
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: dummy_span(),
            }),
        ],
    };
    assert_eq!(codegen::jit_call(&program, "deep_nest", &[]).unwrap(), 10);
}

// ── Multiple Functions Calling Each Other ───────────────────────

#[test]
fn test_jit_call_chain_of_functions() {
    // inc(x) = x + 1; double(x) = x * 2; inc_then_double(x) = double(inc(x))
    let inc_fn = make_fn(
        "inc",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Add, int_expr(1))),
            span: dummy_span(),
        }],
    );
    let double_fn = make_fn(
        "double",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(binop(ident_expr("x"), BinOp::Mul, int_expr(2))),
            span: dummy_span(),
        }],
    );
    let composed_fn = make_fn(
        "inc_then_double",
        vec!["x"],
        vec![Stmt::Return {
            value: Some(call_expr(
                "double",
                vec![call_expr("inc", vec![ident_expr("x")])],
            )),
            span: dummy_span(),
        }],
    );
    let program = Program {
        items: vec![
            Item::Function(inc_fn),
            Item::Function(double_fn),
            Item::Function(composed_fn),
            Item::Function(FunctionDecl {
                slob_limit: None,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                name: "main".to_string(),
                params: vec![],
                return_type: Some(HrType::Void),
                body: vec![],
                is_public: false,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: dummy_span(),
            }),
        ],
    };
    // inc_then_double(5) = double(inc(5)) = double(6) = 12
    assert_eq!(
        codegen::jit_call(&program, "inc_then_double", &[5]).unwrap(),
        12
    );
    // inc_then_double(0) = double(inc(0)) = double(1) = 2
    assert_eq!(
        codegen::jit_call(&program, "inc_then_double", &[0]).unwrap(),
        2
    );
}

// ── Complex If/Else Chains ──────────────────────────────────────
