/// Integration tests for the `filing` serialization system.
///
/// Tests the full HR-Lang interpreter path: source code → lex → parse → eval → filing.
use hr_lang::interpreter::env::Env;
use hr_lang::{interpreter::interpret_with_env, lexer::tokenize, parser::parse};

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
    let tokens = tokenize(source).expect("lex failed");
    let program = parse(tokens).expect("parse failed");
    hr_lang::types::check(&program)
        .unwrap_or_else(|errs| panic!("typecheck failed: {errs:#?}\nSource:\n{source}"));
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

fn run_expect_err(source: &str) -> String {
    match run_program(source) {
        Ok(output) => panic!("Expected program to fail, but it succeeded with output: {output:?}\n\nSource:\n{source}"),
        Err(e) => e,
    }
}

// ══════════════════════════════════════════════════════════════════
// filing's to_gossip — serialize values to JSON
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_filing_to_gossip_int() {
    let out = run_ok("jk json ~> filing's to_gossip 42 // >_<\nngl json  >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_filing_to_gossip_string() {
    let out = run_ok(
        r#"jk json ~> filing's to_gossip {{{hello}}} // >_<
ngl json  >_<"#,
    );
    assert_eq!(out, vec![r#""hello""#]);
}

#[test]
fn test_filing_to_gossip_bool() {
    let out = run_ok("jk json ~> filing's to_gossip love // >_<\nngl json  >_<");
    assert_eq!(out, vec!["true"]);
}

#[test]
fn test_filing_to_gossip_nah() {
    let out = run_ok("jk json ~> filing's to_gossip nah // >_<\nngl json  >_<");
    assert_eq!(out, vec!["false"]);
}

#[test]
fn test_filing_to_gossip_array() {
    let out =
        run_ok("jk arr ~> [1, 2, 3] >_<\njk json ~> filing's to_gossip arr // >_<\nngl json  >_<");
    assert_eq!(out, vec!["[1,2,3]"]);
}

#[test]
fn test_filing_to_gossip_hashmap() {
    let out = run_ok(
        r#"jk m ~> {| {{{name}}}: {{{Chad}}} |} >_<
jk json ~> filing's to_gossip m // >_<
ngl json  >_<"#,
    );
    let json_str = &out[0];
    assert!(
        json_str.contains("Chad"),
        "JSON should contain Chad: {json_str}"
    );
    assert!(
        json_str.contains("name"),
        "JSON should contain name key: {json_str}"
    );
}

// ══════════════════════════════════════════════════════════════════
// filing's from_gossip — deserialize JSON
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_filing_from_gossip_object() {
    let out = run_ok(
        r#"jk data ~> filing's from_gossip {{{{{
{"name":"Bob","age":30}
}}}}} // >_<
ngl data's get {{{name}}} // >_<"#,
    );
    assert_eq!(out, vec!["bet(Bob)"]);
}

#[test]
fn test_filing_from_gossip_array() {
    let out = run_ok(
        r#"jk arr ~> filing's from_gossip {{{[1,2,3]}}} // >_<
ngl arr  >_<"#,
    );
    assert_eq!(out, vec!["[1, 2, 3]"]);
}

#[test]
fn test_filing_from_gossip_invalid() {
    let err = run_expect_err(r#"jk x ~> filing's from_gossip {{{not json}}} // >_<"#);
    assert!(
        err.contains("Filing Error"),
        "Error should mention Filing: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// filing's to_gossip_pretty — pretty-print JSON
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_filing_to_gossip_pretty() {
    let out = run_ok(
        r#"jk m ~> {| {{{a}}}: 1 |} >_<
jk pretty ~> filing's to_gossip_pretty m // >_<
ngl pretty  >_<"#,
    );
    let output = out.join("\n");
    assert!(
        output.contains("\"a\""),
        "Pretty output should contain key: {output}"
    );
}

// ══════════════════════════════════════════════════════════════════
// filing's to_policy — serialize to TOML
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_filing_to_policy() {
    let out = run_ok(
        r#"drip ServerCfg {uwu}
    $_$ host >_<
    d-_-b port >_<
{owo}
jk m ~> ServerCfg {| host: {{{localhost}}}, port: 8080 |} >_<
jk toml_str ~> filing's to_policy m // >_<
ngl toml_str  >_<"#,
    );
    let output = out.join("\n");
    assert!(
        output.contains("localhost"),
        "TOML should contain host: {output}"
    );
    assert!(
        output.contains("8080"),
        "TOML should contain port: {output}"
    );
}

// ══════════════════════════════════════════════════════════════════
// filing's from_policy — deserialize TOML
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_filing_from_policy() {
    let out = run_ok(
        r#"jk data ~> filing's from_policy {{{{
name = "HR-Lang"
version = 42
}}}} // >_<
ngl data's get {{{name}}} // >_<"#,
    );
    assert_eq!(out, vec!["bet(HR-Lang)"]);
}

