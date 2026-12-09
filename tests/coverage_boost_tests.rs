//! Coverage boost tests for HR-Lang.
//! Adds tests across error, span, type system, consent, interpreter, and lexer modules.

use hr_lang::{
    error::{ErrorKind, HrError},
    span::Span,
};

// ══════════════════════════════════════════════════════════════
// Error Module Tests
// ══════════════════════════════════════════════════════════════
#[test]
pub(crate) fn test_error_kind_vibe_check_contains_complaint_number() {
    assert!(ErrorKind::Lex.vibe_check().contains("Complaint #"));
    assert!(ErrorKind::Parse.vibe_check().contains("Complaint #"));
    assert!(ErrorKind::Type.vibe_check().contains("Complaint #"));
    assert!(ErrorKind::Consent.vibe_check().contains("Complaint #"));
    assert!(ErrorKind::Runtime.vibe_check().contains("Complaint #"));
    assert!(ErrorKind::Io.vibe_check().contains("Complaint #"));
}

#[test]
pub(crate) fn test_hr_error_new_with_span() {
    let err = HrError::new(ErrorKind::Lex, "bad token", Some(Span::new(1, 5, 4, 3)));
    assert_eq!(err.kind, ErrorKind::Lex);
    assert_eq!(err.message, "bad token");
    assert_eq!(err.span.unwrap().line, 1);
    assert_eq!(err.span.unwrap().col, 5);
    assert!(err.hint.is_none());
}

#[test]
pub(crate) fn test_hr_error_new_without_span() {
    let err = HrError::new(ErrorKind::Runtime, "oops", None);
    assert!(err.span.is_none());
    assert_eq!(err.message, "oops");
}

#[test]
pub(crate) fn test_cb_hr_error_with_hint() {
    let err = HrError::new(ErrorKind::Type, "wrong type", None).with_hint("try casting with `as`");
    assert_eq!(err.hint.as_deref(), Some("try casting with `as`"));
}

#[test]
pub(crate) fn test_hr_error_lex_constructor() {
    let err = HrError::lex("unexpected character", Span::new(3, 7, 20, 1));
    assert_eq!(err.kind, ErrorKind::Lex);
    assert_eq!(err.span.unwrap().line, 3);
}

#[test]
pub(crate) fn test_cb_hr_error_display_contains_emoji() {
    let err = HrError::new(
        ErrorKind::Parse,
        "unexpected token",
        Some(Span::new(2, 3, 5, 1)),
    );
    let display = format!("{err}");
    assert!(display.contains("💀"), "Display should contain parse emoji");
}

#[test]
pub(crate) fn test_hr_error_display_contains_message() {
    let err = HrError::new(ErrorKind::Runtime, "division by zero", None);
    let display = format!("{err}");
    assert!(
        display.contains("division by zero"),
        "Display should contain message"
    );
}

#[test]
pub(crate) fn test_hr_error_display_contains_span_info() {
    let err = HrError::new(ErrorKind::Type, "mismatch", Some(Span::new(10, 5, 100, 3)));
    let display = format!("{err}");
    assert!(display.contains("10:5"), "Display should contain line:col");
}

#[test]
pub(crate) fn test_hr_error_display_contains_hint() {
    let err = HrError::new(ErrorKind::Consent, "ghosted", None).with_hint("use rebound instead");
    let display = format!("{err}");
    assert!(
        display.contains("use rebound instead"),
        "Display should contain hint"
    );
}

#[test]
pub(crate) fn test_hr_error_display_contains_department() {
    let err = HrError::new(ErrorKind::Io, "file not found", None);
    let display = format!("{err}");
    assert!(
        display.contains("Ghost Protocol Affairs"),
        "Display should contain department"
    );
}

#[test]
pub(crate) fn test_cb_hr_error_display_contains_vibe() {
    let err = HrError::new(ErrorKind::Lex, "bad", None);
    let display = format!("{err}");
    assert!(
        display.contains("Vibe:"),
        "Display should contain vibe section"
    );
}

