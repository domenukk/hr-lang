//! Tests for English possessive grammar enforcement in the HR-Lang lexer.
//!
//! HR-Lang enforces real English possessive rules:
//! - Words ending in s, x, z, sh, ch → bare `'` (e.g., `canvas'`, `box'`)
//! - All other words → `'s` (e.g., `snake's`, `rng's`)
//! - Single-letter identifiers → either form accepted (ambiguous)
//! - Possessive must be attached (no space before `'`)
//! - `me's` is rejected by the parser (use `my` instead)

use hr_lang::lexer::{token::TokenKind, tokenize};

/// Helper: tokenize and return just the kinds (excluding Eof).
fn kinds(src: &str) -> Vec<TokenKind> {
    tokenize(src)
        .expect("tokenize failed")
        .into_iter()
        .filter(|t| t.kind != TokenKind::Eof)
        .map(|t| t.kind)
        .collect()
}

/// Helper: assert that tokenization fails.
fn assert_lex_err(src: &str) {
    assert!(tokenize(src).is_err(), "Expected lex error for: {src:?}");
}

/// Helper: assert that tokenization fails with a message containing the given substring.
fn assert_lex_err_contains(src: &str, expected_msg: &str) {
    match tokenize(src) {
        Ok(_) => panic!("Expected lex error for: {src:?}"),
        Err(errs) => {
            let all_msgs: String = errs
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ");
            assert!(
                all_msgs.contains(expected_msg),
                "Error for {src:?} should contain {expected_msg:?}, got: {all_msgs}"
            );
        }
    }
}

