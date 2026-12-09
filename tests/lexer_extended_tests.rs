//! Extended lexer tests — token edge cases, display names, and error recovery.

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

/// Helper: tokenize and return the single non-Eof token kind.
fn single(src: &str) -> TokenKind {
    let k = kinds(src);
    assert_eq!(k.len(), 1, "expected 1 token, got {}: {:?}", k.len(), k);
    k.into_iter().next().unwrap()
}

// ══════════════════════════════════════════════════════════════
// display_name coverage
// ══════════════════════════════════════════════════════════════

#[test]
fn test_display_name_int_lit() {
    assert_eq!(TokenKind::IntLit(0).display_name(), "integer literal");
}

#[test]
fn test_display_name_float_lit() {
    assert_eq!(
        TokenKind::FloatLit("0.0".into()).display_name(),
        "float literal"
    );
}

#[test]
fn test_display_name_string_lit() {
    assert_eq!(
        TokenKind::StringLit("".into()).display_name(),
        "string literal"
    );
}

#[test]
fn test_display_name_char_lit() {
    assert_eq!(TokenKind::CharLit('x').display_name(), "char literal");
}

#[test]
fn test_display_name_love() {
    assert_eq!(TokenKind::Love.display_name(), "'love'");
}

#[test]
fn test_display_name_nah() {
    assert_eq!(TokenKind::Nah.display_name(), "'nah'");
}

#[test]
fn test_display_name_ident() {
    assert_eq!(TokenKind::Ident("x".into()).display_name(), "identifier");
}

#[test]
fn test_display_name_cook() {
    assert_eq!(TokenKind::Cook.display_name(), "'cook'");
}

#[test]
fn test_display_name_cooked() {
    assert_eq!(TokenKind::Cooked.display_name(), "'cooked'");
}

#[test]
fn test_display_name_body() {
    assert_eq!(TokenKind::Drip.display_name(), "'drip'");
}

#[test]
fn test_display_name_swing() {
    assert_eq!(TokenKind::Mood.display_name(), "'mood'");
}

#[test]
fn test_display_name_aura() {
    assert_eq!(TokenKind::Aura.display_name(), "'aura'");
}

#[test]
fn test_display_name_lock_in() {
    assert_eq!(TokenKind::LockIn.display_name(), "'lock_in'");
}

#[test]
fn test_display_name_vibe_check() {
    assert_eq!(TokenKind::VibeCheck.display_name(), "'vibe_check'");
}

#[test]
fn test_display_name_out() {
    assert_eq!(TokenKind::Out.display_name(), "'out'");
}

#[test]
fn test_display_name_self_kw() {
    assert_eq!(TokenKind::SelfKw.display_name(), "'me'");
}

#[test]
fn test_display_name_rebound() {
    assert_eq!(TokenKind::Rebound.display_name(), "'rebound'");
}

#[test]
fn test_display_name_where() {
    assert_eq!(TokenKind::Where.display_name(), "'where'");
}

#[test]
fn test_display_name_bet() {
    assert_eq!(TokenKind::Bet.display_name(), "'bet'");
}

#[test]
fn test_display_name_nope() {
    assert_eq!(TokenKind::Nope.display_name(), "'nope'");
}

#[test]
fn test_display_name_nice() {
    assert_eq!(TokenKind::Nice.display_name(), "'nice'");
}

#[test]
fn test_display_name_dang() {
    assert_eq!(TokenKind::Dang.display_name(), "'dang'");
}

#[test]
fn test_display_name_thrust() {
    assert_eq!(TokenKind::Yeet.display_name(), "'yeet'");
}

#[test]
fn test_display_name_withdraw() {
    assert_eq!(TokenKind::Withdraw.display_name(), "'withdraw'");
}

#[test]
fn test_display_name_jailbreak() {
    assert_eq!(TokenKind::Jailbreak.display_name(), "'jailbreak'");
}

#[test]
fn test_display_name_add() {
    assert_eq!(TokenKind::Add.display_name(), "'+_+'");
}

#[test]
fn test_display_name_sub() {
    assert_eq!(TokenKind::Sub.display_name(), "'-_-'");
}

#[test]
fn test_display_name_mul() {
    assert_eq!(TokenKind::Mul.display_name(), "'*_*'");
}

#[test]
fn test_display_name_div() {
    assert_eq!(TokenKind::Div.display_name(), "'/_/'");
}

#[test]
fn test_display_name_mod() {
    assert_eq!(TokenKind::Mod.display_name(), "'%_%'");
}

#[test]
fn test_display_name_pow() {
    assert_eq!(TokenKind::Pow.display_name(), "'^_^'");
}

#[test]
fn test_display_name_concat() {
    assert_eq!(TokenKind::Concat.display_name(), "'o_o'");
}

