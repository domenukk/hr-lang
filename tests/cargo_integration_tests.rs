//! Tests verifying that the hr-lang crate API works for the cargo integration
//! compilation pipeline (tokenize → parse → interpret with output capture).
//!
//! These tests exercise the same pipeline that `build.rs` and generated
//! bindings use, ensuring the API surface is stable and correct.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Runs the full HR-lang pipeline and returns captured output.
fn run_hr_pipeline(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|errors| {
        errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n")
    })?;

    let program = parse(tokens).map_err(|errors| {
        errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n")
    })?;

    let mut env = Env::new();
    interpret_with_env(&program, &mut env).map_err(|errors| {
        errors
            .iter()
            .map(|e| format!("{e}"))
            .collect::<Vec<_>>()
            .join("\n")
    })?;

    Ok(env.get_output().to_vec())
}

#[test]
fn test_cargo_pipeline_simple_print() {
    let source = r#"ngl {{Hello from HR!}} >_<"#;
    let output = run_hr_pipeline(source).expect("Pipeline failed");
    assert_eq!(output, vec!["Hello from HR!"]);
}

#[test]
fn test_cargo_pipeline_function_call() {
    let source = r#"
        cook greet |$_$ name| {uwu}
            ngl {{Hello, }} o_o name >_<
        {owo}
        greet {{World}} // >_<
    "#;
    let output = run_hr_pipeline(source).expect("Pipeline failed");
    assert_eq!(output, vec!["Hello, World"]);
}

#[test]
fn test_cargo_pipeline_arithmetic() {
    let source = r#"
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            cooked a +_+ b >_<
        {owo}
        ngl add 3 / 4 // >_<
    "#;
    let output = run_hr_pipeline(source).expect("Pipeline failed");
    assert_eq!(output, vec!["7"]);
}

#[test]
fn test_cargo_pipeline_multiple_outputs() {
    let source = r#"
        ngl {{first}} >_<
        ngl {{second}} >_<
        ngl {{third}} >_<
    "#;
    let output = run_hr_pipeline(source).expect("Pipeline failed");
    assert_eq!(output, vec!["first", "second", "third"]);
}

#[test]
fn test_cargo_pipeline_lex_error() {
    // A source that triggers a lex error
    let source = "ngl ` >_<";
    let result = run_hr_pipeline(source);
    assert!(result.is_err(), "Expected lex error for invalid token");
}

#[test]
fn test_cargo_pipeline_parse_error() {
    // Missing terminator
    let source = "ngl 42";
    let result = run_hr_pipeline(source);
    assert!(
        result.is_err(),
        "Expected parse error for missing terminator"
    );
}

#[test]
fn test_cargo_pipeline_runtime_error() {
    // Undefined variable access
    let source = "ngl nonexistent_var >_<";
    let result = run_hr_pipeline(source);
    assert!(
        result.is_err(),
        "Expected runtime error for undefined variable"
    );
}

#[test]
fn test_cargo_pipeline_empty_program() {
    let output = run_hr_pipeline("").expect("Empty program should succeed");
    assert!(output.is_empty(), "Empty program should produce no output");
}

#[test]
fn test_cargo_pipeline_output_capture_is_independent() {
    // Two separate pipeline runs should have independent output buffers.
    let output1 = run_hr_pipeline(r#"ngl {{run1}} >_<"#).expect("Run 1 failed");
    let output2 = run_hr_pipeline(r#"ngl {{run2}} >_<"#).expect("Run 2 failed");

    assert_eq!(output1, vec!["run1"]);
    assert_eq!(output2, vec!["run2"]);
}

#[test]
fn test_cargo_pipeline_loop_output() {
    let source = r#"
        grind i <-- 1..=3 {uwu}
            ngl i >_<
        {owo}
    "#;
    let output = run_hr_pipeline(source).expect("Pipeline failed");
    assert_eq!(output, vec!["1", "2", "3"]);
}
