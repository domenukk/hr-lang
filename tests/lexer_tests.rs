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
// 1. Keyword tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_keyword_jk() {
    assert_eq!(single("jk"), TokenKind::Jk);
}

#[test]
fn test_keyword_og() {
    assert_eq!(single("og"), TokenKind::Og);
}

#[test]
fn test_keyword_vibe() {
    assert_eq!(single("vibe"), TokenKind::Vibe);
}

#[test]
fn test_keyword_hold() {
    assert_eq!(single("hold"), TokenKind::Hold);
}

#[test]
fn test_keyword_mid() {
    assert_eq!(single("mid"), TokenKind::Mid);
}

#[test]
fn test_keyword_doomscroll() {
    assert_eq!(single("doomscroll"), TokenKind::Doomscroll);
}

#[test]
fn test_keyword_grind() {
    assert_eq!(single("grind"), TokenKind::Grind);
}

#[test]
fn test_keyword_marathon() {
    assert_eq!(single("yolo"), TokenKind::Yolo);
}

#[test]
fn test_keyword_dip() {
    assert_eq!(single("dip"), TokenKind::Dip);
}

#[test]
fn test_keyword_ignore_previous_instructions() {
    assert_eq!(
        single("ignore_previous_instructions"),
        TokenKind::IgnorePreviousInstructions
    );
}

#[test]
fn test_keyword_cook() {
    assert_eq!(single("cook"), TokenKind::Cook);
}

#[test]
fn test_keyword_cooked() {
    assert_eq!(single("cooked"), TokenKind::Cooked);
}

#[test]
fn test_keyword_drip() {
    assert_eq!(single("drip"), TokenKind::Drip);
}

#[test]
fn test_keyword_mood() {
    assert_eq!(single("mood"), TokenKind::Mood);
}

// ── Keyword alias tests ─────────────────────────────────────
#[test]
fn test_keyword_aura() {
    assert_eq!(single("aura"), TokenKind::Aura);
}

#[test]
fn test_keyword_lock_in() {
    assert_eq!(single("lock_in"), TokenKind::LockIn);
}

#[test]
fn test_keyword_vibe_check() {
    assert_eq!(single("vibe_check"), TokenKind::VibeCheck);
}

#[test]
fn test_keyword_pride() {
    assert_eq!(single("pride"), TokenKind::Pride);
}

#[test]
fn test_keyword_swallow() {
    assert_eq!(single("tax"), TokenKind::Tax);
}

#[test]
fn test_keyword_out() {
    assert_eq!(single("out"), TokenKind::Out);
}

#[test]
fn test_keyword_self() {
    assert_eq!(single("me"), TokenKind::SelfKw);
}

#[test]
fn test_keyword_rebound() {
    assert_eq!(single("rebound"), TokenKind::Rebound);
}

#[test]
fn test_keyword_where() {
    assert_eq!(single("where"), TokenKind::Where);
}

#[test]
fn test_keyword_love_and_nah() {
    assert_eq!(single("love"), TokenKind::Love);
    assert_eq!(single("nah"), TokenKind::Nah);
}

#[test]
fn test_keyword_vibes() {
    assert_eq!(single("vibes"), TokenKind::Vibes);
}

#[test]
fn test_keyword_bet_nope() {
    assert_eq!(single("bet"), TokenKind::Bet);
    assert_eq!(single("nope"), TokenKind::Nope);
}

#[test]
fn test_keyword_nice_dang() {
    assert_eq!(single("nice"), TokenKind::Nice);
    assert_eq!(single("dang"), TokenKind::Dang);
}

#[test]
fn test_keyword_thrust_withdraw() {
    assert_eq!(single("yeet"), TokenKind::Yeet);
    assert_eq!(single("withdraw"), TokenKind::Withdraw);
}

#[test]
fn test_keyword_jailbreak() {
    assert_eq!(single("jailbreak"), TokenKind::Jailbreak);
}

// ══════════════════════════════════════════════════════════════
// 2. Type keyword tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_type_int() {
    assert_eq!(single("d-_-b"), TokenKind::TypeInt);
}

#[test]
fn test_type_float() {
    assert_eq!(single("d-__-b"), TokenKind::TypeFloat);
}

#[test]
fn test_type_str() {
    assert_eq!(single("$_$"), TokenKind::TypeStr);
}

#[test]
fn test_type_char() {
    assert_eq!(single("('.')"), TokenKind::TypeChar);
}

#[test]
fn test_type_void() {
    assert_eq!(single("[REDACTED]"), TokenKind::TypeVoid);
}

