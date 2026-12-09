//! Tests for the HR-Lang ↔ Rust bridge system.
//!
//! Demonstrates calling Rust functions from HR-Lang code via the `booty_call`
//! extern declaration system and direct function calls through the bridge.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
    stdlib::rust_bridge,
};

/// Run a full pipeline and return captured output lines.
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

fn run_ok(source: &str) -> Vec<String> {
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

fn run_err(source: &str) -> String {
    match run_program(source) {
        Ok(output) => panic!(
            "Expected program to fail, but it succeeded with output: {output:?}\n\nSource:\n{source}"
        ),
        Err(e) => e,
    }
}

// ══════════════════════════════════════════════════════════════════
// Bridge API: registration and lookup
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bridge_builtins_are_registered() {
    assert!(rust_bridge::is_registered("rust_add"));
    assert!(rust_bridge::is_registered("rust_upper"));
    assert!(rust_bridge::is_registered("rust_is_positive"));
}

#[test]
fn test_bridge_list_includes_builtins() {
    let fns = rust_bridge::list_functions();
    assert!(fns.iter().any(|i| i == "rust_add"));
    assert!(fns.iter().any(|i| i == "rust_upper"));
    assert!(fns.iter().any(|i| i == "rust_is_positive"));
}

#[test]
fn test_bridge_custom_registration() {
    rust_bridge::register("test_custom_bridge_mul", |args| {
        match (&args[0], &args[1]) {
            (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a * b)),
            _ => Err("need ints".to_string()),
        }
    });
    assert!(rust_bridge::is_registered("test_custom_bridge_mul"));
    let result = rust_bridge::call("test_custom_bridge_mul", vec![Value::Int(6), Value::Int(7)]);
    assert_eq!(result.unwrap().unwrap().to_string(), "42");
}

// ══════════════════════════════════════════════════════════════════
// Direct calls: calling bridge functions from HR-Lang without extern
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bridge_rust_add_from_hr() {
    let src = r#"
        ngl rust_add 10 / 32 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_bridge_rust_add_negative_numbers() {
    let src = r#"
        ngl rust_add 0 -_- 10 / 3 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["-7"]);
}

#[test]
fn test_bridge_rust_add_zero() {
    let src = r#"
        ngl rust_add 0 / 0 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_bridge_rust_upper_from_hr() {
    let src = r#"
        ngl rust_upper {{hello world}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["HELLO WORLD"]);
}

#[test]
fn test_bridge_rust_upper_already_upper() {
    let src = r#"
        ngl rust_upper {{ABC}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["ABC"]);
}

#[test]
fn test_bridge_rust_upper_empty_string() {
    let src = r#"
        ngl rust_upper {{}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec![""]);
}

#[test]
fn test_bridge_rust_is_positive_from_hr() {
    let src = r#"
        ngl rust_is_positive 42 // >_<
        ngl rust_is_positive 0 -_- 5 // >_<
        ngl rust_is_positive 0 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// Extern block: `booty_call "rust"` declarations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_extern_block_with_valid_functions() {
    let src = r#"
        jailbreak {{rust}} {uwu}
            cook rust_add |d-_-b a, d-_-b b| >_<
            cook rust_upper |$_$ s| >_<
            cook rust_is_positive |d-_-b n| >_<
        {owo}

        ngl rust_add 100 / 200 // >_<
        ngl rust_upper {{declared}} // >_<
        ngl rust_is_positive 1 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["300", "DECLARED", "love"]);
}

#[test]
fn test_extern_block_unregistered_function_fails() {
    let src = r#"
        jailbreak {{rust}} {uwu}
            cook nonexistent_rust_fn |d-_-b x| >_<
        {owo}
    "#;
    let err = run_err(src);
    assert!(
        err.contains("hasn't been registered with HR"),
        "Expected registration error, got: {err}"
    );
}

#[test]
fn test_extern_block_unsupported_language_fails() {
    let src = r#"
        jailbreak {{python}} {uwu}
            cook some_fn |d-_-b x| >_<
        {owo}
    "#;
    let err = run_err(src);
    assert!(
        err.contains("HR hasn't approved that vendor"),
        "Expected vendor error, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Bridge functions used in expressions and control flow
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bridge_result_in_variable() {
    let src = r#"
        jk result ~> rust_add 20 / 22 // >_<
        ngl result >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_bridge_result_in_condition() {
    let src = r#"
        vibe rust_is_positive 10 // {uwu}
            ngl {{positive}} >_<
        {owo} mid {uwu}
            ngl {{not positive}} >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["positive"]);
}

#[test]
fn test_bridge_result_in_condition_negative() {
    let src = r#"
        vibe rust_is_positive 0 -_- 1 // {uwu}
            ngl {{positive}} >_<
        {owo} mid {uwu}
            ngl {{not positive}} >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["not positive"]);
}

#[test]
fn test_bridge_chained_calls() {
    let src = r#"
        ngl rust_upper {{the answer is: }} // >_<
        ngl rust_add rust_add 10 / 20 // / 12 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["THE ANSWER IS: ", "42"]);
}

#[test]
fn test_bridge_in_loop() {
    let src = r#"
        jk sum ~> 0 >_<
        grind i <-- 1..4 {uwu}
            sum ~> rust_add sum / i // >_<
        {owo}
        ngl sum >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["6"]);
}

// ══════════════════════════════════════════════════════════════════
// Error handling
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bridge_rust_add_wrong_types() {
    let src = r#"
        ngl rust_add {{hello}} / 42 // >_<
    "#;
    let err = run_err(src);
    assert!(
        err.contains("contractors aren't compatible"),
        "Expected type error, got: {err}"
    );
}

#[test]
fn test_bridge_rust_add_wrong_arity() {
    let src = r#"
        ngl rust_add 42 // >_<
    "#;
    let err = run_err(src);
    assert!(
        err.contains("HR requires proper headcount"),
        "Expected arity error, got: {err}"
    );
}

#[test]
fn test_bridge_rust_upper_wrong_type() {
    let src = r#"
        ngl rust_upper 42 // >_<
    "#;
    let err = run_err(src);
    assert!(
        err.contains("doesn't handle text"),
        "Expected type error, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Custom bridge function registered at test time
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bridge_dynamically_registered_function() {
    rust_bridge::register("test_bridge_greet", |args| match args.first() {
        Some(Value::Str(name)) => Ok(Value::Str(format!("Hello, {name}!"))),
        _ => Err("💥 Need a name ($_$) to greet! 👋".to_string()),
    });

    let src = r#"
        ngl test_bridge_greet {{HR-Lang}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello, HR-Lang!"]);
}

// ══════════════════════════════════════════════════════════════════
// Bridge coexists with stdlib and hookups
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bridge_coexists_with_stdlib() {
    let src = r#"
        ngl math's abs 0 -_- 42 // >_<
        ngl rust_add 20 / 22 // >_<
        ngl str's to_upper {{hi}} // >_<
        ngl rust_upper {{hi}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "42", "HI", "HI"]);
}

#[test]
fn test_bridge_coexists_with_user_functions() {
    let src = r#"
        cook double |d-_-b n| ~> d-_-b {uwu}
            cooked rust_add n / n // >_<
        {owo}

        ngl double 21 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42"]);
}
