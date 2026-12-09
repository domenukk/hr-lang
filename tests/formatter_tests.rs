//! Dedicated integration tests for HR-Lang AST Formatter parity.

use hr_lang::formatter::format_source;

#[test]
fn test_formatter_possessive_where_clause() {
    let code = r#"
        cook print_item[T] |T item| where T's aura: Showable {uwu}
            ngl item's show // >_<
        {owo}
    "#;

    let formatted = format_source(code);
    assert!(
        formatted.contains("where"),
        "Formatted output should retain where clause"
    );
    assert!(
        formatted.contains("Showable"),
        "Formatted output should retain trait bound"
    );
}

#[test]
fn test_formatter_struct_and_methods() {
    let code = r#"
        drip Worker {uwu}
            $_$ name,
            d-_-b id
        {owo}

        lock_in Worker {uwu}
            cook get_name |&jk me| ~> $_$ {uwu}
                cooked my name >_<
            {owo}
        {owo}
    "#;

    let formatted = format_source(code);
    assert!(
        formatted.contains("drip Worker"),
        "Formatted output should format struct declaration"
    );
    assert!(
        formatted.contains("lock_in Worker"),
        "Formatted output should format impl block"
    );
}

#[test]
fn test_formatter_closure_and_arrays() {
    let code = r#"
        cook main || {uwu}
            jk items ~> [10, 20, 30] >_<
            jk doubled ~> items' map \~/ |d-_-b n| => n *_* 2 /~\ // >_<
            ngl doubled@0 >_<
        {owo}
    "#;

    let formatted = format_source(code);
    assert!(
        formatted.contains("map"),
        "Formatted output should format method call"
    );
    assert!(
        formatted.contains("doubled@0"),
        "Formatted output should format index access"
    );
}

#[test]
fn test_formatter_roundtrip_negation_variant_tenure_and_types() {
    let code = r#"
        mood Phase {uwu}
            Active(d-_-b) >_<
            Idle >_<
        {owo}

        drip Holder {uwu}
            $_$ label >_<
        {owo}

        lock_in Holder {uwu}
            cook @a get_label |&@a me| ~> &@a $_$ {uwu}
                cooked &my label >_<
            {owo}
        {owo}

        cook compute |Option[d-_-b] opt, Phase p| ~> Result[d-_-b, $_$] {uwu}
            vibe_check p {uwu}
                |> Phase's Active(v) => cooked nice(-_- v) >_< xD
                |> Phase's Idle => cooked dang({{idle}}) >_< xD
            {owo}
        {owo}
    "#;

    let formatted = format_source(code);
    assert!(
        formatted.contains("Phase's Active(v)"),
        "Variant pattern must use possessive 's, got:\n{formatted}"
    );
    assert!(
        formatted.contains("-_- v"),
        "Unary negation must format as '-_- v', got:\n{formatted}"
    );
    assert!(
        formatted.contains("&@a me") && formatted.contains("&@a $_$"),
        "Tenure ref must format cleanly without merging tokens, got:\n{formatted}"
    );

    // Must re-lex, re-parse, and format idempotently
    let tokens = hr_lang::lexer::tokenize(&formatted).expect("formatted output must lex");
    let _prog = hr_lang::parser::parse(tokens).expect("formatted output must parse");
    let formatted_twice = format_source(&formatted);
    assert_eq!(
        formatted, formatted_twice,
        "format_source must be idempotent"
    );
}

#[test]
fn test_removed_legacy_synonyms_are_rejected() {
    // `::` path separator is rejected by the parser (use possessive `'s` / `'`)
    let colon_colon_tokens = hr_lang::lexer::tokenize("ngl math::abs -_- 5 // >_<").unwrap();
    assert!(hr_lang::parser::parse(colon_colon_tokens).is_err());
    // `->` member access arrow is rejected by the lexer
    assert!(hr_lang::lexer::tokenize("obj->field").is_err());
    // `?` error propagation operator is rejected by the lexer (use `sep`)
    assert!(hr_lang::lexer::tokenize("res?").is_err());
    // bare `!` is rejected by the lexer (use `!>`)
    assert!(hr_lang::lexer::tokenize("!flag").is_err());

    // `tax foo/bar` slash import is rejected (use `tax foo's bar`)
    let slash_tax_tokens = hr_lang::lexer::tokenize("tax foo/bar >_<").unwrap();
    assert!(hr_lang::parser::parse(slash_tax_tokens).is_err());

    // `where T : aura Bound` non-possessive bound is rejected (use `where T's aura: Bound`)
    let legacy_where_tokens =
        hr_lang::lexer::tokenize("cook f[T] |T x| where T : aura Showable {uwu} {owo}").unwrap();
    assert!(hr_lang::parser::parse(legacy_where_tokens).is_err());
}
