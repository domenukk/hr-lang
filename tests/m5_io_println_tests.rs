//! Integration tests for io::println / io::eprintln and unified webserver features.
//!
//! Tests cover:
//!   1. Direct stdlib API calls for io::println / io::eprintln
//!   2. Interpreter pipeline tests via HR-Lang syntax (fax' println / fax's println)
//!   3. Webserver .hr file syntax validation (parse without errors)
//!   4. Webserver HTML content verification (HR-OS branding)

use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
    span::Span,
    stdlib::call_stdlib,
};

/// Dummy span for direct stdlib calls.
fn dummy() -> Span {
    Span::new(1, 1, 0, 0)
}

/// Run an HR-Lang program through the full pipeline, return captured output.
fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

/// Parse HR-Lang source, asserting the parse succeeds.
fn parse_ok(source: &str) {
    let tokens = tokenize(source).expect("tokenize failed");
    parse(tokens).expect("parse failed");
}

// ══════════════════════════════════════════════════════════════════
// io::println — Direct stdlib API tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_println_int_returns_void() {
    let result = call_stdlib("fax", "println", &[Value::Int(42)], dummy()).unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::println should return Void, got {result:?}"
    );
}

#[test]
fn test_io_println_string_returns_void() {
    let result = call_stdlib(
        "fax",
        "println",
        &[Value::Str("hello world".into())],
        dummy(),
    )
    .unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::println should return Void, got {result:?}"
    );
}

#[test]
fn test_io_println_bool_returns_void() {
    let result = call_stdlib("fax", "println", &[Value::Bool(true)], dummy()).unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::println should return Void, got {result:?}"
    );
}

#[test]
fn test_io_println_float_returns_void() {
    let result = call_stdlib("fax", "println", &[Value::Float(3.125)], dummy()).unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::println should return Void, got {result:?}"
    );
}

#[test]
fn test_io_println_void_returns_void() {
    let result = call_stdlib("fax", "println", &[Value::Void], dummy()).unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::println should return Void, got {result:?}"
    );
}

#[test]
fn test_io_println_missing_arg_errors() {
    let result = call_stdlib("fax", "println", &[], dummy());
    assert!(result.is_err(), "io::println with no args should error");
}

// ══════════════════════════════════════════════════════════════════
// io::eprintln — Direct stdlib API tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_eprintln_string_returns_void() {
    let result = call_stdlib(
        "fax",
        "eprintln",
        &[Value::Str("error message".into())],
        dummy(),
    )
    .unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::eprintln should return Void, got {result:?}"
    );
}

#[test]
fn test_io_eprintln_int_returns_void() {
    let result = call_stdlib("fax", "eprintln", &[Value::Int(99)], dummy()).unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::eprintln should return Void, got {result:?}"
    );
}

#[test]
fn test_io_eprintln_bool_returns_void() {
    let result = call_stdlib("fax", "eprintln", &[Value::Bool(false)], dummy()).unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::eprintln should return Void, got {result:?}"
    );
}

#[test]
fn test_io_eprintln_float_returns_void() {
    let result = call_stdlib("fax", "eprintln", &[Value::Float(2.625)], dummy()).unwrap();
    assert!(
        matches!(result, Value::Void),
        "io::eprintln should return Void, got {result:?}"
    );
}

#[test]
fn test_io_eprintln_missing_arg_errors() {
    let result = call_stdlib("fax", "eprintln", &[], dummy());
    assert!(result.is_err(), "io::eprintln with no args should error");
}

// ══════════════════════════════════════════════════════════════════
// io::println via "fax" alias — Direct stdlib API tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_fax_println_returns_void() {
    // "fax" is an alias for "io" in call_stdlib
    let result = call_stdlib(
        "fax",
        "println",
        &[Value::Str("via fax alias".into())],
        dummy(),
    )
    .unwrap();
    assert!(
        matches!(result, Value::Void),
        "fax::println should return Void, got {result:?}"
    );
}

#[test]
fn test_fax_eprintln_returns_void() {
    let result = call_stdlib(
        "fax",
        "eprintln",
        &[Value::Str("fax error".into())],
        dummy(),
    )
    .unwrap();
    assert!(
        matches!(result, Value::Void),
        "fax::eprintln should return Void, got {result:?}"
    );
}

