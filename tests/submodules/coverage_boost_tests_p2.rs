use super::*;

#[test]
fn test_env_record_output() {
    let mut env = Env::new();
    env.record_output("hello".into());
    env.record_output("world".into());
    assert_eq!(env.get_output(), &["hello", "world"]);
}

#[test]
fn test_env_empty_output() {
    let env = Env::new();
    assert!(env.get_output().is_empty());
}

#[test]
fn test_env_define_struct() {
    let mut env = Env::new();
    env.define_struct("Point", vec!["x".into(), "y".into()]);
    let def = env.get_struct_def("Point");
    assert!(def.is_some());
    assert_eq!(def.unwrap(), &vec!["x".to_string(), "y".to_string()]);
}

#[test]
fn test_env_get_struct_def_nonexistent() {
    let env = Env::new();
    assert!(env.get_struct_def("Nope").is_none());
}

// ══════════════════════════════════════════════════════════════
// Formatter Tests
// ══════════════════════════════════════════════════════════════

use hr_lang::formatter::format_source;

#[test]
fn test_formatter_empty_input() {
    let result = format_source("");
    assert!(result.is_empty() || result.trim().is_empty());
}

#[test]
fn test_formatter_preserves_simple_statement() {
    let src = "ngl 42 >_<\n";
    let result = format_source(src);
    assert!(result.contains("ngl"), "Should preserve ngl keyword");
    assert!(result.contains("42"), "Should preserve value");
}

#[test]
fn test_formatter_preserves_variable_declaration() {
    let src = "fr x ~> 10 >_<\n";
    let result = format_source(src);
    assert!(result.contains("fr"), "Should preserve fr keyword");
    assert!(result.contains("x"), "Should preserve variable name");
}

// ══════════════════════════════════════════════════════════════
// Linter Tests
// ══════════════════════════════════════════════════════════════

use hr_lang::linter::lint;

#[test]
fn test_linter_empty_program_no_diagnostics() {
    let tokens = tokenize("").expect("lex");
    let program = parse(tokens).expect("parse");
    let diags = lint(&program);
    assert!(diags.is_empty());
}

#[test]
fn test_linter_simple_program_no_crash() {
    let tokens = tokenize("ngl 42 >_<").expect("lex");
    let program = parse(tokens).expect("parse");
    let _diags = lint(&program);
    // Just verifying it doesn't panic.
}

// ══════════════════════════════════════════════════════════════
// Additional Interpreter Pipeline Tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_interp_string_length_method() {
    assert_eq!(run_ok("ngl {{hello}}'s len // >_<"), vec!["5"]);
}

#[test]
fn test_interp_array_literal() {
    assert_eq!(
        run_ok("fr arr ~> [1, 2, 3] >_<\nngl arr's len // >_<"),
        vec!["3"]
    );
}

#[test]
fn test_interp_array_push() {
    let out = run_ok("jk arr ~> [1, 2] >_<\nyeet arr / 3 // >_<\nngl arr's len // >_<");
    assert_eq!(out, vec!["3"]);
}

#[test]
fn test_interp_print_love_literal() {
    assert_eq!(run_ok("ngl love >_<"), vec!["love"]);
}

#[test]
fn test_interp_print_nah_literal() {
    assert_eq!(run_ok("ngl nah >_<"), vec!["nah"]);
}

#[test]
fn test_interp_print_char_literal() {
    assert_eq!(run_ok("ngl 'a' >_<"), vec!["a"]);
}

#[test]
fn test_interp_print_large_integer() {
    assert_eq!(run_ok("ngl 999999 >_<"), vec!["999999"]);
}

#[test]
fn test_interp_nested_arithmetic() {
    assert_eq!(run_ok("ngl (2 +_+ 3) *_* 4 >_<"), vec!["20"]);
}

#[test]
fn test_interp_greater_than_comparison() {
    assert_eq!(run_ok("ngl 5 </3 2 >_<"), vec!["love"]);
}