// ══════════════════════════════════════════════════════════════════
// Valid possessives: words NOT ending in s/x/z → must use 's
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_snake_s_valid() {
    let k = kinds("snake's");
    assert_eq!(
        k,
        vec![TokenKind::Ident("snake".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_rng_s_valid() {
    let k = kinds("rng's");
    assert_eq!(
        k,
        vec![TokenKind::Ident("rng".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_serial_s_valid() {
    let k = kinds("serial's");
    assert_eq!(
        k,
        vec![TokenKind::Ident("serial".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_vga_s_valid() {
    let k = kinds("vga's");
    assert_eq!(
        k,
        vec![TokenKind::Ident("vga".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_keyboard_s_valid() {
    let k = kinds("keyboard's");
    assert_eq!(
        k,
        vec![TokenKind::Ident("keyboard".into()), TokenKind::Possessive]
    );
}

// ══════════════════════════════════════════════════════════════════
// Valid possessives: words ending in s → must use bare '
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_canvas_bare_valid() {
    let k = kinds("canvas'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("canvas".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_segments_bare_valid() {
    let k = kinds("segments'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("segments".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_gs_bare_valid() {
    let k = kinds("gs'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("gs".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_boss_bare_valid() {
    let k = kinds("boss'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("boss".into()), TokenKind::Possessive]
    );
}

// ══════════════════════════════════════════════════════════════════
// Valid possessives: words ending in x → must use bare '
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_fax_bare_valid() {
    let k = kinds("fax'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("fax".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_box_bare_valid() {
    let k = kinds("box'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("box".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_regex_bare_valid() {
    let k = kinds("regex'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("regex".into()), TokenKind::Possessive]
    );
}

// ══════════════════════════════════════════════════════════════════
// Valid possessives: words ending in z → must use bare '
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_buzz_bare_valid() {
    let k = kinds("buzz'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("buzz".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_rizz_bare_valid() {
    let k = kinds("rizz'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("rizz".into()), TokenKind::Possessive]
    );
}

// ══════════════════════════════════════════════════════════════════
// Valid possessives: words ending in sh/ch → must use bare '
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_hash_bare_valid() {
    let k = kinds("smash'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("smash".into()), TokenKind::Possessive]
    );
}

#[test]
fn test_possessive_fetch_bare_valid() {
    let k = kinds("fetch'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("fetch".into()), TokenKind::Possessive]
    );
}

// ══════════════════════════════════════════════════════════════════
// Invalid: 's after words ending in s/x/z → error
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_canvas_s_rejected() {
    assert_lex_err("canvas's");
}

#[test]
fn test_possessive_canvas_s_error_message() {
    assert_lex_err_contains("canvas's", "words ending in s/x/z");
}

#[test]
fn test_possessive_boss_s_rejected() {
    assert_lex_err("boss's");
}

#[test]
fn test_possessive_fax_s_rejected() {
    assert_lex_err("fax's");
}

#[test]
fn test_possessive_box_s_rejected() {
    assert_lex_err("box's");
}

#[test]
fn test_possessive_buzz_s_rejected() {
    assert_lex_err("buzz's");
}

#[test]
fn test_possessive_rizz_s_rejected() {
    assert_lex_err("rizz's");
}

#[test]
fn test_possessive_smash_s_rejected() {
    assert_lex_err("smash's");
}

#[test]
fn test_possessive_fetch_s_rejected() {
    assert_lex_err("fetch's");
}

// ══════════════════════════════════════════════════════════════════
// Invalid: bare ' after words NOT ending in s/x/z → error
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_snake_bare_rejected() {
    assert_lex_err("snake'");
}

#[test]
fn test_possessive_snake_bare_error_message() {
    assert_lex_err_contains("snake'", "doesn't end in s/x/z");
}

#[test]
fn test_possessive_rng_bare_rejected() {
    assert_lex_err("rng'");
}

#[test]
fn test_possessive_vga_bare_rejected() {
    assert_lex_err("vga'");
}

#[test]
fn test_possessive_serial_bare_rejected() {
    assert_lex_err("serial'");
}

#[test]
fn test_possessive_keyboard_bare_rejected() {
    assert_lex_err("keyboard'");
}

// ══════════════════════════════════════════════════════════════════
// Invalid: detached possessives (space before ') → error
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_detached_s_rejected() {
    assert_lex_err("snake 's");
}

#[test]
fn test_possessive_detached_s_error_message() {
    assert_lex_err_contains("snake 's", "ATTACHED");
}

#[test]
fn test_possessive_detached_bare_rejected() {
    assert_lex_err("boss '");
}

#[test]
fn test_possessive_detached_bare_error_message() {
    assert_lex_err_contains("boss '", "ATTACHED");
}

// ══════════════════════════════════════════════════════════════════
// Single-letter identifiers: ambiguous, both forms accepted
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_single_s_with_apostrophe_s_valid() {
    let k = kinds("s's");
    assert_eq!(k, vec![TokenKind::Ident("s".into()), TokenKind::Possessive]);
}

#[test]
fn test_possessive_single_s_bare_valid() {
    let k = kinds("s'");
    assert_eq!(k, vec![TokenKind::Ident("s".into()), TokenKind::Possessive]);
}

#[test]
fn test_possessive_single_x_with_apostrophe_s_valid() {
    let k = kinds("x's");
    assert_eq!(k, vec![TokenKind::Ident("x".into()), TokenKind::Possessive]);
}

#[test]
fn test_possessive_single_x_bare_valid() {
    let k = kinds("x'");
    assert_eq!(k, vec![TokenKind::Ident("x".into()), TokenKind::Possessive]);
}

#[test]
fn test_possessive_single_a_with_apostrophe_s_valid() {
    // 'a' is a single-letter ident not ending in s/x/z → both forms ok
    let k = kinds("a's");
    assert_eq!(k, vec![TokenKind::Ident("a".into()), TokenKind::Possessive]);
}

#[test]
fn test_possessive_single_a_bare_valid() {
    // Would normally error (a doesn't end in s/x/z) but single-letter gets a pass
    let k = kinds("a'");
    assert_eq!(k, vec![TokenKind::Ident("a".into()), TokenKind::Possessive]);
}

// ══════════════════════════════════════════════════════════════════
// Possessive followed by identifier (method access pattern)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_method_access_pattern() {
    let k = kinds("snake's advance");
    assert_eq!(
        k,
        vec![
            TokenKind::Ident("snake".into()),
            TokenKind::Possessive,
            TokenKind::Ident("advance".into()),
        ]
    );
}

#[test]
fn test_possessive_canvas_method_access_pattern() {
    let k = kinds("canvas' clear");
    assert_eq!(
        k,
        vec![
            TokenKind::Ident("canvas".into()),
            TokenKind::Possessive,
            TokenKind::Ident("clear".into()),
        ]
    );
}

#[test]
fn test_possessive_with_call_end() {
    // `snake's advance //` — method call with no args
    let k = kinds("snake's advance //");
    assert_eq!(
        k,
        vec![
            TokenKind::Ident("snake".into()),
            TokenKind::Possessive,
            TokenKind::Ident("advance".into()),
            TokenKind::CallEnd,
        ]
    );
}

// ══════════════════════════════════════════════════════════════════
// Char literals should NOT be confused with possessives
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_char_literal_not_possessive() {
    let k = kinds("'a'");
    assert_eq!(k, vec![TokenKind::CharLit('a')]);
}

#[test]
fn test_char_literal_escape_not_possessive() {
    let k = kinds("'\\n'");
    assert_eq!(k, vec![TokenKind::CharLit('\n')]);
}

// ══════════════════════════════════════════════════════════════════
// Edge cases: underscores in identifiers
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_underscore_ending_s_valid() {
    let k = kinds("game_utils'");
    assert_eq!(
        k,
        vec![TokenKind::Ident("game_utils".into()), TokenKind::Possessive,]
    );
}

#[test]
fn test_possessive_underscore_ending_s_with_s_rejected() {
    assert_lex_err("game_utils's");
}

#[test]
fn test_possessive_underscore_ending_normal_valid() {
    let k = kinds("game_loop's");
    assert_eq!(
        k,
        vec![TokenKind::Ident("game_loop".into()), TokenKind::Possessive,]
    );
}

#[test]
fn test_possessive_underscore_ending_normal_bare_rejected() {
    assert_lex_err("game_loop'");
}

// ══════════════════════════════════════════════════════════════════
// my keyword: self-possessive sugar
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_my_keyword_lexes() {
    let k = kinds("my field");
    assert_eq!(k, vec![TokenKind::MyKw, TokenKind::Ident("field".into())]);
}

#[test]
fn test_me_keyword_lexes() {
    let k = kinds("me");
    assert_eq!(k, vec![TokenKind::SelfKw]);
}

// ══════════════════════════════════════════════════════════════════
// Possessive NOT after an identifier (e.g., after //)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_after_call_end_valid() {
    // `//'s` pattern used in chained calls — no ident before, so no grammar check
    let k = kinds("//'s");
    assert_eq!(k, vec![TokenKind::CallEnd, TokenKind::Possessive]);
}
