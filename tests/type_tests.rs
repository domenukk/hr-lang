use hr_lang::{
    ast::{types::HrType, *},
    span::Span,
};

// ── Test Helpers ────────────────────────────────────────────────

pub(crate) fn sp(line: usize) -> Span {
    Span::new(line, 1, 0, 1)
}

pub(crate) fn int_lit(val: i64, line: usize) -> Expr {
    Expr::IntLit {
        value: val,
        span: sp(line),
    }
}

pub(crate) fn float_lit(val: &str, line: usize) -> Expr {
    Expr::FloatLit {
        value: val.to_string(),
        span: sp(line),
    }
}

pub(crate) fn string_lit(val: &str, line: usize) -> Expr {
    Expr::StringLit {
        value: val.to_string(),
        span: sp(line),
    }
}

pub(crate) fn bool_lit(val: bool, line: usize) -> Expr {
    Expr::BoolLit {
        value: val,
        span: sp(line),
    }
}

pub(crate) fn char_lit(val: char, line: usize) -> Expr {
    Expr::CharLit {
        value: val,
        span: sp(line),
    }
}

pub(crate) fn ident(name: &str, line: usize) -> Expr {
    Expr::Ident {
        name: name.to_string(),
        span: sp(line),
    }
}

pub(crate) fn binop(left: Expr, op: BinOp, right: Expr, line: usize) -> Expr {
    Expr::BinaryOp {
        left: Box::new(left),
        op,
        right: Box::new(right),
        span: sp(line),
    }
}

pub(crate) fn unaryop(op: UnaryOp, operand: Expr, line: usize) -> Expr {
    Expr::UnaryOp {
        op,
        operand: Box::new(operand),
        span: sp(line),
    }
}

pub(crate) fn var_decl(
    name: &str,
    ty: Option<HrType>,
    value: Expr,
    mutable: bool,
    line: usize,
) -> Stmt {
    Stmt::VarDecl {
        name: name.to_string(),
        ty,
        value,
        is_mutable: mutable,
        span: sp(line),
    }
}

pub(crate) fn const_decl(name: &str, ty: HrType, value: Expr, line: usize) -> Stmt {
    Stmt::ConstDecl {
        name: name.to_string(),
        ty,
        value,
        span: sp(line),
    }
}

pub(crate) fn assign(name: &str, value: Expr, line: usize) -> Stmt {
    Stmt::Assignment {
        target: Box::new(ident(name, line)),
        value,
        span: sp(line),
    }
}

pub(crate) fn func(
    name: &str,
    params: Vec<Param>,
    ret: Option<HrType>,
    body: Vec<Stmt>,
    line: usize,
) -> Item {
    Item::Function(FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: name.to_string(),
        params,
        return_type: ret,
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: vec![],
        lifetime_params: vec![],
        span: sp(line),
    })
}

pub(crate) fn param(name: &str, ty: HrType, line: usize) -> Param {
    Param {
        name: name.to_string(),
        ty,
        is_mutable: false,
        default_value: None,
        span: sp(line),
    }
}

pub(crate) fn program(items: Vec<Item>) -> Program {
    Program { items }
}

// ── Type Checker Tests ──────────────────────────────────────────

#[test]
fn test_int_arithmetic_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            Some(HrType::Int),
            binop(int_lit(1, 1), BinOp::Add, int_lit(2, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_float_arithmetic_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            Some(HrType::Float),
            binop(float_lit("1.0", 1), BinOp::Mul, float_lit("2.0", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_arithmetic_on_bools_fails() {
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
    assert!(!err.is_empty());
    assert!(err[0].message.contains("Math is for numbers"));
}

#[test]
fn test_arithmetic_on_strings_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(string_lit("a", 1), BinOp::Sub, string_lit("b", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Math is for numbers"));
}

#[test]
fn test_mixed_arithmetic_types_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(int_lit(1, 1), BinOp::Add, float_lit("2.0", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("mix"));
}

#[test]
fn test_bool_condition_required_for_vibe() {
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
    assert!(err[0].message.contains("vibes"));
}

#[test]
fn test_bool_condition_required_for_doomscroll() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::While {
            condition: string_lit("yes", 1),
            body: vec![],
            span: sp(1),
        }],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("vibes"));
}

#[test]
fn test_fr_variable_reassignment_rejected() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(1, 1), false, 1),
            assign("x", int_lit(2, 2), 2),
        ],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("fr"));
}