#[test]
fn test_filing_from_policy_invalid() {
    let err = run_expect_err(r#"jk x ~> filing's from_policy {{{[invalid toml}}} // >_<"#);
    assert!(
        err.contains("Filing Error"),
        "Error should mention Filing: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// .to_gossip() built-in method — available on ALL values
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_method_to_gossip_int() {
    let out = run_ok("ngl 42's to_gossip // >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_method_to_gossip_string() {
    let out = run_ok("jk txt ~> {{{hello}}} >_<\nngl txt's to_gossip // >_<");
    assert_eq!(out, vec![r#""hello""#]);
}

#[test]
fn test_method_to_gossip_array() {
    let out = run_ok("jk arr ~> [1, 2, 3] >_<\nngl arr's to_gossip // >_<");
    assert_eq!(out, vec!["[1,2,3]"]);
}

#[test]
fn test_method_to_gossip_bool_love() {
    let out = run_ok("ngl love's to_gossip // >_<");
    assert_eq!(out, vec!["true"]);
}

#[test]
fn test_method_to_gossip_pretty() {
    let out = run_ok(
        r#"jk m ~> {| {{{x}}}: 1 |} >_<
ngl m's to_gossip_pretty // >_<"#,
    );
    let output = out.join("\n");
    assert!(
        output.contains("\"x\""),
        "Pretty method should have key: {output}"
    );
}

// ══════════════════════════════════════════════════════════════════
// .to_policy() built-in method — available on serializable values
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_method_to_policy() {
    let out = run_ok(
        r#"jk m ~> {| {{{host}}}: {{{localhost}}} |} >_<
ngl m's to_policy // >_<"#,
    );
    let output = out.join("\n");
    assert!(
        output.contains("localhost"),
        "TOML method should produce output: {output}"
    );
}

// ══════════════════════════════════════════════════════════════════
// JSON roundtrip
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_json_roundtrip_via_interpreter() {
    let out = run_ok(
        r#"jk original ~> {| {{{name}}}: {{{HR-Lang}}}, {{{version}}}: {{{1}}} |} >_<
jk json ~> filing's to_gossip original // >_<
jk restored ~> filing's from_gossip json // >_<
ngl restored's get {{{name}}} // >_<"#,
    );
    assert_eq!(out, vec!["bet(HR-Lang)"]);
}

// ══════════════════════════════════════════════════════════════════
// Struct serialization
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_struct_to_gossip() {
    let out = run_ok(
        r#"
drip User {uwu} $_$ name >_< d-_-b age >_< {owo}

jk u ~> User {| name: {{{Chad}}}, age: 28 |} >_<
jk json ~> filing's to_gossip u // >_<
ngl json  >_<
"#,
    );
    let json_str = &out[0];
    assert!(
        json_str.contains("Chad"),
        "JSON should contain name: {json_str}"
    );
    assert!(
        json_str.contains("28"),
        "JSON should contain age: {json_str}"
    );
    assert!(
        json_str.contains("User"),
        "JSON should contain type: {json_str}"
    );
}

#[test]
fn test_struct_method_to_gossip() {
    let out = run_ok(
        r#"
drip Config {uwu} $_$ host >_< d-_-b port >_< {owo}

jk c ~> Config {| host: {{{localhost}}}, port: 3000 |} >_<
ngl c's to_gossip // >_<
"#,
    );
    let json_str = &out[0];
    assert!(
        json_str.contains("localhost"),
        "JSON should contain host: {json_str}"
    );
    assert!(
        json_str.contains("3000"),
        "JSON should contain port: {json_str}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Option serialization
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_option_bet_to_gossip() {
    let out = run_ok("jk x ~> bet(42) >_<\nngl filing's to_gossip x // >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_option_nope_to_gossip() {
    let out = run_ok("jk x ~> nope >_<\nngl filing's to_gossip x // >_<");
    assert_eq!(out, vec!["null"]);
}

// ══════════════════════════════════════════════════════════════════
// Error cases
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_unknown_filing_function() {
    let err = run_expect_err("jk x ~> filing's nonexistent 42 // >_<");
    assert!(
        err.contains("filing cabinet"),
        "Error should be on-brand: {err}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Nested structures
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_nested_hashmap_to_gossip() {
    let out = run_ok(
        r#"
drip Envelope {uwu}
    HashMap[$_$, d-_-b] data >_<
    $_$ label >_<
{owo}
jk inner ~> {| {{{a}}}: 1, {{{b}}}: 2 |} >_<
jk outer ~> Envelope {| data: inner, label: {{{test}}} |} >_<
ngl outer's to_gossip // >_<
"#,
    );
    let json_str = &out[0];
    assert!(
        json_str.contains("data"),
        "JSON should contain data key: {json_str}"
    );
    assert!(
        json_str.contains("label"),
        "JSON should contain label key: {json_str}"
    );
    assert!(
        json_str.contains("test"),
        "JSON should contain label value: {json_str}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Void serialization
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_void_to_gossip() {
    // Call a void-returning function and serialize the result
    let out = run_ok(
        r#"
cook noop || {uwu} {owo}
jk result ~> noop // >_<
ngl filing's to_gossip result // >_<
"#,
    );
    assert_eq!(out, vec!["null"]);
}