#[test]
pub(crate) fn test_error_kind_clone() {
    let k = ErrorKind::Parse;
    let k2 = k.clone();
    assert_eq!(k, k2);
}

#[test]
pub(crate) fn test_error_kind_debug() {
    let debug_str = format!("{:?}", ErrorKind::Consent);
    assert_eq!(debug_str, "Consent");
}

#[test]
pub(crate) fn test_hr_error_clone() {
    let err = HrError::new(ErrorKind::Type, "test", Some(Span::new(1, 1, 0, 4))).with_hint("hint");
    let err2 = err.clone();
    assert_eq!(err.message, err2.message);
    assert_eq!(err.hint, err2.hint);
}

// ══════════════════════════════════════════════════════════════
// Span Module Tests
// ══════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_span_new() {
    let s = Span::new(5, 10, 42, 7);
    assert_eq!(s.line, 5);
    assert_eq!(s.col, 10);
    assert_eq!(s.start, 42);
    assert_eq!(s.len, 7);
}

#[test]
pub(crate) fn test_span_zero_length() {
    let s = Span::new(1, 1, 0, 0);
    assert_eq!(s.len, 0);
}

#[test]
pub(crate) fn test_span_copy() {
    let s1 = Span::new(1, 2, 3, 4);
    let s2 = s1;
    assert_eq!(s1, s2);
}
#[test]
pub(crate) fn test_span_equality() {
    let s1 = Span::new(1, 1, 0, 5);
    let s2 = Span::new(1, 1, 0, 5);
    assert_eq!(s1, s2);
}

#[test]
pub(crate) fn test_span_inequality_line() {
    assert_ne!(Span::new(1, 1, 0, 5), Span::new(2, 1, 0, 5));
}

#[test]
pub(crate) fn test_span_inequality_col() {
    assert_ne!(Span::new(1, 1, 0, 5), Span::new(1, 2, 0, 5));
}

#[test]
pub(crate) fn test_span_inequality_start() {
    assert_ne!(Span::new(1, 1, 0, 5), Span::new(1, 1, 1, 5));
}

#[test]
pub(crate) fn test_span_inequality_len() {
    assert_ne!(Span::new(1, 1, 0, 5), Span::new(1, 1, 0, 6));
}

#[test]
pub(crate) fn test_span_debug() {
    let s = Span::new(3, 7, 20, 5);
    let debug = format!("{s:?}");
    assert!(debug.contains("3"), "Debug should contain line");
    assert!(debug.contains("7"), "Debug should contain col");
}

#[test]
pub(crate) fn test_span_large_values() {
    let s = Span::new(100_000, 500, 999_999, 10_000);
    assert_eq!(s.line, 100_000);
    assert_eq!(s.col, 500);
    assert_eq!(s.start, 999_999);
    assert_eq!(s.len, 10_000);
}

// ══════════════════════════════════════════════════════════════
// Type System Tests — has_plot_armor
// ══════════════════════════════════════════════════════════════

use hr_lang::{ast::types::HrType, types::has_plot_armor};

#[test]
pub(crate) fn test_has_plot_armor_int() {
    assert!(has_plot_armor(&HrType::Int));
}

#[test]
pub(crate) fn test_has_plot_armor_float() {
    assert!(has_plot_armor(&HrType::Float));
}

#[test]
pub(crate) fn test_has_plot_armor_bool() {
    assert!(has_plot_armor(&HrType::Bool));
}

#[test]
pub(crate) fn test_has_plot_armor_char() {
    assert!(has_plot_armor(&HrType::Char));
}

#[test]
pub(crate) fn test_has_no_plot_armor_str() {
    assert!(!has_plot_armor(&HrType::Str));
}

#[test]
pub(crate) fn test_has_no_plot_armor_void() {
    assert!(!has_plot_armor(&HrType::Void));
}

#[test]
pub(crate) fn test_has_no_plot_armor_array() {
    assert!(!has_plot_armor(&HrType::Array(Box::new(HrType::Int))));
}

#[test]
pub(crate) fn test_has_no_plot_armor_tuple() {
    assert!(!has_plot_armor(&HrType::Tuple(vec![HrType::Str])));
}

