use super::*;

#[test]
fn test_struct_field_type_check() {
    let prog = program(vec![
        Item::Struct(StructDecl {
            name: "Point".to_string(),
            type_params: vec![],
            fields: vec![
                FieldDecl {
                    name: "x".to_string(),
                    ty: HrType::Int,
                    is_public: false,
                    span: sp(1),
                },
                FieldDecl {
                    name: "y".to_string(),
                    ty: HrType::Int,
                    is_public: false,
                    span: sp(2),
                },
            ],
            is_public: false,
            span: sp(1),
        }),
        func(
            "main",
            vec![],
            None,
            vec![var_decl(
                "p",
                None,
                Expr::StructLit {
                    name: "Point".to_string(),
                    fields: vec![
                        ("x".to_string(), string_lit("not_int", 5)),
                        ("y".to_string(), int_lit(2, 5)),
                    ],
                    span: sp(5),
                },
                false,
                5,
            )],
            4,
        ),
    ]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(!err.is_empty());
}

#[test]
fn test_type_inference_int_literal() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", None, int_lit(42, 1), false, 1),
            var_decl(
                "y",
                None,
                binop(ident("x", 2), BinOp::Add, int_lit(1, 2), 2),
                false,
                2,
            ),
        ],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_option_some_type_inferred() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "opt",
            None,
            Expr::Some {
                value: Box::new(int_lit(42, 1)),
                span: sp(1),
            },
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_error_messages_contain_emoji() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(bool_lit(true, 1), BinOp::Add, bool_lit(false, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    // Error messages should have emoji.
    let msg = &err[0].message;
    assert!(!msg.is_ascii(), "Error should contain emoji: {msg}");
}

#[test]
fn test_error_kind_is_type() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(bool_lit(true, 1), BinOp::Add, bool_lit(false, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert_eq!(err[0].kind, hr_lang::error::ErrorKind::Type);
}

#[test]
fn test_empty_program_passes() {
    let prog = program(vec![]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_for_loop_needs_iterable() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::For {
            variable: "i".to_string(),
            iterable: int_lit(42, 1),
            body: vec![],
            span: sp(1),
        }],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("grind"));
}

#[test]
fn test_ref_type_inferred() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), false, 1),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
        ],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_ref_mut_type_inferred() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), true, 1),
            var_decl(
                "r",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
        ],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_tuple_type_inferred() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "t",
            None,
            Expr::TupleLit {
                elements: vec![int_lit(1, 1), string_lit("a", 1)],
                span: sp(1),
            },
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_cast_type() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            Expr::Cast {
                value: Box::new(int_lit(42, 1)),
                target_type: HrType::Float,
                span: sp(1),
            },
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_bitnot_on_float_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            unaryop(UnaryOp::BitNot, float_lit("3.14", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("d-_-b"));
}

#[test]
fn test_char_literal_type() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "c",
            Some(HrType::Char),
            char_lit('a', 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_nested_if_with_correct_types() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::If {
            condition: bool_lit(true, 1),
            then_body: vec![Stmt::If {
                condition: bool_lit(false, 2),
                then_body: vec![],
                else_if_clauses: vec![],
                else_body: None,
                span: sp(2),
            }],
            else_if_clauses: vec![],
            else_body: None,
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_reassign_undefined_variable() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![assign("nonexistent", int_lit(1, 1), 1)],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("doesn't exist"));
}