#[test]
fn test_display_name_less_than() {
    assert_eq!(TokenKind::LessThan.display_name(), "'<3'");
}

#[test]
fn test_display_name_greater_than() {
    assert_eq!(TokenKind::GreaterThan.display_name(), "'</3'");
}

#[test]
fn test_display_name_equal() {
    assert_eq!(
        TokenKind::Equal.display_name(),
        format!("'{}'", hr_lang::lexer::token::LIT_EQUAL)
    );
}

#[test]
fn test_display_name_not_equal() {
    assert_eq!(
        TokenKind::NotEqual.display_name(),
        format!("'{}'", hr_lang::lexer::token::LIT_NOT_EQUAL)
    );
}

#[test]
fn test_display_name_eof() {
    assert_eq!(TokenKind::Eof.display_name(), "end of file");
}

#[test]
fn test_display_name_terminator() {
    assert_eq!(TokenKind::Terminator.display_name(), ">_<");
}

#[test]
fn test_display_name_assign() {
    assert_eq!(TokenKind::Assign.display_name(), "'~>'");
}

#[test]
fn test_display_name_fat_arrow() {
    assert_eq!(TokenKind::FatArrow.display_name(), "'=>'");
}

#[test]
fn test_display_name_block_open() {
    assert_eq!(TokenKind::BlockOpen.display_name(), "'{uwu}'");
}

#[test]
fn test_display_name_block_close() {
    assert_eq!(TokenKind::BlockClose.display_name(), "'{owo}'");
}

#[test]
fn test_display_name_at() {
    assert_eq!(TokenKind::At.display_name(), "'@'");
}

#[test]
fn test_display_name_hash() {
    assert_eq!(TokenKind::Hash.display_name(), "'#'");
}

#[test]
fn test_display_name_cast() {
    assert_eq!(TokenKind::Cast.display_name(), "'~~~>'");
}

#[test]
fn test_display_name_print() {
    assert_eq!(TokenKind::Ngl.display_name(), "'ngl'");
}

#[test]
fn test_display_name_print_err() {
    assert_eq!(TokenKind::Cope.display_name(), "'cope'");
}

#[test]
fn test_display_name_match_arm_end() {
    assert_eq!(TokenKind::MatchArmEnd.display_name(), "xD");
}

// ══════════════════════════════════════════════════════════════
// Lexer token tests — additional operators and brainrot cases
// ══════════════════════════════════════════════════════════════

#[test]
fn test_lex_logical_and() {
    assert_eq!(single("&&>"), TokenKind::LogicalAnd);
}

#[test]
fn test_lex_logical_or() {
    assert_eq!(single("||>"), TokenKind::LogicalOr);
}

#[test]
fn test_lex_logical_not() {
    assert_eq!(single("!>"), TokenKind::LogicalNot);
}

#[test]
fn test_lex_bitwise_and() {
    assert_eq!(single("&>"), TokenKind::BitwiseAnd);
}

#[test]
fn test_lex_bitwise_xor() {
    assert_eq!(single("^>"), TokenKind::BitwiseXor);
}

#[test]
fn test_lex_bitwise_not() {
    assert_eq!(single("~>~"), TokenKind::BitwiseNot);
}

#[test]
fn test_lex_shift_left() {
    assert_eq!(single("<<>"), TokenKind::ShiftLeft);
}

#[test]
fn test_lex_shift_right() {
    assert_eq!(single("<>>"), TokenKind::ShiftRight);
}

#[test]
fn test_lex_range_exclusive() {
    let k = kinds("1..5");
    assert!(k.contains(&TokenKind::RangeExcl));
}

#[test]
fn test_lex_range_inclusive() {
    let k = kinds("1..=5");
    assert!(k.contains(&TokenKind::RangeIncl));
}

#[test]
fn test_lex_cast_operator() {
    let k = kinds("x ~~~> d-_-b");
    assert!(k.contains(&TokenKind::Cast));
}

#[test]
fn test_lex_at_operator() {
    let k = kinds("a@0");
    assert!(k.contains(&TokenKind::At));
}

#[test]
fn test_lex_hash_operator() {
    let k = kinds("#arr");
    assert!(k.contains(&TokenKind::Hash));
}

#[test]
fn test_lex_closure_open() {
    assert_eq!(single("\\~/"), TokenKind::ClosureOpen);
}

#[test]
fn test_lex_struct_lit_open() {
    assert_eq!(single("{|"), TokenKind::StructLitOpen);
}

#[test]
fn test_lex_struct_lit_close() {
    assert_eq!(single("|}"), TokenKind::StructLitClose);
}

// ── Integer literal brainrot cases ──────────────────────────────

#[test]
fn test_lex_zero() {
    assert_eq!(single("0"), TokenKind::IntLit(0));
}