#[test]
pub(crate) fn test_has_no_plot_armor_hashmap() {
    assert!(!has_plot_armor(&HrType::HashMap(
        Box::new(HrType::Str),
        Box::new(HrType::Int)
    )));
}

#[test]
pub(crate) fn test_has_no_plot_armor_option() {
    assert!(!has_plot_armor(&HrType::Option(Box::new(HrType::Int))));
}

#[test]
pub(crate) fn test_has_no_plot_armor_result() {
    assert!(!has_plot_armor(&HrType::Result(
        Box::new(HrType::Int),
        Box::new(HrType::Str)
    )));
}

#[test]
pub(crate) fn test_has_plot_armor_ref() {
    assert!(has_plot_armor(&HrType::Ref(Box::new(HrType::Int), None)));
}

#[test]
pub(crate) fn test_has_no_plot_armor_ref_mut() {
    assert!(!has_plot_armor(&HrType::RefMut(
        Box::new(HrType::Int),
        None
    )));
}

#[test]
pub(crate) fn test_has_no_plot_armor_named() {
    assert!(!has_plot_armor(&HrType::Named("MyStruct".to_string())));
}

#[test]
pub(crate) fn test_has_no_plot_armor_function() {
    assert!(!has_plot_armor(&HrType::Function(
        vec![HrType::Int],
        Box::new(HrType::Void)
    )));
}

// ══════════════════════════════════════════════════════════════
// Type System Tests — types_compatible and fmt_type
// ══════════════════════════════════════════════════════════════

use hr_lang::types::{fmt_type, is_numeric, types_compatible};

#[test]
pub(crate) fn test_types_compatible_same_int() {
    assert!(types_compatible(&HrType::Int, &HrType::Int));
}

#[test]
pub(crate) fn test_types_compatible_same_str() {
    assert!(types_compatible(&HrType::Str, &HrType::Str));
}

#[test]
pub(crate) fn test_types_compatible_same_bool() {
    assert!(types_compatible(&HrType::Bool, &HrType::Bool));
}

#[test]
pub(crate) fn test_types_incompatible_int_str() {
    assert!(!types_compatible(&HrType::Int, &HrType::Str));
}

#[test]
pub(crate) fn test_types_incompatible_bool_int() {
    assert!(!types_compatible(&HrType::Bool, &HrType::Int));
}

#[test]
pub(crate) fn test_types_compatible_named_same() {
    let a = HrType::Named("Point".to_string());
    let b = HrType::Named("Point".to_string());
    assert!(types_compatible(&a, &b));
}

#[test]
pub(crate) fn test_types_incompatible_named_different() {
    let a = HrType::Named("Point".to_string());
    let b = HrType::Named("Line".to_string());
    assert!(!types_compatible(&a, &b));
}

#[test]
pub(crate) fn test_is_numeric_int() {
    assert!(is_numeric(&HrType::Int));
}

#[test]
pub(crate) fn test_is_numeric_float() {
    assert!(is_numeric(&HrType::Float));
}

#[test]
pub(crate) fn test_is_not_numeric_str() {
    assert!(!is_numeric(&HrType::Str));
}

#[test]
pub(crate) fn test_is_not_numeric_bool() {
    assert!(!is_numeric(&HrType::Bool));
}

#[test]
pub(crate) fn test_fmt_type_int() {
    assert_eq!(fmt_type(&HrType::Int), "d-_-b");
}

#[test]
pub(crate) fn test_fmt_type_float() {
    assert_eq!(fmt_type(&HrType::Float), "d-__-b");
}

#[test]
pub(crate) fn test_fmt_type_bool() {
    assert_eq!(fmt_type(&HrType::Bool), "vibes");
}

#[test]
pub(crate) fn test_fmt_type_str() {
    assert_eq!(fmt_type(&HrType::Str), "$_$");
}

#[test]
pub(crate) fn test_fmt_type_char() {
    assert_eq!(fmt_type(&HrType::Char), "('.')");
}

