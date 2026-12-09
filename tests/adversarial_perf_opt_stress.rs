//! Adversarial Empirical Stress Test Suite for the HR-Lang AST Optimizer.
//!
//! Verifies algebraic identities, power-of-two strength reduction, constant folding,
//! dead loop (`while (nah)`) elimination, and pure expression elimination.

use hr_lang::{
    ast::{BinOp, Expr, Item, Stmt},
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    optimizer,
    parser::parse,
    span::Span,
};

pub(crate) fn make_span() -> Span {
    Span::new(0, 0, 0, 0)
}

pub(crate) fn expr_eq(a: &Expr, b: &Expr) -> bool {
    match (a, b) {
        (Expr::IntLit { value: v1, .. }, Expr::IntLit { value: v2, .. }) => v1 == v2,
        (Expr::FloatLit { value: v1, .. }, Expr::FloatLit { value: v2, .. }) => v1 == v2,
        (Expr::StringLit { value: v1, .. }, Expr::StringLit { value: v2, .. }) => v1 == v2,
        (Expr::CharLit { value: v1, .. }, Expr::CharLit { value: v2, .. }) => v1 == v2,
        (Expr::BoolLit { value: v1, .. }, Expr::BoolLit { value: v2, .. }) => v1 == v2,
        (Expr::Ident { name: n1, .. }, Expr::Ident { name: n2, .. }) => n1 == n2,
        (
            Expr::BinaryOp {
                left: l1,
                op: op1,
                right: r1,
                ..
            },
            Expr::BinaryOp {
                left: l2,
                op: op2,
                right: r2,
                ..
            },
        ) => op1 == op2 && expr_eq(l1, l2) && expr_eq(r1, r2),
        (
            Expr::UnaryOp {
                op: op1,
                operand: o1,
                ..
            },
            Expr::UnaryOp {
                op: op2,
                operand: o2,
                ..
            },
        ) => op1 == op2 && expr_eq(o1, o2),
        _ => false,
    }
}

#[test]
pub(crate) fn test_adversarial_ast_optimizer_algebraic_identities_exhaustive() {
    let var_x = Expr::Ident {
        name: "x".to_string(),
        span: make_span(),
    };

    let test_cases = vec![
        // x + 0 -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::Add,
                right: Box::new(Expr::IntLit {
                    value: 0,
                    span: make_span(),
                }),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // 0 + x -> x
        (
            Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 0,
                    span: make_span(),
                }),
                op: BinOp::Add,
                right: Box::new(var_x.clone()),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // x - 0 -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::Sub,
                right: Box::new(Expr::IntLit {
                    value: 0,
                    span: make_span(),
                }),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // #x - #x -> 0 (provably integer expression; untyped Ident stays unfolded for NaN safety)
        (
            Expr::BinaryOp {
                left: Box::new(Expr::Length {
                    value: Box::new(var_x.clone()),
                    span: make_span(),
                }),
                op: BinOp::Sub,
                right: Box::new(Expr::Length {
                    value: Box::new(var_x.clone()),
                    span: make_span(),
                }),
                span: make_span(),
            },
            Expr::IntLit {
                value: 0,
                span: make_span(),
            },
        ),
        // x * 1 -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::Mul,
                right: Box::new(Expr::IntLit {
                    value: 1,
                    span: make_span(),
                }),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // 1 * x -> x
        (
            Expr::BinaryOp {
                left: Box::new(Expr::IntLit {
                    value: 1,
                    span: make_span(),
                }),
                op: BinOp::Mul,
                right: Box::new(var_x.clone()),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // x * 0 -> 0 (for pure x)
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::Mul,
                right: Box::new(Expr::IntLit {
                    value: 0,
                    span: make_span(),
                }),
                span: make_span(),
            },
            Expr::IntLit {
                value: 0,
                span: make_span(),
            },
        ),
        // x / 1 -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::Div,
                right: Box::new(Expr::IntLit {
                    value: 1,
                    span: make_span(),
                }),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // x % 1 -> 0
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::Mod,
                right: Box::new(Expr::IntLit {
                    value: 1,
                    span: make_span(),
                }),
                span: make_span(),
            },
            Expr::IntLit {
                value: 0,
                span: make_span(),
            },
        ),
        // x & 0 -> 0
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitAnd,
                right: Box::new(Expr::IntLit {
                    value: 0,
                    span: make_span(),
                }),
                span: make_span(),
            },
            Expr::IntLit {
                value: 0,
                span: make_span(),
            },
        ),
        // x & -1 -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitAnd,
                right: Box::new(Expr::IntLit {
                    value: -1,
                    span: make_span(),
                }),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // x | 0 -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitOr,
                right: Box::new(Expr::IntLit {
                    value: 0,
                    span: make_span(),
                }),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // x | -1 -> -1
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitOr,
                right: Box::new(Expr::IntLit {
                    value: -1,
                    span: make_span(),
                }),
                span: make_span(),
            },
            Expr::IntLit {
                value: -1,
                span: make_span(),
            },
        ),
        // x ^ 0 -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitXor,
                right: Box::new(Expr::IntLit {
                    value: 0,
                    span: make_span(),
                }),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // x ^ x -> 0
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitXor,
                right: Box::new(var_x.clone()),
                span: make_span(),
            },
            Expr::IntLit {
                value: 0,
                span: make_span(),
            },
        ),
        // x & x -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitAnd,
                right: Box::new(var_x.clone()),
                span: make_span(),
            },
            var_x.clone(),
        ),
        // x | x -> x
        (
            Expr::BinaryOp {
                left: Box::new(var_x.clone()),
                op: BinOp::BitOr,
                right: Box::new(var_x.clone()),
                span: make_span(),
            },
            var_x.clone(),
        ),
    ];

    for (mut input, expected) in test_cases {
        optimizer::optimize_expr_for_test(&mut input);
        assert!(
            expr_eq(&input, &expected),
            "Algebraic simplification failed for test expression. Got: {:?}",
            input
        );
    }
}

#[path = "submodules/adversarial_perf_opt_stress_p2.rs"]
mod adversarial_perf_opt_stress_p2;
