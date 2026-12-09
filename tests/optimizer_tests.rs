//! Integration tests for the HR-Lang optimizer: constant folding, dead branch
//! elimination, and the optimized interpretation pipeline.

use hr_lang::{
    ast::{BinOp, Expr, UnaryOp},
    interpreter::{env::Env, interpret_optimized, interpret_with_env, value::Value},
    lexer::tokenize,
    optimizer,
    parser::parse,
    span::Span,
};

/// Full pipeline: parse, optimize, interpret with output capture.
fn run_optimized(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let mut program = parse(tokens).expect("parser failed");
    optimizer::optimize(&mut program);
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

/// Full pipeline via `interpret_optimized` (convenience wrapper).
fn run_interpret_optimized(src: &str) -> Value {
    let tokens = tokenize(src).expect("lexer failed");
    let mut program = parse(tokens).expect("parser failed");
    interpret_optimized(&mut program).expect("interpreter failed")
}

/// Full pipeline WITHOUT optimization, for comparison.
fn run_unoptimized(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

fn make_span() -> Span {
    Span::new(0, 0, 0, 0)
}

// ── Constant folding: Integer arithmetic ────────────────────────

#[test]
fn test_optimizer_fold_int_subtraction() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 10,
            span: make_span(),
        }),
        op: BinOp::Sub,
        right: Box::new(Expr::IntLit {
            value: 3,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 7),
        _ => panic!("Expected IntLit after folding subtraction, got {expr:?}"),
    }
}

#[test]
fn test_optimizer_fold_int_multiplication() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 6,
            span: make_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::IntLit {
            value: 7,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 42),
        _ => panic!("Expected IntLit after folding multiplication"),
    }
}

#[test]
fn test_optimizer_fold_int_division() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 20,
            span: make_span(),
        }),
        op: BinOp::Div,
        right: Box::new(Expr::IntLit {
            value: 4,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 5),
        _ => panic!("Expected IntLit after folding division"),
    }
}

#[test]
fn test_optimizer_fold_int_modulo() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 17,
            span: make_span(),
        }),
        op: BinOp::Mod,
        right: Box::new(Expr::IntLit {
            value: 5,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 2),
        _ => panic!("Expected IntLit after folding modulo"),
    }
}

#[test]
fn test_optimizer_fold_int_power() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 2,
            span: make_span(),
        }),
        op: BinOp::Pow,
        right: Box::new(Expr::IntLit {
            value: 10,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 1024),
        _ => panic!("Expected IntLit after folding power"),
    }
}

// ── Constant folding: Comparisons ───────────────────────────────

#[test]
fn test_optimizer_fold_int_comparison_lt() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 3,
            span: make_span(),
        }),
        op: BinOp::Lt,
        right: Box::new(Expr::IntLit {
            value: 5,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(value, "3 < 5 should be true"),
        _ => panic!("Expected BoolLit after folding comparison"),
    }
}

#[test]
fn test_optimizer_fold_int_comparison_eq() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 42,
            span: make_span(),
        }),
        op: BinOp::Eq,
        right: Box::new(Expr::IntLit {
            value: 42,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(value, "42 == 42 should be true"),
        _ => panic!("Expected BoolLit after folding equality"),
    }
}

// ── Constant folding: Bitwise operations ────────────────────────

#[test]
fn test_optimizer_fold_bitwise_and() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 0xFF,
            span: make_span(),
        }),
        op: BinOp::BitAnd,
        right: Box::new(Expr::IntLit {
            value: 0x0F,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 0x0F),
        _ => panic!("Expected IntLit after folding bitwise AND"),
    }
}

#[test]
fn test_optimizer_fold_shift_left() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 1,
            span: make_span(),
        }),
        op: BinOp::Shl,
        right: Box::new(Expr::IntLit {
            value: 8,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 256),
        _ => panic!("Expected IntLit after folding shift left"),
    }
}

// ── Constant folding: Float operations ──────────────────────────

#[test]
fn test_optimizer_fold_float_add() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::FloatLit {
            value: "1.5".to_string(),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::FloatLit {
            value: "2.5".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::FloatLit { value, .. } => assert_eq!(value, "4.0"),
        _ => panic!("Expected FloatLit after folding float addition"),
    }
}

#[test]
fn test_optimizer_fold_float_comparison() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::FloatLit {
            value: "3.14".to_string(),
            span: make_span(),
        }),
        op: BinOp::Gt,
        right: Box::new(Expr::FloatLit {
            value: "2.71".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(value, "3.14 > 2.71 should be true"),
        _ => panic!("Expected BoolLit after folding float comparison"),
    }
}

