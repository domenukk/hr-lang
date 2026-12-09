//! Tests for HR-Lang error messages — verify HR-themed wording, emoji, and structure.

use hr_lang::{
    error::{ErrorKind, HrError},
    interpreter::interpret,
    lexer::tokenize,
    parser::parse,
    span::Span,
};

/// Lex + parse + interpret, expecting errors.
fn interpret_err(src: &str) -> Vec<HrError> {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    interpret(&program).unwrap_err()
}

/// Lex, expecting errors.
fn lex_err(src: &str) -> Vec<HrError> {
    tokenize(src).unwrap_err()
}

/// Lex + parse, expecting errors.
fn parse_err(src: &str) -> Vec<HrError> {
    let tokens = tokenize(src).expect("lexer should succeed");
    parse(tokens).unwrap_err()
}

// ── ErrorKind emoji tests ───────────────────────────────────────

#[test]
fn test_error_kind_lex_emoji() {
    assert_eq!(ErrorKind::Lex.emoji(), "🗿");
}

#[test]
fn test_error_kind_parse_emoji() {
    assert_eq!(ErrorKind::Parse.emoji(), "💀");
}

#[test]
fn test_error_kind_type_emoji() {
    assert_eq!(ErrorKind::Type.emoji(), "🔥");
}

#[test]
fn test_error_kind_consent_emoji() {
    assert_eq!(ErrorKind::Consent.emoji(), "🚫");
}

#[test]
fn test_error_kind_runtime_emoji() {
    assert_eq!(ErrorKind::Runtime.emoji(), "💥");
}

#[test]
fn test_error_kind_io_emoji() {
    assert_eq!(ErrorKind::Io.emoji(), "📁");
}

// ── ErrorKind label tests ───────────────────────────────────────

#[test]
fn test_error_kind_lex_label() {
    assert_eq!(ErrorKind::Lex.label(), "LexError");
}

#[test]
fn test_error_kind_parse_label() {
    assert_eq!(ErrorKind::Parse.label(), "ParseError");
}

#[test]
fn test_error_kind_type_label() {
    assert_eq!(ErrorKind::Type.label(), "TypeError");
}

#[test]
fn test_error_kind_consent_label() {
    assert_eq!(ErrorKind::Consent.label(), "ConsentViolation");
}

#[test]
fn test_error_kind_runtime_label() {
    assert_eq!(ErrorKind::Runtime.label(), "RuntimeError");
}

#[test]
fn test_error_kind_io_label() {
    assert_eq!(ErrorKind::Io.label(), "IOError");
}

// ── ErrorKind vibe_check tests ──────────────────────────────────

#[test]
fn test_error_kind_lex_vibe_check_is_hr_themed() {
    let vibe = ErrorKind::Lex.vibe_check();
    assert!(
        vibe.contains("Complaint"),
        "Lex vibe should be HR-themed: {vibe}"
    );
}

#[test]
fn test_error_kind_parse_vibe_check_is_hr_themed() {
    let vibe = ErrorKind::Parse.vibe_check();
    assert!(
        vibe.contains("Complaint"),
        "Parse vibe should be HR-themed: {vibe}"
    );
}

#[test]
fn test_error_kind_type_vibe_check_is_hr_themed() {
    let vibe = ErrorKind::Type.vibe_check();
    assert!(
        vibe.contains("Complaint"),
        "Type vibe should be HR-themed: {vibe}"
    );
}

#[test]
fn test_error_kind_runtime_vibe_check_is_hr_themed() {
    let vibe = ErrorKind::Runtime.vibe_check();
    assert!(
        vibe.contains("Complaint"),
        "Runtime vibe should be HR-themed: {vibe}"
    );
}

#[test]
fn test_error_kind_consent_vibe_check_is_hr_themed() {
    let vibe = ErrorKind::Consent.vibe_check();
    assert!(
        vibe.contains("Complaint"),
        "Consent vibe should be HR-themed: {vibe}"
    );
}

#[test]
fn test_error_kind_io_vibe_check_is_hr_themed() {
    let vibe = ErrorKind::Io.vibe_check();
    assert!(
        vibe.contains("Complaint"),
        "IO vibe should be HR-themed: {vibe}"
    );
}

// ── ErrorKind hr_department tests ───────────────────────────────

#[test]
fn test_error_kind_lex_department() {
    assert_eq!(
        ErrorKind::Lex.hr_department(),
        "Bureau of Unreadable Nonsense"
    );
}

#[test]
fn test_error_kind_parse_department() {
    assert_eq!(
        ErrorKind::Parse.hr_department(),
        "Dept. of 'Did You Even Try?'"
    );
}

#[test]
fn test_error_kind_type_department() {
    assert_eq!(
        ErrorKind::Type.hr_department(),
        "The Vibes Verification Squad"
    );
}

#[test]
fn test_error_kind_consent_department() {
    assert_eq!(
        ErrorKind::Consent.hr_department(),
        "Consent & Boundaries Division (they're tired)"
    );
}

#[test]
fn test_error_kind_runtime_department() {
    assert_eq!(
        ErrorKind::Runtime.hr_department(),
        "Dept. of 'It Worked On My Machine'"
    );
}

#[test]
fn test_error_kind_io_department() {
    assert_eq!(ErrorKind::Io.hr_department(), "Ghost Protocol Affairs");
}

// ── HrError construction and display ────────────────────────────

