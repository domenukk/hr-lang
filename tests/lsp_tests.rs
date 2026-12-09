//! LSP integration tests for HR-Lang.
//!
//! These test the internal diagnostic/navigation functions directly,
//! without requiring a running LSP server.

#![cfg(feature = "lsp")]

use hr_lang::lsp;

// ── Diagnostic tests ────────────────────────────────────────────

#[test]
fn test_valid_code_produces_no_diagnostics() {
    // A valid HR-Lang program should produce zero diagnostics.
    let source = r#"
cook main || {uwu}
    ngl {{hello world}} >_<
{owo}
"#;
    let diagnostics = lsp::generate_diagnostics(source);
    assert!(
        diagnostics.is_empty(),
        "Valid code should produce no diagnostics, got: {diagnostics:?}"
    );
}

#[test]
fn test_invalid_syntax_produces_error_diagnostic() {
    // Completely broken syntax should produce at least one diagnostic.
    let source = r#"cook {uwu} >_< {owo}"#;
    let diagnostics = lsp::generate_diagnostics(source);
    assert!(
        !diagnostics.is_empty(),
        "Invalid syntax should produce at least one diagnostic"
    );
    // Check that it's an error severity
    let first = &diagnostics[0];
    assert_eq!(
        first.severity,
        Some(tower_lsp::lsp_types::DiagnosticSeverity::ERROR),
        "Syntax errors should be ERROR severity"
    );
}

#[test]
fn test_unterminated_string_produces_lex_error() {
    // An unterminated string literal should be caught by the lexer.
    let source = r#"fr d-_-b x ~> {{hello"#;
    let diagnostics = lsp::generate_diagnostics(source);
    assert!(
        !diagnostics.is_empty(),
        "Unterminated string should produce a diagnostic"
    );
    // The message should come from the lexer (hr-lang-lexerror source)
    let first = &diagnostics[0];
    assert!(
        first.source.as_ref().is_some_and(|s| s.contains("lex")),
        "Should be a lex error, got source: {:?}",
        first.source
    );
}

#[test]
fn test_consent_violation_produces_consent_diagnostic() {
    let source = r#"
cook main || {uwu}
    fr $_$ s ~> {{hello}} >_<
    fr $_$ s2 ~> s >_<
    ngl s >_<
{owo}
"#;
    let diagnostics = lsp::generate_diagnostics(source);
    assert!(
        diagnostics
            .iter()
            .any(|d| d.source.as_ref().is_some_and(|s| s.contains("consent"))),
        "Use-after-move should produce a consent error diagnostic, got: {diagnostics:?}"
    );
}

// ── Conversion tests ────────────────────────────────────────────

#[test]
fn test_hr_error_to_diagnostic_preserves_span_info() {
    use hr_lang::{
        error::{ErrorKind, HrError},
        span::Span,
    };

    let error = HrError::new(
        ErrorKind::Type,
        "types are not vibing bestie",
        Some(Span::new(5, 10, 40, 15)),
    );

    let diag = lsp::hr_error_to_diagnostic(&error);

    // Span is 1-based, LSP range is 0-based
    assert_eq!(diag.range.start.line, 4);
    assert_eq!(diag.range.start.character, 9);
    assert_eq!(diag.range.end.character, 24); // 9 + 15
    assert!(diag.message.contains("types are not vibing bestie"));
    assert!(diag.message.contains("Filed by"));
}

#[test]
fn test_hr_error_to_diagnostic_without_span() {
    use hr_lang::error::{ErrorKind, HrError};

    let error = HrError::new(ErrorKind::Runtime, "crashed and burned", None);
    let diag = lsp::hr_error_to_diagnostic(&error);

    // No span means position (0, 0)
    assert_eq!(diag.range.start.line, 0);
    assert_eq!(diag.range.start.character, 0);
}

// ── Go-to-definition tests ──────────────────────────────────────

#[test]
fn test_find_definition_for_function() {
    let source = r#"
cook greet || {uwu}
    ngl {{hey bestie}} >_<
{owo}
"#;
    let tokens = hr_lang::lexer::tokenize(source).expect("lex should succeed");
    let program = hr_lang::parser::parse(tokens).expect("parse should succeed");

    let span = lsp::find_definition(&program, "greet");
    assert!(span.is_some(), "Should find definition of 'greet'");
    let span = span.unwrap();
    assert!(span.line > 0, "Span line should be positive");
}

#[test]
fn test_find_definition_returns_none_for_unknown() {
    let source = r#"
cook main || {uwu}
    ngl {{hello}} >_<
{owo}
"#;
    let tokens = hr_lang::lexer::tokenize(source).expect("lex should succeed");
    let program = hr_lang::parser::parse(tokens).expect("parse should succeed");

    let span = lsp::find_definition(&program, "nonexistent_function");
    assert!(span.is_none(), "Should not find unknown definition");
}

// ── Hover tests ─────────────────────────────────────────────────

#[test]
fn test_hover_info_for_function() {
    let source = r#"
cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    cooked a +_+ b >_<
{owo}
"#;
    let tokens = hr_lang::lexer::tokenize(source).expect("lex should succeed");
    let program = hr_lang::parser::parse(tokens).expect("parse should succeed");

    let info = lsp::hover_info(&program, "add");
    assert!(info.is_some(), "Should have hover info for 'add'");
    let info = info.unwrap();
    assert!(info.contains("cook add"), "Hover should contain signature");
    assert!(info.contains("no cap"), "Hover should use doomscroll tone");
}

#[test]
fn test_hover_info_returns_none_for_unknown() {
    let source = "cook main || {uwu} ngl {{hi}} >_< {owo}";
    let tokens = hr_lang::lexer::tokenize(source).expect("lex should succeed");
    let program = hr_lang::parser::parse(tokens).expect("parse should succeed");

    let info = lsp::hover_info(&program, "ghost_function");
    assert!(info.is_none(), "Should not have hover for unknown name");
}

// ── Span conversion tests ───────────────────────────────────────

#[test]
fn test_span_to_range_boundary_values() {
    use hr_lang::span::Span;

    // Line 1, col 1 → LSP line 0, char 0
    let span = Span::new(1, 1, 0, 5);
    let range = lsp::span_to_range(span);
    assert_eq!(range.start.line, 0);
    assert_eq!(range.start.character, 0);
    assert_eq!(range.end.character, 5);
}
