//! Milestone 2 Iteration 2 Challenger 2: Adversarial Stress Tests for
//! Optimizer Checked Arithmetic, Boundary Values, Strength Reduction, and Statement Elimination
//!
//! Verifies:
//! 1. Checked arithmetic in `fold_int_binary`:
//!    - Exponentiation overflow (`2 ^_^ 63`, `2 ^_^ 64`, `10 ^_^ 20`, negative exponents, bounds).
//!    - Multiplication overflow (`i64::MAX * 2`, `i64::MIN * -1`, `i64::MAX * i64::MAX`).
//!    - Addition overflow (`i64::MAX + 1`, `i64::MAX + i64::MAX`, `i64::MIN + -1`).
//!    - Subtraction overflow (`i64::MIN - 1`, `i64::MAX - -1`).
//!    - Division / Modulo overflow and zero guards (`i64::MIN / -1`, `i64::MIN % -1`, `x / 0`, `x % 0`).
//! 2. Parity & Trapping between Unoptimized and Optimized Interpreter:
//!    - All overflow conditions trap with runtime error in BOTH `interpret` and `interpret_optimized`.
//!    - All valid arithmetic edge cases produce bit-identical results in BOTH execution modes.
//! 3. Statement Elimination Safety:
//!    - Unreferenced undefined identifiers (`missing_ident >_<`, `bogus_var >_<`) are NOT dropped.
//!    - Syntax/semantic checks in loop bodies (`grind i <-- 1..=3 { missing_ident >_< }`) are preserved.
//!    - Truly pure statements (`42 >_<`, `{{string}} >_<`) are eliminated in optimized AST.
//! 4. Strength Reduction:
//!    - Power-of-2 multiplications reduce to `Shl` (`x * 2^k -> x << k`).
//!    - Non-powers-of-2, negative numbers, 0, 1, and boundary powers are handled correctly.
//!    - Modulo power-of-2 reductions (`x % 2^k -> x & (2^k - 1)`).

use std::sync::Mutex;

use hr_lang::{
    ast::{BinOp, Expr, Item, Stmt},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    optimizer::{self, optimize_expr_for_test},
    parser::parse,
    span::Span,
};

static TEST_MUTEX: Mutex<()> = Mutex::new(());

fn make_span() -> Span {
    Span::new(1, 1, 0, 0)
}

fn eval_unoptimized(src: &str) -> Result<(Value, Vec<String>), String> {
    let tokens = tokenize(src).map_err(|e| format!("Lexer error: {:?}", e))?;
    let program = parse(tokens).map_err(|e| format!("Parser error: {:?}", e))?;
    let mut env = Env::new();
    match interpret_with_env(&program, &mut env) {
        Ok(val) => Ok((val, env.get_output().to_vec())),
        Err(err) => Err(format!("{:?}", err)),
    }
}

fn eval_optimized(src: &str) -> Result<(Value, Vec<String>), String> {
    let tokens = tokenize(src).map_err(|e| format!("Lexer error: {:?}", e))?;
    let mut program = parse(tokens).map_err(|e| format!("Parser error: {:?}", e))?;
    let mut env = Env::new();
    optimizer::optimize(&mut program);
    match interpret_with_env(&program, &mut env) {
        Ok(val) => Ok((val, env.get_output().to_vec())),
        Err(err) => Err(format!("{:?}", err)),
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 1. FOLD INT BINARY ARITHMETIC OVERFLOW SAFETY (AST Level)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_fold_int_binary_pow_overflow_rejection() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let overflow_cases = [
        (2i64, 63i64),
        (2i64, 64i64),
        (2i64, 100i64),
        (10i64, 20i64),
        (3i64, 40i64),
        (i64::MAX, 2i64),
        (-2i64, 64i64),
        (i64::MIN, 2i64),
    ];

    for (base, exp) in overflow_cases {
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: base,
                span: make_span(),
            }),
            op: BinOp::Pow,
            right: Box::new(Expr::IntLit {
                value: exp,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);
        assert!(
            matches!(expr, Expr::BinaryOp { op: BinOp::Pow, .. }),
            "fold_int_binary must NOT fold overflowing pow({base}, {exp}) into wrapped literal"
        );
    }
}

