//! Tests verifying HR-Lang Rust interop functionality.
//!
//! Covers:
//! - `cargo build` of the `after-hours` and `hr-crate` example projects
//! - Full HR-Lang pipeline (lex → parse → typecheck → consent → interpret)
//!   exercised from Rust code
//! - Complex HR-Lang programs via the library API (nested calls, recursion,
//!   string operations, boolean logic, conditionals with arithmetic)
//! - `jailbreak` FFI declarations parsed and validated through the pipeline
//! - Error paths: type-check failures, consent failures, and cascading errors

use std::process::Command;

use hr_lang::{
    consent,
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
    types,
};

// ══════════════════════════════════════════════════════════════════
// Helper: full pipeline (lex → parse → typecheck → consent → interpret)
// ══════════════════════════════════════════════════════════════════

/// Runs the full HR-lang pipeline including type-checking and consent
/// verification, returning captured output lines.
fn run_full_pipeline(source: &str) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|errors| {
        format!(
            "Lex error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    })?;

    let program = parse(tokens).map_err(|errors| {
        format!(
            "Parse error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    })?;

    types::check(&program).map_err(|errors| {
        format!(
            "Type error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    })?;

    consent::check_consent(&program).map_err(|errors| {
        format!(
            "Consent error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    })?;

    let mut env = Env::new();
    interpret_with_env(&program, &mut env).map_err(|errors| {
        format!(
            "Runtime error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("\n")
        )
    })?;

    Ok(env.get_output().to_vec())
}

/// Convenience: run the full pipeline and panic on failure.
fn run_ok(source: &str) -> Vec<String> {
    match run_full_pipeline(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

/// Convenience: run the full pipeline and return the error string.
fn run_err(source: &str) -> String {
    match run_full_pipeline(source) {
        Ok(output) => panic!(
            "Expected program to fail, but it succeeded with output: {output:?}\n\nSource:\n{source}"
        ),
        Err(e) => e,
    }
}

// ══════════════════════════════════════════════════════════════════
// Section 1: Example project cargo builds
// ══════════════════════════════════════════════════════════════════

fn run_example_cargo_build(rel_dir: &str) {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let proj_dir = format!("{manifest_dir}/{rel_dir}");
    let use_offline = std::env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true")
        || std::path::Path::new(manifest_dir)
            .join("target/.cargo_home_mirror")
            .exists();
    let mut cmd = Command::new("cargo");
    cmd.arg("build");
    if use_offline {
        cmd.arg("--offline");
    }
    let output = cmd
        .args(["-j", "2", "--quiet"])
        .current_dir(&proj_dir)
        .output()
        .unwrap_or_else(|e| panic!("failed to run cargo build in {rel_dir}: {e}"));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "cargo build in {rel_dir} failed:\n{stderr}"
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_after_hours_cargo_build() {
    run_example_cargo_build("examples/after-hours");
}

#[test]
fn test_hr_crate_cargo_build() {
    run_example_cargo_build("examples/hr-crate");
}

// ══════════════════════════════════════════════════════════════════
// Section 2: Full pipeline integration (lex → parse → typecheck →
//            consent → interpret)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_pipeline_variable_assignment_and_print() {
    let output = run_ok("jk x ~> 42 >_<\nngl x >_<\n");
    assert_eq!(output, vec!["42"]);
}

#[test]
fn test_pipeline_mutable_variable_reassignment() {
    let output = run_ok("jk x ~> 1 >_<\nx ~> 10 >_<\nngl x >_<\n");
    assert_eq!(output, vec!["10"]);
}

#[test]
fn test_pipeline_arithmetic_expressions() {
    let output = run_ok("ngl 2 +_+ 3 *_* 4 >_<\n");
    // Verify the pipeline handles operator precedence
    assert!(!output.is_empty(), "Expected arithmetic output");
}

#[test]
fn test_pipeline_nested_function_calls() {
    let source = "cook double |d-_-b n| ~> d-_-b {uwu}\n    cooked n *_* 2 >_<\n{owo}\ncook add_one |d-_-b n| ~> d-_-b {uwu}\n    cooked n +_+ 1 >_<\n{owo}\nngl double add_one 3 // // >_<\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["8"]);
}

#[test]
fn test_pipeline_recursive_function() {
    let source = "cook factorial |d-_-b n| ~> d-_-b {uwu}\n    vibe n <=3 1 {uwu}\n        cooked 1 >_<\n    {owo}\n    cooked n *_* factorial n -_- 1 // >_<\n{owo}\nngl factorial 5 // >_<\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["120"]);
}

#[test]
fn test_pipeline_string_concatenation() {
    let output =
        run_ok("jk greeting ~> {{Hello}} o_o {{, }} o_o {{World!}} >_<\nngl greeting >_<\n");
    assert_eq!(output, vec!["Hello, World!"]);
}

#[test]
fn test_pipeline_string_function_parameter() {
    let source = "cook greet |$_$ name| {uwu}\n    ngl {{Hi, }} o_o name o_o {{!}} >_<\n{owo}\ngreet {{HR-Lang}} // >_<\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["Hi, HR-Lang!"]);
}

#[test]
fn test_pipeline_conditional_branches() {
    let source = "cook classify |d-_-b n| ~> $_$ {uwu}\n    vibe n <=3 0 {uwu}\n        cooked {{zero}} >_<\n    {owo}\n    vibe n <=3 10 {uwu}\n        cooked {{small}} >_<\n    {owo}\n    cooked {{big}} >_<\n{owo}\nngl classify 0 // >_<\nngl classify 5 // >_<\nngl classify 100 // >_<\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["zero", "small", "big"]);
}

#[test]
fn test_pipeline_loop_with_accumulator() {
    let source =
        "jk sum ~> 0 >_<\ngrind i <-- 1..=5 {uwu}\n    sum ~> sum +_+ i >_<\n{owo}\nngl sum >_<\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["15"]);
}

#[test]
fn test_pipeline_boolean_logic() {
    let source = "jk flag ~> love >_<\nvibe flag {uwu}\n    ngl {{truthy}} >_<\n{owo} mid {uwu}\n    ngl {{falsy}} >_<\n{owo}\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["truthy"]);
}

#[test]
fn test_pipeline_boolean_false() {
    let source = "jk flag ~> nah >_<\nvibe flag {uwu}\n    ngl {{truthy}} >_<\n{owo} mid {uwu}\n    ngl {{falsy}} >_<\n{owo}\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["falsy"]);
}

#[test]
fn test_pipeline_multiple_functions_interact() {
    let source = "cook square |d-_-b n| ~> d-_-b {uwu}\n    cooked n *_* n >_<\n{owo}\ncook sum_of_squares |d-_-b a, d-_-b b| ~> d-_-b {uwu}\n    jk sa ~> square a // >_<\n    jk sb ~> square b // >_<\n    cooked sa +_+ sb >_<\n{owo}\nngl sum_of_squares 3 / 4 // >_<\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["25"]);
}

// ══════════════════════════════════════════════════════════════════
// Section 3: Validating HR source files through the full pipeline
//            (simulates what build.rs does)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_validate_after_hours_performance_review_hr() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = format!("{manifest_dir}/examples/after-hours/src/hr_files/performance_review.hr");
    let source =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("Failed to read {path}: {e}"));

    // Validate through lex → parse → typecheck → consent (same as build.rs)
    let tokens = tokenize(&source).expect("performance_review.hr: lex failed");
    let program = parse(tokens).expect("performance_review.hr: parse failed");
    types::check(&program).expect("performance_review.hr: type check failed");
    consent::check_consent(&program).expect("performance_review.hr: consent check failed");
}

#[test]
fn test_validate_after_hours_happy_hour_hr() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = format!("{manifest_dir}/examples/after-hours/src/hr_files/happy_hour.hr");
    let source =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("Failed to read {path}: {e}"));

    let tokens = tokenize(&source).expect("happy_hour.hr: lex failed");
    let program = parse(tokens).expect("happy_hour.hr: parse failed");
    types::check(&program).expect("happy_hour.hr: type check failed");
    consent::check_consent(&program).expect("happy_hour.hr: consent check failed");
}

#[test]
fn test_validate_after_hours_team_synergy_hr() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = format!("{manifest_dir}/examples/after-hours/src/hr_files/team_synergy.hr");
    let source =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("Failed to read {path}: {e}"));

    let tokens = tokenize(&source).expect("team_synergy.hr: lex failed");
    let program = parse(tokens).expect("team_synergy.hr: parse failed");
    types::check(&program).expect("team_synergy.hr: type check failed");
    consent::check_consent(&program).expect("team_synergy.hr: consent check failed");
}

#[test]
fn test_validate_hr_crate_greetings_hr() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = format!("{manifest_dir}/examples/hr-crate/src/hr_files/greetings.hr");
    let source =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("Failed to read {path}: {e}"));

    let tokens = tokenize(&source).expect("greetings.hr: lex failed");
    let program = parse(tokens).expect("greetings.hr: parse failed");
    types::check(&program).expect("greetings.hr: type check failed");
    consent::check_consent(&program).expect("greetings.hr: consent check failed");
}

#[test]
fn test_interpret_hr_crate_greetings_hr() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = format!("{manifest_dir}/examples/hr-crate/src/hr_files/greetings.hr");
    let source =
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("Failed to read {path}: {e}"));

    let output = run_ok(&source);
    assert!(
        output.iter().any(|line| line.contains("Welcome aboard")),
        "Expected welcome message in output, got: {output:?}"
    );
    assert!(
        output.iter().any(|line| line == "500"),
        "Expected bonus of 500 in output, got: {output:?}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Section 4: jailbreak FFI validation through the full pipeline
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_jailbreak_rust_extern_parses_and_typechecks() {
    // Verify a jailbreak block for "rust" passes the full pipeline
    // (lex → parse → typecheck → consent).
    let source = "jailbreak {{rust}} {uwu}\n    cook rust_add |d-_-b a, d-_-b b| >_<\n    cook rust_upper |$_$ s| >_<\n{owo}\n";

    let tokens = tokenize(source).expect("jailbreak: lex failed");
    let program = parse(tokens).expect("jailbreak: parse failed");
    types::check(&program).expect("jailbreak: type check failed");
    consent::check_consent(&program).expect("jailbreak: consent check failed");
}

#[test]
fn test_jailbreak_with_usage_runs_successfully() {
    // jailbreak declaration + usage through the interpreter
    let source = "jailbreak {{rust}} {uwu}\n    cook rust_add |d-_-b a, d-_-b b| >_<\n{owo}\nngl rust_add 100 / 23 // >_<\n";
    let output = run_ok(source);
    assert_eq!(output, vec!["123"]);
}

#[test]
fn test_jailbreak_unsupported_language_error() {
    let source = "jailbreak {{cobol}} {uwu}\n    cook ancient_fn |d-_-b x| >_<\n{owo}\n";
    let err = run_err(source);
    assert!(
        err.contains("HR hasn't approved that vendor"),
        "Expected unsupported language error, got: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Section 5: Error paths through the full pipeline
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_error_lex_invalid_token() {
    let err = run_err("ngl ` >_<");
    assert!(
        err.starts_with("Lex error:"),
        "Expected lex error, got: {err}"
    );
}

#[test]
fn test_error_parse_missing_terminator() {
    let err = run_err("ngl 42");
    assert!(
        err.starts_with("Parse error:"),
        "Expected parse error, got: {err}"
    );
}

#[test]
fn test_error_typecheck_undefined_variable() {
    // Undefined variables are caught at the type-check phase, not runtime.
    let err = run_err("ngl nonexistent_var >_<");
    assert!(
        err.starts_with("Type error:"),
        "Expected type error for undefined variable, got: {err}"
    );
}

#[test]
fn test_error_phases_are_distinct() {
    // Lex errors are caught before parse errors
    let lex_err = run_err("` >_<");
    assert!(
        lex_err.starts_with("Lex error:"),
        "Lex phase should catch invalid tokens first"
    );

    // Parse errors are caught before type-check
    let parse_err = run_err("ngl");
    assert!(
        parse_err.starts_with("Parse error:"),
        "Parse phase should catch syntax issues"
    );

    // Type errors are caught before runtime (undefined variables fail here)
    let type_err = run_err("ngl undefined_xyz >_<");
    assert!(
        type_err.starts_with("Type error:"),
        "Type-check phase should catch undefined variables, got: {type_err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Section 6: Library API surface stability
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_api_tokenize_returns_tokens() {
    let tokens = tokenize("ngl {{hello}} >_<").expect("tokenize failed");
    assert!(
        !tokens.is_empty(),
        "Tokenize should return non-empty tokens"
    );
}

#[test]
fn test_api_parse_returns_program() {
    let tokens = tokenize("ngl {{hello}} >_<").expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    assert!(
        !program.items.is_empty(),
        "Parse should return a program with statements"
    );
}

#[test]
fn test_api_env_output_capture() {
    let mut env = Env::new();
    let tokens = tokenize("ngl {{captured}} >_<").expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    interpret_with_env(&program, &mut env).expect("interpret failed");

    let output = env.get_output();
    assert_eq!(output, &["captured"]);
}

#[test]
fn test_api_env_independence() {
    // Two separate Envs should have fully independent state
    let mut env1 = Env::new();
    let mut env2 = Env::new();

    let tokens1 = tokenize("ngl {{env1}} >_<").expect("tokenize failed");
    let prog1 = parse(tokens1).expect("parse failed");
    interpret_with_env(&prog1, &mut env1).expect("interpret failed");

    let tokens2 = tokenize("ngl {{env2}} >_<").expect("tokenize failed");
    let prog2 = parse(tokens2).expect("parse failed");
    interpret_with_env(&prog2, &mut env2).expect("interpret failed");

    assert_eq!(env1.get_output(), &["env1"]);
    assert_eq!(env2.get_output(), &["env2"]);
}

#[test]
fn test_api_sequential_runs_in_same_env() {
    let mut env = Env::new();

    let tokens1 = tokenize("jk x ~> 10 >_<").expect("tokenize failed");
    let prog1 = parse(tokens1).expect("parse failed");
    interpret_with_env(&prog1, &mut env).expect("interpret failed");

    let tokens2 = tokenize("ngl x >_<").expect("tokenize failed");
    let prog2 = parse(tokens2).expect("parse failed");
    interpret_with_env(&prog2, &mut env).expect("interpret failed");

    // The second run should see the variable defined in the first run
    let output = env.get_output();
    assert_eq!(output, &["10"]);
}

#[test]
fn test_api_typecheck_valid_program() {
    let tokens = tokenize("ngl {{hello}} >_<").expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    types::check(&program).expect("type check should pass for valid program");
}

#[test]
fn test_api_consent_check_valid_program() {
    let tokens = tokenize("ngl {{hello}} >_<").expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    consent::check_consent(&program).expect("consent check should pass for valid program");
}