#[test]
fn test_hr_error_display_contains_emoji() {
    let err = HrError::new(ErrorKind::Lex, "bad token", Some(Span::new(1, 1, 0, 0)));
    let display = format!("{err}");
    assert!(
        display.contains("🗿"),
        "Display should contain lex emoji: {display}"
    );
}

#[test]
fn test_hr_error_display_contains_label() {
    let err = HrError::new(ErrorKind::Runtime, "crash", Some(Span::new(1, 1, 0, 0)));
    let display = format!("{err}");
    assert!(
        display.contains("RuntimeError"),
        "Display should contain label: {display}"
    );
}

#[test]
fn test_hr_error_display_contains_line_col() {
    let err = HrError::new(ErrorKind::Parse, "bad syntax", Some(Span::new(5, 10, 0, 0)));
    let display = format!("{err}");
    assert!(
        display.contains("5:10"),
        "Display should contain line:col: {display}"
    );
}

#[test]
fn test_hr_error_with_hint() {
    let err = HrError::new(ErrorKind::Type, "mismatch", Some(Span::new(1, 1, 0, 0)))
        .with_hint("Did you mean to cast?");
    let display = format!("{err}");
    assert!(
        display.contains("Did you mean to cast?"),
        "Display should contain hint: {display}"
    );
    assert!(
        display.contains("Hint"),
        "Display should label the hint: {display}"
    );
}

#[test]
fn test_hr_error_display_contains_vibe() {
    let err = HrError::new(ErrorKind::Runtime, "crash", Some(Span::new(1, 1, 0, 0)));
    let display = format!("{err}");
    assert!(
        display.contains("Vibe"),
        "Display should contain vibe section: {display}"
    );
}

#[test]
fn test_hr_error_display_contains_filed_by() {
    let err = HrError::new(
        ErrorKind::Consent,
        "unauthorized",
        Some(Span::new(1, 1, 0, 0)),
    );
    let display = format!("{err}");
    assert!(
        display.contains("Filed by"),
        "Display should contain filed by: {display}"
    );
}

#[test]
fn test_hr_error_lex_helper() {
    let err = HrError::lex("bad", Span::new(3, 7, 0, 0));
    assert_eq!(err.kind, ErrorKind::Lex);
    assert_eq!(err.message, "bad");
    assert_eq!(err.span.unwrap().line, 3);
    assert_eq!(err.span.unwrap().col, 7);
}

#[test]
fn test_hr_error_no_span() {
    let err = HrError::new(ErrorKind::Runtime, "no location", None);
    let display = format!("{err}");
    // Should not panic without a span
    assert!(display.contains("no location"));
}

// ── Lex error messages ──────────────────────────────────────────

#[test]
fn test_lex_error_double_quote_rejected() {
    // Double-quoted strings are permanently banned
    let errors = lex_err("\"hello\"");
    assert!(!errors.is_empty(), "Should produce at least one error");
    assert_eq!(errors[0].kind, ErrorKind::Lex);
    assert!(
        errors[0].message.contains("brace strings") || errors[0].message.contains("NOT it"),
        "Should reject with brace string suggestion: {}",
        errors[0].message
    );
}

#[test]
fn test_lex_error_unterminated_brace_string_message() {
    let errors = lex_err("{{unterminated");
    assert!(!errors.is_empty());
    assert!(errors[0].message.contains("Unterminated"));
}

#[test]
fn test_lex_error_unterminated_block_comment_message() {
    let errors = lex_err("~/~ never closed");
    assert!(errors[0].message.contains("Unterminated block comment"));
}

#[test]
fn test_lex_error_has_span() {
    let errors = lex_err("\"unterminated");
    assert!(
        errors[0].span.is_some(),
        "Lex errors should have span information"
    );
}

// ── Runtime error messages ──────────────────────────────────────

#[test]
fn test_runtime_error_undefined_variable() {
    let errors = interpret_err("ngl unknown_var >_<");
    assert!(!errors.is_empty());
    assert_eq!(errors[0].kind, ErrorKind::Runtime);
}

#[test]
fn test_runtime_error_division_by_zero() {
    let errors = interpret_err("ngl 1 /_/ 0 >_<");
    assert!(!errors.is_empty());
    assert_eq!(errors[0].kind, ErrorKind::Runtime);
}

#[test]
fn test_runtime_error_immutable_reassign() {
    let errors = interpret_err("fr d-_-b x ~> 1 >_< x ~> 2 >_<");
    assert!(!errors.is_empty());
    assert_eq!(errors[0].kind, ErrorKind::Runtime);
}

#[test]
fn test_runtime_error_index_out_of_bounds() {
    let errors = interpret_err("ngl [1, 2]@10 >_<");
    assert!(!errors.is_empty());
    assert_eq!(errors[0].kind, ErrorKind::Runtime);
}

// ── Parse error messages ────────────────────────────────────────

#[test]
fn test_parse_error_has_parse_kind() {
    // An expression that doesn't form valid HR-Lang syntax after valid tokens
    let errors = parse_err("{owo}");
    assert!(!errors.is_empty());
    assert_eq!(errors[0].kind, ErrorKind::Parse);
}

#[test]
fn test_parse_error_display_contains_skull_emoji() {
    let errors = parse_err("{owo}");
    let display = format!("{}", errors[0]);
    assert!(
        display.contains("💀"),
        "Parse error display should contain 💀: {display}"
    );
}