// ── Constant folding: Boolean operations ────────────────────────

#[test]
fn test_optimizer_fold_bool_and() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BoolLit {
            value: true,
            span: make_span(),
        }),
        op: BinOp::And,
        right: Box::new(Expr::BoolLit {
            value: false,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(!value, "true && false should be false"),
        _ => panic!("Expected BoolLit after folding boolean AND"),
    }
}

#[test]
fn test_optimizer_fold_bool_or() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BoolLit {
            value: false,
            span: make_span(),
        }),
        op: BinOp::Or,
        right: Box::new(Expr::BoolLit {
            value: true,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(value, "false || true should be true"),
        _ => panic!("Expected BoolLit after folding boolean OR"),
    }
}

// ── Constant folding: Unary operations ──────────────────────────

#[test]
fn test_optimizer_fold_unary_neg_int() {
    let mut expr = Expr::UnaryOp {
        op: UnaryOp::Neg,
        operand: Box::new(Expr::IntLit {
            value: 42,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, -42),
        _ => panic!("Expected IntLit after folding negation"),
    }
}

#[test]
fn test_optimizer_fold_unary_bitnot() {
    let mut expr = Expr::UnaryOp {
        op: UnaryOp::BitNot,
        operand: Box::new(Expr::IntLit {
            value: 0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, -1),
        _ => panic!("Expected IntLit after folding bitwise NOT"),
    }
}

// ── Constant folding: String operations ─────────────────────────

#[test]
fn test_optimizer_fold_string_equality() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::StringLit {
            value: "hello".to_string(),
            span: make_span(),
        }),
        op: BinOp::Eq,
        right: Box::new(Expr::StringLit {
            value: "hello".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(value, "\"hello\" == \"hello\" should be true"),
        _ => panic!("Expected BoolLit after folding string equality"),
    }
}

#[test]
fn test_optimizer_fold_string_inequality() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::StringLit {
            value: "foo".to_string(),
            span: make_span(),
        }),
        op: BinOp::Ne,
        right: Box::new(Expr::StringLit {
            value: "bar".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(value, "\"foo\" != \"bar\" should be true"),
        _ => panic!("Expected BoolLit after folding string inequality"),
    }
}

// ── Safety: no fold on division by zero ─────────────────────────