#[test]
pub(crate) fn test_fmt_type_void() {
    assert_eq!(fmt_type(&HrType::Void), "[REDACTED]");
}

#[test]
pub(crate) fn test_fmt_type_array() {
    assert_eq!(fmt_type(&HrType::Array(Box::new(HrType::Int))), "array");
}

#[test]
pub(crate) fn test_fmt_type_option() {
    assert_eq!(fmt_type(&HrType::Option(Box::new(HrType::Int))), "Option");
}

// ══════════════════════════════════════════════════════════════
// Lexer Edge Case Tests
// ══════════════════════════════════════════════════════════════

use hr_lang::lexer::{token::TokenKind, tokenize};

#[test]
pub(crate) fn test_lex_empty_string_produces_eof() {
    let tokens = tokenize("").expect("should succeed");
    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, TokenKind::Eof);
}

#[test]
pub(crate) fn test_lex_whitespace_only_produces_eof() {
    let tokens = tokenize("   \t  \n  ").expect("should succeed");
    assert_eq!(tokens.last().unwrap().kind, TokenKind::Eof);
}

#[test]
pub(crate) fn test_lex_single_integer_value() {
    let tokens = tokenize("42").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof.len(), 1);
    assert!(matches!(non_eof[0].kind, TokenKind::IntLit(42)));
}

#[test]
pub(crate) fn test_lex_zero_integer() {
    let tokens = tokenize("0").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(matches!(non_eof[0].kind, TokenKind::IntLit(0)));
}

#[test]
pub(crate) fn test_lex_float_literal_value() {
    let tokens = tokenize("3.14").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(matches!(non_eof[0].kind, TokenKind::FloatLit(_)));
}

#[test]
pub(crate) fn test_lex_string_literal_content() {
    // Double-quoted strings are banned — brace strings are the way
    let tokens = tokenize("{{hello}}").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(matches!(non_eof[0].kind, TokenKind::StringLit(_)));
}

#[test]
pub(crate) fn test_lex_double_quoted_string_is_rejected() {
    let result = tokenize("\"hello\"");
    assert!(result.is_err(), "Double-quoted strings should be rejected");
}

#[test]
pub(crate) fn test_lex_char_literal_value() {
    let tokens = tokenize("'a'").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(matches!(non_eof[0].kind, TokenKind::CharLit('a')));
}

#[test]
pub(crate) fn test_lex_identifier_name() {
    let tokens = tokenize("myVar").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(matches!(&non_eof[0].kind, TokenKind::Ident(n) if n == "myVar"));
}

#[test]
pub(crate) fn test_lex_bool_love_keyword() {
    let tokens = tokenize("love").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof[0].kind, TokenKind::Love);
}

#[test]
pub(crate) fn test_lex_bool_nah_keyword() {
    let tokens = tokenize("nah").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof[0].kind, TokenKind::Nah);
}

#[test]
pub(crate) fn test_lex_multiple_tokens_dry_decl() {
    let tokens = tokenize("fr x ~> 42 >_<").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(non_eof.len() >= 4, "Expected at least 4 tokens");
}

#[test]
pub(crate) fn test_lex_comment_skipped() {
    let tokens = tokenize("42 ~//~ comment\n43").expect("should succeed");
    let ints: Vec<_> = tokens
        .iter()
        .filter(|t| matches!(t.kind, TokenKind::IntLit(_)))
        .collect();
    assert_eq!(ints.len(), 2);
}

#[test]
pub(crate) fn test_lex_token_line_tracking() {
    let tokens = tokenize("42\n{{hello}}").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof[0].span.line, 1);
    assert_eq!(non_eof[1].span.line, 2);
}

// ══════════════════════════════════════════════════════════════
// Interpreter Pipeline Tests
// ══════════════════════════════════════════════════════════════

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    parser::parse,
};

