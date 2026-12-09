// ── Kwargs Syntax Tests ──────────────────────────────────────────
//
// Trailing labels in call arguments are syntactic sugar for readability.
// These tests verify that the syntax parses and examples work correctly.

use hr_lang::{lexer::tokenize, parser::parse};

/// Verify that a source string parses without errors.
fn assert_parses(src: &str) {
    let tokens = tokenize(src).expect("lexer failed");
    parse(tokens).expect("parser failed");
}

// ═══════════════════════════════════════════════════════════════════
//  Parser: valid syntax still parses
// ═══════════════════════════════════════════════════════════════════

#[test]
fn test_basic_function_parses() {
    assert_parses("cook greet |$_$ name| {uwu} ngl name >_< {owo} greet {{hi}} // >_<");
}

#[test]
fn test_slash_call_parses() {
    assert_parses(
        "cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo} add 1 / 2 // >_<",
    );
}

#[test]
fn test_method_call_parses() {
    assert_parses(
        "\
        drip Counter {uwu} \
            d-_-b count >_< \
        {owo} \
        lock_in Counter {uwu} \
            cook inc |me| {uwu} me ~> my count +_+ 1 >_< {owo} \
        {owo} \
        fr d-_-b c ~> Counter {| count: 0 |} >_< \
        c's inc // >_<",
    );
}

// ═══════════════════════════════════════════════════════════════════
//  Integration: example files parse correctly
// ═══════════════════════════════════════════════════════════════════

#[test]
fn test_webserver_example_parses() {
    let src = std::fs::read_to_string("examples/webserver.hr").expect("read webserver.hr");
    assert_parses(&src);
}

#[test]
fn test_kwargs_and_struct_methods_fixture_parses() {
    let src = r#"
drip Point {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}

cook move_pt |Point p, d-_-b dx, d-_-b dy| ~> Point {uwu}
    cooked Point {| x: p's x +_+ dx, y: p's y +_+ dy |} >_<
{owo}

cook main || ~> d-_-b {uwu}
    fr Point start ~> Point {| x: 3, y: 4 |} >_<
    fr Point next ~> move_pt start p / 2 dx / 5 dy // >_<
    cooked next's x +_+ next's y >_<
{owo}
"#;
    assert_parses(src);
}