#[test]
fn test_optimizer_no_fold_float_division_by_zero() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::FloatLit {
            value: "1.0".to_string(),
            span: make_span(),
        }),
        op: BinOp::Div,
        right: Box::new(Expr::FloatLit {
            value: "0.0".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    assert!(
        matches!(expr, Expr::BinaryOp { .. }),
        "Should NOT fold float division by zero"
    );
}

#[test]
fn test_optimizer_no_fold_modulo_by_zero() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 10,
            span: make_span(),
        }),
        op: BinOp::Mod,
        right: Box::new(Expr::IntLit {
            value: 0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    assert!(
        matches!(expr, Expr::BinaryOp { .. }),
        "Should NOT fold modulo by zero"
    );
}

// ── Nested constant folding ─────────────────────────────────────

#[test]
fn test_optimizer_fold_deeply_nested() {
    // ((1 + 2) * (3 + 4)) - 1 = 20
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 1,
                    span: make_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 2,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 3,
                    span: make_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 4,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Sub,
        right: Box::new(Expr::IntLit {
            value: 1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 20),
        _ => panic!("Expected IntLit after deeply nested folding, got {expr:?}"),
    }
}

// ── End-to-end: optimized vs unoptimized produce same results ───

#[test]
fn test_optimizer_e2e_constant_expression() {
    let src = "ngl 2 +_+ 3 >_<";
    let (_, out_opt) = run_optimized(src);
    let (_, out_plain) = run_unoptimized(src);
    assert_eq!(
        out_opt, out_plain,
        "Optimized and unoptimized should produce same output"
    );
    assert_eq!(out_opt, vec!["5"]);
}

#[test]
fn test_optimizer_e2e_nested_constant() {
    // (2 + 3) * 4 => 20
    let src = "ngl (2 +_+ 3) *_* 4 >_<";
    let (_, out) = run_optimized(src);
    assert_eq!(out, vec!["20"]);
}

#[test]
fn test_optimizer_e2e_with_variable_preserves_behavior() {
    let src = "jk x ~> 10 >_< jk y ~> x +_+ 5 >_< ngl y >_<";
    let (_, out_opt) = run_optimized(src);
    let (_, out_plain) = run_unoptimized(src);
    assert_eq!(out_opt, out_plain);
    assert_eq!(out_opt, vec!["15"]);
}

#[test]
fn test_optimizer_e2e_string_concat() {
    let src = r#"ngl {{hello}} o_o {{ world}} >_<"#;
    let (_, out) = run_optimized(src);
    assert_eq!(out, vec!["hello world"]);
}

#[test]
fn test_optimizer_e2e_dead_branch_true() {
    // vibe love -> always true, should take this branch
    let src = "vibe love {uwu} ngl {{taken}} >_< {owo} mid {uwu} ngl {{dead}} >_< {owo}";
    let (_, out) = run_optimized(src);
    assert_eq!(out, vec!["taken"]);
}

#[test]
fn test_optimizer_e2e_dead_branch_false() {
    // vibe nah -> always false, should take vanilla
    let src = "vibe nah {uwu} ngl {{dead}} >_< {owo} mid {uwu} ngl {{taken}} >_< {owo}";
    let (_, out) = run_optimized(src);
    assert_eq!(out, vec!["taken"]);
}

#[test]
fn test_optimizer_e2e_dead_branch_false_no_else() {
    // vibe nah -> always false, no vanilla block, nothing should print
    let src = "vibe nah {uwu} ngl {{dead}} >_< {owo}";
    let (_, out) = run_optimized(src);
    assert!(
        out.is_empty(),
        "No output expected when dead branch is eliminated"
    );
}

#[test]
fn test_optimizer_e2e_dead_branch_curious_chain() {
    // vibe nah -> skip, curious love -> take
    let src = "vibe nah {uwu} ngl {{dead1}} >_< {owo} hold love {uwu} ngl {{taken}} >_< {owo} mid {uwu} ngl {{dead2}} >_< {owo}";
    let (_, out) = run_optimized(src);
    assert_eq!(out, vec!["taken"]);
}

// ── Interpret optimized convenience function ────────────────────

#[test]
fn test_interpret_optimized_convenience() {
    let val = run_interpret_optimized("jk x ~> 2 +_+ 3 >_<");
    assert!(
        matches!(val, Value::Void),
        "Last stmt is a decl, returns Void"
    );
}

#[test]
fn test_checked_interp_optimizer_preserves_i64_overflow_errors() {
    let eq = hr_lang::lexer::token::LIT_EQUAL;
    let cases = [
        "fr d-_-b m ~> 9223372036854775807 >_<\nngl (m *_* 2) >_<\n".to_string(),
        "fr d-_-b m ~> 9223372036854775807 >_<\nngl ((m +_+ 1) -_- 1) >_<\n".to_string(),
        "jk d-_-b m ~> 9223372036854775807 >_<\nngl (m *_* 2) >_<\n".to_string(),
        "jk d-_-b m ~> 9223372036854775807 >_<\nngl (2 *_* m) >_<\n".to_string(),
        "jk d-_-b m ~> 9223372036854775807 >_<\nngl ((m +_+ 1) -_- 1) >_<\n".to_string(),
        "jk d-_-b m ~> 9223372036854775807 >_<\nngl ((m +_+ 1) +_+ (0 -_- 1)) >_<\n".to_string(),
        "jk d-_-b lo ~> (0 -_- 9223372036854775807) -_- 1 >_<\nngl ((lo -_- 1) +_+ 1) >_<\n"
            .to_string(),
        "jk d-_-b lo ~> (0 -_- 9223372036854775807) -_- 1 >_<\nngl ((lo -_- 1) -_- (0 -_- 1)) >_<\n"
            .to_string(),
        format!("jk d-_-b m ~> 9223372036854775807 >_<\nngl ((m +_+ 1) {eq} (m +_+ 2)) >_<\n"),
        format!("jk d-_-b m ~> 9223372036854775807 >_<\nngl ((m +_+ 1) {eq} m) >_<\n"),
    ];

    for (idx, src) in cases.iter().enumerate() {
        let mut prog = parse(tokenize(src).expect("lex")).expect("parse");
        let interp_res = hr_lang::interpreter::interpret_optimized(&mut prog);
        assert!(
            interp_res.is_err(),
            "case {idx} must raise checked overflow error via interpret_optimized:\n{src}"
        );

        let cli_prog =
            hr_lang::cli::compile_pipeline_for_interp(src, "overflow_check.hr").expect("pipeline");
        let cli_res = hr_lang::interpreter::interpret(&cli_prog);
        assert!(
            cli_res.is_err(),
            "case {idx} must raise checked overflow error via compile_pipeline_for_interp:\n{src}"
        );
    }
}
