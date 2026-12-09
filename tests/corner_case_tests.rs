//! Corner-case tests for context-sensitive `me`/`my` keywords
//! and possessive grammar (apostrophe) rules.
//!
//! These tests verify that:
//! - `me` works as a keyword (self-ref) inside `lock_in` blocks
//! - `me` works as a regular variable name outside `lock_in` blocks
//! - `my` works as a keyword (self-possessive) inside `lock_in` blocks
//! - `my` works as a regular variable name outside `lock_in` blocks
//! - Single-letter identifiers accept both `'` and `'s` possessive forms
//! - Multi-letter identifiers enforce English possessive grammar
//! - Possessive tokens require no space before the apostrophe
//! - `my field ~> val` correctly assigns to self fields

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run source through the full pipeline, return output lines.
fn run_ok(src: &str) -> Vec<String> {
    let tokens = tokenize(src).unwrap_or_else(|e| panic!("lexer failed: {e:?}"));
    let program = parse(tokens).unwrap_or_else(|e| panic!("parser failed: {e:?}"));
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).unwrap_or_else(|e| panic!("interpreter failed: {e:?}"));
    env.get_output().to_vec()
}

/// Assert that the source fails at lex time.
fn assert_lex_err(src: &str) {
    assert!(tokenize(src).is_err(), "Expected lex error for: {src}");
}

/// Assert that the source lexes and parses successfully (at minimum).
fn assert_parses_ok(src: &str) {
    let tokens = tokenize(src).unwrap_or_else(|e| panic!("lexer failed for: {src}\n{e:?}"));
    parse(tokens).unwrap_or_else(|e| panic!("parser failed for: {src}\n{e:?}"));
}

// ══════════════════════════════════════════════════════════════════
// `me` as a regular variable name (outside satisfy)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_me_as_variable_binding() {
    // `me` can be used as a mutable variable name outside satisfy
    let out = run_ok(r#"jk me ~> {{hello from me}} >_< ngl me >_<"#);
    assert_eq!(out, vec!["hello from me"]);
}

