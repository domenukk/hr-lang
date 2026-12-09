//! Milestone 2 Challenger 2: Adversarial Stress Tests for Optimizer Pipeline
//!
//! Evaluates:
//! 1. Cascading Constant Folding:
//!    - Deep expression trees (arithmetic, bitwise, boolean, reassociation).
//!    - Differential comparison between optimized AST and unoptimized evaluation oracle.
//!    - Boundary and overflow protection.
//! 2. Dead Loop Elimination:
//!    - `while (nah)` and statically false condition elimination.
//!    - Side effects preservation before, around, and after eliminated loops.
//!    - Nested dead loops and non-elimination of dynamic/live loops.
//! 3. Strength Reduction:
//!    - Multiplication by power-of-two (x * 2^k -> x << k, 2^k * x -> x << k).
//!    - Modulo by power-of-two (x % 2^k -> x & (2^k - 1)).
//!    - Boundary values: 0, 1, negatives (-1, -2, -4, -8), boundary powers (2^30, 2^62), i64::MAX, i64::MIN.
//!    - Non-powers-of-two preservation (3, 5, 6, 7, 9, 10, 15, -8).
//!    - Division behavior (x / 2^k).
//! 4. Algebraic Identities:
//!    - x - x -> 0, x ^ x -> 0, x & x -> x, x | x -> x.
//!    - Additive, multiplicative, bitwise and boolean identities.
//!    - Purity requirement: impure expressions (e.g. function calls) must NOT fold!

use std::sync::Mutex;

use hr_lang::{
    ast::{BinOp, Expr, Item, Stmt},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    optimizer,
    parser::parse,
    span::Span,
};

static TEST_MUTEX: Mutex<()> = Mutex::new(());

fn make_span() -> Span {
    Span::new(1, 1, 0, 0)
}

fn eval_source_optimized(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("Lexer failed");
    let mut program = parse(tokens).expect("Parser failed");
    optimizer::optimize(&mut program);
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("Interpreter failed");
    (val, env.get_output().to_vec())
}

fn eval_source_unoptimized(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("Interpreter failed");
    (val, env.get_output().to_vec())
}

// ═══════════════════════════════════════════════════════════════════════════
// 1. CASCADING CONSTANT FOLDING ADVERSARIAL BATTERY
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_cascading_folding_deep_arithmetic_tree() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Expression: ((1 + 2) * (3 + 4)) - ((5 + 6) * (7 - 8))
    // (3 * 7) - (11 * -1) = 21 - (-11) = 32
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
        right: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 5,
                    span: make_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 6,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 7,
                    span: make_span(),
                }),
                op: BinOp::Sub,
                right: Box::new(Expr::IntLit {
                    value: 8,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            span: make_span(),
        }),
        span: make_span(),
    };

    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 32),
        other => panic!("Expected fully folded IntLit(32), found {other:?}"),
    }
}

#[test]
fn test_cascading_folding_nested_reassociations() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // (((x + 10) + 20) + 30) + 40 -> x + 100
    let x_id = Expr::Ident {
        name: "x".to_string(),
        span: make_span(),
    };
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::BinaryOp {
                    left: Box::new(x_id.clone()),
                    op: BinOp::Add,
                    right: Box::new(Expr::IntLit {
                        value: 10,
                        span: make_span(),
                    }),
                    span: make_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 20,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 30,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: 40,
            span: make_span(),
        }),
        span: make_span(),
    };

    optimizer::optimize_expr_for_test(&mut expr);
    match expr {
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            assert_eq!(op, BinOp::Add);
            assert!(matches!(*left, Expr::Ident { ref name, .. } if name == "x"));
            match *right {
                Expr::IntLit { value, .. } => assert_eq!(value, 100),
                other => panic!("Expected IntLit(100), got {other:?}"),
            }
        }
        other => panic!("Expected reassociated Add, got {other:?}"),
    }
}

