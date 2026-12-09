use super::*;
use crate::{ast::*, span::Span};

fn make_span() -> Span {
    Span::new(0, 0, 0, 0)
}

#[test]
fn test_fold_int_add() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 2,
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: 3,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 5),
        _ => unreachable!("Expected IntLit after folding, got {expr:?}"),
    }
}

#[test]
fn test_fold_nested_arithmetic() {
    // (2 + 3) * 4 should fold to 20
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: 2,
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 3,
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
    match expr {
        Expr::IntLit { value, .. } => assert_eq!(value, 20),
        _ => unreachable!("Expected IntLit after nested folding, got {expr:?}"),
    }
}

#[test]
fn test_fold_bool_not() {
    let mut expr = Expr::UnaryOp {
        op: UnaryOp::Not,
        operand: Box::new(Expr::BoolLit {
            value: true,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    match expr {
        Expr::BoolLit { value, .. } => assert!(!value),
        _ => unreachable!("Expected BoolLit after folding, got {expr:?}"),
    }
}

#[test]
fn test_fold_string_concat() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::StringLit {
            value: "hello".to_string(),
            span: make_span(),
        }),
        op: BinOp::Concat,
        right: Box::new(Expr::StringLit {
            value: " world".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    match expr {
        Expr::StringLit { value, .. } => assert_eq!(value, "hello world"),
        _ => unreachable!("Expected StringLit after folding, got {expr:?}"),
    }
}

#[test]
fn test_no_fold_with_variable() {
    // 2 + x should NOT be folded
    let original = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 2,
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    let mut expr = original.clone();
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::BinaryOp { .. }));
}

#[test]
fn test_no_fold_division_by_zero() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 10,
            span: make_span(),
        }),
        op: BinOp::Div,
        right: Box::new(Expr::IntLit {
            value: 0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::BinaryOp { .. }));
}

#[test]
fn test_fold_algebraic_identity_add_zero() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::Add,
        right: Box::new(Expr::IntLit {
            value: 0,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::Ident { ref name, .. } if name == "x"));
}

#[test]
fn test_fold_algebraic_identity_mul_one() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::IntLit {
            value: 1,
            span: make_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::Ident {
            name: "y".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::Ident { ref name, .. } if name == "y"));
}

#[test]
fn test_fold_algebraic_identity_mul_zero() {
    let mut expr = Expr::BinaryOp {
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
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::IntLit { value: 0, .. }));
}

