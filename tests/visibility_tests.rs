//! Tests for R4: Visibility (`out`) enforcement.
//!
//! Functions, struct fields, and items without `out` should be private
//! to their defining module. Items marked `out` should be accessible
//! from outside.

use hr_lang::{
    interpreter::{env::Env, interpret, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

/// Helper: runs HR-Lang source and returns (last_value, captured_output_lines).
fn run_with_output(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

/// Helper: runs HR-Lang source and expects a runtime error containing a substring.
fn expect_error(src: &str, expected_fragment: &str) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let result = interpret(&program);
    match result {
        Err(errs) => {
            let msg = format!("{errs:?}");
            assert!(
                msg.contains(expected_fragment),
                "Expected error containing '{expected_fragment}', got: {msg}"
            );
        }
        Ok(_) => {
            panic!("Expected an error containing '{expected_fragment}', but execution succeeded")
        }
    }
}

// ── Public access tests ─────────────────────────────────────────

#[test]
fn test_visibility_public_function_accessible() {
    // Functions marked `out` should be callable from outside the module
    let src = r#"
        pride utils {uwu}
            out cook greet || ~> $_$ {uwu}
                cooked {{hello}} >_<
            {owo}
        {owo}
        ngl utils' greet // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_visibility_public_field_accessible() {
    // Struct fields marked `out` should be accessible from outside the module
    let src = r#"
        pride models {uwu}
            drip Person {uwu}
                out $_$ name >_<
                out d-_-b age >_<
            {owo}
        {owo}
        jk p ~> models' Person {| name: {{Alice}}, age: 30 |} >_<
        ngl p's name >_<
        ngl p's age >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["Alice", "30"]);
}

// ── Private access tests ────────────────────────────────────────

#[test]
fn test_visibility_private_function_rejected() {
    // Functions WITHOUT `out` should NOT be callable from outside the module
    let src = r#"
        pride secrets {uwu}
            cook hidden || ~> $_$ {uwu}
                cooked {{classified}} >_<
            {owo}
        {owo}
        ngl secrets' hidden // >_<
    "#;
    expect_error(src, "private");
}

#[test]
fn test_visibility_private_field_rejected() {
    // Struct fields WITHOUT `out` should NOT be accessible from outside the module
    let src = r#"
        pride records {uwu}
            drip Employee {uwu}
                $_$ ssn >_<
                out $_$ name >_<
            {owo}
        {owo}
        jk e ~> records' Employee {| ssn: {{secret}}, name: {{Bob}} |} >_<
        ngl e's ssn >_<
    "#;
    expect_error(src, "private");
}

// ── Same-module access tests ────────────────────────────────────

#[test]
fn test_visibility_same_module_can_access_private() {
    // Private functions should be accessible from within the same module
    // via a public wrapper that calls the private helper internally
    let src = r#"
        pride internals {uwu}
            cook helper || ~> d-_-b {uwu}
                cooked 42 >_<
            {owo}
            out cook public_api || ~> d-_-b {uwu}
                jk result ~> internals' helper // >_<
                cooked result >_<
            {owo}
        {owo}
        ngl internals' public_api // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["42"]);
}

// ── Cross-module access tests ───────────────────────────────────

#[test]
fn test_visibility_cross_module_public() {
    // Public functions in one module should be callable from another module
    let src = r#"
        pride maths {uwu}
            out cook double |d-_-b n| ~> d-_-b {uwu}
                cooked n *_* 2 >_<
            {owo}
        {owo}
        pride apps {uwu}
            out cook run || ~> d-_-b {uwu}
                jk result ~> maths' double 5 // >_<
                cooked result >_<
            {owo}
        {owo}
        ngl apps' run // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_visibility_cross_module_private_rejected() {
    // Private functions in one module should NOT be callable from another module
    let src = r#"
        pride maths {uwu}
            cook secret_algo |d-_-b n| ~> d-_-b {uwu}
                cooked n *_* 3 >_<
            {owo}
        {owo}
        pride apps {uwu}
            out cook run || ~> d-_-b {uwu}
                jk result ~> maths' secret_algo 5 // >_<
                cooked result >_<
            {owo}
        {owo}
        ngl apps' run // >_<
    "#;
    expect_error(src, "private");
}

// ── Mixed visibility tests ──────────────────────────────────────

#[test]
fn test_visibility_mixed_fields_public_accessible() {
    // Only public fields should be accessible from outside the module
    let src = r#"
        pride configs {uwu}
            drip Config {uwu}
                out $_$ host >_<
                d-_-b internal_port >_<
            {owo}
        {owo}
        jk c ~> configs' Config {| host: {{localhost}}, internal_port: 8080 |} >_<
        ngl c's host >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["localhost"]);
}

#[test]
fn test_visibility_mixed_fields_private_rejected() {
    // Accessing the private field from the mixed struct should fail
    let src = r#"
        pride configs {uwu}
            drip Config {uwu}
                out $_$ host >_<
                d-_-b internal_port >_<
            {owo}
        {owo}
        jk c ~> configs' Config {| host: {{localhost}}, internal_port: 8080 |} >_<
        ngl c's internal_port >_<
    "#;
    expect_error(src, "private");
}

// ── Top-level items are always accessible ───────────────────────

#[test]
fn test_visibility_top_level_functions_always_accessible() {
    // Functions defined at top level (no module) are always accessible,
    // even without `out`
    let src = r#"
        cook greet || ~> $_$ {uwu}
            cooked {{top-level}} >_<
        {owo}
        ngl greet // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["top-level"]);
}
