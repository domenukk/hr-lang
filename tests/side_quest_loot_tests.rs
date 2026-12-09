//! Integration tests for `side_quest` / `loot` threading primitives.
//!
//! Tests spawning threads with `side_quest`, joining with `loot`,
//! capturing variables, and error handling.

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
    hr_lang::types::check(&program).expect("type check failed");
    hr_lang::consent::check_consent(&program).expect("consent check failed");
    hr_lang::borrow_checker::check_program(&program).expect("borrow check failed");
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
    hr_lang::types::check(&program)?;
    hr_lang::consent::check_consent(&program)?;
    hr_lang::borrow_checker::check_program(&program)?;
    hr_lang::interpreter::interpret(&program)
}

// ── Basic Spawn + Join ──────────────────────────────────────────

#[test]
fn test_side_quest_returns_handle() {
    let result = run_hr_result(
        r#"
        fr Task[d-_-b] worker ~> side_quest {uwu}
            cooked 42 >_<
        {owo} >_<
        fr d-_-b joined ~> loot worker // >_<
        cooked joined >_<
    "#,
    );
    assert!(result.is_ok(), "unexpected error: {:?}", result.err());
    match result.unwrap() {
        hr_lang::interpreter::value::Value::Int(n) => assert_eq!(n, 42),
        other => panic!("Expected Int(42), got {other}"),
    }
}

#[test]
fn test_loot_returns_value() {
    let output = run_hr(
        r#"
        fr Task[d-_-b] worker ~> side_quest {uwu}
            cooked 42 >_<
        {owo} >_<
        fr d-_-b result ~> loot worker // >_<
        ngl result >_<
    "#,
    );
    assert_eq!(output, "42");
}

#[test]
fn test_side_quest_captures_outer_variables() {
    let output = run_hr(
        r#"
        fr d-_-b x ~> 10 >_<
        fr Task[d-_-b] worker ~> side_quest {uwu}
            cooked x +_+ 5 >_<
        {owo} >_<
        fr d-_-b result ~> loot worker // >_<
        ngl result >_<
    "#,
    );
    assert_eq!(output, "15");
}

#[test]
fn test_side_quest_string_return() {
    let output = run_hr(
        r#"
        fr Task[$_$] worker ~> side_quest {uwu}
            cooked {{hello from contractor}} >_<
        {owo} >_<
        fr $_$ msg ~> loot worker // >_<
        ngl msg >_<
    "#,
    );
    assert_eq!(output, "hello from contractor");
}

// ── Multiple side_quests ──────────────────────────────────────────

#[test]
fn test_multiple_side_quests() {
    let output = run_hr(
        r#"
        fr Task[d-_-b] w1 ~> side_quest {uwu}
            cooked 1 >_<
        {owo} >_<
        fr Task[d-_-b] w2 ~> side_quest {uwu}
            cooked 2 >_<
        {owo} >_<
        fr Task[d-_-b] w3 ~> side_quest {uwu}
            cooked 3 >_<
        {owo} >_<

        fr d-_-b r1 ~> loot w1 // >_<
        fr d-_-b r2 ~> loot w2 // >_<
        fr d-_-b r3 ~> loot w3 // >_<
        ngl r1 +_+ r2 +_+ r3 >_<
    "#,
    );
    assert_eq!(output, "6");
}

// ── Invalid handle ──────────────────────────────────────────────

#[test]
fn test_loot_invalid_handle() {
    let result = run_hr_result(
        r#"
        fr d-_-b result ~> loot 9999 // >_<
    "#,
    );
    assert!(result.is_err());
}

#[test]
fn test_side_quest_with_functions_and_structs() {
    let output = run_hr(
        r#"
        cook compute_double |d-_-b n| ~> d-_-b {uwu}
            cooked n *_* 2 >_<
        {owo}

        drip Point {uwu}
            d-_-b x >_<
            d-_-b y >_<
        {owo}

        lock_in Point {uwu}
            cook sum |me| ~> d-_-b {uwu}
                cooked my x +_+ my y >_<
            {owo}
        {owo}

        jk pt ~> Point {| x: 10, y: 20 |} >_<

        fr Task[d-_-b] worker ~> side_quest {uwu}
            fr d-_-b d ~> compute_double 15 // >_<
            fr d-_-b s ~> pt's sum // >_<
            cooked d +_+ s >_<
        {owo} >_<

        fr d-_-b total ~> loot worker // >_<
        ngl total >_<
    "#,
    );
    assert_eq!(output, "60");
}