#[test]
fn test_interp_greater_than_false() {
    assert_eq!(run_ok("ngl 1 </3 5 >_<"), vec!["nah"]);
}

#[test]
fn test_interp_less_equal() {
    assert_eq!(run_ok("ngl 3 <=3 3 >_<"), vec!["love"]);
}

#[test]
fn test_interp_greater_equal() {
    assert_eq!(run_ok("ngl 5 <=/3 5 >_<"), vec!["love"]);
}

#[test]
fn test_interp_not_operator() {
    assert_eq!(run_ok("ngl !> love >_<"), vec!["nah"]);
}

#[test]
fn test_interp_not_nah() {
    assert_eq!(run_ok("ngl !> nah >_<"), vec!["love"]);
}

#[test]
fn test_interp_empty_array() {
    let tokens = tokenize("fr arr ~> [] >_<\nngl arr's len // >_<").expect("lex");
    let program = parse(tokens).expect("parse");
    let mut env = Env::new();
    let result = interpret_with_env(&program, &mut env);
    // May fail type check without annotation, but shouldn't panic
    match result {
        Ok(val) => assert!(!format!("{val:?}").is_empty()),
        Err(errs) => assert!(!errs.is_empty()),
    }
}

#[test]
fn test_interp_multiple_var_declarations() {
    let out = run_ok("fr a ~> 1 >_<\nfr b ~> 2 >_<\nfr c ~> 3 >_<\nngl a +_+ b +_+ c >_<");
    assert_eq!(out, vec!["6"]);
}

#[test]
fn test_interp_var_shadowing_in_scope() {
    let out = run_ok("fr x ~> 10 >_<\nvibe love {uwu} fr x ~> 20 >_< ngl x >_< {owo}\nngl x >_<");
    // Inner x = 20, outer x = 10 (unchanged after scope)
    assert_eq!(out, vec!["20", "10"]);
}
#[test]
fn test_interp_exponentiation() {
    assert_eq!(run_ok("ngl 2 ^_^ 10 >_<"), vec!["1024"]);
}

#[test]
fn test_interp_string_to_upper() {
    assert_eq!(run_ok("ngl {{hello}}'s to_upper // >_<"), vec!["HELLO"]);
}

#[test]
fn test_interp_string_to_lower() {
    assert_eq!(run_ok("ngl {{HELLO}}'s to_lower // >_<"), vec!["hello"]);
}

#[test]
fn test_interp_string_contains() {
    assert_eq!(
        run_ok("ngl {{hello world}}'s contains {{world}} // >_<"),
        vec!["love"]
    );
}

#[test]
fn test_interp_string_contains_false() {
    assert_eq!(
        run_ok("ngl {{hello}}'s contains {{xyz}} // >_<"),
        vec!["nah"]
    );
}

#[test]
fn test_interp_string_trim() {
    assert_eq!(run_ok("ngl {{  hello  }}'s trim // >_<"), vec!["hello"]);
}

// ══════════════════════════════════════════════════════════════
// Lexer Additional Tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_lex_type_keywords() {
    let tokens = tokenize("d-_-b").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof[0].kind, TokenKind::TypeInt);
}

#[test]
fn test_lex_float_type_keyword() {
    let tokens = tokenize("d-__-b").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof[0].kind, TokenKind::TypeFloat);
}

#[test]
fn test_lex_hex_integer() {
    let tokens = tokenize("0xFF").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(matches!(non_eof[0].kind, TokenKind::IntLit(255)));
}

#[test]
fn test_lex_binary_integer() {
    let tokens = tokenize("0b1010").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert!(matches!(non_eof[0].kind, TokenKind::IntLit(10)));
}

#[test]
fn test_lex_inline_block_comment_between_ints() {
    let tokens = tokenize("42 ~/~ block comment ~\\~ 100").expect("should succeed");
    let ints: Vec<_> = tokens
        .iter()
        .filter(|t| matches!(t.kind, TokenKind::IntLit(_)))
        .collect();
    assert_eq!(ints.len(), 2);
}