#[test]
fn test_function_params_in_scope() {
    let prog = program(vec![func(
        "double",
        vec![param("n", HrType::Int, 1)],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(binop(ident("n", 2), BinOp::Mul, int_lit(2, 2), 2)),
            span: sp(2),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Task 3: Additional Type Checker Tests ───────────────────────

// ── Method Return Type Tests ────────────────────────────────────

#[test]
fn test_function_returns_int() {
    let prog = program(vec![func(
        "get_five",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_lit(5, 2)),
            span: sp(2),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_function_returns_bool() {
    let prog = program(vec![func(
        "is_positive",
        vec![param("n", HrType::Int, 1)],
        Some(HrType::Bool),
        vec![Stmt::Return {
            value: Some(binop(ident("n", 2), BinOp::Gt, int_lit(0, 2), 2)),
            span: sp(2),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_function_returns_string() {
    let prog = program(vec![func(
        "greet",
        vec![],
        Some(HrType::Str),
        vec![Stmt::Return {
            value: Some(string_lit("hello", 2)),
            span: sp(2),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_function_with_multiple_params() {
    let prog = program(vec![func(
        "add",
        vec![param("a", HrType::Int, 1), param("b", HrType::Int, 1)],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(binop(ident("a", 2), BinOp::Add, ident("b", 2), 2)),
            span: sp(2),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── If/Match Expression Type Tests ──────────────────────────────

#[test]
fn test_if_with_bool_condition_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::If {
            condition: binop(int_lit(1, 1), BinOp::Lt, int_lit(2, 1), 1),
            then_body: vec![Stmt::Print {
                expr: string_lit("yes", 2),
                span: sp(2),
            }],
            else_if_clauses: vec![],
            else_body: Some(vec![Stmt::Print {
                expr: string_lit("no", 3),
                span: sp(3),
            }]),
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_if_condition_must_be_bool() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::If {
            condition: int_lit(42, 1),
            then_body: vec![],
            else_if_clauses: vec![],
            else_body: None,
            span: sp(1),
        }],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(!err.is_empty());
}

#[test]
fn test_while_condition_must_be_bool() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::While {
            condition: string_lit("true", 1),
            body: vec![],
            span: sp(1),
        }],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(!err.is_empty());
}

#[test]
fn test_while_with_bool_condition_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::While {
            condition: bool_lit(true, 1),
            body: vec![Stmt::Break {
                value: None,
                span: sp(2),
            }],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── For-Loop Variable Type Tests ────────────────────────────────

#[test]
fn test_for_loop_with_range() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::For {
            variable: "i".to_string(),
            iterable: Expr::Range {
                start: Box::new(int_lit(0, 1)),
                end: Box::new(int_lit(10, 1)),
                span: sp(1),
            },
            body: vec![Stmt::Print {
                expr: ident("i", 2),
                span: sp(2),
            }],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_for_loop_with_inclusive_range() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::For {
            variable: "i".to_string(),
            iterable: Expr::RangeInclusive {
                start: Box::new(int_lit(1, 1)),
                end: Box::new(int_lit(5, 1)),
                span: sp(1),
            },
            body: vec![Stmt::Print {
                expr: ident("i", 2),
                span: sp(2),
            }],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_for_loop_with_array_literal() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::For {
            variable: "x".to_string(),
            iterable: Expr::ArrayLit {
                elements: vec![int_lit(1, 1), int_lit(2, 1), int_lit(3, 1)],
                span: sp(1),
            },
            body: vec![Stmt::Print {
                expr: ident("x", 2),
                span: sp(2),
            }],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Const Declaration Tests ─────────────────────────────────────

#[test]
fn test_const_decl_int() {
    let prog = program(vec![Item::Stmt(const_decl(
        "MAX",
        HrType::Int,
        int_lit(100, 1),
        1,
    ))]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_const_decl_string() {
    let prog = program(vec![Item::Stmt(const_decl(
        "GREETING",
        HrType::Str,
        string_lit("hello", 1),
        1,
    ))]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_const_decl_bool() {
    let prog = program(vec![Item::Stmt(const_decl(
        "DEBUG",
        HrType::Bool,
        bool_lit(true, 1),
        1,
    ))]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Unary Operation Tests ───────────────────────────────────────

#[test]
fn test_not_on_bool_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            Some(HrType::Bool),
            unaryop(UnaryOp::Not, bool_lit(true, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_neg_on_int_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            Some(HrType::Int),
            unaryop(UnaryOp::Neg, int_lit(42, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_neg_on_float_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            Some(HrType::Float),
            unaryop(UnaryOp::Neg, float_lit("3.14", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Comparison Operator Tests ───────────────────────────────────

#[test]
fn test_comparison_int_int_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "result",
            Some(HrType::Bool),
            binop(int_lit(1, 1), BinOp::Lt, int_lit(2, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_comparison_ge_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "result",
            Some(HrType::Bool),
            binop(int_lit(5, 1), BinOp::Ge, int_lit(3, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_comparison_le_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "result",
            Some(HrType::Bool),
            binop(int_lit(3, 1), BinOp::Le, int_lit(5, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_equality_int_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "result",
            Some(HrType::Bool),
            binop(int_lit(42, 1), BinOp::Eq, int_lit(42, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_inequality_int_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "result",
            Some(HrType::Bool),
            binop(int_lit(1, 1), BinOp::Ne, int_lit(2, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Multiple Function Scope Tests ───────────────────────────────

#[test]
fn test_two_functions_separate_scopes() {
    let prog = program(vec![
        func(
            "foo",
            vec![param("x", HrType::Int, 1)],
            Some(HrType::Int),
            vec![Stmt::Return {
                value: Some(binop(ident("x", 2), BinOp::Add, int_lit(1, 2), 2)),
                span: sp(2),
            }],
            1,
        ),
        func(
            "bar",
            vec![param("x", HrType::Int, 3)],
            Some(HrType::Int),
            vec![Stmt::Return {
                value: Some(binop(ident("x", 4), BinOp::Mul, int_lit(2, 4), 4)),
                span: sp(4),
            }],
            3,
        ),
    ]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_function_with_no_return_type() {
    let prog = program(vec![func(
        "greet",
        vec![],
        None,
        vec![Stmt::Print {
            expr: string_lit("hello", 2),
            span: sp(2),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Variable Shadowing Tests ────────────────────────────────────

#[test]
fn test_variable_shadowing_same_type() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(1, 1), false, 1),
            var_decl("x", Some(HrType::Int), int_lit(2, 2), false, 2),
        ],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Block Statement Tests ───────────────────────────────────────

#[test]
fn test_block_statement_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::Block {
            stmts: vec![
                var_decl("x", Some(HrType::Int), int_lit(1, 2), false, 2),
                Stmt::Print {
                    expr: ident("x", 3),
                    span: sp(3),
                },
            ],
            span: sp(1),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

// ── Match Statement Tests ───────────────────────────────────────
