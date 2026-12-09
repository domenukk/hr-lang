use super::*;

#[test]
fn test_struct_lit_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "val",
                Some(HrType::Str),
                string_lit("field_val", 1),
                false,
                1,
            ),
            var_decl("stolen", Some(HrType::Str), ident("val", 2), false, 2),
            expr_stmt(
                Expr::StructLit {
                    name: "Foo".to_string(),
                    fields: vec![("data".to_string(), ident("val", 3))],
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_err_wrapper_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("msg", Some(HrType::Str), string_lit("error!", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("msg", 2), false, 2),
            expr_stmt(
                Expr::Err {
                    value: Box::new(ident("msg", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_length_checks_consent() {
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
                "stolen",
                Some(HrType::Array(Box::new(HrType::Int))),
                ident("arr", 2),
                false,
                2,
            ),
            expr_stmt(
                Expr::Length {
                    value: Box::new(ident("arr", 3)),
                    span: sp(3),
                },
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_assignment_to_active_fling_rejected() {
    // Can't modify a variable while it has an active fling.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("original", 1), true, 1),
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
            Stmt::Assignment {
                target: Box::new(ident("x", 3)),
                value: string_lit("changed", 3),
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("fling") || err[0].message.contains("Consent"),
        "Should reject assignment while fling active, got: {}",
        err[0].message
    );
}

#[test]
fn test_print_err_checks_consent() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("s", Some(HrType::Str), string_lit("stderr", 1), false, 1),
            var_decl("stolen", Some(HrType::Str), ident("s", 2), false, 2),
            Stmt::PrintErr {
                expr: ident("s", 3),
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_consent_error_is_sassy() {
    // Verify error messages contain emoji and personality.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("bae", Some(HrType::Str), string_lit("love", 1), false, 1),
            var_decl("rebound_guy", Some(HrType::Str), ident("bae", 2), false, 2),
            print_stmt(ident("bae", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = &err[0].message;
    // Should have emoji
    assert!(!msg.is_ascii(), "Error should have emoji: {msg}");
    // Should be sassy (mention bestie, toxic, or ghosted)
    assert!(
        msg.contains("bestie") || msg.contains("toxic") || msg.contains("ghosted"),
        "Error should be sassy: {msg}"
    );
}

#[test]
fn test_void_type_is_ghosted() {
    // Void type does NOT have stamina, so it should be ghosted on move.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Void), int_lit(0, 1), false, 1),
            var_decl("y", Some(HrType::Void), ident("x", 2), false, 2),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_option_type_is_ghosted() {
    // Option type does NOT have stamina.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Option(Box::new(HrType::Int))),
                Expr::Some {
                    value: Box::new(int_lit(1, 1)),
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "y",
                Some(HrType::Option(Box::new(HrType::Int))),
                ident("x", 2),
                false,
                2,
            ),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_result_type_is_ghosted() {
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "r",
                Some(HrType::Result(Box::new(HrType::Int), Box::new(HrType::Str))),
                Expr::Ok {
                    value: Box::new(int_lit(1, 1)),
                    span: sp(1),
                },
                false,
                1,
            ),
            var_decl(
                "r2",
                Some(HrType::Result(Box::new(HrType::Int), Box::new(HrType::Str))),
                ident("r", 2),
                false,
                2,
            ),
            print_stmt(ident("r", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_ref_type_is_ghosted() {
    // Mutable reference types (RefMut) don't have stamina and are ghosted (moved) on assignment.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::RefMut(Box::new(HrType::Int), None)),
                int_lit(42, 1),
                false,
                1,
            ),
            var_decl(
                "y",
                Some(HrType::RefMut(Box::new(HrType::Int), None)),
                ident("x", 2),
                false,
                2,
            ),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

#[test]
fn test_immutable_ref_type_has_stamina_not_ghosted() {
    // Immutable reference types (Ref) have stamina (Copy) and are not ghosted on assignment.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "x",
                Some(HrType::Ref(Box::new(HrType::Int), None)),
                int_lit(42, 1),
                false,
                1,
            ),
            var_decl(
                "y",
                Some(HrType::Ref(Box::new(HrType::Int), None)),
                ident("x", 2),
                false,
                2,
            ),
            print_stmt(ident("x", 3), 3),
        ],
        1,
    )]);
    let res = hr_lang::consent::check_consent(&prog);
    assert!(res.is_ok());
}

#[test]
fn test_multiple_consent_errors_reported() {
    // Multiple violations should all be reported.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("a", Some(HrType::Str), string_lit("a", 1), false, 1),
            var_decl("stolen_a", Some(HrType::Str), ident("a", 2), false, 2),
            var_decl("b", Some(HrType::Str), string_lit("b", 3), false, 3),
            var_decl("stolen_b", Some(HrType::Str), ident("b", 4), false, 4),
            print_stmt(ident("a", 5), 5),
            print_stmt(ident("b", 6), 6),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err.len() >= 2,
        "Should report multiple errors, got {}",
        err.len()
    );
}

#[test]
fn test_top_level_stmt_checked() {
    // Top-level statements (Item::Stmt) should be consent-checked.
    let prog = program(vec![
        Item::Stmt(var_decl(
            "g",
            Some(HrType::Str),
            string_lit("global", 1),
            false,
            1,
        )),
        Item::Stmt(var_decl(
            "stolen",
            Some(HrType::Str),
            ident("g", 2),
            false,
            2,
        )),
        Item::Stmt(print_stmt(ident("g", 3), 3)),
    ]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(err[0].message.contains("ghosted"));
}

// ══════════════════════════════════════════════════════════════════
// New M2 Consent Tests — Use-After-Ghosting, Double-Ghosting,
// Dangling References, and HR-Themed Error Messages
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_use_after_ghosting_hr_violation_message() {
    // Verify use-after-ghosting produces an "HR VIOLATION" error message.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "alice",
                Some(HrType::Str),
                string_lit("engineer", 1),
                false,
                1,
            ),
            var_decl("bob", Some(HrType::Str), ident("alice", 2), false, 2),
            print_stmt(ident("alice", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = &err[0].message;
    assert!(
        msg.contains("HR VIOLATION"),
        "Expected 'HR VIOLATION' in: {msg}"
    );
    assert!(
        msg.contains("transferred"),
        "Expected 'transferred' in: {msg}"
    );
    assert!(msg.contains("rebound"), "Expected 'rebound' hint in: {msg}");
}

#[test]
fn test_use_after_ghosting_mentions_department() {
    // Error should refer to the target as a "department" for maximum HR flavor.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "employee",
                Some(HrType::Str),
                string_lit("data", 1),
                false,
                1,
            ),
            var_decl(
                "new_team",
                Some(HrType::Str),
                ident("employee", 2),
                false,
                2,
            ),
            expr_stmt(ident("employee", 3), 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = &err[0].message;
    assert!(
        msg.contains("department"),
        "Error should mention department: {msg}"
    );
    assert!(
        msg.contains("new_team"),
        "Error should mention transfer target: {msg}"
    );
}

#[test]
fn test_double_ghosting_workplace_incident() {
    // Moving an already-ghosted value should produce a "WORKPLACE INCIDENT" error.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("victim", Some(HrType::Str), string_lit("data", 1), false, 1),
            var_decl(
                "first_move",
                Some(HrType::Str),
                ident("victim", 2),
                false,
                2,
            ),
            var_decl(
                "second_move",
                Some(HrType::Str),
                ident("victim", 3),
                false,
                3,
            ),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    // Find the double-ghosting error (there should be both a use-after-ghost and a double-ghost)
    let has_workplace_incident = err.iter().any(|e| e.message.contains("WORKPLACE INCIDENT"));
    let has_redundancy = err.iter().any(|e| e.message.contains("redundancy"));
    assert!(
        has_workplace_incident,
        "Expected 'WORKPLACE INCIDENT' error, got: {:?}",
        err.iter().map(|e| &e.message).collect::<Vec<_>>()
    );
    assert!(
        has_redundancy,
        "Expected 'redundancy' mention in double-ghost error"
    );
}

#[test]
fn test_double_ghosting_mentions_original_transfer() {
    // Double-ghosting error should mention who the employee was originally transferred to.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "contract",
                Some(HrType::Str),
                string_lit("terms", 1),
                false,
                1,
            ),
            var_decl("legal", Some(HrType::Str), ident("contract", 2), false, 2),
            var_decl("finance", Some(HrType::Str), ident("contract", 3), false, 3),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let double_ghost = err
        .iter()
        .find(|e| e.message.contains("WORKPLACE INCIDENT"));
    assert!(double_ghost.is_some(), "Expected double-ghosting error");
    let msg = &double_ghost.unwrap().message;
    assert!(
        msg.contains("legal"),
        "Should mention original transfer target 'legal': {msg}"
    );
    assert!(
        msg.contains("consult legal"),
        "Should mention consulting legal: {msg}"
    );
}

#[test]
fn test_dangling_reference_restraining_order() {
    // Returning a reference to a local variable should produce a "RESTRAINING ORDER" error.
    let prog = program(vec![func(
        "leaker",
        vec![],
        None,
        vec![
            var_decl(
                "secret",
                Some(HrType::Str),
                string_lit("classified", 1),
                false,
                1,
            ),
            Stmt::Return {
                value: Some(Expr::Ref {
                    value: Box::new(ident("secret", 2)),
                    span: sp(2),
                }),
                span: sp(2),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = &err[0].message;
    assert!(
        msg.contains("RESTRAINING ORDER"),
        "Expected 'RESTRAINING ORDER' in: {msg}"
    );
    assert!(
        msg.contains("office"),
        "Expected 'office (scope)' reference in: {msg}"
    );
    assert!(
        msg.contains("no contact after hours"),
        "Expected HR policy language in: {msg}"
    );
}

#[test]
fn test_dangling_wet_reference_detected() {
    // Returning a mutable reference to a local should also be caught.
    let prog = program(vec![func(
        "leaker",
        vec![],
        None,
        vec![
            var_decl("data", Some(HrType::Str), string_lit("mutable", 1), true, 1),
            Stmt::Return {
                value: Some(Expr::RefMut {
                    value: Box::new(ident("data", 2)),
                    span: sp(2),
                }),
                span: sp(2),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("RESTRAINING ORDER"),
        "Mutable dangling ref should be caught: {}",
        err[0].message
    );
}

#[test]
fn test_dangling_reference_in_some_wrapper() {
    // Returning Some(&local) should detect the dangling reference inside the wrapper.
    let prog = program(vec![func(
        "wrapped_leak",
        vec![],
        None,
        vec![
            var_decl(
                "local",
                Some(HrType::Str),
                string_lit("wrapped", 1),
                false,
                1,
            ),
            Stmt::Return {
                value: Some(Expr::Some {
                    value: Box::new(Expr::Ref {
                        value: Box::new(ident("local", 2)),
                        span: sp(2),
                    }),
                    span: sp(2),
                }),
                span: sp(2),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    assert!(
        err[0].message.contains("RESTRAINING ORDER"),
        "Dangling ref in Some should be caught: {}",
        err[0].message
    );
}

#[test]
fn test_return_owned_value_no_dangling_error() {
    // Returning an owned value (not a reference) should NOT trigger dangling ref error.
    let prog = program(vec![func(
        "safe",
        vec![],
        None,
        vec![
            var_decl("result", Some(HrType::Str), string_lit("safe", 1), false, 1),
            Stmt::Return {
                value: Some(ident("result", 2)),
                span: sp(2),
            },
        ],
        1,
    )]);
    assert!(
        hr_lang::consent::check_consent(&prog).is_ok(),
        "Returning owned value should not trigger dangling ref error"
    );
}

#[test]
fn test_double_ghosting_triple_attempt() {
    // Moving a value three times should produce errors for the 2nd and 3rd attempts.
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl(
                "asset",
                Some(HrType::Str),
                string_lit("valuable", 1),
                false,
                1,
            ),
            var_decl("dept_a", Some(HrType::Str), ident("asset", 2), false, 2),
            var_decl("dept_b", Some(HrType::Str), ident("asset", 3), false, 3),
            var_decl("dept_c", Some(HrType::Str), ident("asset", 4), false, 4),
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    // Should have errors for the 2nd and 3rd move attempts
    assert!(
        err.len() >= 2,
        "Expected at least 2 errors for triple ghost, got {}",
        err.len()
    );
}

#[test]
fn test_conflicting_fling_cease_and_desist() {
    // Modifying a variable with active fling should produce "CEASE AND DESIST".
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("original", 1), true, 1),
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
            Stmt::Assignment {
                target: Box::new(ident("x", 3)),
                value: string_lit("changed", 3),
                span: sp(3),
            },
        ],
        1,
    )]);
    let err = hr_lang::consent::check_consent(&prog).unwrap_err();
    let msg = &err[0].message;
    assert!(
        msg.contains("CEASE AND DESIST"),
        "Expected 'CEASE AND DESIST' in: {msg}"
    );
    assert!(
        msg.contains("written consent"),
        "Expected 'written consent' in: {msg}"
    );
}

#[test]
fn test_wet_fling_policy_breach() {
    // Trying to create a jk fling while dry flings exist should mention "POLICY BREACH".
    let prog = program(vec![func(
        "main",
        vec![],
        None,
        vec![
            var_decl("x", Some(HrType::Str), string_lit("shared", 1), true, 1),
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
    let msg = &err[0].message;
    assert!(
        msg.contains("POLICY BREACH"),
        "Expected 'POLICY BREACH' in: {msg}"
    );
    assert!(
        msg.contains("handbook"),
        "Expected handbook reference in: {msg}"
    );
}

#[test]
fn test_pipeline_rejects_dangling_reference() {
    // Pipeline test: returning &local should fail.
    let src = r#"
        cook leak || ~> &$_$ {uwu}
            fr local ~> {{secret}} >_<
            cooked &local >_<
        {owo}
    "#;
    let err = parse_and_check_consent(src).unwrap_err();
    assert!(
        err.contains("RESTRAINING ORDER"),
        "Pipeline should reject dangling reference, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// TENURE (LIFETIME) ANALYSIS TESTS
// ══════════════════════════════════════════════════════════════════

// ── Lexer Tests ─────────────────────────────────────────────────

#[test]
fn test_tenure_lexer_basic_token() {
    // @probation should lex as Tenure("probation")
    let tokens = hr_lang::lexer::tokenize("@probation").unwrap();
    assert_eq!(tokens.len(), 2); // Tenure + Eof
    assert!(
        matches!(&tokens[0].kind, hr_lang::lexer::token::TokenKind::Tenure(name) if name == "probation"),
        "Expected Tenure \"probation\" //, got: {:?}",
        tokens[0].kind
    );
}

#[test]
fn test_tenure_lexer_multiple_tokens() {
    // @a @b should lex as two Tenure tokens
    let tokens = hr_lang::lexer::tokenize("@fulltime @probation").unwrap();
    assert_eq!(tokens.len(), 3); // 2 Tenures + Eof
    assert!(
        matches!(&tokens[0].kind, hr_lang::lexer::token::TokenKind::Tenure(n) if n == "fulltime"),
        "First should be Tenure \"fulltime\" //"
    );
    assert!(
        matches!(&tokens[1].kind, hr_lang::lexer::token::TokenKind::Tenure(n) if n == "probation"),
        "Second should be Tenure \"probation\" //"
    );
}

#[test]
fn test_tenure_lexer_at_index_preserved() {
    // Plain @ followed by digit should still be At token (index operator)
    let tokens = hr_lang::lexer::tokenize("arr@0").unwrap();
    // arr = Ident, @ = At, 0 = IntLit, Eof
    assert!(
        tokens
            .iter()
            .any(|t| t.kind == hr_lang::lexer::token::TokenKind::At),
        "@ before digit should remain At token, got: {:?}",
        tokens
    );
}

#[test]
fn test_tenure_lexer_underscore_name() {
    // @_internal should lex as Tenure("_internal")
    let tokens = hr_lang::lexer::tokenize("@_internal").unwrap();
    assert!(
        matches!(&tokens[0].kind, hr_lang::lexer::token::TokenKind::Tenure(n) if n == "_internal"),
        "Expected Tenure \"_internal\" //"
    );
}

// ── Parser Tests ────────────────────────────────────────────────

#[test]
fn test_tenure_parser_ref_with_lifetime() {
    // `&@probation d-_-b` should parse as Ref(Int, Some(Lifetime("probation")))
    let src = r#"
        cook @probation identity |&@probation d-_-b x| ~> &@probation d-_-b {uwu}
            cooked x >_<
        {owo}
    "#;
    let tokens = hr_lang::lexer::tokenize(src).unwrap();
    let program = hr_lang::parser::parse(tokens).unwrap();

    // Should have one function with lifetime_params
    if let Item::Function(f) = &program.items[0] {
        assert_eq!(f.lifetime_params.len(), 1, "Should have 1 tenure param");
        assert_eq!(f.lifetime_params[0].name, "probation");
    } else {
        panic!("Expected function item");
    }
}