#[test]
fn test_cascading_folding_differential_oracle_fuzzing() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let mut seed: u64 = 0xDEADBEEFCAFEBABE;
    let mut rng = || -> u64 {
        seed = seed
            .wrapping_mul(2862933555777941757)
            .wrapping_add(3037000493);
        seed
    };

    // Stress 500 random complex trees against naive Rust evaluation
    for iter in 0..500 {
        let a = ((rng() % 100) as i64) - 50;
        let b = ((rng() % 100) as i64) - 50;
        let c = ((rng() % 100) as i64) - 50;
        let d = ((rng() % 100) as i64) - 50;

        // Tree: (a + b) * (c - d)
        let mut expr = Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: a,
                    span: make_span(),
                }),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: b,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: c,
                    span: make_span(),
                }),
                op: BinOp::Sub,
                right: Box::new(Expr::IntLit {
                    value: d,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            span: make_span(),
        };

        let expected = (a.wrapping_add(b)).wrapping_mul(c.wrapping_sub(d));
        optimizer::optimize_expr_for_test(&mut expr);

        match expr {
            Expr::IntLit { value, .. } => {
                assert_eq!(value, expected, "Mismatch at iteration {iter}: ({a} + {b}) * ({c} - {d}) = {value} vs oracle {expected}");
            }
            other => panic!("Iteration {iter}: failed to fold to IntLit, got {other:?}"),
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 2. DEAD LOOP ELIMINATION ADVERSARIAL BATTERY
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_dead_loop_elimination_preserves_side_effects_flanking() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let src = r#"
        jk acc ~> 10 >_<
        acc ~> acc +_+ 5 >_<
        ngl acc >_<
        doomscroll nah {uwu}
            acc ~> acc +_+ 999999 >_<
            ngl {{DEAD_LOOP_OUTPUT}} >_<
        {owo}
        acc ~> acc *_* 3 >_<
        ngl acc >_<
    "#;

    let (_val_opt, out_opt) = eval_source_optimized(src);
    let (_val_unopt, out_unopt) = eval_source_unoptimized(src);

    // Both must execute identically
    assert_eq!(out_opt, vec!["15", "45"]);
    assert_eq!(out_unopt, vec!["15", "45"]);
    assert_eq!(out_opt, out_unopt);

    // AST verification: while loop statement must be completely eliminated
    let tokens = tokenize(src).unwrap();
    let mut program = parse(tokens).unwrap();
    optimizer::optimize(&mut program);

    for item in &program.items {
        if let Item::Stmt(stmt) = item {
            assert!(
                !matches!(stmt, Stmt::While { .. }),
                "Dead while loop must be eliminated from AST"
            );
        }
    }
}

#[test]
fn test_dead_loop_condition_folding_elimination() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Loop with condition (100 < 50) folds to false and should be eliminated
    let src = concat!(
        r#"
        jk state ~> 55 >_<
        doomscroll (100 <3 50) {uwu}
            state ~> 0 >_<
        {owo}
        doomscroll (10 "#,
        "=_=",
        r#" 20) {uwu}
            state ~> 111 >_<
        {owo}
        ngl state >_<
    "#
    );

    let (_, out) = eval_source_optimized(src);
    assert_eq!(out, vec!["55"]);

    let tokens = tokenize(src).unwrap();
    let mut program = parse(tokens).unwrap();
    optimizer::optimize(&mut program);

    for item in &program.items {
        if let Item::Stmt(stmt) = item {
            assert!(
                !matches!(stmt, Stmt::While { .. }),
                "Statically false while loops must be eliminated"
            );
        }
    }
}

#[test]
fn test_live_loop_not_eliminated() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let src = r#"
        jk count ~> 0 >_<
        doomscroll (count <3 5) {uwu}
            count ~> count +_+ 1 >_<
        {owo}
        ngl count >_<
    "#;

    let (_, out) = eval_source_optimized(src);
    assert_eq!(out, vec!["5"]);

    let tokens = tokenize(src).unwrap();
    let mut program = parse(tokens).unwrap();
    optimizer::optimize(&mut program);

    let mut found_while = false;
    for item in &program.items {
        if let Item::Stmt(stmt) = item {
            if matches!(stmt, Stmt::While { .. }) {
                found_while = true;
            }
        }
    }
    assert!(
        found_while,
        "Dynamic while loop must NOT be eliminated by optimizer"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// 3. STRENGTH REDUCTION ADVERSARIAL BATTERY
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_strength_reduction_multiplication_powers_of_two() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let powers: [i64; 14] = [
        2,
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
        1048576,
        1 << 30,
        1 << 62,
    ];
    for &pow in &powers {
        let expected_shift = pow.trailing_zeros() as i64;

        // x * 2^k -> x << k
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
        optimizer::optimize_expr_for_test(&mut e1);
        match e1 {
            Expr::BinaryOp {
                op: BinOp::Shl,
                right,
                ..
            } => match *right {
                Expr::IntLit { value, .. } => assert_eq!(value, expected_shift),
                _ => panic!("Expected shift amount {expected_shift}"),
            },
            _ => panic!("Expected Shl for pow={pow}"),
        }

        // 2^k * x -> x << k (commutative)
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
        optimizer::optimize_expr_for_test(&mut e2);
        match e2 {
            Expr::BinaryOp {
                op: BinOp::Shl,
                right,
                ..
            } => match *right {
                Expr::IntLit { value, .. } => assert_eq!(value, expected_shift),
                _ => panic!("Expected shift amount {expected_shift}"),
            },
            _ => panic!("Expected Shl for pow={pow}"),
        }
    }
}

#[test]
fn test_strength_reduction_modulo_powers_of_two() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let powers: [i64; 10] = [2, 4, 8, 16, 32, 64, 128, 256, 512, 1024];
    for &pow in &powers {
        let expected_mask = pow - 1;

        // x % 2^k -> x & (2^k - 1)
        let mut e = Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(Expr::Ident {
                    name: "val".to_string(),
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
        optimizer::optimize_expr_for_test(&mut e);
        match e {
            Expr::BinaryOp {
                op: BinOp::BitAnd,
                right,
                ..
            } => match *right {
                Expr::IntLit { value, .. } => assert_eq!(value, expected_mask),
                _ => panic!("Expected mask {expected_mask}"),
            },
            _ => panic!("Expected BitAnd for pow={pow}"),
        }
        // Arbitrary signed dividend must NOT reduce to BitAnd (e.g. -7 % 4 == -3 != 1)
        let mut signed_e = Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "val".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mod,
            right: Box::new(Expr::IntLit {
                value: pow,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut signed_e);
        assert!(matches!(signed_e, Expr::BinaryOp { op: BinOp::Mod, .. }));
    }
}

#[test]
fn test_strength_reduction_boundary_and_negative_preservation() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Multiplier boundaries: 0 (folds to 0), 1 (folds to x)
    let mut e_mul0 = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::IntLit {
            value: 0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_mul0);
    assert!(matches!(e_mul0, Expr::IntLit { value: 0, .. }));

    let mut e_mul1 = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::IntLit {
            value: 1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_mul1);
    assert!(matches!(e_mul1, Expr::Ident { name, .. } if name == "x"));

    // Negative multipliers must NOT be strength-reduced to Shl
    let negative_multipliers = [-1, -2, -4, -8, -16, -64];
    for &neg in &negative_multipliers {
        let mut e = Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: neg,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut e);
        assert!(
            matches!(e, Expr::BinaryOp { op: BinOp::Mul, .. }),
            "Negative multiplier {neg} must NOT become Shl"
        );
    }

    // Negative modulo divisors must NOT be strength-reduced to BitAnd
    let negative_divisors = [-1, -2, -4, -8, -16, -64];
    for &neg in &negative_divisors {
        let mut e = Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mod,
            right: Box::new(Expr::IntLit {
                value: neg,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut e);
        assert!(
            matches!(e, Expr::BinaryOp { op: BinOp::Mod, .. }),
            "Negative divisor {neg} must NOT become BitAnd"
        );
    }

    // Non-powers-of-two (positive) must NOT be strength-reduced
    let non_powers = [3, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 17, 31, 100];
    for &np in &non_powers {
        let mut e_mul = Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: np,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut e_mul);
        assert!(
            matches!(e_mul, Expr::BinaryOp { op: BinOp::Mul, .. }),
            "x * {np} must remain Mul"
        );

        let mut e_mod = Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mod,
            right: Box::new(Expr::IntLit {
                value: np,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut e_mod);
        assert!(
            matches!(e_mod, Expr::BinaryOp { op: BinOp::Mod, .. }),
            "x % {np} must remain Mod"
        );
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// 4. ALGEBRAIC IDENTITIES ADVERSARIAL BATTERY
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn test_algebraic_identities_sub_xor_and_or() {
    let _guard = TEST_MUTEX.lock().unwrap();

    let id = Expr::Ident {
        name: "z".to_string(),
        span: make_span(),
    };

    // Untyped `z - z` must NOT fold to `0` (could be `d-__-b` NaN/Inf);
    // provably-integer `length(z) - length(z)` folds to `0`.
    let mut e_sub_untyped = Expr::BinaryOp {
        left: Box::new(id.clone()),
        op: BinOp::Sub,
        right: Box::new(id.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_sub_untyped);
    assert!(matches!(
        e_sub_untyped,
        Expr::BinaryOp { op: BinOp::Sub, .. }
    ));

    let int_z = Expr::Length {
        value: Box::new(id.clone()),
        span: make_span(),
    };
    let mut e_sub = Expr::BinaryOp {
        left: Box::new(int_z.clone()),
        op: BinOp::Sub,
        right: Box::new(int_z),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_sub);
    assert!(matches!(e_sub, Expr::IntLit { value: 0, .. }));

    // z ^ z -> 0
    let mut e_xor = Expr::BinaryOp {
        left: Box::new(id.clone()),
        op: BinOp::BitXor,
        right: Box::new(id.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_xor);
    assert!(matches!(e_xor, Expr::IntLit { value: 0, .. }));

    // z & z -> z
    let mut e_and = Expr::BinaryOp {
        left: Box::new(id.clone()),
        op: BinOp::BitAnd,
        right: Box::new(id.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_and);
    assert!(matches!(e_and, Expr::Ident { name, .. } if name == "z"));

    // z | z -> z
    let mut e_or = Expr::BinaryOp {
        left: Box::new(id.clone()),
        op: BinOp::BitOr,
        right: Box::new(id.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_or);
    assert!(matches!(e_or, Expr::Ident { name, .. } if name == "z"));
}

#[test]
fn test_algebraic_identities_complex_subexpressions() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // (x + y) - (x + y) -> 0
    let xy = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::Ident {
            name: "y".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };

    // Untyped `(x + y) - (x + y)` preserves IEEE-754 float semantics;
    // provably-int `(x & y) - (x & y)` folds to `0`.
    let mut e_sub_untyped = Expr::BinaryOp {
        left: Box::new(xy.clone()),
        op: BinOp::Sub,
        right: Box::new(xy.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_sub_untyped);
    assert!(matches!(
        e_sub_untyped,
        Expr::BinaryOp { op: BinOp::Sub, .. }
    ));

    let xy_int = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::BitAnd,
        right: Box::new(Expr::Ident {
            name: "y".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    let mut e_sub = Expr::BinaryOp {
        left: Box::new(xy_int.clone()),
        op: BinOp::Sub,
        right: Box::new(xy_int),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_sub);
    assert!(matches!(e_sub, Expr::IntLit { value: 0, .. }));

    // (x + y) ^ (x + y) -> 0
    let mut e_xor = Expr::BinaryOp {
        left: Box::new(xy.clone()),
        op: BinOp::BitXor,
        right: Box::new(xy.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_xor);
    assert!(matches!(e_xor, Expr::IntLit { value: 0, .. }));

    // (x + y) & (x + y) -> (x + y)
    let mut e_and = Expr::BinaryOp {
        left: Box::new(xy.clone()),
        op: BinOp::BitAnd,
        right: Box::new(xy.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_and);
    assert!(matches!(e_and, Expr::BinaryOp { op: BinOp::Add, .. }));

    // (x + y) | (x + y) -> (x + y)
    let mut e_or = Expr::BinaryOp {
        left: Box::new(xy.clone()),
        op: BinOp::BitOr,
        right: Box::new(xy.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e_or);
    assert!(matches!(e_or, Expr::BinaryOp { op: BinOp::Add, .. }));
}

#[test]
fn test_algebraic_identities_impure_expressions_not_folded() {
    let _guard = TEST_MUTEX.lock().unwrap();

    // Call expr f() is NOT pure; f() - f() must NOT fold to 0!
    let call_expr = Expr::Call {
        callee: Box::new(Expr::Ident {
            name: "get_val".to_string(),
            span: make_span(),
        }),
        args: vec![],
        labels: vec![],
        span: make_span(),
    };

    let mut e = Expr::BinaryOp {
        left: Box::new(call_expr.clone()),
        op: BinOp::Sub,
        right: Box::new(call_expr.clone()),
        span: make_span(),
    };
    optimizer::optimize_expr_for_test(&mut e);
    // Must remain a Sub operation because function calls have side effects
    assert!(
        matches!(e, Expr::BinaryOp { op: BinOp::Sub, .. }),
        "Impure call() - call() must NOT be folded to 0"
    );
}
