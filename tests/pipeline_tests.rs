//! Integration tests for the `pipeline::` stdlib module (CSP-style channels).
//!
//! Tests pipeline::new, send/recv via method calls and stdlib dispatch,
//! and try_recv non-blocking semantics.

use std::sync::Once;

static INIT: Once = Once::new();

fn setup() {
    INIT.call_once(|| {
        // No special init needed
    });
}

fn run_hr(source: &str) -> String {
    setup();
    let tokens = hr_lang::lexer::tokenize(source).expect("lex failed");
    let program = hr_lang::parser::parse(tokens).expect("parse failed");
    hr_lang::types::check(&program).expect("typecheck failed");
    let mut env = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().join("\n")
}

fn run_hr_result(
    source: &str,
) -> Result<hr_lang::interpreter::value::Value, Vec<hr_lang::error::HrError>> {
    setup();
    let tokens = hr_lang::lexer::tokenize(source).expect("lex failed");
    let program = hr_lang::parser::parse(tokens).expect("parse failed");
    hr_lang::interpreter::interpret(&program)
}

// ── Pipeline Creation ───────────────────────────────────────────

#[test]
fn test_e2e_pipeline_new() {
    let result = run_hr_result(
        r#"
        fr d-_-b pipe ~> pipeline's new // >_<
        ngl pipe >_<
    "#,
    );
    // Should not error — pipeline creation works
    assert!(result.is_ok());
}

// ── Send and Recv via stdlib ────────────────────────────────────

#[test]
fn test_pipeline_send_recv_via_stdlib() {
    let output = run_hr(
        r#"
        fr d-_-b pipe ~> pipeline's new // >_<
        pipeline's send pipe / 42 // >_<
        fr d-_-b msg ~> pipeline's recv pipe // >_<
        ngl msg >_<
    "#,
    );
    assert_eq!(output, "42");
}

// ── Send and Recv via method calls ──────────────────────────────

#[test]
fn test_pipeline_send_recv_via_methods() {
    let output = run_hr(
        r#"
        fr d-_-b pipe ~> pipeline's new // >_<
        pipe's send 99 // >_<
        fr d-_-b msg ~> pipe's recv // >_<
        ngl msg >_<
    "#,
    );
    assert_eq!(output, "99");
}

// ── Multiple messages ───────────────────────────────────────────

#[test]
fn test_pipeline_multiple_messages() {
    let output = run_hr(
        r#"
        fr d-_-b pipe ~> pipeline's new // >_<
        pipe's send 1 // >_<
        pipe's send 2 // >_<
        pipe's send 3 // >_<
        fr d-_-b a ~> pipe's recv // >_<
        fr d-_-b b ~> pipe's recv // >_<
        fr d-_-b c ~> pipe's recv // >_<
        ngl a >_<
        ngl b >_<
        ngl c >_<
    "#,
    );
    assert_eq!(output, "1\n2\n3");
}

// ── Try recv ────────────────────────────────────────────────────

#[test]
fn test_e2e_pipeline_try_recv_empty() {
    let output = run_hr(concat!(
        r#"
        fr d-_-b pipe ~> pipeline's new // >_<
        fr result ~> pipeline's try_recv pipe // >_<
        vibe result "#,
        "=_=",
        r#" nope {uwu}
            ngl {{empty}} >_<
        {owo} mid {uwu}
            ngl {{got something}} >_<
        {owo}
    "#
    ));
    assert_eq!(output, "empty");
}

#[test]
fn test_e2e_pipeline_try_recv_with_message() {
    let output = run_hr(concat!(
        r#"
        fr d-_-b pipe ~> pipeline's new // >_<
        pipe's send {{hello}} // >_<
        fr result ~> pipe's try_recv // >_<
        vibe result "#,
        "=_=",
        r#" nope {uwu}
            ngl {{empty}} >_<
        {owo} mid {uwu}
            ngl {{got message}} >_<
        {owo}
    "#
    ));
    assert_eq!(output, "got message");
}

// ── String messages ─────────────────────────────────────────────

#[test]
fn test_pipeline_string_messages() {
    let output = run_hr(
        r#"
        fr d-_-b pipe ~> pipeline's new // >_<
        pipe's send {{hello from pipeline}} // >_<
        fr $_$ msg ~> pipe's recv // >_<
        ngl msg >_<
    "#,
    );
    assert_eq!(output, "hello from pipeline");
}

// ── Unknown function error ──────────────────────────────────────

#[test]
fn test_e2e_pipeline_unknown_function() {
    let result = run_hr_result(
        r#"
        pipeline's nonexistent // >_<
    "#,
    );
    assert!(result.is_err());
}