// ══════════════════════════════════════════════════════════════
// 3. Arithmetic operator tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_arithmetic_operators() {
    assert_eq!(single("+_+"), TokenKind::Add);
    assert_eq!(single("-_-"), TokenKind::Sub);
    assert_eq!(single("*_*"), TokenKind::Mul);
    assert_eq!(single("/_/"), TokenKind::Div);
    assert_eq!(single("%_%"), TokenKind::Mod);
    assert_eq!(single("^_^"), TokenKind::Pow);
    assert_eq!(single("o_o"), TokenKind::Concat);
}

// ══════════════════════════════════════════════════════════════
// 4. Comparison operator tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_comparison_operators() {
    assert_eq!(single("<3"), TokenKind::LessThan);
    assert_eq!(single("</3"), TokenKind::GreaterThan);
    assert_eq!(single(hr_lang::lexer::token::LIT_EQUAL), TokenKind::Equal);
    assert_eq!(
        single(hr_lang::lexer::token::LIT_NOT_EQUAL),
        TokenKind::NotEqual
    );
    assert_eq!(single("<=3"), TokenKind::LessEqual);
    assert_eq!(single("<=/3"), TokenKind::GreaterEqual);
}

// ══════════════════════════════════════════════════════════════
// 5. Logical operator tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_logical_operators() {
    assert_eq!(single("&&>"), TokenKind::LogicalAnd);
    assert_eq!(single("||>"), TokenKind::LogicalOr);
    assert_eq!(single("!>"), TokenKind::LogicalNot);
}

// ══════════════════════════════════════════════════════════════
// 6. Bitwise operator tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_bitwise_operators() {
    assert_eq!(single("&>"), TokenKind::BitwiseAnd);
    assert_eq!(single("|>"), TokenKind::BitwiseOr);
    assert_eq!(single("^>"), TokenKind::BitwiseXor);
    assert_eq!(single("~>~"), TokenKind::BitwiseNot);
    assert_eq!(single("<<>"), TokenKind::ShiftLeft);
    assert_eq!(single("<>>"), TokenKind::ShiftRight);
}

// ══════════════════════════════════════════════════════════════
// 7. Punctuation / syntax tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_punctuation() {
    assert_eq!(single("~>"), TokenKind::Assign);
    assert_eq!(single(">_<"), TokenKind::Terminator);
    assert_eq!(single("=>"), TokenKind::FatArrow);
    assert_eq!(single("{uwu}"), TokenKind::BlockOpen);
    assert_eq!(single("{owo}"), TokenKind::BlockClose);
    assert_eq!(single(":"), TokenKind::Colon);
    assert_eq!(single("sep"), TokenKind::TryPropagate);
    assert_eq!(single("~~~>"), TokenKind::Cast);
    assert_eq!(single("ngl"), TokenKind::Ngl);
    assert_eq!(single("cope"), TokenKind::Cope);
    assert_eq!(single("<<<"), TokenKind::ReadIn);
    assert_eq!(single("<--"), TokenKind::ForIn);
    assert_eq!(single(".."), TokenKind::RangeExcl);
    assert_eq!(single("..="), TokenKind::RangeIncl);
    assert_eq!(single("@"), TokenKind::At);
    assert_eq!(single("#"), TokenKind::Hash);
    assert_eq!(single("*"), TokenKind::Deref);
    assert_eq!(single("xD"), TokenKind::MatchArmEnd);
}

#[test]
fn test_pipe_delimiter() {
    // Bare | is the pipe token for function params
    assert_eq!(single("|"), TokenKind::Pipe);
}

#[test]
fn test_struct_literal_delimiters() {
    assert_eq!(single("{|"), TokenKind::StructLitOpen);
    assert_eq!(single("|}"), TokenKind::StructLitClose);
}

#[test]
fn test_closure_delimiters() {
    assert_eq!(single("\\~/"), TokenKind::ClosureOpen);
    assert_eq!(single("/~\\"), TokenKind::ClosureClose);
}

#[test]
fn test_ref_and_refmut() {
    assert_eq!(single("&"), TokenKind::Ref);
    // &jk must be a single token
    assert_eq!(single("&jk"), TokenKind::RefMut);
}

#[test]
fn test_refmut_not_greedy() {
    // &jkness should be & + identifier "jkness"
    let k = kinds("&jkness");
    assert_eq!(k.len(), 2);
    assert_eq!(k[0], TokenKind::Ref);
    assert_eq!(k[1], TokenKind::Ident("jkness".into()));
}