#[test]
fn test_fold_int_binary_pow_negative_and_excessive_exponent() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let invalid_exp_cases = [
        (2i64, -1i64),
        (2i64, -63i64),
        (10i64, -5i64),
        (2i64, (u32::MAX as i64) + 1),
        (2i64, i64::MAX),
    ];

    for (base, exp) in invalid_exp_cases {
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: base,
                span: make_span(),
            }),
            op: BinOp::Pow,
            right: Box::new(Expr::IntLit {
                value: exp,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);
        assert!(
            matches!(expr, Expr::BinaryOp { op: BinOp::Pow, .. }),
            "fold_int_binary must NOT fold pow({base}, {exp}) with negative or out-of-range exponent"
        );
    }
}

#[test]
fn test_fold_int_binary_pow_valid_boundary_cases() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let valid_cases = [
        (2i64, 62i64, 1i64 << 62),
        (2i64, 0i64, 1i64),
        (0i64, 0i64, 1i64),
        (0i64, 10i64, 0i64),
        (1i64, 63i64, 1i64),
        (-1i64, 2i64, 1i64),
        (-1i64, 3i64, -1i64),
        (-2i64, 63i64, i64::MIN),
    ];

    for (base, exp, expected) in valid_cases {
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: base,
                span: make_span(),
            }),
            op: BinOp::Pow,
            right: Box::new(Expr::IntLit {
                value: exp,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);
        match expr {
            Expr::IntLit { value, .. } => {
                assert_eq!(
                    value, expected,
                    "pow({base}, {exp}) should fold to {expected}"
                );
            }
            _ => panic!("Expected pow({base}, {exp}) to fold to IntLit({expected})"),
        }
    }
}

#[test]
fn test_fold_int_binary_mul_overflow_rejection() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let overflow_cases = [
        (i64::MAX, 2i64),
        (i64::MAX, i64::MAX),
        (i64::MIN, 2i64),
        (i64::MIN, -1i64),
        (i64::MIN, i64::MIN),
        ((i64::MAX / 2) + 1, 2i64),
        ((i64::MIN / 2) - 1, 2i64),
    ];

    for (lv, rv) in overflow_cases {
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: lv,
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: rv,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);
        assert!(
            matches!(expr, Expr::BinaryOp { op: BinOp::Mul, .. }),
            "fold_int_binary must NOT fold overflowing mul({lv}, {rv})"
        );
    }
}

#[test]
fn test_fold_int_binary_add_sub_overflow_rejection() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Additions that overflow i64
    let add_overflows = [
        (i64::MAX, 1i64),
        (i64::MAX, i64::MAX),
        (i64::MIN, -1i64),
        (i64::MIN, i64::MIN),
    ];
    for (lv, rv) in add_overflows {
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: lv,
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: rv,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);
        assert!(
            matches!(expr, Expr::BinaryOp { op: BinOp::Add, .. }),
            "fold_int_binary must NOT fold overflowing add({lv}, {rv})"
        );
    }

    // Subtractions that overflow i64
    let sub_overflows = [
        (i64::MIN, 1i64),
        (i64::MIN, i64::MAX),
        (i64::MAX, -1i64),
        (i64::MAX, i64::MIN),
    ];
    for (lv, rv) in sub_overflows {
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: lv,
                span: make_span(),
            }),
            op: BinOp::Sub,
            right: Box::new(Expr::IntLit {
                value: rv,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);
        assert!(
            matches!(expr, Expr::BinaryOp { op: BinOp::Sub, .. }),
            "fold_int_binary must NOT fold overflowing sub({lv}, {rv})"
        );
    }
}

