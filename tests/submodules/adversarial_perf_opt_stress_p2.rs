use super::*;

#[test]
fn test_adversarial_ast_optimizer_power_of_two_strength_reduction() {
    let var_x = Expr::Ident {
        name: "x".to_string(),
        span: make_span(),
    };

    for k in 1..=30 {
        let val = 1i64 << k;

        // x * 2^k -> x << k
        let mut mul_expr = Expr::BinaryOp {
            left: Box::new(var_x.clone()),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: val,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut mul_expr);

        match mul_expr {
            Expr::BinaryOp {
                left, op, right, ..
            } => {
                assert!(expr_eq(&left, &var_x));
                assert_eq!(op, BinOp::Shl);
                match *right {
                    Expr::IntLit { value: shift, .. } => assert_eq!(shift, k),
                    other => panic!("Expected IntLit shift amount {}, got {:?}", k, other),
                }
            }
            other => panic!("Expected BinaryOp Shl for 2^{}, got {:?}", k, other),
        }

        // 2^k * x -> x << k (commutative)
        let mut mul_comm = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: val,
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(var_x.clone()),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut mul_comm);

        match mul_comm {
            Expr::BinaryOp {
                left, op, right, ..
            } => {
                assert!(expr_eq(&left, &var_x));
                assert_eq!(op, BinOp::Shl);
                match *right {
                    Expr::IntLit { value: shift, .. } => assert_eq!(shift, k),
                    other => panic!("Expected IntLit shift amount {}, got {:?}", k, other),
                }
            }
            other => panic!("Expected BinaryOp Shl for 2^{}, got {:?}", k, other),
        }

        // Signed x % 2^k stays Mod (since -7 % 4 == -3 != 1), while non-negative (x & i64::MAX) % 2^k -> x & (2^k - 1)
        let mut signed_mod = Expr::BinaryOp {
            left: Box::new(var_x.clone()),
            op: BinOp::Mod,
            right: Box::new(Expr::IntLit {
                value: val,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut signed_mod);
        assert!(matches!(signed_mod, Expr::BinaryOp { op: BinOp::Mod, .. }));

        let mut mod_expr = Expr::BinaryOp {
            left: Box::new(Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitAnd,
                right: Box::new(Expr::IntLit {
                    value: i64::MAX,
                    span: make_span(),
                }),
                span: make_span(),
            }),
            op: BinOp::Mod,
            right: Box::new(Expr::IntLit {
                value: val,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut mod_expr);

        match mod_expr {
            Expr::BinaryOp {
                left, op, right, ..
            } => {
                assert!(expr_eq(&left, &var_x));
                assert_eq!(op, BinOp::BitAnd);
                match *right {
                    Expr::IntLit { value: mask, .. } => assert_eq!(mask, val - 1),
                    other => panic!("Expected IntLit mask {}, got {:?}", val - 1, other),
                }
            }
            other => panic!("Expected BinaryOp BitAnd for mod 2^{}, got {:?}", k, other),
        }
    }

    let non_powers = [3, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 17, 100, 1000];
    for &np in &non_powers {
        let mut mul_np = Expr::BinaryOp {
            left: Box::new(var_x.clone()),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: np,
                span: make_span(),
            }),
            span: make_span(),
        };
        let original = mul_np.clone();
        optimizer::optimize_expr_for_test(&mut mul_np);
        assert!(
            expr_eq(&mul_np, &original),
            "Non-power-of-two {} must not be strength-reduced to Shl",
            np
        );
    }
}

#[test]
fn test_adversarial_ast_optimizer_constant_folding_and_differential_fuzzing() {
    let test_src = concat!(
        r#"
    jk a ~> ((10 +_+ 20) *_* 3 -_- 40) /_/ 5 >_<
    jk b ~> 100 %_% 32 >_<
    jk c ~> 15 "#,
        "=_=",
        r#" 15 >_<
    jk d ~> 10 </3 20 >_<
    ngl a >_<
    ngl b >_<
    ngl c >_<
    ngl d >_<
    "#
    );

    let tokens = tokenize(test_src).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    optimizer::optimize(&mut program);

    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    let out = env.get_output();

    assert_eq!(out, &["10", "4", "love", "nah",]);

    let mut rng: u64 = 0xCAFEBABE;
    for _ in 0..5_000 {
        rng = rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let v1 = ((rng % 200) as i64) - 100;
        rng = rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let v2 = ((rng % 50) as i64) + 1;

        let expected_add = v1 + v2;
        let mut expr_add = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: v1,
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: v2,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut expr_add);
        assert!(expr_eq(
            &expr_add,
            &Expr::IntLit {
                value: expected_add,
                span: make_span()
            }
        ));

        let expected_mul = v1 * v2;
        let mut expr_mul = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: v1,
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: v2,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut expr_mul);
        assert!(expr_eq(
            &expr_mul,
            &Expr::IntLit {
                value: expected_mul,
                span: make_span()
            }
        ));

        let expected_sub = v1 - v2;
        let mut expr_sub = Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: v1,
                span: make_span(),
            }),
            op: BinOp::Sub,
            right: Box::new(Expr::IntLit {
                value: v2,
                span: make_span(),
            }),
            span: make_span(),
        };
        optimizer::optimize_expr_for_test(&mut expr_sub);
        assert!(expr_eq(
            &expr_sub,
            &Expr::IntLit {
                value: expected_sub,
                span: make_span()
            }
        ));
    }
}

#[test]
fn test_adversarial_ast_optimizer_dead_loops_and_pure_expr_elimination() {
    let src = concat!(
        r#"
    cook test_elimination || {uwu}
        ~//~ Dead loops that should be eliminated
        doomscroll nah {uwu}
            ngl {{should never run}} >_<
        {owo}
        doomscroll 1 "#,
        "=_=",
        r#" 2 {uwu}
            ngl {{never here}} >_<
        {owo}

        ~//~ Pure expression statements that should be eliminated
        10 +_+ 20 >_<
        {{pure unused string}} >_<
        [1, 2, 3] >_<

        ~//~ Dead if branch elimination
        vibe nah {uwu}
            ngl {{dead if}} >_<
        {owo} hold nah {uwu}
            ngl {{dead hold}} >_<
        {owo} mid {uwu}
            ngl {{live mid}} >_<
        {owo}

        ~//~ Always true if branch flattening
        vibe love {uwu}
            ngl {{always taken}} >_<
        {owo} mid {uwu}
            ngl {{never taken}} >_<
        {owo}
    {owo}
    test_elimination // >_<
    "#
    );

    let tokens = tokenize(src).expect("tokenize failed");
    let mut program = parse(tokens).expect("parse failed");
    optimizer::optimize(&mut program);

    if let Item::Function(f) = &program.items[0] {
        for stmt in &f.body {
            match stmt {
                Stmt::While { condition, .. } => {
                    panic!("Dead while loop remained in AST: {:?}", condition);
                }
                Stmt::ExprStmt { expr, .. } => {
                    panic!("Pure expression statement remained in AST: {:?}", expr);
                }
                _ => {}
            }
        }
    }

    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    let out = env.get_output();

    assert_eq!(out, &["live mid", "always taken"]);
}