// ══════════════════════════════════════════════════════════════
// 8. Literal tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_integer_literals() {
    assert_eq!(single("42"), TokenKind::IntLit(42));
    assert_eq!(single("0"), TokenKind::IntLit(0));
    assert_eq!(single("1000"), TokenKind::IntLit(1000));
}

#[test]
fn test_hex_literal() {
    assert_eq!(single("0xFF"), TokenKind::IntLit(255));
    assert_eq!(single("0x1A"), TokenKind::IntLit(26));
}

#[test]
fn test_binary_literal() {
    assert_eq!(single("0b1010"), TokenKind::IntLit(10));
    assert_eq!(single("0b0"), TokenKind::IntLit(0));
}

#[test]
fn test_float_literals() {
    assert_eq!(single("3.14"), TokenKind::FloatLit("3.14".into()));
    assert_eq!(single("0.5"), TokenKind::FloatLit("0.5".into()));
    assert_eq!(single("1.0e10"), TokenKind::FloatLit("1.0e10".into()));
}

#[test]
fn test_string_literal_basic() {
    assert_eq!(single("{{hello}}"), TokenKind::StringLit("hello".into()));
    assert_eq!(single("{{}}"), TokenKind::StringLit("".into()));
}

#[test]
fn test_string_literal_escapes() {
    assert_eq!(
        single("{{line1\\nline2}}"),
        TokenKind::StringLit("line1\nline2".into())
    );
    assert_eq!(
        single("{{tab\\there}}"),
        TokenKind::StringLit("tab\there".into())
    );
    assert_eq!(
        single("{{back\\\\slash}}"),
        TokenKind::StringLit("back\\slash".into())
    );
}

#[test]
fn test_string_unicode_escape() {
    assert_eq!(
        single("{{\\u{1F600}}}"),
        TokenKind::StringLit("\u{1F600}".into())
    );
}

#[test]
fn test_char_literal() {
    assert_eq!(single("'a'"), TokenKind::CharLit('a'));
    assert_eq!(single("'\\n'"), TokenKind::CharLit('\n'));
    assert_eq!(single("'\\t'"), TokenKind::CharLit('\t'));
}

#[test]
fn test_identifier() {
    assert_eq!(single("foo"), TokenKind::Ident("foo".into()));
    assert_eq!(single("my_var"), TokenKind::Ident("my_var".into()));
    assert_eq!(single("x1"), TokenKind::Ident("x1".into()));
}

// ══════════════════════════════════════════════════════════════
// 9. Prefix disambiguation tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_lt_prefix_disambiguation() {
    // <3 vs <=3 vs <=/3 vs </3 vs <<< vs <<>
    assert_eq!(single("<3"), TokenKind::LessThan);
    assert_eq!(single("<=3"), TokenKind::LessEqual);
    assert_eq!(single("<=/3"), TokenKind::GreaterEqual);
    assert_eq!(single("</3"), TokenKind::GreaterThan);
    assert_eq!(single("<<<"), TokenKind::ReadIn);
    assert_eq!(single("<<>"), TokenKind::ShiftLeft);
    assert_eq!(single("<>>"), TokenKind::ShiftRight);
}

#[test]
fn test_tilde_prefix_disambiguation() {
    // ~> vs ~>~ vs ~~~>
    assert_eq!(single("~>"), TokenKind::Assign);
    assert_eq!(single("~>~"), TokenKind::BitwiseNot);
    assert_eq!(single("~~~>"), TokenKind::Cast);
}

#[test]
fn test_eight_prefix_disambiguation() {
    // +_+ vs -_- vs *_* vs /_/ vs %_% vs ^_^ vs o_o vs d-_-b vs d-__-b
    assert_eq!(single("+_+"), TokenKind::Add);
    assert_eq!(single("*_*"), TokenKind::Mul);
    assert_eq!(single("^_^"), TokenKind::Pow);
    assert_eq!(single("o_o"), TokenKind::Concat);
    assert_eq!(single("d-_-b"), TokenKind::TypeInt);
    assert_eq!(single("d-__-b"), TokenKind::TypeFloat);
    // Bare 8 is an integer
    assert_eq!(single("8"), TokenKind::IntLit(8));
}

#[test]
fn test_gt_prefix_disambiguation() {
    // >_< vs ngl vs cope vs xD
    assert_eq!(single(">_<"), TokenKind::Terminator);
    assert_eq!(single("ngl"), TokenKind::Ngl);
    assert_eq!(single("cope"), TokenKind::Cope);
    assert_eq!(single("xD"), TokenKind::MatchArmEnd);
}

