use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Full pipeline with output capture: returns captured output lines.
pub(crate) fn run(src: &str) -> Vec<String> {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpreter failed");
    env.get_output().to_vec()
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 1: Parsing
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_stan_parses_basic_aspect() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{before}} >_<
          {owo}
          after {uwu}
            ngl {{after}} >_<
          {owo}
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser should accept stan declaration");
    assert!(!program.items.is_empty());
}

#[test]
pub(crate) fn test_plz_follow_parses_on_function() {
    let src = r#"
        plz_follow cook greet || {uwu}
          ngl {{hi}} >_<
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser should accept plz_follow function");
    assert!(!program.items.is_empty());
}

#[test]
pub(crate) fn test_ghosted_parses() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu} {owo}
          after {uwu} {owo}
        {owo}
        ghosted Logger >_<
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser should accept ghosted statement");
    assert!(!program.items.is_empty());
}

#[test]
pub(crate) fn test_plz_follow_with_return_type_parses() {
    let src = r#"
        plz_follow cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
          cooked a +_+ b >_<
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("plz_follow with return type should parse");
    assert!(!program.items.is_empty());
}

#[test]
pub(crate) fn test_public_plz_follow_parses() {
    let src = r#"
        out plz_follow cook greet || {uwu}
          ngl {{hi}} >_<
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("out plz_follow should parse");
    assert!(!program.items.is_empty());
}

#[test]
pub(crate) fn test_stan_is_plz_follow_flag_set() {
    let src = r#"
        plz_follow cook greet || {uwu}
          ngl {{hi}} >_<
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    match &program.items[0] {
        hr_lang::ast::Item::Function(f) => {
            assert!(f.is_plz_follow, "plz_follow flag should be true");
        }
        _ => panic!("Expected a function item"),
    }
}

#[test]
pub(crate) fn test_regular_function_not_plz_follow() {
    let src = r#"
        cook greet || {uwu}
          ngl {{hi}} >_<
        {owo}
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    match &program.items[0] {
        hr_lang::ast::Item::Function(f) => {
            assert!(
                !f.is_plz_follow,
                "regular function should NOT have plz_follow"
            );
        }
        _ => panic!("Expected a function item"),
    }
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 2: Before/After Advice (Interpreter)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_stan_before_advice_runs() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{BEFORE}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook greet || {uwu}
          ngl {{BODY}} >_<
        {owo}

        greet // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["BEFORE", "BODY"]);
}

#[test]
pub(crate) fn test_stan_after_advice_runs() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu} {owo}
          after {uwu}
            ngl {{AFTER}} >_<
          {owo}
        {owo}

        plz_follow cook greet || {uwu}
          ngl {{BODY}} >_<
        {owo}

        greet // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["BODY", "AFTER"]);
}

#[test]
pub(crate) fn test_stan_before_and_after_wrap_function() {
    let src = r#"
        stan Wrapper for {{*}} {uwu}
          before {uwu}
            ngl {{BEFORE}} >_<
          {owo}
          after {uwu}
            ngl {{AFTER}} >_<
          {owo}
        {owo}

        plz_follow cook work || {uwu}
          ngl {{WORK}} >_<
        {owo}

        work // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["BEFORE", "WORK", "AFTER"]);
}

#[test]
pub(crate) fn test_stan_with_multiple_stmts_in_advice() {
    let src = r#"
        stan Multi for {{*}} {uwu}
          before {uwu}
            ngl {{B1}} >_<
            ngl {{B2}} >_<
            ngl {{B3}} >_<
          {owo}
          after {uwu}
            ngl {{A1}} >_<
            ngl {{A2}} >_<
          {owo}
        {owo}

        plz_follow cook f || {uwu}
          ngl {{BODY}} >_<
        {owo}

        f // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["B1", "B2", "B3", "BODY", "A1", "A2"]);
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 3: Consent Model (plz_follow opt-in)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_stan_does_not_affect_non_opted_in_function() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{BEFORE}} >_<
          {owo}
          after {uwu}
            ngl {{AFTER}} >_<
          {owo}
        {owo}

        cook secret || {uwu}
          ngl {{SECRET}} >_<
        {owo}

        secret // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["SECRET"]);
}