#[test]
fn test_lex_large_int() {
    assert_eq!(single("999999"), TokenKind::IntLit(999_999));
}

#[test]
fn test_lex_hex_int() {
    assert_eq!(single("0xFF"), TokenKind::IntLit(255));
}

#[test]
fn test_lex_binary_int() {
    assert_eq!(single("0b1010"), TokenKind::IntLit(10));
}

// ── Float literal brainrot cases ────────────────────────────────

#[test]
fn test_lex_float_zero() {
    assert_eq!(single("0.0"), TokenKind::FloatLit("0.0".to_string()));
}

#[test]
fn test_lex_float_trailing_zeros() {
    assert_eq!(single("1.00"), TokenKind::FloatLit("1.00".to_string()));
}

// ── Brace-string literal brainrot cases ───────────────────────────────

#[test]
fn test_lex_string_empty() {
    assert_eq!(single("{{}}"), TokenKind::StringLit(String::new()));
}

#[test]
fn test_lex_string_simple_content() {
    assert_eq!(
        single("{{hello world}}"),
        TokenKind::StringLit("hello world".to_string())
    );
}

#[test]
fn test_lex_string_with_special_chars() {
    assert_eq!(single("{{a\tb}}"), TokenKind::StringLit("a\tb".to_string()));
}

#[test]
fn test_lex_string_with_quotes() {
    // Brace strings can contain double quotes directly
    assert_eq!(
        single("{{he said \"hi\"}}"),
        TokenKind::StringLit("he said \"hi\"".to_string())
    );
}

// ── Char literal brainrot cases ─────────────────────────────────

#[test]
fn test_lex_char_a() {
    assert_eq!(single("'a'"), TokenKind::CharLit('a'));
}

#[test]
fn test_lex_char_newline_escape() {
    assert_eq!(single("'\\n'"), TokenKind::CharLit('\n'));
}

// ── Whitespace and comments ─────────────────────────────────

#[test]
fn test_lex_whitespace_only() {
    let k = kinds("   \t\n  ");
    assert!(k.is_empty(), "whitespace should produce no tokens");
}

#[test]
fn test_lex_line_comment() {
    let k = kinds("~//~ this is a comment\n42");
    assert_eq!(k, vec![TokenKind::IntLit(42)]);
}

#[test]
fn test_lex_block_comment() {
    let k = kinds("~/~ comment ~\\~\n42");
    assert_eq!(k, vec![TokenKind::IntLit(42)]);
}

// ── Multiple tokens ─────────────────────────────────────────

#[test]
fn test_lex_simple_variable_declaration() {
    let k = kinds("jk x ~> 42 >_<");
    assert_eq!(
        k,
        vec![
            TokenKind::Jk,
            TokenKind::Ident("x".into()),
            TokenKind::Assign,
            TokenKind::IntLit(42),
            TokenKind::Terminator,
        ]
    );
}

#[test]
fn test_lex_print_string_lit() {
    let k = kinds("ngl {{hello}} >_<");
    assert_eq!(
        k,
        vec![
            TokenKind::Ngl,
            TokenKind::StringLit("hello".into()),
            TokenKind::Terminator,
        ]
    );
}

#[test]
fn test_lex_for_in_range() {
    let k = kinds("grind i <-- 0..10");
    assert_eq!(
        k,
        vec![
            TokenKind::Grind,
            TokenKind::Ident("i".into()),
            TokenKind::ForIn,
            TokenKind::IntLit(0),
            TokenKind::RangeExcl,
            TokenKind::IntLit(10),
        ]
    );
}

#[test]
fn test_lex_comparison_chain() {
    let k = kinds("x <3 5");
    assert_eq!(
        k,
        vec![
            TokenKind::Ident("x".into()),
            TokenKind::LessThan,
            TokenKind::IntLit(5),
        ]
    );
}

// ── Error cases ─────────────────────────────────────────────

#[test]
fn test_lex_single_quote_with_ident() {
    let k = kinds("'a");
    assert_eq!(k, vec![TokenKind::Possessive, TokenKind::Ident("a".into())]);
}

#[test]
fn test_lex_unterminated_string_with_content() {
    assert!(tokenize("\"hello world").is_err());
}

// ── Token equality ──────────────────────────────────────────

#[test]
fn test_token_kind_equality_ident() {
    assert_eq!(
        TokenKind::Ident("foo".into()),
        TokenKind::Ident("foo".into())
    );
}

#[test]
fn test_token_kind_inequality_ident() {
    assert_ne!(
        TokenKind::Ident("foo".into()),
        TokenKind::Ident("bar".into())
    );
}

#[test]
fn test_token_kind_clone() {
    let t = TokenKind::IntLit(42);
    let t2 = t.clone();
    assert_eq!(t, t2);
}