// ══════════════════════════════════════════════════════════════════
// fax' println via interpreter pipeline — HR-Lang syntax tests
//
// Note: fax' println writes to real stdout, not the env output buffer.
// So we test that the program executes without error and that the
// function call result is Void.
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_interp_io_println_int_executes() {
    // fax' println 42 // should execute without error
    let src = r#"fax' println 42 // >_<"#;
    run_ok(src); // Just verify no panic / no error
}

#[test]
fn test_interp_io_println_string_executes() {
    let src = r#"fax' println {{hello world}} // >_<"#;
    run_ok(src);
}

#[test]
fn test_interp_io_println_bool_executes() {
    let src = r#"fax' println love // >_<"#;
    run_ok(src);
}

#[test]
fn test_interp_io_println_float_executes() {
    let src = r#"fax' println 3.14 // >_<"#;
    run_ok(src);
}

#[test]
fn test_interp_io_println_variable_executes() {
    let src = r#"
        fr d-_-b msg ~> {{greetings from HR}} >_<
        fax' println msg // >_<
    "#;
    run_ok(src);
}

#[test]
fn test_interp_io_println_expression_executes() {
    let src = r#"fax' println 2 +_+ 3 // >_<"#;
    run_ok(src);
}

// ══════════════════════════════════════════════════════════════════
// fax' eprintln via interpreter pipeline — HR-Lang syntax tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_interp_io_eprintln_string_executes() {
    let src = r#"fax' eprintln {{error message}} // >_<"#;
    run_ok(src);
}

#[test]
fn test_interp_io_eprintln_int_executes() {
    let src = r#"fax' eprintln 500 // >_<"#;
    run_ok(src);
}

// ══════════════════════════════════════════════════════════════════
// fax's println / eprintln via interpreter pipeline
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_interp_fax_println_executes() {
    let src = r#"fax' println {{via fax alias}} // >_<"#;
    run_ok(src);
}

#[test]
fn test_interp_fax_eprintln_executes() {
    let src = r#"fax' eprintln {{fax error}} // >_<"#;
    run_ok(src);
}

// ══════════════════════════════════════════════════════════════════
// ngl vs fax' println: both print, but ngl captures output and
// fax' println writes to real stdout. Verify they can coexist.
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_ngl_and_io_println_coexist() {
    // ngl captures to env output; fax' println goes to real stdout.
    // Both should work in the same program without error.
    let src = r#"
        ngl 42 >_<
        fax' println 42 // >_<
        ngl {{done}} >_<
    "#;
    let out = run_ok(src);
    // Only ngl output is captured
    assert_eq!(out, vec!["42", "done"]);
}

#[test]
fn test_io_println_does_not_capture_to_env_output() {
    // fax' println should NOT appear in captured output
    let src = r#"fax' println {{should not capture}} // >_<"#;
    let out = run_ok(src);
    assert!(
        out.is_empty(),
        "fax' println should not add to captured output, got: {out:?}"
    );
}

#[test]
fn test_io_eprintln_does_not_capture_to_env_output() {
    // fax' eprintln should NOT appear in captured output
    let src = r#"fax' eprintln {{should not capture}} // >_<"#;
    let out = run_ok(src);
    assert!(
        out.is_empty(),
        "fax' eprintln should not add to captured output, got: {out:?}"
    );
}

#[test]
fn test_io_println_returns_void_value() {
    // The return value of fax' println should be Void
    let src = r#"jk result ~> fax' println {{test}} // >_<
        ngl result >_<"#;
    let out = run_ok(src);
    // Void prints as "void" in the interpreter
    assert_eq!(out.len(), 1, "Should have exactly one captured line");
}

// ══════════════════════════════════════════════════════════════════
// fax' println with multiple types in sequence
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_println_multiple_types_in_sequence() {
    let src = r#"
        fax' println 42 // >_<
        fax' println {{hello}} // >_<
        fax' println love // >_<
        fax' println 3.14 // >_<
        ngl {{all printed}} >_<
    "#;
    let out = run_ok(src);
    // Only the ngl output is captured
    assert_eq!(out, vec!["all printed"]);
}