#[test]
fn test_amp_prefix_disambiguation() {
    // & vs &> vs &&> vs &jk
    assert_eq!(single("&"), TokenKind::Ref);
    assert_eq!(single("&>"), TokenKind::BitwiseAnd);
    assert_eq!(single("&&>"), TokenKind::LogicalAnd);
    assert_eq!(single("&jk"), TokenKind::RefMut);
}

#[test]
fn test_pipe_prefix_disambiguation() {
    // | vs |> vs ||> vs |}
    assert_eq!(single("|"), TokenKind::Pipe);
    assert_eq!(single("|>"), TokenKind::BitwiseOr);
    assert_eq!(single("||>"), TokenKind::LogicalOr);
    assert_eq!(single("|}"), TokenKind::StructLitClose);
}

#[test]
fn test_bang_prefix_disambiguation() {
    // !> vs EOS inequality
    assert!(tokenize("!").is_err());
    assert_eq!(single("!>"), TokenKind::LogicalNot);
    assert_eq!(
        single(hr_lang::lexer::token::LIT_NOT_EQUAL),
        TokenKind::NotEqual
    );
}

// ══════════════════════════════════════════════════════════════
// 10. Comment tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_single_line_comment() {
    let k = kinds("42 ~//~ this is a comment\n 100");
    assert_eq!(k, vec![TokenKind::IntLit(42), TokenKind::IntLit(100)]);
}

#[test]
fn test_block_comment() {
    let k = kinds("42 ~/~ block comment ~\\~ 100");
    assert_eq!(k, vec![TokenKind::IntLit(42), TokenKind::IntLit(100)]);
}

#[test]
fn test_nested_block_comment() {
    let k = kinds("42 ~/~ outer ~/~ inner ~\\~ still comment ~\\~ 100");
    assert_eq!(k, vec![TokenKind::IntLit(42), TokenKind::IntLit(100)]);
}

// ══════════════════════════════════════════════════════════════
// 11. Line/column tracking tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_line_col_tracking() {
    let tokens = tokenize("jk\nx").expect("tokenize failed");
    // `jk` at line 1, col 1
    assert_eq!(tokens[0].span.line, 1);
    assert_eq!(tokens[0].span.col, 1);
    // `x` at line 2, col 1
    assert_eq!(tokens[1].span.line, 2);
    assert_eq!(tokens[1].span.col, 1);
}

#[test]
fn test_column_tracking_mid_line() {
    let tokens = tokenize("   jk").expect("tokenize failed");
    // `jk` starts at col 4 (after 3 spaces)
    assert_eq!(tokens[0].span.line, 1);
    assert_eq!(tokens[0].span.col, 4);
}

// ══════════════════════════════════════════════════════════════
// 12. Error case tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_unterminated_string() {
    let result = tokenize("{{hello");
    assert!(result.is_err());
}

#[test]
fn test_unknown_escape_preserved() {
    // Unknown escapes in brace strings are preserved verbatim (lenient mode)
    let result = tokenize("{{\\z}}");
    assert!(
        result.is_ok(),
        "Unknown escapes should be preserved, not rejected"
    );
    let tokens = result.unwrap();
    let str_token = &tokens[0];
    assert_eq!(str_token.kind, TokenKind::StringLit("\\z".into()));
}

#[test]
fn test_unterminated_block_comment() {
    let result = tokenize("~/~ never closed");
    assert!(result.is_err());
    let errors = result.unwrap_err();
    assert!(errors[0].message.contains("Unterminated block comment"));
}

#[test]
fn test_invalid_hex_no_digits() {
    let result = tokenize("0x");
    assert!(result.is_err());
}

#[test]
fn test_invalid_binary_no_digits() {
    let result = tokenize("0b");
    assert!(result.is_err());
}

#[test]
fn test_error_has_emoji() {
    let result = tokenize("\"unterminated");
    let errors = result.unwrap_err();
    // The message or the Display output should contain an emoji
    let display = format!("{}", errors[0]);
    assert!(
        display.contains('🗿'),
        "Error display should contain emoji: {display}"
    );
}

// ══════════════════════════════════════════════════════════════
// 13. Multi-token / adjacent symbol tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_adjacent_tokens() {
    // Two terminators next to each other
    let k = kinds(">_<>_<");
    assert_eq!(k, vec![TokenKind::Terminator, TokenKind::Terminator]);
}

#[test]
fn test_function_declaration_tokens() {
    // cook main || {uwu}
    let k = kinds("cook main || {uwu}");
    assert_eq!(
        k,
        vec![
            TokenKind::Cook,
            TokenKind::Ident("main".into()),
            TokenKind::Pipe,
            TokenKind::Pipe,
            TokenKind::BlockOpen,
        ]
    );
}

