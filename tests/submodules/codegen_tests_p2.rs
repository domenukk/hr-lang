use super::*;

#[test]
fn test_jit_call_loop_with_break() {
    // f(n) { var i = 0; loop { if i >= n { break } i = i + 1 } return i }
    let f = make_fn(
        "count_to",
        vec!["n"],
        vec![
            Stmt::VarDecl {
                name: "i".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(0),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::Loop {
                body: vec![
                    Stmt::If {
                        condition: binop(ident_expr("i"), BinOp::Ge, ident_expr("n")),
                        then_body: vec![Stmt::Break {
                            value: None,
                            span: dummy_span(),
                        }],
                        else_if_clauses: vec![],
                        else_body: None,
                        span: dummy_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(ident_expr("i")),
                        value: binop(ident_expr("i"), BinOp::Add, int_expr(1)),
                        span: dummy_span(),
                    },
                ],
                span: dummy_span(),
            },
            Stmt::Return {
                value: Some(ident_expr("i")),
                span: dummy_span(),
            },
        ],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "count_to", &[5]).unwrap(), 5);
    assert_eq!(codegen::jit_call(&program, "count_to", &[0]).unwrap(), 0);
}

// ── For Loop Tests ──────────────────────────────────────────────

#[test]
fn test_jit_call_for_range_sum() {
    // sum_range(n) { var acc = 0; for i in 0..n { acc = acc + i } return acc }
    let f = make_fn(
        "sum_range",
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
    assert_eq!(codegen::jit_call(&program, "sum_range", &[5]).unwrap(), 10); // 0+1+2+3+4
    assert_eq!(codegen::jit_call(&program, "sum_range", &[1]).unwrap(), 0); // just 0
}

// ── If/Else-If Tests ────────────────────────────────────────────

#[test]
fn test_jit_call_if_else_returns_correct_branch() {
    // classify(n) { if n > 0 { return 1 } else { return -1 } }
    let f = make_fn(
        "classify",
        vec!["n"],
        vec![Stmt::If {
            condition: binop(ident_expr("n"), BinOp::Gt, int_expr(0)),
            then_body: vec![Stmt::Return {
                value: Some(int_expr(1)),
                span: dummy_span(),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Return {
                value: Some(int_expr(-1)),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "classify", &[5]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "classify", &[-3]).unwrap(), -1);
}

#[test]
fn test_jit_call_else_if_chain() {
    // classify(n): if n > 0 return 1, else if n == 0 return 0, else return -1
    let f = make_fn(
        "classify3",
        vec!["n"],
        vec![Stmt::If {
            condition: binop(ident_expr("n"), BinOp::Gt, int_expr(0)),
            then_body: vec![Stmt::Return {
                value: Some(int_expr(1)),
                span: dummy_span(),
            }],
            else_if_clauses: vec![(
                binop(ident_expr("n"), BinOp::Eq, int_expr(0)),
                vec![Stmt::Return {
                    value: Some(int_expr(0)),
                    span: dummy_span(),
                }],
            )],
            else_body: Some(vec![Stmt::Return {
                value: Some(int_expr(-1)),
                span: dummy_span(),
            }]),
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "classify3", &[5]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "classify3", &[0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "classify3", &[-3]).unwrap(), -1);
}

// ── Match / Pattern Matching Tests ──────────────────────────────

use hr_lang::ast::{MatchArm, Pattern};

#[test]
fn test_jit_call_match_literal_patterns() {
    // f(n) { match n { 1 => return 10, 2 => return 20, _ => return 0 } }
    let f = make_fn(
        "match_lit",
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
    assert_eq!(codegen::jit_call(&program, "match_lit", &[1]).unwrap(), 10);
    assert_eq!(codegen::jit_call(&program, "match_lit", &[2]).unwrap(), 20);
    assert_eq!(codegen::jit_call(&program, "match_lit", &[999]).unwrap(), 0);
}

#[test]
fn test_jit_call_match_wildcard_binds() {
    // f(n) { match n { x => return x + 1 } }
    let f = make_fn(
        "inc",
        vec!["n"],
        vec![Stmt::Match {
            scrutinee: ident_expr("n"),
            arms: vec![MatchArm {
                pattern: Pattern::Ident("x".to_string()),
                body: vec![Stmt::Return {
                    value: Some(binop(ident_expr("x"), BinOp::Add, int_expr(1))),
                    span: dummy_span(),
                }],
                span: dummy_span(),
            }],
            span: dummy_span(),
        }],
    );

    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "inc", &[41]).unwrap(), 42);
}

// ── Comparison Tests ────────────────────────────────────────────

#[test]
fn test_jit_call_comparison_operators() {
    // Create separate functions for each comparison
    let lt_fn = make_fn(
        "is_lt",
        vec!["a", "b"],
        vec![Stmt::If {
            condition: binop(ident_expr("a"), BinOp::Lt, ident_expr("b")),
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

    let program = program_with_function(lt_fn);
    assert_eq!(codegen::jit_call(&program, "is_lt", &[3, 5]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "is_lt", &[5, 3]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "is_lt", &[5, 5]).unwrap(), 0);
}

// ── Boolean Logic Tests ─────────────────────────────────────────

#[test]
fn test_jit_call_boolean_and() {
    let f = make_fn(
        "bool_and",
        vec!["a", "b"],
        vec![Stmt::If {
            condition: binop(
                binop(ident_expr("a"), BinOp::Gt, int_expr(0)),
                BinOp::And,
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
    assert_eq!(codegen::jit_call(&program, "bool_and", &[1, 1]).unwrap(), 1);
    assert_eq!(codegen::jit_call(&program, "bool_and", &[1, 0]).unwrap(), 0);
    assert_eq!(codegen::jit_call(&program, "bool_and", &[0, 1]).unwrap(), 0);
}

// ── String Operations Tests ─────────────────────────────────────

#[test]
fn test_codegen_string_literal() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: Expr::StringLit {
                value: "hello".to_string(),
                span: dummy_span(),
            },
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
        "String literal codegen failed: {:?}",
        result.err()
    );
}

#[test]
fn test_codegen_string_print() {
    let program = program_with_main(vec![Stmt::Print {
        expr: Expr::StringLit {
            value: "test output".to_string(),
            span: dummy_span(),
        },
        span: dummy_span(),
    }]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok());
}

// ── Cast Tests ──────────────────────────────────────────────────

#[test]
fn test_codegen_cast_compiles() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "x".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(42),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::ExprStmt {
            expr: Expr::Cast {
                value: Box::new(ident_expr("x")),
                target_type: HrType::Str,
                span: dummy_span(),
            },
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(result.is_ok(), "Cast codegen failed: {:?}", result.err());
}

// ── Nested Control Flow Tests ───────────────────────────────────

#[test]
fn test_jit_call_nested_loops() {
    // Compute n*m using nested loops
    let f = make_fn(
        "mul_loop",
        vec!["n", "m"],
        vec![
            Stmt::VarDecl {
                name: "result".to_string(),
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
            Stmt::While {
                condition: binop(ident_expr("i"), BinOp::Lt, ident_expr("n")),
                body: vec![
                    Stmt::Assignment {
                        target: Box::new(ident_expr("result")),
                        value: binop(ident_expr("result"), BinOp::Add, ident_expr("m")),
                        span: dummy_span(),
                    },
                    Stmt::Assignment {
                        target: Box::new(ident_expr("i")),
                        value: binop(ident_expr("i"), BinOp::Add, int_expr(1)),
                        span: dummy_span(),
                    },
                ],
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
        codegen::jit_call(&program, "mul_loop", &[3, 4]).unwrap(),
        12
    );
    assert_eq!(codegen::jit_call(&program, "mul_loop", &[0, 5]).unwrap(), 0);
}

// ── String Concatenation Tests ──────────────────────────────────

#[test]
fn test_codegen_string_concat() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "greeting".to_string(),
            ty: Some(HrType::Str),
            value: binop(
                Expr::StringLit {
                    value: "hello ".to_string(),
                    span: dummy_span(),
                },
                BinOp::Concat,
                Expr::StringLit {
                    value: "world".to_string(),
                    span: dummy_span(),
                },
            ),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::Print {
            expr: ident_expr("greeting"),
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "String concat codegen failed: {:?}",
        result.err()
    );
}

#[test]
fn test_codegen_multi_string_concat() {
    // "a" o_o "b" o_o "c"
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: binop(
                binop(
                    Expr::StringLit {
                        value: "a".to_string(),
                        span: dummy_span(),
                    },
                    BinOp::Concat,
                    Expr::StringLit {
                        value: "b".to_string(),
                        span: dummy_span(),
                    },
                ),
                BinOp::Concat,
                Expr::StringLit {
                    value: "c".to_string(),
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
        "Multi string concat failed: {:?}",
        result.err()
    );
}

// ── Module-Qualified Call Tests ─────────────────────────────────

/// Helper: make a module-qualified call expression (e.g. log::info).
fn module_call(module: &str, func: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        callee: Box::new(Expr::PathExpr {
            segments: vec![module.to_string(), func.to_string()],
            span: dummy_span(),
        }),
        args,
        labels: vec![],
        span: dummy_span(),
    }
}

#[test]
fn test_codegen_module_call_log_info_compiles() {
    // Module calls require the runtime library at link time, so we test AOT compilation.
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: module_call(
            "log",
            "info",
            vec![Expr::StringLit {
                value: "test log message".to_string(),
                span: dummy_span(),
            }],
        ),
        span: dummy_span(),
    }]);
    let output = "/tmp/hr_test_module_log_info";
    let result = codegen::compile(&program, output, codegen::OptLevel::O0);
    assert!(
        result.is_ok(),
        "Module call log::info compile failed: {:?}",
        result.err()
    );
    std::fs::remove_file(output).expect("cleanup compiled binary");
}

#[test]
fn test_codegen_module_call_log_warn_compiles() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: module_call(
            "log",
            "warn",
            vec![Expr::StringLit {
                value: "test warning".to_string(),
                span: dummy_span(),
            }],
        ),
        span: dummy_span(),
    }]);
    let output = "/tmp/hr_test_module_log_warn";
    let result = codegen::compile(&program, output, codegen::OptLevel::O0);
    assert!(
        result.is_ok(),
        "Module call log::warn compile failed: {:?}",
        result.err()
    );
    std::fs::remove_file(output).expect("cleanup compiled binary");
}

#[test]
fn test_codegen_module_call_log_error_compiles() {
    let program = program_with_main(vec![Stmt::ExprStmt {
        expr: module_call(
            "log",
            "error",
            vec![Expr::StringLit {
                value: "test error".to_string(),
                span: dummy_span(),
            }],
        ),
        span: dummy_span(),
    }]);
    let output = "/tmp/hr_test_module_log_error";
    let result = codegen::compile(&program, output, codegen::OptLevel::O0);
    assert!(
        result.is_ok(),
        "Module call log::error compile failed: {:?}",
        result.err()
    );
    std::fs::remove_file(output).expect("cleanup compiled binary");
}

// ── Match with Ok/Err Pattern Tests ─────────────────────────────

#[test]
fn test_codegen_match_ok_pattern() {
    // match nice(42) { nice(x) => return x, dang(_) => return -1 }
    let f = make_fn(
        "test_ok",
        vec![],
        vec![Stmt::Match {
            scrutinee: Expr::Ok {
                value: Box::new(int_expr(42)),
                span: dummy_span(),
            },
            arms: vec![
                MatchArm {
                    pattern: Pattern::Ok(Box::new(Pattern::Ident("x".to_string()))),
                    body: vec![Stmt::Return {
                        value: Some(ident_expr("x")),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Err(Box::new(Pattern::Wildcard)),
                    body: vec![Stmt::Return {
                        value: Some(int_expr(-1)),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
            ],
            span: dummy_span(),
        }],
    );
    let program = program_with_function(f);
    assert_eq!(codegen::jit_call(&program, "test_ok", &[]).unwrap(), 42);
}

#[test]
fn test_codegen_match_err_pattern_compiles() {
    // Match on Err pattern — bindings extract pointer-typed payloads internally,
    // so we test AOT compilation rather than JIT return-value assertions.
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "result".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(0),
            is_mutable: true,
            span: dummy_span(),
        },
        Stmt::Match {
            scrutinee: Expr::Err {
                value: Box::new(int_expr(99)),
                span: dummy_span(),
            },
            arms: vec![
                MatchArm {
                    pattern: Pattern::Ok(Box::new(Pattern::Wildcard)),
                    body: vec![Stmt::Assignment {
                        target: Box::new(ident_expr("result")),
                        value: int_expr(1),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
                MatchArm {
                    pattern: Pattern::Err(Box::new(Pattern::Wildcard)),
                    body: vec![Stmt::Assignment {
                        target: Box::new(ident_expr("result")),
                        value: int_expr(2),
                        span: dummy_span(),
                    }],
                    span: dummy_span(),
                },
            ],
            span: dummy_span(),
        },
    ]);
    let result = codegen::jit_run(&program);
    assert!(
        result.is_ok(),
        "Match Err pattern failed: {:?}",
        result.err()
    );
}

// ── For Range with Continue Tests ───────────────────────────────

#[test]
fn test_jit_call_for_range_with_continue() {
    // Sum only even numbers in 0..n using continue to skip odds
    let f = make_fn(
        "sum_even",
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
                body: vec![
                    // if i % 2 != 0 { continue }
                    Stmt::If {
                        condition: binop(
                            binop(ident_expr("i"), BinOp::Mod, int_expr(2)),
                            BinOp::Ne,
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
    // 0..10 evens: 0+2+4+6+8 = 20
    assert_eq!(codegen::jit_call(&program, "sum_even", &[10]).unwrap(), 20);
    // 0..5 evens: 0+2+4 = 6
    assert_eq!(codegen::jit_call(&program, "sum_even", &[5]).unwrap(), 6);
}

#[test]
fn test_jit_call_for_range_with_break() {
    // Sum elements but break when i >= 3
    let f = make_fn(
        "sum_until_3",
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
                body: vec![
                    Stmt::If {
                        condition: binop(ident_expr("i"), BinOp::Ge, int_expr(3)),
                        then_body: vec![Stmt::Break {
                            value: None,
                            span: dummy_span(),
                        }],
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
    // 0+1+2 = 3 (breaks when i=3)
    assert_eq!(
        codegen::jit_call(&program, "sum_until_3", &[100]).unwrap(),
        3
    );
    // n=2: 0+1 = 1 (never reaches break)
    assert_eq!(codegen::jit_call(&program, "sum_until_3", &[2]).unwrap(), 1);
}

// ── Cast / Type Conversion Tests ────────────────────────────────

#[test]
fn test_codegen_cast_int_to_string() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "n".to_string(),
            ty: Some(HrType::Int),
            value: int_expr(42),
            is_mutable: false,
            span: dummy_span(),
        },
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: Expr::Cast {
                value: Box::new(ident_expr("n")),
                target_type: HrType::Str,
                span: dummy_span(),
            },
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
        "Int to string cast failed: {:?}",
        result.err()
    );
}

#[test]
fn test_codegen_cast_negative_int_to_string() {
    let program = program_with_main(vec![
        Stmt::VarDecl {
            name: "s".to_string(),
            ty: Some(HrType::Str),
            value: Expr::Cast {
                value: Box::new(int_expr(-999)),
                target_type: HrType::Str,
                span: dummy_span(),
            },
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
        "Negative int to string cast failed: {:?}",
        result.err()
    );
}

// ── Edge Case Tests ─────────────────────────────────────────────

#[test]
fn test_jit_call_zero_iterations_for_range() {
    // for i in 0..0 — should not execute body
    let f = make_fn(
        "zero_range",
        vec![],
        vec![
            Stmt::VarDecl {
                name: "acc".to_string(),
                ty: Some(HrType::Int),
                value: int_expr(42),
                is_mutable: true,
                span: dummy_span(),
            },
            Stmt::For {
                variable: "i".to_string(),
                iterable: Expr::Range {
                    start: Box::new(int_expr(0)),
                    end: Box::new(int_expr(0)),
                    span: dummy_span(),
                },
                body: vec![Stmt::Assignment {
                    target: Box::new(ident_expr("acc")),
                    value: int_expr(0),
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
    // Body never runs, acc stays 42
    assert_eq!(codegen::jit_call(&program, "zero_range", &[]).unwrap(), 42);
}