#[test]
fn test_fold_int_binary_div_rem_edge_cases() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Division by zero
    let mut div_zero = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 100,
            span: make_span(),
        }),
        op: BinOp::Div,
        right: Box::new(Expr::IntLit {
            value: 0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr_for_test(&mut div_zero);
    assert!(
        matches!(div_zero, Expr::BinaryOp { op: BinOp::Div, .. }),
        "Division by zero must not fold"
    );

    // Remainder by zero
    let mut rem_zero = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 100,
            span: make_span(),
        }),
        op: BinOp::Mod,
        right: Box::new(Expr::IntLit {
            value: 0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr_for_test(&mut rem_zero);
    assert!(
        matches!(rem_zero, Expr::BinaryOp { op: BinOp::Mod, .. }),
        "Modulo by zero must not fold"
    );

    // i64::MIN / -1 overflows
    let mut div_overflow = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: i64::MIN,
            span: make_span(),
        }),
        op: BinOp::Div,
        right: Box::new(Expr::IntLit {
            value: -1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr_for_test(&mut div_overflow);
    assert!(
        matches!(div_overflow, Expr::BinaryOp { op: BinOp::Div, .. }),
        "i64::MIN / -1 must not fold"
    );

    // i64::MIN % -1 overflows
    let mut rem_overflow = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: i64::MIN,
            span: make_span(),
        }),
        op: BinOp::Mod,
        right: Box::new(Expr::IntLit {
            value: -1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr_for_test(&mut rem_overflow);
    assert!(
        matches!(rem_overflow, Expr::BinaryOp { op: BinOp::Mod, .. }),
        "i64::MIN % -1 must not fold"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// 2. UNOPTIMIZED VS OPTIMIZED INTERPRETER PARITY & TRAPPING
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_interpreter_pow_overflow_traps_both_modes() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let sources = [
        ("2 ^_^ 63", "fr x ~> 2 ^_^ 63 >_<"),
        ("2 ^_^ 64", "fr x ~> 2 ^_^ 64 >_<"),
        ("10 ^_^ 20", "fr x ~> 10 ^_^ 20 >_<"),
        ("negative exp", "fr x ~> 2 ^_^ (0 -_- 1) >_<"),
        ("excessive exp", "fr x ~> 2 ^_^ 5000000000 >_<"),
    ];

    for (desc, src) in sources {
        let unopt_res = eval_unoptimized(src);
        assert!(
            unopt_res.is_err(),
            "Unoptimized execution must trap on {desc}: got {:?}",
            unopt_res
        );

        let opt_res = eval_optimized(src);
        assert!(
            opt_res.is_err(),
            "Optimized execution must trap on {desc}: got {:?}",
            opt_res
        );
    }
}

#[test]
fn test_interpreter_arithmetic_overflow_traps_both_modes() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let overflow_sources = [
        ("add overflow", "fr x ~> 9223372036854775807 +_+ 1 >_<"),
        (
            "sub overflow",
            "fr x ~> (0 -_- 9223372036854775807 -_- 1) -_- 1 >_<",
        ),
        ("mul overflow", "fr x ~> 9223372036854775807 *_* 2 >_<"),
        (
            "mul min neg1",
            "fr x ~> (0 -_- 9223372036854775807 -_- 1) *_* (0 -_- 1) >_<",
        ),
        ("div zero", "fr x ~> 42 /_/ 0 >_<"),
        ("mod zero", "fr x ~> 42 %_% 0 >_<"),
    ];

    for (desc, src) in overflow_sources {
        let unopt_res = eval_unoptimized(src);
        assert!(
            unopt_res.is_err(),
            "Unoptimized execution must trap on {desc}: got {:?}",
            unopt_res
        );

        let opt_res = eval_optimized(src);
        assert!(
            opt_res.is_err(),
            "Optimized execution must trap on {desc}: got {:?}",
            opt_res
        );
    }
}

#[test]
fn test_interpreter_valid_edge_cases_differential_parity() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let test_scripts = [
        "ngl 2 ^_^ 62 >_<",
        "ngl 2 ^_^ 0 >_<",
        "ngl 0 ^_^ 0 >_<",
        "ngl 1 ^_^ 100 >_<",
        "ngl 9223372036854775807 -_- 1 >_<",
        "ngl (0 -_- 9223372036854775807 -_- 1) +_+ 1 >_<",
        "ngl 4611686018427387903 *_* 2 >_<",
        "ngl (0 -_- 9223372036854775807 -_- 1) /_/ 1 >_<",
        "ngl (0 -_- 9223372036854775807 -_- 1) /_/ (0 -_- 1) >_<",
        "ngl (0 -_- 9223372036854775807 -_- 1) %_% (0 -_- 1) >_<",
        "ngl 9223372036854775807 /_/ 9223372036854775807 >_<",
        "ngl 9223372036854775807 %_% 9223372036854775807 >_<",
    ];

    for src in test_scripts {
        let unopt_out = eval_unoptimized(src).expect("Unoptimized failed");
        let opt_out = eval_optimized(src).expect("Optimized failed");
        assert_eq!(
            unopt_out.1, opt_out.1,
            "Differential mismatch on script: {src}"
        );
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 3. STATEMENT ELIMINATION SAFETY
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_statement_elimination_preserves_undefined_identifiers() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Standalone identifier lookup that does not exist
    let src1 = "tease >_<";
    let unopt_res1 = eval_unoptimized(src1);
    assert!(
        unopt_res1.is_err(),
        "Unoptimized must fail on undefined identifier 'tease'"
    );
    let opt_res1 = eval_optimized(src1);
    assert!(
        opt_res1.is_err(),
        "Optimized must NOT eliminate undefined identifier 'tease'"
    );

    let src2 = "unresolved_audit_ident_12345 >_<";
    let unopt_res2 = eval_unoptimized(src2);
    assert!(unopt_res2.is_err());
    let opt_res2 = eval_optimized(src2);
    assert!(
        opt_res2.is_err(),
        "Optimized must NOT eliminate undefined identifier"
    );

    // Inside loop body
    let loop_src = r#"
        grind i <-- 1..=3 {uwu}
            tease >_<
        {owo}
    "#;
    let unopt_loop = eval_unoptimized(loop_src);
    assert!(unopt_loop.is_err());
    let opt_loop = eval_optimized(loop_src);
    assert!(
        opt_loop.is_err(),
        "Loop body with undefined identifier must trap in optimized execution"
    );
}

#[test]
fn test_statement_elimination_safely_drops_pure_literals() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let src = r#"
        42 >_<
        3.14159 >_<
        {{pure discardable string}} >_<
        jk keep ~> 100 >_<
        ngl keep >_<
    "#;

    let (_unopt_val, unopt_out) = eval_unoptimized(src).expect("Unoptimized failed");
    let (_opt_val, opt_out) = eval_optimized(src).expect("Optimized failed");
    assert_eq!(unopt_out, vec!["100"]);
    assert_eq!(opt_out, vec!["100"]);

    // AST verification: pure literals eliminated
    let tokens = tokenize(src).unwrap();
    let mut program = parse(tokens).unwrap();
    optimizer::optimize(&mut program);

    let mut expr_stmt_count = 0;
    for item in &program.items {
        if let Item::Stmt(Stmt::ExprStmt { .. }) = item {
            expr_stmt_count += 1;
        }
    }
    assert_eq!(
        expr_stmt_count, 0,
        "Pure literal expression statements must be eliminated from AST"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// 4. STRENGTH REDUCTION AND ARITHMETIC BOUNDARIES
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_strength_reduction_multiplication_power_of_two() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let powers = [
        2i64,
        4,
        8,
        16,
        32,
        64,
        128,
        256,
        512,
        1024,
        65536,
        1 << 30,
        1 << 62,
    ];

    for pow in powers {
        let expected_shift = pow.trailing_zeros() as i64;

        // x * 2^k
        let mut e1 = Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: pow,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut e1);
        match e1 {
            Expr::BinaryOp {
                op: BinOp::Shl,
                right,
                ..
            } => {
                if let Expr::IntLit { value, .. } = *right {
                    assert_eq!(value, expected_shift);
                } else {
                    panic!("Expected IntLit shift for pow={pow}");
                }
            }
            _ => panic!("Expected Shl for pow={pow}"),
        }

        // 2^k * x (commutative)
        let mut e2 = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: pow,
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut e2);
        match e2 {
            Expr::BinaryOp {
                op: BinOp::Shl,
                right,
                ..
            } => {
                if let Expr::IntLit { value, .. } = *right {
                    assert_eq!(value, expected_shift);
                } else {
                    panic!("Expected IntLit shift for pow={pow}");
                }
            }
            _ => panic!("Expected Shl for pow={pow}"),
        }
    }
}

