//! Tests for the `{{ }}` string and `{{{ }}}` template grammar.
//!
//! Covers: lexer tokenization, parser AST, interpreter evaluation,
//! and edge cases for brace-delimited string/template literals.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::{token::TokenKind, tokenize},
    parser::parse,
};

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

fn _run_err(source: &str) -> String {
    match run_program(source) {
        Ok(output) => {
            panic!("Expected program to fail, but succeeded with: {output:?}\n\nSource:\n{source}")
        }
        Err(e) => e,
    }
}

// ══════════════════════════════════════════════════════════════════
// 1. {{ }} STRING LEXER TESTS
// ══════════════════════════════════════════════════════════════════

#[test]
fn two_brace_lexes_as_string_lit() {
    let tokens = tokenize("{{hello}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::StringLit(s) if s == "hello"),
        "Expected StringLit(\"hello\"), got {:?}",
        token.kind
    );
}

#[test]
fn two_brace_empty_string() {
    let tokens = tokenize("{{}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::StringLit(s) if s.is_empty()),
        "Expected empty StringLit, got {:?}",
        token.kind
    );
}

#[test]
fn two_brace_multiline_strips_newlines() {
    let tokens = tokenize("{{\nhello\nworld\n}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::StringLit(s) if s == "\nhello\nworld\n"),
        "Expected StringLit with preserved newlines, got {:?}",
        token.kind
    );
}

#[test]
fn two_brace_preserves_spaces() {
    let tokens = tokenize("{{  hello  world  }}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::StringLit(s) if s == "  hello  world  "),
        "Expected StringLit with preserved spaces, got {:?}",
        token.kind
    );
}

#[test]
fn two_brace_with_single_brace_inside() {
    let tokens = tokenize("{{a { b } c}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::StringLit(s) if s == "a { b } c"),
        "Expected StringLit with single braces, got {:?}",
        token.kind
    );
}

// ══════════════════════════════════════════════════════════════════
// 2. {{{ }}} TEMPLATE LEXER TESTS
// ══════════════════════════════════════════════════════════════════

#[test]
fn three_brace_lexes_as_template_lit() {
    let tokens = tokenize("{{{hello}}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::TemplateLit(s) if s == "hello"),
        "Expected TemplateLit(\"hello\"), got {:?}",
        token.kind
    );
}

#[test]
fn three_brace_empty_template() {
    let tokens = tokenize("{{{}}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::TemplateLit(s) if s.is_empty()),
        "Expected empty TemplateLit, got {:?}",
        token.kind
    );
}

#[test]
fn three_brace_with_double_braces_inside() {
    // {{{ content with {{ and }} inside }}}
    let tokens = tokenize("{{{a {{ b }} c}}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::TemplateLit(s) if s == "a {{ b }} c"),
        "Expected TemplateLit with double braces inside, got {:?}",
        token.kind
    );
}

// ══════════════════════════════════════════════════════════════════
// 3. {{{{ }}}} FOUR-BRACE ESCAPING
// ══════════════════════════════════════════════════════════════════

#[test]
fn four_brace_lexes_as_template_lit() {
    let tokens = tokenize("{{{{inner}}}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::TemplateLit(s) if s == "inner"),
        "Expected TemplateLit(\"inner\") from 4-brace, got {:?}",
        token.kind
    );
}

#[test]
fn four_brace_can_contain_triple_braces() {
    // {{{{ content with }}} inside }}}}
    let tokens = tokenize("{{{{a }}} b}}}}").unwrap();
    let token = &tokens[0];
    assert!(
        matches!(&token.kind, TokenKind::TemplateLit(s) if s == "a }}} b"),
        "Expected TemplateLit with triple braces inside, got {:?}",
        token.kind
    );
}

// ══════════════════════════════════════════════════════════════════
// 4. {{ }} STRING INTERPRETER TESTS
// ══════════════════════════════════════════════════════════════════

