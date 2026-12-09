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

pub(crate) fn float_lit(val: &str, line: usize) -> Expr {
    Expr::FloatLit {
        value: val.to_string(),
        span: sp(line),
    }
}

pub(crate) fn ident(name: &str, line: usize) -> Expr {
    Expr::Ident {
        name: name.to_string(),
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
        default_value: None,
        name: name.to_string(),
        ty,
        is_mutable: false,
        span: sp(line),
    }
}

pub(crate) fn program(items: Vec<Item>) -> Program {
    Program { items }
}

pub(crate) fn expr_stmt(expr: Expr, line: usize) -> Stmt {
    Stmt::ExprStmt {
        expr,
        span: sp(line),
    }
}

pub(crate) fn print_stmt(expr: Expr, line: usize) -> Stmt {
    Stmt::Print {
        expr,
        span: sp(line),
    }
}

// ── Consent Checker Tests ───────────────────────────────────────

#[test]
pub(crate) fn test_ghosting_makes_original_unusable() {
    // y ~> x, then use x -> error
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("y", Some(HrType::Str), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_use_after_ghosting_has_line_info() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("greeting", Some(HrType::Str), string_lit("hi", 1), false, 1),
            var_decl("copy", Some(HrType::Str), ident("greeting", 2), false, 2),
            expr_stmt(ident("greeting", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("line 2"));
}

#[test]
pub(crate) fn test_stamina_type_int_not_ghosted() {
    // Integers have Stamina (Copy), so moving one should NOT ghost it.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), false, 1),
            var_decl("y", Some(HrType::Int), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_stamina_type_float_not_ghosted() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Float), float_lit("3.14", 1), false, 1),
            var_decl("y", Some(HrType::Float), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_stamina_type_bool_not_ghosted() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Bool), bool_lit(true, 1), false, 1),
            var_decl("y", Some(HrType::Bool), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_stamina_type_char_not_ghosted() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Char), char_lit('a', 1), false, 1),
            var_decl("y", Some(HrType::Char), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_multiple_dry_flings_ok() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl(
                "r1",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            var_decl(
                "r2",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
            print_stmt(ident("r1", 4), 4),
            print_stmt(ident("r2", 5), 5),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_wet_fling_plus_dry_fling_rejected() {
    // Can't have dry fling while jk fling exists.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("Cheating") || err[0].message.contains("jk fling"));
}

#[test]
pub(crate) fn test_dry_fling_plus_wet_fling_rejected() {
    // Can't create jk fling while dry flings exist.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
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
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("fr fling"));
}

#[test]
pub(crate) fn test_two_wet_flings_rejected() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl(
                "w1",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            var_decl(
                "w2",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("Double jk fling") || err[0].message.contains("exclusive"));
}

#[test]
pub(crate) fn test_rebound_allows_continued_use() {
    // rebound (clone) should not ghost the original.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl(
                "y",
                None,
                Expr::Rebound {
                    value: Box::new(ident("x", 2)),
                    span: sp(2),
                },
                false,
                2,
            ),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_correct_consent_program_passes() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Int), int_lit(42, 1), false, 1),
            var_decl("y", Some(HrType::Str), string_lit("world", 2), false, 2),
            print_stmt(ident("x", 3), 3),
            print_stmt(ident("y", 4), 4),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_nested_scope_ghosting() {
    // Ghost in inner scope, try to use in outer -> error.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "data",
                Some(HrType::Str),
                string_lit("important", 1),
                false,
                1,
            ),
            Stmt::Block {
                stmts: vec![var_decl(
                    "moved",
                    Some(HrType::Str),
                    ident("data", 3),
                    false,
                    3,
                )],
                span: sp(2),
            },
            print_stmt(ident("data", 5), 5),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_function_parameter_ghosting() {
    // When a string param is moved to a local, the param should be ghosted.
    let prog = program(vec![func(
        "consume",
        vec![param("input", HrType::Str, 1)],
        None,
        vec![
            var_decl("local", Some(HrType::Str), ident("input", 2), false, 2),
            print_stmt(ident("input", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_error_kind_is_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("y", Some(HrType::Str), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert_eq!(err[0].kind, hr_lang::error::ErrorKind::Consent);
}

#[test]
pub(crate) fn test_consent_error_has_emoji() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("y", Some(HrType::Str), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(!err[0].message.is_ascii(), "Consent errors must have emoji");
}

#[test]
pub(crate) fn test_empty_program_passes_consent() {
    let prog = program(vec![]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_dry_fling_on_ghosted_value_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("y", Some(HrType::Str), ident("x", 2), false, 2),
            var_decl(
                "r",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_wet_fling_on_ghosted_value_fails() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            var_decl("y", Some(HrType::Str), ident("x", 2), false, 2),
            var_decl(
                "w",
                None,
                Expr::RefMut {
                    value: Box::new(ident("x", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_ghosting_string_multiple_times() {
    // x -> y (ghost x), then x -> z (should fail since x is ghosted).
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("data", 1), false, 1),
            var_decl("y", Some(HrType::Str), ident("x", 2), false, 2),
            var_decl("z", Some(HrType::Str), ident("x", 3), false, 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("already transferred"));
}

#[test]
pub(crate) fn test_literal_assignment_no_ghosting() {
    // Assigning a literal doesn't ghost anything.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("y", Some(HrType::Str), string_lit("world", 2), false, 2),
            print_stmt(ident("x", 3), 3),
            print_stmt(ident("y", 4), 4),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_if_condition_uses_consent_check() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("flag", Some(HrType::Str), string_lit("yes", 1), false, 1),
            var_decl("moved", Some(HrType::Str), ident("flag", 2), false, 2),
            Stmt::If {
                condition: ident("flag", 3),
                then_body: vec![],
                else_if_clauses: vec![],
                else_body: None,
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_array_of_strings_ghosting() {
    // Array elements should be checked for consent.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("hello", 1), false, 1),
            var_decl("moved", Some(HrType::Str), ident("s", 2), false, 2),
            var_decl(
                "arr",
                None,
                Expr::ArrayLit {
                    elements: vec![ident("s", 3)],
                    span: sp(3),
                },
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_wet_fling_in_separate_scopes_ok() {
    // Wet flings in non-overlapping scopes should be fine.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), true, 1),
            Stmt::Block {
                stmts: vec![var_decl(
                    "w1",
                    None,
                    Expr::RefMut {
                        value: Box::new(ident("x", 3)),
                        span: sp(3),
                    },
                    false,
                    3,
                )],
                span: sp(2),
            },
            Stmt::Block {
                stmts: vec![var_decl(
                    "w2",
                    None,
                    Expr::RefMut {
                        value: Box::new(ident("x", 6)),
                        span: sp(6),
                    },
                    false,
                    6,
                )],
                span: sp(5),
            },
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_dry_flings_in_separate_scopes_ok() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("hello", 1), false, 1),
            Stmt::Block {
                stmts: vec![var_decl(
                    "r1",
                    None,
                    Expr::Ref {
                        value: Box::new(ident("x", 3)),
                        span: sp(3),
                    },
                    false,
                    3,
                )],
                span: sp(2),
            },
            var_decl(
                "r2",
                None,
                Expr::Ref {
                    value: Box::new(ident("x", 5)),
                    span: sp(5),
                },
                false,
                5,
            ),
        ],
        1,
    )]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

#[test]
pub(crate) fn test_named_type_ghosting() {
    // Named (struct) types don't have Stamina, so they get ghosted.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "p",
                Some(HrType::Named("Point".to_string())),
                Expr::StructLit {
                    name: "Point".to_string(),
                    fields: vec![],
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "q",
                Some(HrType::Named("Point".to_string())),
                ident("p", 2),
                false,
                2,
            ),
            print_stmt(ident("p", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_array_type_ghosting() {
    // Arrays don't have Stamina.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "arr",
                Some(HrType::Array(Box::new(HrType::Int))),
                Expr::ArrayLit {
                    elements: vec![int_lit(1, 1)],
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "arr2",
                Some(HrType::Array(Box::new(HrType::Int))),
                ident("arr", 2),
                false,
                2,
            ),
            print_stmt(ident("arr", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_ghosting_error_mentions_target() {
    // Error message should mention who the value was ghosted to.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "original",
                Some(HrType::Str),
                string_lit("data", 1),
                false,
                1,
            ),
            var_decl("thief", Some(HrType::Str), ident("original", 2), false, 2),
            print_stmt(ident("original", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("thief"),
        "Should mention who stole it: {}",
        err[0].message
    );
}

#[test]
pub(crate) fn test_while_loop_uses_ghosted_var() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("loop", 1), false, 1),
            var_decl("moved", Some(HrType::Str), ident("s", 2), false, 2),
            Stmt::While {
                condition: ident("s", 3),
                body: vec![],
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_for_loop_body_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("data", Some(HrType::Str), string_lit("hello", 1), false, 1),
            Stmt::For {
                variable: "i".to_string(),
                iterable: Expr::ArrayLit {
                    elements: vec![int_lit(1, 2)],
                    span: sp(2),
                },
                body: vec![var_decl(
                    "stolen",
                    Some(HrType::Str),
                    ident("data", 3),
                    false,
                    3,
                )],
                span: sp(2),
            },
            print_stmt(ident("data", 5), 5),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_return_value_consent_check() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("ret", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("x", 2), false, 2),
            Stmt::Return {
                value: Some(ident("x", 3)),
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_option_value_consent() {
    // Option wrapping should consent-check the inner value.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("wrapped", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            var_decl(
                "opt",
                None,
                Expr::Some {
                    value: Box::new(ident("s", 3)),
                    span: sp(3),
                },
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_break_value_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("break_val", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            Stmt::Loop {
                body: vec![Stmt::Break {
                    value: Some(ident("s", 4)),
                    span: sp(4),
                }],
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
pub(crate) fn test_multiple_functions_separate_consent() {
    // Each function has its own scope — ghosting in one doesn't affect the other.
    let prog = program(vec![
        func(
            "first",
            vec![],
            None,
            vec![var_decl("a", Some(HrType::Int), int_lit(1, 1), false, 1)],
            1,
        ),
        func(
            "second",
            vec![],
            None,
            vec![var_decl("b", Some(HrType::Int), int_lit(2, 3), false, 3)],
            3,
        ),
    ]);
    assert!(hr_lang::consent::check_consent(&prog).is_ok());
}

// ── Pipeline Helper ─────────────────────────────────────────────

/// Lex → parse → consent check. Returns Ok(()) or Err with error messages.
pub(crate) fn parse_and_check_consent(source: &str) -> Result<(), String> {
    let tokens = hr_lang::lexer::tokenize(source).map_err(|e| {
        e.iter()
            .map(|err| format!("{err}"))
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    let program = hr_lang::parser::parse(tokens).map_err(|e| {
        e.iter()
            .map(|err| format!("{err}"))
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    hr_lang::consent::check_consent(&program).map_err(|e| {
        e.iter()
            .map(|err| format!("{err}"))
            .collect::<Vec<_>>()
            .join("; ")
    })
}

// ══════════════════════════════════════════════════════════════════
// Pipeline-based positive tests (should pass consent check)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_pipeline_simple_ownership_passes() {
    let src = r#"
        cook main || {uwu}
            fr x ~> 42 >_<
            ngl x >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Simple ownership should pass");
}

#[test]
pub(crate) fn test_pipeline_multiple_dry_flings_passes() {
    let src = r#"
        cook main || {uwu}
            fr name ~> {{hello}} >_<
            fr r1 ~> &name >_<
            fr r2 ~> &name >_<
            ngl r1 >_<
            ngl r2 >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Multiple dry flings should pass");
}

#[test]
pub(crate) fn test_pipeline_stamina_copy_passes() {
    let src = r#"
        cook main || {uwu}
            fr d-_-b x ~> 10 >_<
            fr d-_-b y ~> x >_<
            ngl x >_<
            ngl y >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Int (stamina) copy should pass");
}

#[test]
pub(crate) fn test_pipeline_bool_copy_passes() {
    let src = r#"
        cook main || {uwu}
            fr vibes flag ~> love >_<
            fr vibes other ~> flag >_<
            ngl flag >_<
            ngl other >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Bool (stamina) copy should pass");
}

#[test]
pub(crate) fn test_pipeline_rebound_no_ghost() {
    let src = r#"
        cook main || {uwu}
            fr original ~> {{keep me}} >_<
            fr cloned ~> rebound original >_<
            ngl original >_<
            ngl cloned >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Rebound should not ghost original");
}

#[test]
pub(crate) fn test_pipeline_match_arms_scoped() {
    let src = r#"
        cook main || {uwu}
            jk val ~> 42 >_<
            vibe_check val {uwu}
                |> 0 => ngl {{zero}} >_< xD
                |> 42 => ngl {{answer}} >_< xD
                |> _ => ngl {{other}} >_< xD
            {owo}
        {owo}
    "#;
    parse_and_check_consent(src).expect("Match arms should pass");
}

#[test]
pub(crate) fn test_pipeline_loop_with_break_value() {
    let src = r#"
        cook main || {uwu}
            jk i ~> 0 >_<
            yolo {uwu}
                vibe i </3 5 {uwu}
                    dip >_<
                {owo}
                i ~> i +_+ 1 >_<
            {owo}
            ngl i >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Loop with break should pass");
}

#[test]
pub(crate) fn test_pipeline_for_range_loop() {
    let src = r#"
        cook main || {uwu}
            jk sum ~> 0 >_<
            grind i <-- 0..10 {uwu}
                sum ~> sum +_+ i >_<
            {owo}
            ngl sum >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("For-range loop should pass");
}

#[test]
pub(crate) fn test_pipeline_closure_passes() {
    let src = r#"
        cook main || {uwu}
            jk add ~> \~/ |d-_-b a, d-_-b b| => a +_+ b /~\ >_<
            ngl add 3 / 7 // >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Closure should pass");
}

#[test]
pub(crate) fn test_pipeline_cast_passes() {
    let src = r#"
        cook main || {uwu}
            fr x ~> 42 >_<
            ngl x ~~~> $_$ >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Cast should pass");
}

#[test]
pub(crate) fn test_cast_to_shared_ref_preserves_borrow_loans() {
    let check_bc = |src: &str| {
        let tokens = hr_lang::lexer::tokenize(src).expect("tokenize");
        let program = hr_lang::parser::parse(tokens).expect("parse");
        hr_lang::borrow_checker::check_program(&program)
    };

    let mut_while_borrowed = r#"
        cook main || {uwu}
            jk d-_-b x ~> 10 >_<
            fr &d-_-b r ~> ((&x) ~~~> &d-_-b) >_<
            x ~> 20 >_<
            ngl r >_<
        {owo}
    "#;
    assert!(
        check_bc(mut_while_borrowed).is_err(),
        "borrow_checker::check_program must preserve shared loan across (&x) ~~~> &T"
    );

    let mut_alias_via_cast = r#"
        cook main || {uwu}
            jk d-_-b x ~> 10 >_<
            fr &d-_-b r ~> ((&jk x) ~~~> &d-_-b) >_<
            fr &jk d-_-b m ~> &jk x >_<
            ngl r >_<
            ngl m >_<
        {owo}
    "#;
    assert!(
        check_bc(mut_alias_via_cast).is_err(),
        "borrow_checker::check_program must preserve active loan across (&jk x) ~~~> &T"
    );

    let non_copy_to_scalar = r#"
        cook main || {uwu}
            fr $_$ s ~> {{hello}} >_<
            fr d-_-b p ~> s ~~~> d-_-b >_<
            ngl p >_<
            ngl #s >_<
        {owo}
    "#;
    assert!(
        check_bc(non_copy_to_scalar).is_ok(),
        "borrow_checker::check_program must allow non-consuming cast of string to scalar int"
    );
}

#[test]
pub(crate) fn test_pipeline_method_call_passes() {
    let src = r#"
        cook main || {uwu}
            jk s ~> {{hello world}} >_<
            ngl s' len // >_<
            ngl s' to_upper // >_<
        {owo}
    "#;
    parse_and_check_consent(src).expect("Method call should pass");
}

/// Helper: creates a FieldAccess expression.
pub(crate) fn field_access(object_name: &str, field: &str, line: usize) -> Expr {
    Expr::FieldAccess {
        object: Box::new(ident(object_name, line)),
        field: field.to_string(),
        span: sp(line),
    }
}

#[path = "submodules/consent_ideal_aliasing_tests.rs"]
mod consent_ideal_aliasing_tests;
#[path = "submodules/consent_tests_p2.rs"]
mod consent_tests_p2;
#[path = "submodules/consent_tests_p3.rs"]
mod consent_tests_p3;
#[path = "submodules/consent_tests_p4.rs"]
mod consent_tests_p4;
#[path = "submodules/consent_tests_p5.rs"]
mod consent_tests_p5;
#[path = "submodules/consent_tests_p6.rs"]
mod consent_tests_p6;
#[path = "submodules/consent_tests_p7.rs"]
mod consent_tests_p7;