#[test]
fn test_strength_reduction_non_powers_and_negatives_not_reduced() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let non_powers = [
        0i64,
        1,
        3,
        5,
        6,
        7,
        9,
        10,
        15,
        100,
        -1,
        -2,
        -4,
        -8,
        -16,
        i64::MAX,
        i64::MIN,
    ];

    for val in non_powers {
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: val,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);

        // Value 0 folds to 0 (if pure, but Ident is preserved or x * 0 -> 0), Value 1 folds to x
        if val == 1 {
            assert!(matches!(expr, Expr::Ident { .. }));
        } else if val == 0 {
            // x * 0 is either 0 or x * 0
            assert!(matches!(
                expr,
                Expr::IntLit { value: 0, .. } | Expr::BinaryOp { op: BinOp::Mul, .. }
            ));
        } else {
            assert!(
                !matches!(expr, Expr::BinaryOp { op: BinOp::Shl, .. }),
                "Value {val} must NOT be strength-reduced to Shl"
            );
        }
    }
}

#[test]
fn test_strength_reduction_modulo_power_of_two() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let powers = [2i64, 4, 8, 16, 32, 64, 128, 256, 512, 1024];

    for pow in powers {
        let expected_mask = pow - 1;
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::Ident {
                    name: "x".to_string(),
                    span: make_span(),
                }),
                op: BinOp::BitAnd,
                right: Box::new(Expr::IntLit {
                    value: i64::MAX,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            op: BinOp::Mod,
            right: Box::new(Expr::IntLit {
                value: pow,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimize_expr_for_test(&mut expr);
        match expr {
            Expr::BinaryOp {
                op: BinOp::BitAnd,
                right,
                ..
            } => {
                if let Expr::IntLit { value, .. } = *right {
                    assert_eq!(value, expected_mask);
                } else {
                    panic!("Expected IntLit mask for pow={pow}");
                }
            }
            _ => panic!("Expected BitAnd for pow={pow}"),
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 5. DIFFERENTIAL FUZZING / ORACLE COMPARISON
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_differential_fuzzing_checked_arithmetic_oracle() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Adversarial boundary candidates
    let candidates = [
        0i64,
        1,
        -1,
        2,
        -2,
        3,
        -3,
        10,
        -10,
        62,
        63,
        64,
        (1i64 << 31) - 1,
        -(1i64 << 31),
        (1i64 << 32) - 1,
        -(1i64 << 32),
        (1i64 << 62) - 1,
        -(1i64 << 62),
        i64::MAX - 1,
        i64::MAX,
        i64::MIN + 1,
        i64::MIN,
    ];

    let ops = [
        BinOp::Add,
        BinOp::Sub,
        BinOp::Mul,
        BinOp::Div,
        BinOp::Mod,
        BinOp::Pow,
    ];

    for &lv in &candidates {
        for &rv in &candidates {
            for &op in &ops {
                // Compute Rust Oracle result
                let oracle: Option<i64> = match op {
                    BinOp::Add => lv.checked_add(rv),
                    BinOp::Sub => lv.checked_sub(rv),
                    BinOp::Mul => lv.checked_mul(rv),
                    BinOp::Div => {
                        if rv == 0 {
                            None
                        } else {
                            lv.checked_div(rv)
                        }
                    }
                    BinOp::Mod => {
                        if rv == 0 {
                            None
                        } else {
                            lv.checked_rem(rv)
                        }
                    }
                    BinOp::Pow => {
                        if rv < 0 || rv > (u32::MAX as i64) {
                            None
                        } else {
                            lv.checked_pow(rv as u32)
                        }
                    }
                    _ => unreachable!(),
                };

                // Test fold_int_binary via optimize_expr_for_test
                let mut expr = Expr::BinaryOp {
                    left: Box::new(Expr::IntLit {
                        value: lv,
                        span: make_span(),
                    }),
                    op,
                    right: Box::new(Expr::IntLit {
                        value: rv,
                        span: make_span(),
                    }),
                    span: make_span(),
                };
                optimize_expr_for_test(&mut expr);

                match oracle {
                    Some(expected_val) => {
                        // Must fold to the exact expected value
                        match expr {
                            Expr::IntLit { value, .. } => {
                                assert_eq!(
                                    value, expected_val,
                                    "Mismatch for {lv} {:?} {rv}: expected {expected_val}, got {value}",
                                    op
                                );
                            }
                            _ => panic!(
                                "Expected {lv} {:?} {rv} to fold to IntLit({expected_val}), got {:?}",
                                op, expr
                            ),
                        }
                    }
                    None => {
                        // Overflow or invalid: must NOT fold to an IntLit!
                        assert!(
                            matches!(expr, Expr::BinaryOp { .. }),
                            "fold_int_binary must NOT fold invalid/overflowing {lv} {:?} {rv} into literal",
                            op
                        );
                    }
                }
            }
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 6. STATEMENT ELIMINATION ON COMPLEX/NESTED IMPURE EXPRESSIONS
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_statement_elimination_preserves_nested_undefined_identifiers() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let nested_scripts = [
        "100 +_+ tease >_<",
        "tease *_* 42 >_<",
        "(10 +_+ 20) -_- tease >_<",
        "!> tease >_<",
        "[1, 2, tease] >_<",
    ];

    for src in nested_scripts {
        let unopt_res = eval_unoptimized(src);
        assert!(
            unopt_res.is_err(),
            "Unoptimized execution must error on undefined variable in '{src}'"
        );

        let opt_res = eval_optimized(src);
        assert!(
            opt_res.is_err(),
            "Optimized execution must NOT eliminate statement containing undefined variable in '{src}'"
        );
    }
}

#[test]
fn test_statement_elimination_preserves_function_call_side_effects() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let src = r#"
        jk flag ~> 0 >_<
        cook side_effect || ~> d-_-b {uwu}
            ngl {{CALLED}} >_<
            cooked 42 >_<
        {owo}

        side_effect // >_<
    "#;

    let (_unopt_val, unopt_out) = eval_unoptimized(src).expect("Unoptimized failed");
    let (_opt_val, opt_out) = eval_optimized(src).expect("Optimized failed");

    assert_eq!(unopt_out, vec!["CALLED"]);
    assert_eq!(opt_out, vec!["CALLED"]);

    // AST verification: function call expression statement must NOT be eliminated
    let tokens = tokenize(src).unwrap();
    let mut program = parse(tokens).unwrap();
    optimizer::optimize(&mut program);

    let mut found_call = false;
    for item in &program.items {
        if let Item::Stmt(Stmt::ExprStmt { expr, .. }) = item {
            if matches!(expr, Expr::Call { .. }) {
                found_call = true;
            }
        }
    }
    assert!(
        found_call,
        "Impure Call statement must NOT be eliminated by optimizer"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// 7. RUNTIME STRENGTH REDUCTION DIFFERENTIAL EXECUTION
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_runtime_strength_reduction_differential_execution() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let test_programs = [
        "fr x ~> 15 >_< fr y ~> x *_* 2 >_< ngl y >_<",
        "fr x ~> 25 >_< fr y ~> x *_* 16 >_< ngl y >_<",
        "fr x ~> 100 >_< fr y ~> 8 *_* x >_< ngl y >_<",
        "fr x ~> 4611686018427387903 >_< fr y ~> x *_* 2 >_< ngl y >_<",
        "fr x ~> 100 >_< fr y ~> x %_% 8 >_< ngl y >_<",
        "fr x ~> 255 >_< fr y ~> x %_% 16 >_< ngl y >_<",
        "fr x ~> 1024 >_< fr y ~> x %_% 64 >_< ngl y >_<",
    ];

    for src in test_programs {
        let unopt = eval_unoptimized(src).expect("Unoptimized failed");
        let opt = eval_optimized(src).expect("Optimized failed");
        assert_eq!(
            unopt.1, opt.1,
            "Runtime parity failed for strength reduction script: {src}"
        );
    }
}