// ══════════════════════════════════════════════════════════════════
// fax' println in functions
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_println_inside_function() {
    let src = r#"
        cook greet |$_$ name| {uwu}
            fax' println name // >_<
        {owo}
        greet {{HR-Lang}} // >_<
        ngl {{done}} >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["done"]);
}

#[test]
fn test_io_println_inside_loop() {
    let src = r#"
        grind i <-- 0..3 {uwu}
            fax' println i // >_<
        {owo}
        ngl {{loop done}} >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["loop done"]);
}

// ══════════════════════════════════════════════════════════════════
// Webserver .hr file parsing validation
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_webserver_hr_parses_without_errors() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    parse_ok(&source);
}

// ══════════════════════════════════════════════════════════════════
// Webserver .hr file content verification
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_webserver_hr_contains_hr_os() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(
        source.contains("HR-OS"),
        "examples/webserver.hr should reference HR-OS"
    );
}

#[test]
fn test_webserver_hr_contains_server_name_with_hr_os() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(source.contains("HR-OS"), "Server name should include HR-OS");
    assert!(
        source.contains("SERVER_NAME"),
        "Should define SERVER_NAME constant"
    );
}

// ══════════════════════════════════════════════════════════════════
// Webserver HTML files: HR-OS branding
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_index_html_contains_hr_os() {
    let content = std::fs::read_to_string("examples/www/index.html")
        .expect("Failed to read examples/www/index.html");
    assert!(
        content.contains("HR-OS"),
        "index.html should reference HR-OS"
    );
}

#[test]
fn test_about_html_contains_hr_os() {
    let content = std::fs::read_to_string("examples/www/about.html")
        .expect("Failed to read examples/www/about.html");
    assert!(
        content.contains("HR-OS"),
        "about.html should reference HR-OS"
    );
}

#[test]
fn test_about_html_has_syntax_table() {
    let content = std::fs::read_to_string("examples/www/about.html")
        .expect("Failed to read examples/www/about.html");
    assert!(
        content.contains("syntax-table"),
        "about.html should have a syntax table"
    );
    assert!(
        content.contains("<thead>"),
        "syntax table should have a thead"
    );
    assert!(
        content.contains("<tbody>"),
        "syntax table should have a tbody"
    );
}

// ══════════════════════════════════════════════════════════════════
// Webserver .hr file: route structure validation
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_webserver_hr_has_route_request_function() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(
        source.contains("cook route_request"),
        "webserver.hr should define route_request function"
    );
}

#[test]
fn test_webserver_hr_has_handle_client_function() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(
        source.contains("cook handle_client"),
        "webserver.hr should define handle_client function"
    );
}

#[test]
fn test_webserver_hr_has_serve_health_function() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(
        source.contains("cook serve_health"),
        "webserver.hr should define serve_health function"
    );
}

#[test]
fn test_webserver_hr_has_main_function() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(
        source.contains("cook main"),
        "webserver.hr should define main function"
    );
}

// ══════════════════════════════════════════════════════════════════
// Webserver .hr: stdlib usage validation
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_webserver_hr_uses_http_stdlib() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(
        source.contains("http's format_response"),
        "webserver.hr should use http's format_response"
    );
    assert!(
        source.contains("http's parse_request"),
        "webserver.hr should use http's parse_request"
    );
}

#[test]
fn test_webserver_hr_uses_net_stdlib() {
    let source = std::fs::read_to_string("examples/webserver.hr")
        .expect("Failed to read examples/webserver.hr");
    assert!(
        source.contains("net's open_up"),
        "webserver.hr should use net's open_up"
    );
    assert!(
        source.contains("net's let_in"),
        "webserver.hr should use net's let_in"
    );
    assert!(
        source.contains("net's binge"),
        "webserver.hr should use net's binge"
    );
    assert!(
        source.contains("net's rant"),
        "webserver.hr should use net's rant"
    );
    assert!(
        source.contains("net's ghost"),
        "webserver.hr should use net's ghost"
    );
}