#[test]
fn test_me_as_immutable_variable() {
    // `me` can be used as an immutable variable too
    let out = run_ok(r#"fr d-_-b me ~> 42 >_< ngl me >_<"#);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_me_as_function_parameter() {
    // `me` can be a regular function parameter name
    let out = run_ok(
        r#"
        cook greet |d-_-b me| {uwu}
            cooked me *_* 2 >_<
        {owo}
        ngl greet 21 // >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_me_reassignment() {
    // `me` can be reassigned like any mutable variable
    let out = run_ok(
        r#"
        jk me ~> 1 >_<
        me ~> 2 >_<
        me ~> me +_+ 10 >_<
        ngl me >_<
    "#,
    );
    assert_eq!(out, vec!["12"]);
}

// ══════════════════════════════════════════════════════════════════
// `me` as self-ref inside satisfy
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_me_as_self_in_satisfy_read() {
    let out = run_ok(
        r#"
        drip Box {uwu} d-_-b val >_< {owo}
        lock_in Box {uwu}
            cook get |me| ~> d-_-b {uwu}
                cooked my val >_<
            {owo}
        {owo}
        jk b ~> Box {| val: 99 |} >_<
        ngl b's get // >_<
    "#,
    );
    assert_eq!(out, vec!["99"]);
}

#[test]
fn test_me_as_self_in_satisfy_write() {
    let out = run_ok(
        r#"
        drip Box {uwu} d-_-b val >_< {owo}
        lock_in Box {uwu}
            cook set |me, d-_-b v| {uwu}
                my val ~> v >_<
            {owo}
            cook get |me| ~> d-_-b {uwu}
                cooked my val >_<
            {owo}
        {owo}
        jk b ~> Box {| val: 0 |} >_<
        b's set 77 // >_<
        ngl b's get // >_<
    "#,
    );
    assert_eq!(out, vec!["77"]);
}

#[test]
fn test_me_self_method_call() {
    // `my method //` calls another method on self
    let out = run_ok(
        r#"
        drip Pair {uwu} d-_-b a >_< d-_-b b >_< {owo}
        lock_in Pair {uwu}
            cook sum |me| ~> d-_-b {uwu}
                cooked my a +_+ my b >_<
            {owo}
            cook doubled_sum |me| ~> d-_-b {uwu}
                cooked my sum // *_* 2 >_<
            {owo}
        {owo}
        jk p ~> Pair {| a: 3, b: 7 |} >_<
        ngl p's doubled_sum // >_<
    "#,
    );
    assert_eq!(out, vec!["20"]);
}

// ══════════════════════════════════════════════════════════════════
// `my` as a regular variable name (outside satisfy)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_my_as_variable_binding() {
    // `my` can be bound as a mutable variable name outside satisfy
    let out = run_ok(r#"jk my ~> {{just a var}} >_< ngl my >_<"#);
    assert_eq!(out, vec!["just a var"]);
}

#[test]
fn test_my_as_immutable_variable() {
    let out = run_ok(r#"fr d-_-b my ~> 100 >_< ngl my >_<"#);
    assert_eq!(out, vec!["100"]);
}

#[test]
fn test_my_as_variable_in_arithmetic() {
    let out = run_ok(
        r#"
        jk my ~> 10 >_<
        ngl my +_+ 5 >_<
        ngl my *_* 2 >_<
    "#,
    );
    assert_eq!(out, vec!["15", "20"]);
}

// ══════════════════════════════════════════════════════════════════
// `my` as self-possessive inside satisfy
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_my_field_access() {
    let out = run_ok(
        r#"
        drip Thing {uwu} d-_-b x >_< {owo}
        lock_in Thing {uwu}
            cook read_x |me| ~> d-_-b {uwu}
                cooked my x >_<
            {owo}
        {owo}
        jk t ~> Thing {| x: 55 |} >_<
        ngl t's read_x // >_<
    "#,
    );
    assert_eq!(out, vec!["55"]);
}

#[test]
fn test_my_field_assignment() {
    let out = run_ok(
        r#"
        drip Thing {uwu} d-_-b x >_< {owo}
        lock_in Thing {uwu}
            cook write_x |me, d-_-b v| {uwu}
                my x ~> v >_<
            {owo}
            cook read_x |me| ~> d-_-b {uwu}
                cooked my x >_<
            {owo}
        {owo}
        jk t ~> Thing {| x: 0 |} >_<
        t's write_x 42 // >_<
        ngl t's read_x // >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_my_method_with_args() {
    let out = run_ok(
        r#"
        drip Acc {uwu} d-_-b total >_< {owo}
        lock_in Acc {uwu}
            cook add |me, d-_-b n| {uwu}
                my total ~> my total +_+ n >_<
            {owo}
            cook get |me| ~> d-_-b {uwu}
                cooked my total >_<
            {owo}
        {owo}
        jk a ~> Acc {| total: 0 |} >_<
        a's add 10 // >_<
        a's add 20 // >_<
        ngl a's get // >_<
    "#,
    );
    assert_eq!(out, vec!["30"]);
}

#[test]
fn test_my_in_loop_condition() {
    // `my field` used as a loop bound
    let out = run_ok(
        r#"
        drip Counter {uwu} d-_-b limit >_< {owo}
        lock_in Counter {uwu}
            cook count_up |me| ~> d-_-b {uwu}
                jk d-_-b sum ~> 0 >_<
                jk d-_-b i ~> 1 >_<
                doomscroll i <=3 my limit {uwu}
                    sum ~> sum +_+ i >_<
                    i ~> i +_+ 1 >_<
                {owo}
                cooked sum >_<
            {owo}
        {owo}
        jk c ~> Counter {| limit: 5 |} >_<
        ngl c's count_up // >_<
    "#,
    );
    assert_eq!(out, vec!["15"]);
}

// ══════════════════════════════════════════════════════════════════
// Single-letter possessive: both `'` and `'s` valid
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_single_letter_bare_possessive() {
    // `s'` (bare apostrophe) valid for single-letter idents
    let out = run_ok(r#"jk s ~> {{hello}} >_< ngl s' len // >_<"#);
    assert_eq!(out, vec!["5"]);
}

#[test]
fn test_single_letter_s_possessive() {
    // `s's` ('s form) also valid for single-letter idents
    let out = run_ok(r#"jk s ~> {{hello}} >_< ngl s's len // >_<"#);
    assert_eq!(out, vec!["5"]);
}

#[test]
fn test_single_letter_x_bare() {
    // Single-letter `x` can use bare possessive
    let out = run_ok(r#"jk x ~> [1, 2, 3] >_< ngl x' join {{, }} // >_<"#);
    assert_eq!(out, vec!["1, 2, 3"]);
}

#[test]
fn test_single_letter_x_s() {
    // Single-letter `x` can also use `'s`
    let out = run_ok(r#"jk x ~> [1, 2, 3] >_< ngl x's join {{, }} // >_<"#);
    assert_eq!(out, vec!["1, 2, 3"]);
}

#[test]
fn test_single_letter_a_s() {
    // Single-letter `a` (not ending in s/x/z) uses `'s`
    let out = run_ok(r#"jk a ~> {{LOUD}} >_< ngl a's to_lower // >_<"#);
    assert_eq!(out, vec!["loud"]);
}

#[test]
fn test_single_letter_a_bare() {
    // Single-letter `a` can also use bare `'` (single-char exception)
    let out = run_ok(r#"jk a ~> {{LOUD}} >_< ngl a' to_lower // >_<"#);
    assert_eq!(out, vec!["loud"]);
}

// ══════════════════════════════════════════════════════════════════
// Multi-letter possessive: English grammar rules enforced
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_multi_letter_ending_s_bare() {
    // Words ending in `s` MUST use bare `'`: `boss'`
    assert_parses_ok(r#"jk boss ~> {{val}} >_< ngl boss' len // >_<"#);
}

#[test]
fn test_multi_letter_ending_s_rejects_s() {
    // Words ending in `s` REJECT `'s`: `boss's` is a lex error
    assert_lex_err(r#"jk boss ~> {{val}} >_< ngl boss's len // >_<"#);
}

#[test]
fn test_multi_letter_ending_x_bare() {
    // Words ending in `x` use bare `'`: `box'`
    assert_parses_ok(r#"jk bx ~> [1] >_< ngl bx' len // >_<"#);
}

#[test]
fn test_multi_letter_ending_z_bare() {
    // Words ending in `z` use bare `'`: `buzz'`
    assert_parses_ok(r#"jk buzz ~> {{hi}} >_< ngl buzz' len // >_<"#);
}

#[test]
fn test_multi_letter_not_ending_s_uses_s() {
    // Words NOT ending in s/x/z MUST use `'s`: `snake's`
    let out = run_ok(r#"jk snake ~> {{python}} >_< ngl snake's len // >_<"#);
    assert_eq!(out, vec!["6"]);
}

#[test]
fn test_multi_letter_not_ending_s_rejects_bare() {
    // Words NOT ending in s/x/z REJECT bare `'`: `snake'` is a lex error
    assert_lex_err(r#"jk snake ~> {{python}} >_< ngl snake' len // >_<"#);
}

// ══════════════════════════════════════════════════════════════════
// Possessive spacing rules
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_possessive_no_space_before_s() {
    // `snake 's` (space before apostrophe) should error
    assert_lex_err(r#"jk snake ~> {{x}} >_< ngl snake 's len // >_<"#);
}

#[test]
fn test_possessive_no_space_before_bare() {
    // `boss '` (space before bare apostrophe) should error
    assert_lex_err(r#"jk boss ~> {{x}} >_< ngl boss ' len // >_<"#);
}

#[test]
fn test_possessive_space_after_required() {
    // After possessive, a space before the field name is expected
    // `snake's len` — space between `'s` and `len`
    let out = run_ok(r#"jk name ~> {{test}} >_< ngl name's len // >_<"#);
    assert_eq!(out, vec!["4"]);
}

// ══════════════════════════════════════════════════════════════════
// Function calls end on `//` but don't start on `//`
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_function_call_with_args() {
    let out = run_ok(
        r#"
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            cooked a +_+ b >_<
        {owo}
        ngl add 3 / 7 // >_<
    "#,
    );
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_function_call_no_args() {
    let out = run_ok(
        r#"
        cook greet || {uwu}
            ngl {{hi}} >_<
        {owo}
        greet // >_<
    "#,
    );
    assert_eq!(out, vec!["hi"]);
}

#[test]
fn test_parenthesized_call() {
    // Parenthesized call syntax is no longer supported; must use slash-call.
    // Verify paren-call is rejected by the parser:
    let src = r#"
        cook double |d-_-b x| ~> d-_-b {uwu}
            cooked x *_* 2 >_<
        {owo}
        ngl double(5) >_<
    "#;
    let tokens = tokenize(src).expect("lexer should succeed");
    let result = parse(tokens);
    assert!(
        result.is_err(),
        "Paren-call syntax should be rejected by the parser"
    );

    // Verify the function works with slash-call syntax:
    let out = run_ok(
        r#"
        cook double |d-_-b x| ~> d-_-b {uwu}
            cooked x *_* 2 >_<
        {owo}
        ngl double 5 // >_<
    "#,
    );
    assert_eq!(out, vec!["10"]);
}

// ══════════════════════════════════════════════════════════════════
// `oO` match syntax
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_vibe_check_match_basic() {
    let out = run_ok(
        r#"
        fr d-_-b x ~> 2 >_<
        vibe_check x {uwu}
            |> 1 => ngl {{one}} >_< xD
            |> 2 => ngl {{two}} >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["two"]);
}

#[test]
fn test_vibe_check_match_option_pattern() {
    let out = run_ok(
        r#"
        jk opt ~> bet(42) >_<
        vibe_check opt {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl 0 >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

// ══════════════════════════════════════════════════════════════════
// Mixed: `me` as variable + `me` as keyword in same program
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_me_variable_and_keyword_coexist() {
    // `me` as a variable outside satisfy, then `me` as self inside
    let out = run_ok(
        r#"
        jk me ~> {{I am a variable}} >_<
        ngl me >_<

        drip Greeter {uwu} $_$ name >_< {owo}
        lock_in Greeter {uwu}
            cook greet |me| ~> $_$ {uwu}
                cooked {{hello }} o_o my name >_<
            {owo}
        {owo}
        jk g ~> Greeter {| name: {{world}} |} >_<
        ngl g's greet // >_<
    "#,
    );
    assert_eq!(out, vec!["I am a variable", "hello world"]);
}

// ══════════════════════════════════════════════════════════════════
// Struct possessive field access (non-self)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_struct_possessive_field_access() {
    let out = run_ok(
        r#"
        drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}
        jk p ~> Point {| x: 10, y: 20 |} >_<
        ngl p's x >_<
        ngl p's y >_<
    "#,
    );
    assert_eq!(out, vec!["10", "20"]);
}

#[test]
fn test_hashmap_possessive_method() {
    let out = run_ok(
        r#"
        jk m ~> {| {{a}}: 1, {{b}}: 2 |} >_<
        ngl m's len // >_<
        ngl m's contains {{a}} // >_<
    "#,
    );
    assert_eq!(out, vec!["2", "love"]);
}

// ══════════════════════════════════════════════════════════════════
// Array method calls with possessive
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_array_possessive_method_sort() {
    let out = run_ok(
        r#"
        jk arr ~> [3, 1, 2] >_<
        ngl arr's sort // >_<
    "#,
    );
    assert_eq!(out, vec!["[1, 2, 3]"]);
}

#[test]
fn test_array_possessive_method_join() {
    let out = run_ok(
        r#"
        jk arr ~> [1, 2, 3] >_<
        ngl arr's join {{-}} // >_<
    "#,
    );
    assert_eq!(out, vec!["1-2-3"]);
}

// ══════════════════════════════════════════════════════════════════
// Chained possessive: `obj's field's method`
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_chained_possessive() {
    let out = run_ok(
        r#"
        drip Inner {uwu} d-_-b val >_< {owo}
        lock_in Inner {uwu}
            cook doubled |me| ~> d-_-b {uwu}
                cooked my val *_* 2 >_<
            {owo}
        {owo}
        drip Outer {uwu} Inner part >_< {owo}
        lock_in Outer {uwu}
            cook inner_doubled |me| ~> d-_-b {uwu}
                cooked my part's doubled // >_<
            {owo}
        {owo}
        jk o ~> Outer {| part: Inner {| val: 7 |} |} >_<
        ngl o's inner_doubled // >_<
    "#,
    );
    assert_eq!(out, vec!["14"]);
}

// ══════════════════════════════════════════════════════════════════
// Edge case: underscored identifiers with possessive
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_underscore_ident_possessive() {
    // `my_var` doesn't end in s/x/z, so needs `'s`
    let out = run_ok(r#"jk my_var ~> {{test}} >_< ngl my_var's len // >_<"#);
    assert_eq!(out, vec!["4"]);
}

#[test]
fn test_underscore_ident_ending_s_possessive() {
    // `my_items` ends in `s`, so needs bare `'`
    let out = run_ok(r#"jk my_items ~> [1, 2] >_< ngl my_items' len // >_<"#);
    assert_eq!(out, vec!["2"]);
}