#[test]
pub(crate) fn test_stan_only_opted_in_functions_get_advice() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{BEFORE}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook opted || {uwu}
          ngl {{OPTED}} >_<
        {owo}

        cook not_opted || {uwu}
          ngl {{NOT_OPTED}} >_<
        {owo}

        opted // >_<
        not_opted // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["BEFORE", "OPTED", "NOT_OPTED"]);
}

#[test]
pub(crate) fn test_stan_mixed_opted_and_non_opted_interleaved() {
    let src = r#"
        stan Log for {{*}} {uwu}
          before {uwu}
            ngl {{[LOG]}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook a || {uwu} ngl {{a}} >_< {owo}
        cook b || {uwu} ngl {{b}} >_< {owo}
        plz_follow cook c || {uwu} ngl {{c}} >_< {owo}

        a // >_<
        b // >_<
        c // >_<
        a // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["[LOG]", "a", "b", "[LOG]", "c", "[LOG]", "a"]);
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 4: Pattern Matching
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_stan_exact_name_pattern() {
    let src = r#"
        stan Tracker for {{target_fn}} {uwu}
          before {uwu}
            ngl {{TRACKED}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook target_fn || {uwu}
          ngl {{TARGET}} >_<
        {owo}

        plz_follow cook other_fn || {uwu}
          ngl {{OTHER}} >_<
        {owo}

        target_fn // >_<
        other_fn // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["TRACKED", "TARGET", "OTHER"]);
}

#[test]
pub(crate) fn test_stan_prefix_wildcard_pattern() {
    let src = r#"
        stan Audit for {{calc_*}} {uwu}
          before {uwu}
            ngl {{AUDIT}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook calc_add || {uwu}
          ngl {{ADD}} >_<
        {owo}

        plz_follow cook calc_mul || {uwu}
          ngl {{MUL}} >_<
        {owo}

        plz_follow cook do_other || {uwu}
          ngl {{OTHER}} >_<
        {owo}

        calc_add // >_<
        calc_mul // >_<
        do_other // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["AUDIT", "ADD", "AUDIT", "MUL", "OTHER"]);
}

#[test]
pub(crate) fn test_stan_star_matches_all() {
    let src = r#"
        stan Universal for {{*}} {uwu}
          before {uwu}
            ngl {{STAR}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook a || {uwu}
          ngl {{A}} >_<
        {owo}

        plz_follow cook b || {uwu}
          ngl {{B}} >_<
        {owo}

        a // >_<
        b // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["STAR", "A", "STAR", "B"]);
}

#[test]
pub(crate) fn test_stan_pattern_no_match_even_with_plz_follow() {
    let src = r#"
        stan NarrowMatch for {{specific_fn}} {uwu}
          before {uwu}
            ngl {{MATCH}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook other_fn || {uwu}
          ngl {{OTHER}} >_<
        {owo}

        other_fn // >_<
    "#;
    let out = run(src);
    // other_fn has plz_follow but doesn't match the pattern "specific_fn"
    assert_eq!(out, vec!["OTHER"]);
}

#[test]
pub(crate) fn test_stan_suffix_wildcard_not_supported() {
    // Current pattern matching only supports:
    //   "*"        → matches all
    //   "prefix_*" → prefix match
    //   "exact"    → exact match
    // Suffix wildcards like "*_handler" do NOT match (treated as literal)
    let src = r#"
        stan Suffix for {{*_handler}} {uwu}
          before {uwu} ngl {{HANDLED}} >_< {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook click_handler || {uwu} ngl {{click}} >_< {owo}
        plz_follow cook submit_handler || {uwu} ngl {{submit}} >_< {owo}
        plz_follow cook other_thing || {uwu} ngl {{other}} >_< {owo}

        click_handler // >_<
        submit_handler // >_<
        other_thing // >_<
    "#;
    let out = run(src);
    // Suffix pattern "*_handler" is treated as literal, no matches
    assert_eq!(out, vec!["click", "submit", "other"]);
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 5: Ghosting (aspect removal)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_ghosted_removes_aspect() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{LOG}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook work || {uwu}
          ngl {{WORK}} >_<
        {owo}

        work // >_<
        ghosted Logger >_<
        work // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["LOG", "WORK", "WORK"]);
}

#[test]
pub(crate) fn test_ghosted_only_affects_named_aspect() {
    let src = r#"
        stan Alpha for {{*}} {uwu}
          before {uwu}
            ngl {{A}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        stan Beta for {{*}} {uwu}
          before {uwu}
            ngl {{B}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook work || {uwu}
          ngl {{W}} >_<
        {owo}

        work // >_<
        ghosted Alpha >_<
        work // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["A", "B", "W", "B", "W"]);
}

#[test]
pub(crate) fn test_ghosted_all_aspects_one_by_one() {
    let src = r#"
        stan X for {{*}} {uwu}
          before {uwu} ngl {{X}} >_< {owo}
          after {uwu} {owo}
        {owo}

        stan Y for {{*}} {uwu}
          before {uwu} ngl {{Y}} >_< {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook f || {uwu} ngl {{F}} >_< {owo}

        f // >_<
        ghosted X >_<
        f // >_<
        ghosted Y >_<
        f // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["X", "Y", "F", "Y", "F", "F"]);
}

#[test]
pub(crate) fn test_ghosted_nonexistent_aspect_is_noop() {
    let src = r#"
        ghosted NonExistent >_<
        ngl {{ok}} >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["ok"]);
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 6: Multiple Aspects
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_multiple_aspects_all_applied() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{LOG_BEFORE}} >_<
          {owo}
          after {uwu}
            ngl {{LOG_AFTER}} >_<
          {owo}
        {owo}

        stan Timer for {{*}} {uwu}
          before {uwu}
            ngl {{TIMER_START}} >_<
          {owo}
          after {uwu}
            ngl {{TIMER_STOP}} >_<
          {owo}
        {owo}

        plz_follow cook work || {uwu}
          ngl {{WORK}} >_<
        {owo}

        work // >_<
    "#;
    let out = run(src);
    assert!(out.iter().any(|i| i == "LOG_BEFORE"));
    assert!(out.iter().any(|i| i == "TIMER_START"));
    assert!(out.iter().any(|i| i == "WORK"));
    assert!(out.iter().any(|i| i == "LOG_AFTER"));
    assert!(out.iter().any(|i| i == "TIMER_STOP"));
}

#[test]
pub(crate) fn test_overlapping_patterns_both_apply() {
    let src = r#"
        stan All for {{*}} {uwu}
          before {uwu} ngl {{ALL}} >_< {owo}
          after {uwu} {owo}
        {owo}

        stan CalcOnly for {{calc_*}} {uwu}
          before {uwu} ngl {{CALC}} >_< {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook calc_sum || {uwu}
          ngl {{SUM}} >_<
        {owo}

        calc_sum // >_<
    "#;
    let out = run(src);
    assert!(out.iter().any(|i| i == "ALL"));
    assert!(out.iter().any(|i| i == "CALC"));
    assert!(out.iter().any(|i| i == "SUM"));
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 7: Function Arguments & Return Values
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_stan_with_function_that_returns_value() {
    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{LOG}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
          cooked a +_+ b >_<
        {owo}

        fr result ~> add 3 / 4 // >_<
        ngl result >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["LOG", "7"]);
}

#[test]
pub(crate) fn test_stan_preserves_return_value_with_after_advice() {
    let src = r#"
        stan Audit for {{*}} {uwu}
          before {uwu} {owo}
          after {uwu}
            ngl {{DONE}} >_<
          {owo}
        {owo}

        plz_follow cook mul |d-_-b a, d-_-b b| ~> d-_-b {uwu}
          cooked a *_* b >_<
        {owo}

        fr result ~> mul 6 / 7 // >_<
        ngl result >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["DONE", "42"]);
}

#[test]
pub(crate) fn test_stan_with_string_function() {
    let src = r#"
        stan Trace for {{*}} {uwu}
          before {uwu}
            ngl {{>>}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook greet |$_$ name| ~> $_$ {uwu}
          cooked {{Hello, }} o_o name >_<
        {owo}

        fr msg ~> greet {{World}} // >_<
        ngl msg >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec![">>", "Hello, World"]);
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 8: Repeated Calls
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_stan_fires_on_every_call() {
    let src = r#"
        stan Counter for {{*}} {uwu}
          before {uwu} ngl {{+}} >_< {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook f || {uwu} ngl {{f}} >_< {owo}

        f // >_<
        f // >_<
        f // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["+", "f", "+", "f", "+", "f"]);
}

#[test]
pub(crate) fn test_stan_with_loop_calls() {
    let src = r#"
        stan Tracker for {{*}} {uwu}
          before {uwu} ngl {{T}} >_< {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook inc |d-_-b x| ~> d-_-b {uwu}
          cooked x +_+ 1 >_<
        {owo}

        jk n ~> 0 >_<
        grind i <-- 0..3 {uwu}
          n ~> inc n // >_<
        {owo}
        ngl n >_<
    "#;
    let out = run(src);
    // 3 calls to inc, each gets T before
    assert_eq!(out, vec!["T", "T", "T", "3"]);
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 9: Edge Cases
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_stan_with_empty_before_and_after() {
    let src = r#"
        stan NoOp for {{*}} {uwu}
          before {uwu} {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook work || {uwu}
          ngl {{WORK}} >_<
        {owo}

        work // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["WORK"]);
}

#[test]
pub(crate) fn test_stan_declared_after_function_still_works() {
    let src = r#"
        plz_follow cook greet || {uwu}
          ngl {{HI}} >_<
        {owo}

        stan Late for {{*}} {uwu}
          before {uwu} ngl {{LATE}} >_< {owo}
          after {uwu} {owo}
        {owo}

        greet // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["LATE", "HI"]);
}

#[test]
pub(crate) fn test_no_aspects_normal_function_unaffected() {
    let src = r#"
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
          cooked a +_+ b >_<
        {owo}

        ngl add 10 / 20 // >_<
    "#;
    let out = run(src);
    assert_eq!(out, vec!["30"]);
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 10: Formatter Round-Trip
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_formatter_stan_roundtrip() {
    use hr_lang::formatter::format_source;

    let input = "stan Logger for {{*}} {uwu} before {uwu} ngl {{log}} >_< {owo} after {uwu} ngl {{done}} >_< {owo} {owo}";
    let formatted = format_source(input);

    // Should contain proper structure
    assert!(
        formatted.contains("stan Logger for"),
        "Missing stan declaration in: {formatted}"
    );
    assert!(
        formatted.contains("before {uwu}"),
        "Missing before block in: {formatted}"
    );
    assert!(
        formatted.contains("after {uwu}"),
        "Missing after block in: {formatted}"
    );

    // Formatted output should still parse correctly
    let tokens = tokenize(&formatted).expect("formatted stan output should tokenize");
    let _program = parse(tokens).expect("formatted stan output should parse");
}

#[test]
pub(crate) fn test_formatter_plz_follow_roundtrip() {
    use hr_lang::formatter::format_source;

    let input = "plz_follow cook greet || {uwu} ngl {{hi}} >_< {owo}";
    let formatted = format_source(input);

    assert!(
        formatted.contains("plz_follow"),
        "Missing plz_follow keyword in: {formatted}"
    );
    assert!(
        formatted.contains("cook greet"),
        "Missing function name in: {formatted}"
    );

    let tokens = tokenize(&formatted).expect("formatted plz_follow output should tokenize");
    let _program = parse(tokens).expect("formatted plz_follow output should parse");
}

#[test]
pub(crate) fn test_formatter_ghosted_roundtrip() {
    use hr_lang::formatter::format_source;

    let input = "ghosted Logger >_<";
    let formatted = format_source(input);

    assert!(
        formatted.contains("ghosted Logger"),
        "Missing ghosted statement in: {formatted}"
    );

    let tokens = tokenize(&formatted).expect("formatted ghosted output should tokenize");
    let _program = parse(tokens).expect("formatted ghosted output should parse");
}

#[test]
pub(crate) fn test_formatter_stan_idempotent() {
    use hr_lang::formatter::format_source;

    let input = r#"stan Logger for {{*}} {uwu} before {uwu} ngl {{log}} >_< {owo} after {uwu} ngl {{done}} >_< {owo} {owo}"#;
    let first = format_source(input);
    let second = format_source(&first);
    assert_eq!(
        first, second,
        "\nFormatting stan is not idempotent!\n--- FIRST ---\n{first}\n--- SECOND ---\n{second}"
    );
}

#[test]
pub(crate) fn test_formatter_plz_follow_idempotent() {
    use hr_lang::formatter::format_source;

    let input = "plz_follow cook greet || {uwu} ngl {{hi}} >_< {owo}";
    let first = format_source(input);
    let second = format_source(&first);
    assert_eq!(
        first, second,
        "plz_follow formatting not idempotent.\n--- FIRST ---\n{first}\n--- SECOND ---\n{second}"
    );
}

#[test]
pub(crate) fn test_formatter_full_stan_program_roundtrip() {
    use hr_lang::formatter::format_source;

    let input = r#"
stan Logger for {{*}} {uwu}
    before {uwu}
        ngl {{log}} >_<
    {owo}
    after {uwu}
        ngl {{done}} >_<
    {owo}
{owo}

plz_follow cook greet |$_$ name| {uwu}
    ngl name >_<
{owo}

greet {{World}} // >_<

ghosted Logger >_<

greet {{Again}} // >_<
"#;
    let formatted = format_source(input);

    // All key elements must survive formatting
    assert!(formatted.contains("stan Logger"), "Missing stan Logger");
    assert!(formatted.contains("cook greet"), "Missing cook greet");
    assert!(formatted.contains("plz_follow"), "Missing plz_follow");
    assert!(
        formatted.contains("ghosted Logger"),
        "Missing ghosted Logger"
    );

    // Re-parse to verify correctness
    let tokens = tokenize(&formatted).expect("full formatted program should tokenize");
    let program = parse(tokens).expect("full formatted program should parse");

    // Run it to verify semantics preserved
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("formatted program should run");
    let out = env.get_output().to_vec();
    assert!(out.iter().any(|i| i == "log"), "Before advice should run");
    assert!(out.iter().any(|i| i == "World"), "Function body should run");
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 11: Type Checker Acceptance
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_type_checker_accepts_stan_program() {
    use hr_lang::types::check;

    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{log}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook greet |$_$ name| {uwu}
          ngl name >_<
        {owo}

        greet {{World}} // >_<
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let result = check(&program);
    assert!(
        result.is_ok(),
        "Type checker should accept stan program: {:?}",
        result.err()
    );
}

#[test]
pub(crate) fn test_type_checker_accepts_ghosted() {
    use hr_lang::types::check;

    let src = r#"
        stan X for {{*}} {uwu}
          before {uwu} {owo}
          after {uwu} {owo}
        {owo}
        ghosted X >_<
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let result = check(&program);
    assert!(
        result.is_ok(),
        "Type checker should accept ghosted: {:?}",
        result.err()
    );
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 12: Linter Acceptance
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_linter_accepts_stan_program() {
    use hr_lang::linter::lint;

    let src = r#"
        stan Logger for {{*}} {uwu}
          before {uwu}
            ngl {{log}} >_<
          {owo}
          after {uwu} {owo}
        {owo}

        plz_follow cook greet |$_$ name| {uwu}
          ngl name >_<
        {owo}

        greet {{World}} // >_<
        ghosted Logger >_<
    "#;
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let warnings = lint(&program);
    // Stan features should not produce spurious warnings
    for w in &warnings {
        let msg = format!("{w:?}");
        assert!(
            !msg.to_lowercase().contains("unreachable") && !msg.to_lowercase().contains("unknown"),
            "Linter produced unexpected warning about AOP features: {msg}"
        );
    }
}

// ══════════════════════════════════════════════════════════════════
//  SECTION 13: Consent Checker Acceptance
// ══════════════════════════════════════════════════════════════════

#[path = "submodules/stan_tests_p2.rs"]
mod stan_tests_p2;