#[test]
fn test_lex_statement_terminator() {
    let tokens = tokenize(">_<").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof.len(), 1);
}

#[test]
fn test_lex_assign_operator() {
    let tokens = tokenize("~>").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    assert_eq!(non_eof[0].kind, TokenKind::Assign);
}

#[test]
fn test_lex_multiple_lines_token_count() {
    let tokens = tokenize("ngl 1 >_<\nngl 2 >_<").expect("should succeed");
    let non_eof: Vec<_> = tokens.iter().filter(|t| t.kind != TokenKind::Eof).collect();
    // ngl, 1, >_<, ngl, 2, >_<  = 6 tokens
    assert_eq!(non_eof.len(), 6);
}

// ══════════════════════════════════════════════════════════════
// Consent Checker Integration Tests
// ══════════════════════════════════════════════════════════════

use hr_lang::consent::check_consent;

#[test]
fn test_consent_simple_program_passes() {
    let tokens = tokenize("ngl 42 >_<").expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(check_consent(&program).is_ok());
}

#[test]
fn test_consent_var_decl_passes() {
    let tokens = tokenize("fr x ~> 42 >_<\nngl x >_<").expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(check_consent(&program).is_ok());
}

#[test]
fn test_consent_empty_program_passes() {
    let tokens = tokenize("").expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(check_consent(&program).is_ok());
}

// ══════════════════════════════════════════════════════════════
// Type Checker Integration Tests
// ══════════════════════════════════════════════════════════════

use hr_lang::types::check as type_check;

#[test]
fn test_type_check_simple_program() {
    let tokens = tokenize("ngl 42 >_<").expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(type_check(&program).is_ok());
}

#[test]
fn test_type_check_empty_program() {
    let tokens = tokenize("").expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(type_check(&program).is_ok());
}

#[test]
fn test_type_check_arithmetic_expression() {
    let tokens = tokenize("ngl 1 +_+ 2 >_<").expect("lex");
    let program = parse(tokens).expect("parse");
    assert!(type_check(&program).is_ok());
}

// ══════════════════════════════════════════════════════════════
// Additional Type Compatibility Tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_types_compatible_same_float() {
    assert!(types_compatible(&HrType::Float, &HrType::Float));
}

#[test]
fn test_types_compatible_same_char() {
    assert!(types_compatible(&HrType::Char, &HrType::Char));
}

#[test]
fn test_types_incompatible_float_str() {
    assert!(!types_compatible(&HrType::Float, &HrType::Str));
}

#[test]
fn test_types_compatible_char_int() {
    assert!(types_compatible(&HrType::Char, &HrType::Int));
    assert!(!types_compatible(&HrType::Char, &HrType::Str));
}

#[test]
fn test_types_compatible_same_void() {
    assert!(types_compatible(&HrType::Void, &HrType::Void));
}

#[test]
fn test_fmt_type_result() {
    assert_eq!(
        fmt_type(&HrType::Result(
            Box::new(HrType::Int),
            Box::new(HrType::Str)
        )),
        "Result"
    );
}

#[test]
fn test_fmt_type_hashmap() {
    assert_eq!(
        fmt_type(&HrType::HashMap(
            Box::new(HrType::Str),
            Box::new(HrType::Int)
        )),
        "hashmap"
    );
}

#[test]
fn test_fmt_type_tuple() {
    assert_eq!(fmt_type(&HrType::Tuple(vec![HrType::Int])), "tuple");
}

#[test]
fn test_fmt_type_ref() {
    assert_eq!(fmt_type(&HrType::Ref(Box::new(HrType::Int), None)), "&ref");
}

#[test]
fn test_fmt_type_ref_mut() {
    assert_eq!(
        fmt_type(&HrType::RefMut(Box::new(HrType::Int), None)),
        "&jk ref"
    );
}

#[test]
fn test_is_numeric_char() {
    assert!(is_numeric(&HrType::Char));
}

#[test]
fn test_is_not_numeric_void() {
    assert!(!is_numeric(&HrType::Void));
}