/// Run and return output lines.
pub(crate) fn run_ok(src: &str) -> Vec<String> {
    let tokens = tokenize(src).expect("lex failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

#[test]
pub(crate) fn test_interp_print_zero() {
    assert_eq!(run_ok("ngl 0 >_<"), vec!["0"]);
}

#[test]
pub(crate) fn test_interp_print_negative() {
    assert_eq!(run_ok("ngl 0 -_- 1 >_<"), vec!["-1"]);
}

#[test]
pub(crate) fn test_interp_print_empty_string() {
    assert_eq!(run_ok("ngl {{}} >_<"), vec![""]);
}

#[test]
pub(crate) fn test_interp_print_multiline_output() {
    assert_eq!(
        run_ok("ngl 1 >_<\nngl 2 >_<\nngl 3 >_<"),
        vec!["1", "2", "3"]
    );
}

#[test]
pub(crate) fn test_interp_add_integers() {
    assert_eq!(run_ok("ngl 2 +_+ 3 >_<"), vec!["5"]);
}

#[test]
pub(crate) fn test_interp_subtract_integers() {
    assert_eq!(run_ok("ngl 10 -_- 3 >_<"), vec!["7"]);
}

#[test]
pub(crate) fn test_interp_multiply_integers() {
    assert_eq!(run_ok("ngl 4 *_* 5 >_<"), vec!["20"]);
}

#[test]
pub(crate) fn test_interp_divide_integers() {
    assert_eq!(run_ok("ngl 10 /_/ 2 >_<"), vec!["5"]);
}

#[test]
pub(crate) fn test_interp_modulo_integers() {
    assert_eq!(run_ok("ngl 10 %_% 3 >_<"), vec!["1"]);
}

#[test]
pub(crate) fn test_interp_boolean_and_true() {
    assert_eq!(run_ok("ngl love &&> love >_<"), vec!["love"]);
}

#[test]
pub(crate) fn test_interp_boolean_and_false() {
    assert_eq!(run_ok("ngl love &&> nah >_<"), vec!["nah"]);
}

#[test]
pub(crate) fn test_interp_boolean_or_true() {
    assert_eq!(run_ok("ngl nah ||> love >_<"), vec!["love"]);
}

#[test]
pub(crate) fn test_interp_boolean_or_both_false() {
    assert_eq!(run_ok("ngl nah ||> nah >_<"), vec!["nah"]);
}

#[test]
pub(crate) fn test_cb_interp_string_concat() {
    assert_eq!(
        run_ok("ngl {{hello}} o_o {{ world}} >_<"),
        vec!["hello world"]
    );
}

#[test]
pub(crate) fn test_interp_comparison_less_than_true() {
    assert_eq!(run_ok("ngl 1 <3 2 >_<"), vec!["love"]);
}

#[test]
pub(crate) fn test_interp_comparison_less_than_false() {
    assert_eq!(run_ok("ngl 2 <3 1 >_<"), vec!["nah"]);
}

#[test]
pub(crate) fn test_interp_comparison_equal_true() {
    assert_eq!(run_ok("ngl 42 =_= 42 >_<"), vec!["love"]);
}

#[test]
pub(crate) fn test_interp_comparison_equal_false() {
    assert_eq!(run_ok("ngl 42 =_= 43 >_<"), vec!["nah"]);
}

#[test]
pub(crate) fn test_interp_comparison_not_equal_true() {
    assert_eq!(run_ok("ngl 42 !_= 43 >_<"), vec!["love"]);
}

#[test]
pub(crate) fn test_interp_var_dry_declaration() {
    assert_eq!(run_ok("fr x ~> 42 >_<\nngl x >_<"), vec!["42"]);
}

#[test]
pub(crate) fn test_interp_var_wet_mutation() {
    assert_eq!(run_ok("jk x ~> 10 >_<\nx ~> 20 >_<\nngl x >_<"), vec!["20"]);
}

#[test]
pub(crate) fn test_interp_if_true_branch() {
    assert_eq!(run_ok("vibe love {uwu} ngl 1 >_< {owo}"), vec!["1"]);
}

#[test]
pub(crate) fn test_interp_if_false_with_else() {
    assert_eq!(
        run_ok("vibe nah {uwu} ngl 1 >_< {owo} mid {uwu} ngl 2 >_< {owo}"),
        vec!["2"]
    );
}

#[test]
pub(crate) fn test_interp_while_loop_basic() {
    let out = run_ok(
        "jk i ~> 0 >_< yolo {uwu} vibe i =_= 3 {uwu} dip >_< {owo} ngl i >_< i ~> i +_+ 1 >_< {owo}",
    );
    assert_eq!(out, vec!["0", "1", "2"]);
}

#[test]
pub(crate) fn test_cb_interp_for_loop_range() {
    let out = run_ok("grind i <-- 0..3 {uwu} ngl i >_< {owo}");
    assert_eq!(out, vec!["0", "1", "2"]);
}

#[test]
pub(crate) fn test_interp_function_call_simple() {
    let out = run_ok("cook greet || {uwu} ngl {{hi}} >_< {owo}\ngreet // >_<");
    assert_eq!(out, vec!["hi"]);
}

#[test]
pub(crate) fn test_interp_function_with_return_value() {
    let out = run_ok(
        "cook double |d-_-b x| ~> d-_-b {uwu} cooked x *_* 2 >_< {owo}\nngl double 5 // >_<",
    );
    assert_eq!(out, vec!["10"]);
}

// ══════════════════════════════════════════════════════════════
// Consent Env Unit Tests (public API only)
// ══════════════════════════════════════════════════════════════

use hr_lang::consent::env::{ConsentEnv, OwnershipState};

#[test]
pub(crate) fn test_consent_env_new_scope_depth() {
    let env = ConsentEnv::new();
    assert_eq!(env.scope_depth(), 0);
}

#[test]
pub(crate) fn test_consent_env_define_and_lookup() {
    let mut env = ConsentEnv::new();
    env.define("count", HrType::Int, 5);
    let info = env.lookup("count");
    assert!(info.is_some());
    assert_eq!(info.unwrap().ty, HrType::Int);
    assert_eq!(info.unwrap().defined_line, 5);
}

#[test]
pub(crate) fn test_consent_env_ghost_variable() {
    let mut env = ConsentEnv::new();
    env.define("data", HrType::Str, 1);
    assert!(!env.is_ghosted("data"));
    env.ghost("data", 2, "sink");
    assert!(env.is_ghosted("data"));
}

#[test]
pub(crate) fn test_consent_env_scope_push_pop_isolates_vars() {
    let mut env = ConsentEnv::new();
    env.define("outer", HrType::Int, 1);
    env.push_scope();
    env.define("inner", HrType::Int, 2);
    assert!(env.lookup("inner").is_some());
    assert!(env.lookup("outer").is_some());
    env.pop_scope();
    assert!(env.lookup("inner").is_none());
    assert!(env.lookup("outer").is_some());
}

#[test]
pub(crate) fn test_consent_env_scope_depth_changes() {
    let mut env = ConsentEnv::new();
    assert_eq!(env.scope_depth(), 0);
    env.push_scope();
    assert_eq!(env.scope_depth(), 1);
    env.push_scope();
    assert_eq!(env.scope_depth(), 2);
    env.pop_scope();
    assert_eq!(env.scope_depth(), 1);
}

#[test]
pub(crate) fn test_consent_env_fr_fling_tracking() {
    let mut env = ConsentEnv::new();
    env.define("x", HrType::Str, 1);
    assert!(!env.has_fr_flings("x"));
    env.add_fr_fling("x", "r", 2);
    assert!(env.has_fr_flings("x"));
    assert_eq!(env.fr_fling_count("x"), 1);
}

#[test]
pub(crate) fn test_consent_env_jk_fling_tracking() {
    let mut env = ConsentEnv::new();
    env.define("x", HrType::Str, 1);
    assert!(env.has_jk_fling("x").is_none());
    env.add_jk_fling("x", "w", 2);
    assert!(env.has_jk_fling("x").is_some());
}

#[test]
pub(crate) fn test_consent_env_is_local_to_current_scope() {
    let mut env = ConsentEnv::new();
    env.define("outer", HrType::Int, 1);
    env.push_scope();
    env.define("inner", HrType::Int, 2);
    assert!(env.is_local_to_current_scope("inner"));
    assert!(!env.is_local_to_current_scope("outer"));
}

#[test]
pub(crate) fn test_consent_env_lookup_nonexistent_returns_none() {
    let env = ConsentEnv::new();
    assert!(env.lookup("nonexistent").is_none());
}

#[test]
pub(crate) fn test_consent_env_ghost_nonexistent_returns_false() {
    let mut env = ConsentEnv::new();
    assert!(!env.ghost("nonexistent", 1, "target"));
}

#[test]
pub(crate) fn test_consent_env_default_trait_impl() {
    let env = ConsentEnv::default();
    assert_eq!(env.scope_depth(), 0);
}

#[test]
pub(crate) fn test_consent_env_ghosted_state_fields() {
    let mut env = ConsentEnv::new();
    env.define("val", HrType::Str, 10);
    env.ghost("val", 15, "dest");
    let info = env.lookup("val").unwrap();
    assert_eq!(info.state, OwnershipState::Ghosted);
    assert_eq!(info.ghosted_line, Some(15));
    assert_eq!(info.ghosted_to.as_deref(), Some("dest"));
}

#[test]
pub(crate) fn test_consent_env_multiple_fr_flings() {
    let mut env = ConsentEnv::new();
    env.define("x", HrType::Str, 1);
    env.add_fr_fling("x", "r1", 2);
    env.add_fr_fling("x", "r2", 3);
    assert_eq!(env.fr_fling_count("x"), 2);
}

#[test]
pub(crate) fn test_consent_env_merge_branches_both_owned() {
    let mut env = ConsentEnv::new();
    env.define("x", HrType::Str, 1);
    let branch1 = env.clone();
    let branch2 = env.clone();
    env.merge_branches(vec![branch1, branch2]);
    let info = env.lookup("x").unwrap();
    assert_eq!(info.state, OwnershipState::Owned);
}

#[test]
pub(crate) fn test_consent_env_merge_branches_both_ghosted() {
    let mut env = ConsentEnv::new();
    env.define("x", HrType::Str, 1);

    let mut branch1 = env.clone();
    branch1.ghost("x", 2, "a");
    let mut branch2 = env.clone();
    branch2.ghost("x", 3, "b");

    env.merge_branches(vec![branch1, branch2]);
    let info = env.lookup("x").unwrap();
    assert_eq!(info.state, OwnershipState::Ghosted);
}

#[test]
pub(crate) fn test_consent_env_merge_branches_mixed_conditionally_ghosted() {
    let mut env = ConsentEnv::new();
    env.define("x", HrType::Str, 1);

    let branch1 = env.clone(); // x is Owned
    let mut branch2 = env.clone();
    branch2.ghost("x", 2, "a"); // x is Ghosted

    env.merge_branches(vec![branch1, branch2]);
    let info = env.lookup("x").unwrap();
    assert_eq!(info.state, OwnershipState::ConditionallyGhosted);
}

// ══════════════════════════════════════════════════════════════
// Value Type Tests
// ══════════════════════════════════════════════════════════════

use hr_lang::interpreter::value::Value;

#[test]
pub(crate) fn test_value_int_display() {
    assert_eq!(format!("{}", Value::Int(42)), "42");
}

#[test]
pub(crate) fn test_value_float_display() {
    let s = format!("{}", Value::Float(3.15));
    assert!(s.starts_with("3.15"), "Expected float display");
}

#[test]
pub(crate) fn test_value_bool_love_display() {
    assert_eq!(format!("{}", Value::Bool(true)), "love");
}

#[test]
pub(crate) fn test_value_bool_nah_display() {
    assert_eq!(format!("{}", Value::Bool(false)), "nah");
}

#[test]
pub(crate) fn test_value_str_display() {
    assert_eq!(format!("{}", Value::Str("hi".into())), "hi");
}

#[test]
pub(crate) fn test_value_char_display() {
    assert_eq!(format!("{}", Value::Char('z')), "z");
}

#[test]
pub(crate) fn test_value_void_display() {
    assert_eq!(format!("{}", Value::Void), "[REDACTED]");
}

#[test]
pub(crate) fn test_value_is_equal_int() {
    assert!(Value::Int(5).is_equal(&Value::Int(5)));
    assert!(!Value::Int(5).is_equal(&Value::Int(6)));
}

#[test]
pub(crate) fn test_value_is_equal_str() {
    assert!(Value::Str("a".into()).is_equal(&Value::Str("a".into())));
    assert!(!Value::Str("a".into()).is_equal(&Value::Str("b".into())));
}

#[test]
pub(crate) fn test_value_is_equal_bool() {
    assert!(Value::Bool(true).is_equal(&Value::Bool(true)));
    assert!(!Value::Bool(true).is_equal(&Value::Bool(false)));
}

#[test]
pub(crate) fn test_value_is_equal_void() {
    assert!(Value::Void.is_equal(&Value::Void));
}

#[test]
pub(crate) fn test_value_is_equal_different_types() {
    assert!(!Value::Int(1).is_equal(&Value::Str("1".into())));
}

#[test]
pub(crate) fn test_value_deep_clone_int() {
    let v = Value::Int(99);
    let cloned = v.deep_clone();
    assert!(v.is_equal(&cloned));
}

#[test]
pub(crate) fn test_value_deep_clone_str() {
    let v = Value::Str("hello".into());
    let cloned = v.deep_clone();
    assert!(v.is_equal(&cloned));
}

#[test]
pub(crate) fn test_value_type_name_int() {
    assert_eq!(Value::Int(0).type_name(), "d-_-b");
}

#[test]
pub(crate) fn test_value_type_name_str() {
    assert_eq!(Value::Str("".into()).type_name(), "$_$");
}

#[test]
pub(crate) fn test_value_type_name_bool() {
    assert_eq!(Value::Bool(true).type_name(), "vibes");
}

#[test]
pub(crate) fn test_value_type_name_void() {
    assert_eq!(Value::Void.type_name(), "[REDACTED]");
}

#[test]
pub(crate) fn test_value_type_name_char() {
    assert_eq!(Value::Char('x').type_name(), "('.')");
}

#[test]
pub(crate) fn test_value_type_name_float() {
    assert_eq!(Value::Float(1.0).type_name(), "d-__-b");
}

// ══════════════════════════════════════════════════════════════
// Interpreter Env Unit Tests
// ══════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_env_define_and_get() {
    let mut env = Env::new();
    env.define("x", Value::Int(42), false, false);
    assert!(env.get("x").is_some());
    assert!(Value::Int(42).is_equal(env.get("x").unwrap()));
}

#[test]
pub(crate) fn test_env_scope_isolation() {
    let mut env = Env::new();
    env.define("outer", Value::Int(1), false, false);
    env.push_scope();
    env.define("inner", Value::Int(2), false, false);
    assert!(env.get("inner").is_some());
    env.pop_scope();
    assert!(env.get("inner").is_none());
    assert!(env.get("outer").is_some());
}

#[test]
pub(crate) fn test_env_set_mutable_var() {
    let mut env = Env::new();
    env.define("x", Value::Int(10), true, false);
    let result = env.set("x", Value::Int(20), Span::new(1, 1, 0, 1));
    assert!(result.is_ok());
    assert!(Value::Int(20).is_equal(env.get("x").unwrap()));
}

#[test]
pub(crate) fn test_env_set_immutable_var_fails() {
    let mut env = Env::new();
    env.define("x", Value::Int(10), false, false);
    let result = env.set("x", Value::Int(20), Span::new(1, 1, 0, 1));
    assert!(result.is_err());
}

#[test]
pub(crate) fn test_env_define_function() {
    let mut env = Env::new();
    env.define_function("myFunc", Value::Void);
    assert!(env.get_function("myFunc").is_some());
}

#[test]
pub(crate) fn test_env_get_function_nonexistent() {
    let env = Env::new();
    assert!(env.get_function("nope").is_none());
}

#[path = "submodules/coverage_boost_tests_p2.rs"]
mod coverage_boost_tests_p2;