#[test]
fn test_jk_variable_reassignment_ok() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(1, 1), true, 1),
            assign("x", int_lit(2, 2), 2),
        ],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_type_mismatch_in_assignment() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(1, 1), true, 1),
            assign("x", string_lit("nope", 2), 2),
        ],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("mismatch") || err[0].message.contains("type"));
}

#[test]
fn test_var_decl_type_mismatch() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl("x", Some(HrType::Bool), int_lit(42, 1), false, 1)],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Mixed signals"));
}

#[test]
fn test_const_decl_type_mismatch() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![const_decl("X", HrType::Int, string_lit("nope", 1), 1)],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Pick a lane"));
}

#[test]
fn test_undefined_variable_access() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![Stmt::ExprStmt {
            expr: ident("ghost_var", 1),
            span: sp(1),
        }],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("doesn't exist"));
}

#[test]
fn test_function_return_type_mismatch() {
    let prog = program(vec![func(
        "make_int",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(string_lit("oops", 2)),
            span: sp(2),
        }],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("cooked"));
}

#[test]
fn test_function_return_void_when_expected_int() {
    let prog = program(vec![func(
        "make_int",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: None,
            span: sp(2),
        }],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("empty-handed"));
}

#[test]
fn test_function_return_correct_type() {
    let prog = program(vec![func(
        "make_int",
        vec![],
        Some(HrType::Int),
        vec![Stmt::Return {
            value: Some(int_lit(42, 2)),
            span: sp(2),
        }],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_function_call_arg_count_mismatch() {
    let prog = program(vec![
        func(
            "add",
            vec![param("a", HrType::Int, 1), param("b", HrType::Int, 1)],
            Some(HrType::Int),
            vec![Stmt::Return {
                value: Some(binop(ident("a", 2), BinOp::Add, ident("b", 2), 2)),
                span: sp(2),
            }],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![Stmt::ExprStmt {
                expr: Expr::Call {
                    callee: Box::new(ident("add", 5)),
                    args: vec![int_lit(1, 5)],
                    labels: vec![],
                    span: sp(5),
                },
                span: sp(5),
            }],
            4,
        ),
    ]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Read the room"));
}

#[test]
fn test_function_call_arg_type_mismatch() {
    let prog = program(vec![
        func(
            "greet",
            vec![param("name", HrType::Str, 1)],
            None,
            vec![],
            1,
        ),
        func(
            "main",
            vec![],
            None,
            vec![Stmt::ExprStmt {
                expr: Expr::Call {
                    callee: Box::new(ident("greet", 3)),
                    args: vec![int_lit(42, 3)],
                    labels: vec![],
                    span: sp(3),
                },
                span: sp(3),
            }],
            2,
        ),
    ]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Wrong type"));
}

#[test]
fn test_array_homogeneity_enforced() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "arr",
            None,
            Expr::ArrayLit {
                elements: vec![int_lit(1, 1), string_lit("nope", 1)],
                span: sp(1),
            },
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Pick a type"));
}

#[test]
fn test_array_homogeneous_ok() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "arr",
            None,
            Expr::ArrayLit {
                elements: vec![int_lit(1, 1), int_lit(2, 1), int_lit(3, 1)],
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
fn test_logical_and_on_non_bools_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(int_lit(1, 1), BinOp::And, int_lit(2, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Bad vibes"));
}

#[test]
fn test_logical_or_on_bools_ok() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(bool_lit(true, 1), BinOp::Or, bool_lit(false, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_not_on_non_bool_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            unaryop(UnaryOp::Not, int_lit(42, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("vibes"));
}

#[test]
fn test_negation_on_string_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            unaryop(UnaryOp::Neg, string_lit("nope", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("negative"));
}

#[test]
fn test_comparison_on_non_numeric_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(string_lit("a", 1), BinOp::Lt, string_lit("b", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("numbers"));
}

#[test]
fn test_equality_on_same_types_ok() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(int_lit(1, 1), BinOp::Eq, int_lit(2, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_equality_on_different_types_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(int_lit(1, 1), BinOp::Eq, string_lit("a", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Apples and oranges"));
}

#[test]
fn test_concat_on_strings_ok() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(string_lit("a", 1), BinOp::Concat, string_lit("b", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_concat_on_non_strings_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(int_lit(1, 1), BinOp::Concat, int_lit(2, 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("String me along"));
}

#[test]
fn test_bitwise_on_non_int_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![var_decl(
            "x",
            None,
            binop(float_lit("1.0", 1), BinOp::BitAnd, float_lit("2.0", 1), 1),
            false,
            1,
        )],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("Bits only"));
}

#[test]
fn test_vibe_check_exhaustiveness_bool_missing_nah() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("flag", Some(HrType::Bool), bool_lit(true, 1), false, 1),
            Stmt::Match {
                scrutinee: ident("flag", 2),
                arms: vec![MatchArm {
                    pattern: Pattern::Literal(bool_lit(true, 3)),
                    body: vec![],
                    span: sp(3),
                }],
                span: sp(2),
            },
        ],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("exhaustive"));
}

#[test]
fn test_vibe_check_exhaustive_bool_both_covered() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("flag", Some(HrType::Bool), bool_lit(true, 1), false, 1),
            Stmt::Match {
                scrutinee: ident("flag", 2),
                arms: vec![
                    MatchArm {
                        pattern: Pattern::Literal(bool_lit(true, 3)),
                        body: vec![],
                        span: sp(3),
                    },
                    MatchArm {
                        pattern: Pattern::Literal(bool_lit(false, 4)),
                        body: vec![],
                        span: sp(4),
                    },
                ],
                span: sp(2),
            },
        ],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_vibe_check_exhaustive_with_wildcard() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(1, 1), false, 1),
            Stmt::Match {
                scrutinee: ident("x", 2),
                arms: vec![MatchArm {
                    pattern: Pattern::Wildcard,
                    body: vec![],
                    span: sp(3),
                }],
                span: sp(2),
            },
        ],
        1,
    )]);
    assert!(hr_lang::types::check(&prog).is_ok());
}

#[test]
fn test_vibe_check_option_not_exhaustive() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "opt",
                Some(HrType::Option(Box::new(HrType::Int))),
                Expr::Some {
                    value: Box::new(int_lit(42, 1)),
                    span: sp(1),
                },
                false,
                1,
            ),
            Stmt::Match {
                scrutinee: ident("opt", 2),
                arms: vec![MatchArm {
                    pattern: Pattern::Some(Box::new(Pattern::Ident("v".to_string()))),
                    body: vec![],
                    span: sp(3),
                }],
                span: sp(2),
            },
        ],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("nope"));
}