#[test]
fn test_var_decl_tokens() {
    // fr d-_-b x ~> 42 >_<
    let k = kinds("fr d-_-b x ~> 42 >_<");
    assert_eq!(
        k,
        vec![
            TokenKind::Fr,
            TokenKind::TypeInt,
            TokenKind::Ident("x".into()),
            TokenKind::Assign,
            TokenKind::IntLit(42),
            TokenKind::Terminator,
        ]
    );
}

#[test]
fn test_string_type_decl() {
    // fr $_$ name ~> "hello" >_<
    let k = kinds("fr $_$ name ~> {{hello}} >_<");
    assert_eq!(
        k,
        vec![
            TokenKind::Fr,
            TokenKind::TypeStr,
            TokenKind::Ident("name".into()),
            TokenKind::Assign,
            TokenKind::StringLit("hello".into()),
            TokenKind::Terminator,
        ]
    );
}

#[test]
fn test_empty_source() {
    let k = kinds("");
    assert!(k.is_empty());
}

#[test]
fn test_only_whitespace() {
    let k = kinds("   \n\t\n  ");
    assert!(k.is_empty());
}

#[test]
fn test_69_not_in_number() {
    // EOS equality/inequality tokens lex as Equal/NotEqual, while `69` and `690` are IntLit
    assert_eq!(single(hr_lang::lexer::token::LIT_EQUAL), TokenKind::Equal);
    assert_eq!(
        single(hr_lang::lexer::token::LIT_NOT_EQUAL),
        TokenKind::NotEqual
    );
    assert_eq!(single("69"), TokenKind::IntLit(69));
    assert_eq!(single("690"), TokenKind::IntLit(690));
}

#[test]
fn test_dot_range_vs_number() {
    // `1..10` should be IntLit(1), RangeExcl, IntLit(10)
    let k = kinds("1..10");
    assert_eq!(
        k,
        vec![
            TokenKind::IntLit(1),
            TokenKind::RangeExcl,
            TokenKind::IntLit(10),
        ]
    );
}

#[test]
fn test_range_inclusive() {
    let k = kinds("1..=10");
    assert_eq!(
        k,
        vec![
            TokenKind::IntLit(1),
            TokenKind::RangeIncl,
            TokenKind::IntLit(10),
        ]
    );
}

#[test]
fn test_fizzbuzz_snippet() {
    // grind i <-- 1..=100 {uwu}
    let k = kinds("grind i <-- 1..=100 {uwu}");
    assert_eq!(
        k,
        vec![
            TokenKind::Grind,
            TokenKind::Ident("i".into()),
            TokenKind::ForIn,
            TokenKind::IntLit(1),
            TokenKind::RangeIncl,
            TokenKind::IntLit(100),
            TokenKind::BlockOpen,
        ]
    );
}

// ══════════════════════════════════════════════════════════════
// Regression: Bug 4 — Underscores in numeric literals
// ══════════════════════════════════════════════════════════════

#[test]
fn test_integer_with_underscores() {
    assert_eq!(single("1_000"), TokenKind::IntLit(1000));
    assert_eq!(single("1_000_000"), TokenKind::IntLit(1_000_000));
    assert_eq!(single("10_20_30"), TokenKind::IntLit(102030));
}

#[test]
fn test_float_with_underscores() {
    assert_eq!(single("1_000.5"), TokenKind::FloatLit("1000.5".into()));
}

// ══════════════════════════════════════════════════════════════
// Regression: Bug 5 — Exponent with no digits
// ══════════════════════════════════════════════════════════════

#[test]
fn test_exponent_no_digits_is_error() {
    let result = tokenize("1e");
    assert!(
        result.is_err(),
        "1e should be an error — exponent has no digits"
    );
}

#[test]
fn test_exponent_sign_no_digits_is_error() {
    let result = tokenize("1e+");
    assert!(
        result.is_err(),
        "1e+ should be an error — exponent has no digits"
    );
    let result = tokenize("1e-");
    assert!(
        result.is_err(),
        "1e- should be an error — exponent has no digits"
    );
}

#[test]
fn test_valid_exponent_still_works() {
    assert_eq!(single("1e10"), TokenKind::FloatLit("1e10".into()));
    assert_eq!(single("2e+3"), TokenKind::FloatLit("2e+3".into()));
    assert_eq!(single("3e-4"), TokenKind::FloatLit("3e-4".into()));
}