#[test]
fn test_fold_double_negation() {
    let mut expr = Expr::UnaryOp {
        op: UnaryOp::Not,
        operand: Box::new(Expr::UnaryOp {
            op: UnaryOp::Not,
            operand: Box::new(Expr::Ident {
                name: "flag".to_string(),
                span: make_span(),
            }),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::Ident { ref name, .. } if name == "flag"));
}

#[test]
fn test_fold_constant_length() {
    let mut expr = Expr::Length {
        value: Box::new(Expr::StringLit {
            value: "hello".to_string(),
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::IntLit { value: 5, .. }));
}

#[test]
fn test_fold_constant_cast() {
    let mut expr = Expr::Cast {
        value: Box::new(Expr::IntLit {
            value: 42,
            span: make_span(),
        }),
        target_type: crate::ast::types::HrType::Str,
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::StringLit { ref value, .. } if value == "42"));
}

#[test]
fn test_fold_array_index() {
    let mut expr = Expr::Index {
        object: Box::new(Expr::ArrayLit {
            elements: vec![
                Expr::IntLit {
                    value: 100,
                    span: make_span(),
                },
                Expr::IntLit {
                    value: 200,
                    span: make_span(),
                },
                Expr::IntLit {
                    value: 300,
                    span: make_span(),
                },
            ],
            span: make_span(),
        }),
        index: Box::new(Expr::IntLit {
            value: 1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::IntLit { value: 200, .. }));
}

#[test]
fn test_fold_string_index() {
    let mut expr = Expr::Index {
        object: Box::new(Expr::StringLit {
            value: "rust".to_string(),
            span: make_span(),
        }),
        index: Box::new(Expr::IntLit {
            value: 2,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::CharLit { value: 's', .. }));
}

#[test]
fn test_fold_string_interpolation() {
    let mut expr = Expr::StringInterpolation {
        parts: vec![
            StringPart::Literal("Value: ".to_string()),
            StringPart::Expr(Expr::IntLit {
                value: 42,
                span: make_span(),
            }),
            StringPart::Literal(" - status: ".to_string()),
            StringPart::Expr(Expr::BoolLit {
                value: true,
                span: make_span(),
            }),
        ],
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(
        matches!(expr, Expr::StringLit { ref value, .. } if value == "Value: 42 - status: love")
    );
}

#[test]
fn test_fold_self_identities_sub_and_xor() {
    let ident = Expr::Ident {
        name: "counter".to_string(),
        span: make_span(),
    };
    // Untyped `Ident - Ident` stays unfolded because `counter` may hold a `d-__-b` float (`NaN`/`Inf`).
    let mut sub_ident = Expr::BinaryOp {
        left: Box::new(ident.clone()),
        op: BinOp::Sub,
        right: Box::new(ident.clone()),
        span: make_span(),
    };
    optimize_expr(&mut sub_ident);
    assert!(matches!(sub_ident, Expr::BinaryOp { op: BinOp::Sub, .. }));

    // Provably integer expression (`#counter - #counter`) folds cleanly to `0`.
    let len_expr = Expr::Length {
        value: Box::new(ident.clone()),
        span: make_span(),
    };
    let mut sub_int = Expr::BinaryOp {
        left: Box::new(len_expr.clone()),
        op: BinOp::Sub,
        right: Box::new(len_expr),
        span: make_span(),
    };
    optimize_expr(&mut sub_int);
    assert!(matches!(sub_int, Expr::IntLit { value: 0, .. }));

    let mut xor_expr = Expr::BinaryOp {
        left: Box::new(ident.clone()),
        op: BinOp::BitXor,
        right: Box::new(ident.clone()),
        span: make_span(),
    };
    optimize_expr(&mut xor_expr);
    assert!(matches!(xor_expr, Expr::IntLit { value: 0, .. }));
}

#[test]
fn test_fold_self_identities_comparisons() {
    let ident = Expr::Ident {
        name: "val".to_string(),
        span: make_span(),
    };
    // Untyped `Ident == Ident` stays unfolded for IEEE-754 `NaN != NaN` safety.
    let mut eq_ident = Expr::BinaryOp {
        left: Box::new(ident.clone()),
        op: BinOp::Eq,
        right: Box::new(ident.clone()),
        span: make_span(),
    };
    optimize_expr(&mut eq_ident);
    assert!(matches!(eq_ident, Expr::BinaryOp { op: BinOp::Eq, .. }));

    // Provably non-float expression folds `==` -> `true` and `!=` -> `false`.
    let non_float = Expr::Length {
        value: Box::new(ident),
        span: make_span(),
    };
    let mut eq_expr = Expr::BinaryOp {
        left: Box::new(non_float.clone()),
        op: BinOp::Eq,
        right: Box::new(non_float.clone()),
        span: make_span(),
    };
    optimize_expr(&mut eq_expr);
    assert!(matches!(eq_expr, Expr::BoolLit { value: true, .. }));

    let mut ne_expr = Expr::BinaryOp {
        left: Box::new(non_float.clone()),
        op: BinOp::Ne,
        right: Box::new(non_float),
        span: make_span(),
    };
    optimize_expr(&mut ne_expr);
    assert!(matches!(ne_expr, Expr::BoolLit { value: false, .. }));
}

#[test]
fn test_strength_reduction_mul_pow2() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::Mul,
        right: Box::new(Expr::IntLit {
            value: 16,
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
        } if matches!(*right, Expr::IntLit { value: 4, .. })
    ));
}

#[test]
fn test_strength_reduction_mod_pow2() {
    // Signed modulo `x % 8` must NOT be rewritten to `x & 7` because `-7 % 8 == -7 != 1`.
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::Mod,
        right: Box::new(Expr::IntLit {
            value: 8,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(
        expr,
        Expr::BinaryOp {
            op: BinOp::Mod,
            right,
            ..
        } if matches!(*right, Expr::IntLit { value: 8, .. })
    ));
}

#[test]
fn test_fold_mod_one() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::Mod,
        right: Box::new(Expr::IntLit {
            value: 1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::IntLit { value: 0, .. }));
}

#[test]
fn test_fold_bitand_all_ones() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::BitAnd,
        right: Box::new(Expr::IntLit {
            value: -1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::Ident { name, .. } if name == "x"));
}

#[test]
fn test_fold_bitor_all_ones() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::BitOr,
        right: Box::new(Expr::IntLit {
            value: -1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(expr, Expr::IntLit { value: -1, .. }));
}

#[test]
fn test_fold_bitxor_all_ones() {
    let mut expr = Expr::BinaryOp {
        left: Box::new(Expr::Ident {
            name: "x".to_string(),
            span: make_span(),
        }),
        op: BinOp::BitXor,
        right: Box::new(Expr::IntLit {
            value: -1,
            span: make_span(),
        }),
        span: make_span(),
    };
    optimize_expr(&mut expr);
    assert!(matches!(
        expr,
        Expr::UnaryOp {
            op: UnaryOp::BitNot,
            operand,
            ..
        } if matches!(&*operand, Expr::Ident { name, .. } if name == "x")
    ));
}

#[test]
fn test_dead_while_false_elimination() {
    let mut stmts = vec![
        Stmt::While {
            condition: Expr::BoolLit {
                value: false,
                span: make_span(),
            },
            body: vec![Stmt::Print {
                expr: Expr::StringLit {
                    value: "unreachable".to_string(),
                    span: make_span(),
                },
                span: make_span(),
            }],
            span: make_span(),
        },
        Stmt::Print {
            expr: Expr::IntLit {
                value: 42,
                span: make_span(),
            },
            span: make_span(),
        },
    ];
    optimize_stmts(&mut stmts);
    assert_eq!(stmts.len(), 1);
    assert!(matches!(stmts[0], Stmt::Print { .. }));
}

#[test]
fn test_dead_pure_expr_stmt_elimination() {
    let mut stmts = vec![
        Stmt::ExprStmt {
            expr: Expr::IntLit {
                value: 123,
                span: make_span(),
            },
            span: make_span(),
        },
        Stmt::Print {
            expr: Expr::IntLit {
                value: 456,
                span: make_span(),
            },
            span: make_span(),
        },
    ];
    optimize_stmts(&mut stmts);
    assert_eq!(stmts.len(), 1);
    assert!(matches!(stmts[0], Stmt::Print { .. }));
}

#[test]
fn test_depth_25_nested_vibe_linear_time() {
    let mut current = vec![Stmt::Print {
        expr: Expr::BinaryOp {
            left: Box::new(Expr::IntLit {
                value: 20,
                span: make_span(),
            }),
            op: BinOp::Add,
            right: Box::new(Expr::IntLit {
                value: 22,
                span: make_span(),
            }),
            span: make_span(),
        },
        span: make_span(),
    }];
    for depth in 0..25 {
        current = vec![Stmt::If {
            condition: Expr::Ident {
                name: alloc::format!("cond_{depth}"),
                span: make_span(),
            },
            then_body: current,
            else_if_clauses: Vec::new(),
            else_body: None,
            span: make_span(),
        }];
    }
    let start = std::time::Instant::now();
    optimize_stmts(&mut current);
    let elapsed = start.elapsed();
    assert!(
        elapsed.as_millis() < 50,
        "Depth-25 nested vibe took {elapsed:?} (expected O(D) < 1 ms in release)"
    );
    assert_eq!(current.len(), 1);
}
