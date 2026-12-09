use super::*;
use crate::{ast::*, span::Span};

fn make_span() -> Span {
    Span::new(0, 0, 0, 0)
}

fn optimize_stmt(stmt: &mut Stmt) {
    let mut consts = FxHashMap::default();
    let modified = FxHashSet::default();
    let empty = FxHashSet::default();
    optimize_stmt_with_ctx(
        stmt,
        &mut consts,
        &modified,
        OptCtx {
            enclosing_declared: &empty,
            enum_variants: &empty,
            mode: OverflowMode::Wrapping,
            has_hoistable_loop: true,
        },
    );
}

#[test]
fn test_reassociate_add_constants() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 5,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: 7,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(
        expr,
        Expr::BinaryOp {
            op: BinOp::Add,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 12, .. })
    ));

    // Cancellation: (x + 5) + -5 -> x
    let mut expr_cancel = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 5,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: -5,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr_cancel);
    assert!(matches!(expr_cancel, Expr::Ident { name, .. } if name == "x"));
}

#[test]
fn test_reassociate_sub_constants() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Sub,
            right: Box::new(Expr::IntLit {
                value: 3,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Sub,
        right: Box::new(Expr::IntLit {
            value: 4,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(
        expr,
        Expr::BinaryOp {
            op: BinOp::Sub,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 7, .. })
    ));
}

#[test]
fn test_reassociate_mul_constants() {
    // (x * 2) * 4 -> x << 3 (via power-of-two strength reduction of 8)
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Mul,
            right: Box::new(Expr::IntLit {
                value: 2,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::IntLit {
            value: 4,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(
        expr,
        Expr::BinaryOp {
            op: BinOp::Shl,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 3, .. })
    ));
}

#[test]
fn test_reassociate_shifts() {
    // (x << 2) << 3 -> x << 5
    let mut expr_shl = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Shl,
            right: Box::new(Expr::IntLit {
                value: 2,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Shl,
        right: Box::new(Expr::IntLit {
            value: 3,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr_shl);
    assert!(matches!(
        expr_shl,
        Expr::BinaryOp {
            op: BinOp::Shl,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 5, .. })
    ));

    // (x >> 1) >> 2 -> x >> 3
    let mut expr_shr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Shr,
            right: Box::new(Expr::IntLit {
                value: 1,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Shr,
        right: Box::new(Expr::IntLit {
            value: 2,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr_shr);
    assert!(matches!(
        expr_shr,
        Expr::BinaryOp {
            op: BinOp::Shr,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 3, .. })
    ));
}

#[test]
fn test_reassociate_bitxor() {
    // (x ^ 5) ^ 5 -> x
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::BitXor,
            right: Box::new(Expr::IntLit {
                value: 5,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::BitXor,
        right: Box::new(Expr::IntLit {
            value: 5,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::Ident { name, .. } if name == "x"));
}

#[test]
fn test_reassociate_bitand_bitor() {
    // (x & 0xFF) & 0x0F -> x & 15
    let mut expr_and = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::BitAnd,
            right: Box::new(Expr::IntLit {
                value: 0xFF,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::BitAnd,
        right: Box::new(Expr::IntLit {
            value: 0x0F,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr_and);
    assert!(matches!(
        expr_and,
        Expr::BinaryOp {
            op: BinOp::BitAnd,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 15, .. })
    ));

    // (x | 0x0F) | 0xF0 -> x | 255
    let mut expr_or = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::BitOr,
            right: Box::new(Expr::IntLit {
                value: 0x0F,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::BitOr,
        right: Box::new(Expr::IntLit {
            value: 0xF0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr_or);
    assert!(matches!(
        expr_or,
        Expr::BinaryOp {
            op: BinOp::BitOr,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 255, .. })
    ));
}

#[test]
fn test_reassociate_mixed_add_sub_constants() {
    // (x + 10) - 3 -> x + 7
    let mut expr1 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 10,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Sub,
        right: Box::new(Expr::IntLit {
            value: 3,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr1);
    assert!(matches!(
        expr1,
        Expr::BinaryOp {
            op: BinOp::Add,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 7, .. })
    ));

    // (x + 3) - 10 -> x - 7
    let mut expr2 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 3,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Sub,
        right: Box::new(Expr::IntLit {
            value: 10,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr2);
    assert!(matches!(
        expr2,
        Expr::BinaryOp {
            op: BinOp::Sub,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 7, .. })
    ));

    // (x - 3) + 10 -> x + 7
    let mut expr3 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Sub,
            right: Box::new(Expr::IntLit {
                value: 3,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: 10,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr3);
    assert!(matches!(
        expr3,
        Expr::BinaryOp {
            op: BinOp::Add,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 7, .. })
    ));
}

#[test]
fn test_dead_match_arm_elimination_and_constant_match() {
    let mut match_stmt = Stmt::Match {
        scrutinee: Expr::IntLit {
            value: 2,
            span: make_span(),
        },
        arms: vec![
            MatchArm {
                pattern: Pattern::Literal(Expr::IntLit {
                    value: 1,
                    span: make_span(),
                }),
                body: vec![Stmt::Print {
                    expr: Expr::StringLit {
                        value: "one".to_string(),
                        span: make_span(),
                    },
                    span: make_span(),
                }],
                span: make_span(),
            },
            MatchArm {
                pattern: Pattern::Literal(Expr::IntLit {
                    value: 2,
                    span: make_span(),
                }),
                body: vec![Stmt::Print {
                    expr: Expr::StringLit {
                        value: "two".to_string(),
                        span: make_span(),
                    },
                    span: make_span(),
                }],
                span: make_span(),
            },
            MatchArm {
                pattern: Pattern::Wildcard,
                body: vec![Stmt::Print {
                    expr: Expr::StringLit {
                        value: "other".to_string(),
                        span: make_span(),
                    },
                    span: make_span(),
                }],
                span: make_span(),
            },
        ],
        span: make_span(),
    };

    optimize_stmt(&mut match_stmt);

    if let Stmt::Block { stmts, .. } = match_stmt {
        assert_eq!(stmts.len(), 1);
        if let Stmt::Print { expr, .. } = &stmts[0] {
            if let Expr::StringLit { value, .. } = expr {
                assert_eq!(value, "two");
            } else {
                panic!("Expected string lit");
            }
        } else {
            panic!("Expected print stmt");
        }
    } else {
        panic!("Expected block stmt");
    }
}

#[test]
fn test_comparison_reduction_with_constants() {
    let mut expr1 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 5,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Eq,
        right: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 5,
                span: make_span(),
            }),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr1);
    assert!(matches!(expr1, Expr::BoolLit { value: true, .. }));

    let mut expr2 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 5,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Lt,
        right: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 10,
                span: make_span(),
            }),
            span: make_span(),
        }),
        span: make_span(),
    };
    // Wrap-sensitive ordering comparison `(x + 5) < (x + 10)` must NOT fold to constant `true`
    // because signed i64 wrapping makes `(i64::MAX - 7 + 5) < (i64::MAX - 7 + 10)` false.
    optimize_expr(&mut expr2);
    assert!(matches!(expr2, Expr::BinaryOp { op: BinOp::Lt, .. }));

    let mut expr3 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 5,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Eq,
        right: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr3);
    assert!(matches!(expr3, Expr::BoolLit { value: false, .. }));
}

#[test]
fn test_bitwise_absorption_laws() {
    let mut expr1 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::BitOr,
            right: Box::new(Expr::IntLit {
                value: 42,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::BitAnd,
        right: Box::new(Expr::IntLit {
            value: 42,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr1);
    assert!(matches!(expr1, Expr::IntLit { value: 42, .. }));

    let mut expr2 = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::BitAnd,
            right: Box::new(Expr::IntLit {
                value: 42,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::BitOr,
        right: Box::new(Expr::IntLit {
            value: 42,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr2);
    assert!(matches!(expr2, Expr::IntLit { value: 42, .. }));
}

#[test]
fn test_unary_algebra_negation_and_bitnot() {
    let mut expr1 = Expr::UnaryOp {
        op: UnaryOp::Neg,
        operand: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: 10,
                span: make_span(),
            }),
            op: BinOp::Sub,
            right: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr1);
    assert!(matches!(
        expr1,
        Expr::BinaryOp {
            op: BinOp::Sub,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 10, .. })
    ));

    let mut expr2 = Expr::UnaryOp {
        op: UnaryOp::BitNot,
        operand: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::BitXor,
            right: Box::new(Expr::IntLit {
                value: 0xFF,
                span: make_span(),
            }),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr2);
    assert!(matches!(
        expr2,
        Expr::BinaryOp {
            op: BinOp::BitXor,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value, .. } if value == !0xFF)
    ));
}

#[test]
fn test_float_fold_preserves_decimal_point() {
    let mut sum = Expr::BinaryOp {
        left: Box::new(Expr::FloatLit {
            value: "1.5".to_string(),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::FloatLit {
            value: "1.5".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut sum);
    assert!(matches!(sum, Expr::FloatLit { ref value, .. } if value == "3.0"));

    let mut neg = Expr::UnaryOp {
        op: UnaryOp::Neg,
        operand: Box::new(Expr::FloatLit {
            value: "3.0".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut neg);
    assert!(matches!(neg, Expr::FloatLit { ref value, .. } if value == "-3.0"));
}

#[test]
fn test_checked_unary_neg_i64_min_does_not_wrap() {
    let mut expr = Expr::UnaryOp {
        op: UnaryOp::Neg,
        operand: Box::new(Expr::IntLit {
            value: i64::MIN,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(
        matches!(
            expr,
            Expr::UnaryOp {
                op: UnaryOp::Neg,
                ..
            }
        ),
        "i64::MIN negation must not silently wrap at compile time"
    );
}

#[test]
fn test_checked_mode_leaves_wrapping_folds_unreduced() {
    let src = "cook probe |d-_-b m| ~> d-_-b {uwu}\n\
        fr d-_-b a ~> m *_* 2 >_<\n\
        fr d-_-b b ~> (m +_+ 1) -_- 1 >_<\n\
        cooked a +_+ b >_<\n\
    {owo}\n";
    let mut prog = crate::parser::parse(crate::lexer::tokenize(src).expect("lex")).expect("parse");
    optimize_for_checked_interp(&mut prog);
    let Item::Function(f) = &prog.items[0] else {
        panic!("expected function");
    };
    assert!(
        matches!(
            &f.body[0],
            Stmt::VarDecl {
                value: Expr::BinaryOp { op: BinOp::Mul, .. },
                ..
            }
        ),
        "Checked mode must keep m * 2 as BinOp::Mul, got {:?}",
        f.body[0]
    );
    assert!(
        matches!(
            &f.body[1],
            Stmt::VarDecl {
                value: Expr::BinaryOp { op: BinOp::Sub, .. },
                ..
            }
        ),
        "Checked mode must keep (m + 1) - 1 un-cancelled, got {:?}",
        f.body[1]
    );
}

#[test]
fn test_additive_cancellation_guards_narrow_width_aliasing() {
    // `(x + 256) == x` must NOT fold to `false` because for `u8`/`i8`, `x + 256 == x`.
    let mut alias_zero = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 256,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Eq,
        right: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut alias_zero);
    assert!(
        matches!(alias_zero, Expr::BinaryOp { op: BinOp::Eq, .. }),
        "(x + 256) == x must stay unfolded for narrow SizedInt soundness"
    );

    // `(x + 1) == (x + 257)` must NOT fold to `false` because `257 - 1 == 256 ≡ 0 (mod 256)`.
    let mut alias_pair = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 1,
                span: make_span(),
            }),
            span: make_span(),
        }),
        op: BinOp::Eq,
        right: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::Ident {
                name: "x".to_string(),
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 257,
                span: make_span(),
            }),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut alias_pair);
    assert!(
        matches!(alias_pair, Expr::BinaryOp { op: BinOp::Eq, .. }),
        "(x + 1) == (x + 257) must stay unfolded for narrow SizedInt soundness"
    );
}

#[test]
fn test_prune_unreachable_stmts_and_empty_const_for_ranges() {
    let mut stmts = vec![
        Stmt::For {
            variable: "i".to_string(),
            iterable: Expr::Range {
                start: Box::new(Expr::IntLit {
                    value: 5,
                    span: make_span(),
                }),
                end: Box::new(Expr::IntLit {
                    value: 5,
                    span: make_span(),
                }),
                span: make_span(),
            },
            body: vec![Stmt::Print {
                expr: Expr::IntLit {
                    value: 1,
                    span: make_span(),
                },
                span: make_span(),
            }],
            span: make_span(),
        },
        Stmt::For {
            variable: "j".to_string(),
            iterable: Expr::RangeInclusive {
                start: Box::new(Expr::IntLit {
                    value: 6,
                    span: make_span(),
                }),
                end: Box::new(Expr::IntLit {
                    value: 4,
                    span: make_span(),
                }),
                span: make_span(),
            },
            body: vec![Stmt::Print {
                expr: Expr::IntLit {
                    value: 2,
                    span: make_span(),
                },
                span: make_span(),
            }],
            span: make_span(),
        },
        Stmt::Return {
            value: Some(Expr::IntLit {
                value: 42,
                span: make_span(),
            }),
            span: make_span(),
        },
        Stmt::Print {
            expr: Expr::IntLit {
                value: 999,
                span: make_span(),
            },
            span: make_span(),
        },
    ];
    optimize_stmts(&mut stmts);
    assert_eq!(
        stmts.len(),
        1,
        "empty for loops and post-return stmt must prune"
    );
    assert!(matches!(stmts[0], Stmt::Return { .. }));
}