#[test]
fn test_vibe_check_result_not_exhaustive() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "res",
                None,
                Expr::Ok {
                    value: Box::new(int_lit(1, 1)),
                    span: sp(1),
                },
                false,
                1,
            ),
            Stmt::Match {
                scrutinee: ident("res", 2),
                arms: vec![MatchArm {
                    pattern: Pattern::Ok(Box::new(Pattern::Ident("v".to_string()))),
                    body: vec![],
                    span: sp(3),
                }],
                span: sp(2),
            },
        ],
        1,
    )]);
    let err = hr_lang::types::check(&prog).unwrap_err();
    assert!(err[0].message.contains("dang"));
}

pub(crate) fn generic_func(
    name: &str,
    type_params: Vec<&str>,
    params: Vec<Param>,
    ret: Option<HrType>,
    body: Vec<Stmt>,
    line: usize,
) -> Item {
    Item::Function(FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: false,
        is_plz_follow: false,
        name: name.to_string(),
        params,
        return_type: ret,
        body,
        is_public: false,
        where_clauses: vec![],
        type_params: type_params.into_iter().map(|s| s.to_string()).collect(),
        lifetime_params: vec![],
        span: sp(line),
    })
}

#[path = "submodules/type_tests_p2.rs"]
mod type_tests_p2;
#[path = "submodules/type_tests_p3.rs"]
mod type_tests_p3;
