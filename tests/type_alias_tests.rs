//! Tests for the `aka` (type alias) feature.
//! Covers: lexer, parser, type checker, and interpreter integration.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
    types::check as type_check,
};

/// Run a full pipeline (lex → parse → typecheck → consent → interpret)
/// and return captured output lines.
fn run_program(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|e| {
        format!(
            "Lexer error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let program = parse(tokens).map_err(|e| {
        format!(
            "Parser error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    type_check(&program).map_err(|e| {
        format!(
            "Type error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).map_err(|e| {
        format!(
            "Interpreter error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    Ok(env.get_output().to_vec())
}

/// Run and expect success, returning output lines.
fn run_ok(source: &str) -> Vec<String> {
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

/// Run and expect failure, returning the error message.
fn run_expect_err(source: &str) -> String {
    match run_program(source) {
        Ok(output) => panic!(
            "Expected program to fail, but it succeeded with output: {output:?}\n\nSource:\n{source}"
        ),
        Err(e) => e,
    }
}

/// Parse only (no type check or interpret). Returns Ok if parsing succeeds.
fn parse_only(source: &str) -> Result<(), String> {
    let tokens = tokenize(source).map_err(|e| {
        format!(
            "Lexer error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    parse(tokens).map_err(|e| {
        format!(
            "Parser error: {}",
            e.iter()
                .map(|err| format!("{err}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;
    Ok(())
}

// ══════════════════════════════════════════════════════════════════
// POSITIVE TESTS — 8 tests that should succeed
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_aka_basic_string_alias() {
    // aka EmployeeName ~> $_$ >_<  — alias for String type
    let src = r#"
        aka EmployeeName ~> $_$ >_<
        fr EmployeeName name ~> {{Alice}} >_<
        ngl name >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Alice"]);
}

#[test]
fn test_aka_basic_int_alias() {
    // aka EmployeeId ~> d-_-b >_<  — alias for Int type
    let src = r#"
        aka EmployeeId ~> d-_-b >_<
        fr EmployeeId id ~> 42 >_<
        ngl id >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_aka_alias_in_function_params() {
    // Use an alias as a function parameter type
    let src = r#"
        aka Score ~> d-_-b >_<
        cook double_score |Score s| ~> d-_-b {uwu}
            cooked s *_* 2 >_<
        {owo}
        ngl double_score 21 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_aka_alias_in_function_return_type() {
    // Use an alias as a function return type
    let src = r#"
        aka Greeting ~> $_$ >_<
        cook hello || ~> Greeting {uwu}
            cooked {{Hello, HR!}} >_<
        {owo}
        ngl hello // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello, HR!"]);
}

#[test]
fn test_aka_alias_for_bool() {
    // Alias for vibes (bool) type
    let src = r#"
        aka IsActive ~> vibes >_<
        fr IsActive active ~> love >_<
        ngl active >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_aka_alias_for_float() {
    // Alias for d-__-b (float) type
    let src = r#"
        aka Salary ~> d-__-b >_<
        fr Salary pay ~> 55000.50 >_<
        ngl pay >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["55000.5"]);
}

#[test]
fn test_aka_alias_for_array_type() {
    // Alias for an array type
    let src = r#"
        aka NumberList ~> [d-_-b] >_<
        fr NumberList nums ~> [1, 2, 3] >_<
        ngl nums >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[1, 2, 3]"]);
}

#[test]
fn test_aka_multiple_aliases_coexist() {
    // Multiple aliases can exist in the same program
    let src = r#"
        aka Name ~> $_$ >_<
        aka Age ~> d-_-b >_<
        fr Name emp_name ~> {{Bob}} >_<
        fr Age emp_age ~> 30 >_<
        ngl emp_name >_<
        ngl emp_age >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Bob", "30"]);
}

// ══════════════════════════════════════════════════════════════════
// NEGATIVE TESTS — 5 tests that should fail
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_aka_missing_terminator_fails() {
    // Forgetting >_< at the end should cause a parse error
    let err = parse_only("aka MyType ~> $_$").unwrap_err();
    assert!(
        err.contains("Parser error"),
        "Expected parser error for missing terminator, got: {err}"
    );
}

#[test]
fn test_aka_missing_arrow_fails() {
    // Forgetting ~> between name and type should cause a parse error
    let err = parse_only("aka MyType $_$ >_<").unwrap_err();
    assert!(
        err.contains("Parser error"),
        "Expected parser error for missing arrow, got: {err}"
    );
}

#[test]
fn test_aka_missing_name_fails() {
    // aka without a name should fail
    let err = parse_only("aka ~> $_$ >_<").unwrap_err();
    assert!(
        err.contains("Parser error") || err.contains("Expected identifier"),
        "Expected parser error for missing name, got: {err}"
    );
}

#[test]
fn test_aka_missing_target_type_fails() {
    // aka with no target type should fail
    let err = parse_only("aka MyType ~> >_<").unwrap_err();
    assert!(
        err.contains("Parser error"),
        "Expected parser error for missing type, got: {err}"
    );
}

#[test]
fn test_aka_wrong_type_assignment_detected() {
    // Assigning wrong type value to an aliased variable should fail at type check
    let err = run_expect_err(
        r#"
        aka EmployeeName ~> $_$ >_<
        fr EmployeeName name ~> 42 >_<
    "#,
    );
    assert!(
        err.contains("Type error") || err.contains("expected type"),
        "Expected type error for wrong type, got: {err}"
    );
}