#[test]
fn string_literal_evaluates() {
    let out = run_ok(r#"ngl {{hello world}} >_<"#);
    assert_eq!(out, vec!["hello world"]);
}

#[test]
fn string_literal_empty() {
    let out = run_ok(r#"ngl {{}} >_<"#);
    assert_eq!(out, vec![""]);
}

#[test]
fn string_literal_concatenation() {
    let out = run_ok(r#"ngl {{hello }} o_o {{world}} >_<"#);
    assert_eq!(out, vec!["hello world"]);
}

#[test]
fn string_literal_in_variable() {
    let out = run_ok(
        r#"
        jk msg ~> {{greetings}} >_<
        ngl msg >_<
    "#,
    );
    assert_eq!(out, vec!["greetings"]);
}

#[test]
fn string_literal_equality() {
    let out = run_ok(concat!(
        r#"
        jk a ~> {{test}} >_<
        jk b ~> {{test}} >_<
        ngl a "#,
        "=_=",
        r#" b >_<
    "#
    ));
    assert_eq!(out, vec!["love"]);
}

#[test]
fn string_literal_inequality() {
    let out = run_ok(concat!(
        r#"
        jk a ~> {{hello}} >_<
        jk b ~> {{world}} >_<
        ngl a "#,
        "=_=",
        r#" b >_<
    "#
    ));
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn string_literal_length() {
    let out = run_ok(
        r#"
        jk s ~> {{hello}} >_<
        ngl s's len // >_<
    "#,
    );
    assert_eq!(out, vec!["5"]);
}

#[test]
fn string_literal_in_array() {
    let out = run_ok(r#"ngl [{{a}}, {{b}}, {{c}}] >_<"#);
    assert_eq!(out, vec!["[a, b, c]"]);
}

#[test]
fn string_literal_in_if_condition() {
    let out = run_ok(concat!(
        r#"
        jk s ~> {{not empty}} >_<
        vibe 1 "#,
        "=_=",
        r#" 1 {uwu}
            ngl s >_<
        {owo}
    "#
    ));
    assert_eq!(out, vec!["not empty"]);
}

#[test]
fn string_literal_multiline_preserves_newlines() {
    let out = run_ok("ngl {{\nline1\nline2\n}} >_<");
    assert_eq!(out, vec!["\nline1\nline2\n"]);
}

// ══════════════════════════════════════════════════════════════════
// 5. {{{ }}} TEMPLATE INTERPRETER TESTS
// ══════════════════════════════════════════════════════════════════

#[test]
fn template_literal_with_frontmatter() {
    let out = run_ok(
        r#"
        jk tmpl ~> {{{---
params:
  - name = str
---
Hello {{ name }}!
}}} >_<
        jk bag ~> tmpl's blank // >_<
        bag's put_on {{name}} / {{World}} // >_<
        ngl tmpl's flex bag // >_<
    "#,
    );
    assert_eq!(out, vec!["Hello World!"]);
}

#[test]
fn template_literal_without_frontmatter_is_inline_interpolation() {
    // {{{ plain text }}} without frontmatter is inline string interpolation.
    // Plain text with no {{ }} placeholders → returns the text as-is.
    let out = run_ok(r#"ngl {{{plain text}}} >_<"#);
    assert_eq!(out, vec!["plain text"]);
}

#[test]
fn template_literal_rendering_with_defaults() {
    let out = run_ok(
        r#"
        jk tmpl ~> {{{---
params:
  - greeting = str := 'Hi'
  - name = str
---
{{ greeting }}, {{ name }}!
}}} >_<
        jk bag ~> tmpl's blank // >_<
        bag's put_on {{name}} / {{User}} // >_<
        ngl tmpl's flex bag // >_<
    "#,
    );
    assert_eq!(out, vec!["Hi, User!"]);
}

// ══════════════════════════════════════════════════════════════════
// 6. EDGE CASES
// ══════════════════════════════════════════════════════════════════

#[test]
fn unterminated_two_brace_is_error() {
    let result = tokenize("{{unterminated");
    assert!(result.is_err(), "Should fail on unterminated string");
}

#[test]
fn unterminated_three_brace_is_error() {
    let result = tokenize("{{{unterminated");
    assert!(result.is_err(), "Should fail on unterminated template");
}

#[test]
fn single_brace_is_lbrace() {
    let tokens = tokenize("{").unwrap();
    assert!(
        matches!(&tokens[0].kind, TokenKind::LBrace),
        "Single brace should be LBrace, got {:?}",
        tokens[0].kind
    );
}

#[test]
fn string_with_special_chars() {
    let out = run_ok(r#"ngl {{hello!@#$%^&*}} >_<"#);
    assert_eq!(out, vec!["hello!@#$%^&*"]);
}

#[test]
fn string_with_unicode() {
    let out = run_ok(r#"ngl {{こんにちは 🎉}} >_<"#);
    assert_eq!(out, vec!["こんにちは 🎉"]);
}
