//! Grammar coverage tests — exercises all language constructs identified
//! in the EBNF grammar that lack dedicated test coverage.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

pub(crate) fn run_program(source: &str) -> Result<Vec<String>, String> {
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

pub(crate) fn run_ok(source: &str) -> Vec<String> {
    match run_program(source) {
        Ok(output) => output,
        Err(e) => panic!("Expected program to succeed, got error:\n{e}\n\nSource:\n{source}"),
    }
}

pub(crate) fn parse_ok(source: &str) {
    let tokens =
        tokenize(source).unwrap_or_else(|e| panic!("Lex error: {e:?}\n\nSource:\n{source}"));
    parse(tokens).unwrap_or_else(|e| panic!("Parse error: {e:?}\n\nSource:\n{source}"));
}

pub(crate) fn lex_ok(source: &str) {
    tokenize(source).unwrap_or_else(|e| panic!("Lex error: {e:?}\n\nSource:\n{source}"));
}

pub(crate) fn lex_err(source: &str) {
    assert!(
        tokenize(source).is_err(),
        "Expected lex error for: {source}"
    );
}

// ══════════════════════════════════════════════════════════════════
// 1. TEMPLATE LITERALS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_template_literal_basic() {
    let out = run_ok(r#"ngl {{{hello world}}} >_<"#);
    assert_eq!(out, vec!["hello world"]);
}

#[test]
pub(crate) fn test_template_literal_with_braces_inside() {
    let out = run_ok(r#"ngl {{{a {b} c}}} >_<"#);
    assert_eq!(out, vec!["a {b} c"]);
}

#[test]
pub(crate) fn test_template_literal_four_braces() {
    parse_ok("jk x ~> {{{{inner}}}} >_<");
}

// ══════════════════════════════════════════════════════════════════
// 2. TYPE ALIAS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_type_alias_basic() {
    parse_ok("aka MyInt ~> d-_-b >_<");
}

#[test]
pub(crate) fn test_type_alias_string() {
    parse_ok("aka Callback ~> $_$ >_<");
}

// ══════════════════════════════════════════════════════════════════
// 3. BITWISE OPERATORS (full integration)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_bitwise_and_integration() {
    let out = run_ok("ngl 0b1100 &> 0b1010 >_<");
    assert_eq!(out, vec!["8"]); // 12 & 10 = 8
}

#[test]
pub(crate) fn test_bitwise_or_integration() {
    let out = run_ok("ngl 0b1100 |> 0b1010 >_<");
    assert_eq!(out, vec!["14"]); // 12 | 10 = 14
}

#[test]
pub(crate) fn test_bitwise_xor_integration() {
    let out = run_ok("ngl 0b1100 ^> 0b1010 >_<");
    assert_eq!(out, vec!["6"]); // 12 ^ 10 = 6
}

#[test]
pub(crate) fn test_bitwise_not_integration() {
    let out = run_ok("ngl ~>~ 0 >_<");
    assert_eq!(out, vec!["-1"]); // !0 = -1
}

#[test]
pub(crate) fn test_shift_left_integration() {
    let out = run_ok("ngl 1 <<> 4 >_<");
    assert_eq!(out, vec!["16"]); // 1 << 4 = 16
}

#[test]
pub(crate) fn test_shift_right_integration() {
    let out = run_ok("ngl 16 <>> 2 >_<");
    assert_eq!(out, vec!["4"]); // 16 >> 2 = 4
}

// ══════════════════════════════════════════════════════════════════
// 4. POWER OPERATOR
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_power_operator() {
    let out = run_ok("ngl 2 ^_^ 10 >_<");
    assert_eq!(out, vec!["1024"]);
}

#[test]
pub(crate) fn test_power_operator_zero() {
    let out = run_ok("ngl 5 ^_^ 0 >_<");
    assert_eq!(out, vec!["1"]);
}

// ══════════════════════════════════════════════════════════════════
// 5. POSSESSIVE GRAMMAR ENFORCEMENT
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_possessive_regular() {
    let out = run_ok(
        r#"
        jk greeting ~> {{hello}} >_<
        ngl greeting's len // >_<
    "#,
    );
    assert_eq!(out, vec!["5"]);
}

#[test]
pub(crate) fn test_possessive_bare_after_s() {
    let out = run_ok(
        r#"
        jk boss ~> {{hello}} >_<
        ngl boss' len // >_<
    "#,
    );
    assert_eq!(out, vec!["5"]);
}

#[test]
pub(crate) fn test_possessive_bare_after_x() {
    let out = run_ok(
        r#"
        jk fox ~> {{hello}} >_<
        ngl fox' len // >_<
    "#,
    );
    assert_eq!(out, vec!["5"]);
}

#[test]
pub(crate) fn test_possessive_detached_error() {
    lex_err("jk snake ~> 1 >_< ngl snake 's len // >_<");
}

#[test]
pub(crate) fn test_possessive_s_on_s_ending_error() {
    lex_err("jk boss ~> 1 >_< ngl boss's len // >_<");
}

#[test]
pub(crate) fn test_possessive_s_on_regular_word_ok() {
    lex_ok("jk cat ~> 1 >_< cat's");
}

// ══════════════════════════════════════════════════════════════════
// 6. LEXER TOKEN GAPS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_lex_aka_keyword() {
    lex_ok("aka");
}

#[test]
pub(crate) fn test_lex_my_keyword() {
    lex_ok("my");
}

#[test]
pub(crate) fn test_lex_ngl_keyword() {
    lex_ok("ngl");
}

#[test]
pub(crate) fn test_lex_cope_keyword() {
    lex_ok("cope");
}

#[test]
pub(crate) fn test_lex_sep_keyword() {
    lex_ok("sep");
}

#[test]
pub(crate) fn test_lex_arg_sep_and_call_end() {
    lex_ok("/ //");
}

#[test]
pub(crate) fn test_grammar_lex_cast_operator() {
    lex_ok("~~~>");
}

#[test]
pub(crate) fn test_lex_template_literal() {
    lex_ok("{{{hello}}}");
}

// ══════════════════════════════════════════════════════════════════
// 7. GENERICS AND TYPE PARAMS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_generic_function_parses() {
    parse_ok(
        r#"
        cook identity[T] |T val| ~> T {uwu}
            cooked val >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_generic_struct_parses() {
    parse_ok(
        r#"
        drip Pair[T] {uwu}
            T first >_<
            T second >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_generic_enum_parses() {
    parse_ok(
        r#"
        mood Container[T] {uwu}
            Full(T),
            Empty,
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_generic_impl_parses() {
    parse_ok(
        r#"
        drip Box[T] {uwu} T inner >_< {owo}
        lock_in[T] Box[T] {uwu}
            cook get |me| ~> T {uwu}
                cooked my inner >_<
            {owo}
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_where_clause_parses() {
    parse_ok(
        r#"
        cook show[T] |T val| where T's aura: Display {uwu}
            ngl val >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_multiple_type_params() {
    parse_ok(
        r#"
        cook swap[A, B] |A a, B b| ~> (B, A) {uwu}
            cooked (b, a) >_<
        {owo}
    "#,
    );
}

// ══════════════════════════════════════════════════════════════════
// 8. TENURE (LIFETIME) ANNOTATIONS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_tenure_on_ref_param() {
    parse_ok(
        r#"
        cook greet |&@a $_$ name| ~> $_$ {uwu}
            cooked name >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_tenure_on_function_decl() {
    parse_ok(
        r#"
        cook @a borrow |&@a d-_-b x| ~> &@a d-_-b {uwu}
            cooked x >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_tenure_mut_ref() {
    parse_ok(
        r#"
        cook modify |&jk @a d-_-b x| {uwu}
            ngl 1 >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_multiple_tenure_params() {
    parse_ok(
        r#"
        cook @a @b combine |&@a $_$ a, &@b $_$ b| ~> $_$ {uwu}
            cooked a o_o b >_<
        {owo}
    "#,
    );
}

// ══════════════════════════════════════════════════════════════════
// 9. TRAITS (kink) AND IMPL (satisfy)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_trait_declaration() {
    parse_ok(
        r#"
        aura Greetable {uwu}
            cook greet |me| ~> $_$ >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_trait_with_default_method() {
    parse_ok(
        r#"
        aura Describable {uwu}
            cook describe |me| ~> $_$ {uwu}
                cooked {{default}} >_<
            {owo}
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_trait_impl_parses() {
    parse_ok(
        r#"
        drip Dog {uwu} $_$ name >_< {owo}
        aura Greetable {uwu}
            cook greet |me| ~> $_$ >_<
        {owo}
        lock_in Dog's Greetable {uwu}
            cook greet |me| ~> $_$ {uwu}
                cooked {{woof}} >_<
            {owo}
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_inherent_impl_with_self() {
    // Static method calls via Type's method // are interpreted as module path
    // lookups, so we test instance methods instead.
    let out = run_ok(
        r#"
        drip Counter {uwu} d-_-b count >_< {owo}
        lock_in Counter {uwu}
            cook get_count |me| ~> d-_-b {uwu}
                cooked my count >_<
            {owo}
        {owo}
        jk c ~> Counter {| count: 7 |} >_<
        ngl c's get_count // >_<
    "#,
    );
    assert_eq!(out, vec!["7"]);
}

#[test]
pub(crate) fn test_self_field_access_my() {
    let out = run_ok(
        r#"
        drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}
        lock_in Point {uwu}
            cook sum |me| ~> d-_-b {uwu}
                cooked my x +_+ my y >_<
            {owo}
        {owo}
        jk p ~> Point {| x: 3, y: 7 |} >_<
        ngl p's sum // >_<
    "#,
    );
    assert_eq!(out, vec!["10"]);
}

#[test]
pub(crate) fn test_method_with_args() {
    let out = run_ok(
        r#"
        drip Calc {uwu} d-_-b val >_< {owo}
        lock_in Calc {uwu}
            cook add |me, d-_-b n| ~> d-_-b {uwu}
                cooked my val +_+ n >_<
            {owo}
        {owo}
        jk c ~> Calc {| val: 10 |} >_<
        ngl c's add 5 // >_<
    "#,
    );
    assert_eq!(out, vec!["15"]);
}

// ══════════════════════════════════════════════════════════════════
// 10. MODULE SYSTEM
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_inline_module_parses() {
    parse_ok(
        r#"
        pride utils {uwu}
            cook helper || ~> d-_-b {uwu}
                cooked 42 >_<
            {owo}
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_import_basic_parses() {
    parse_ok("tax math >_<");
}

#[test]
pub(crate) fn test_import_with_alias_parses() {
    parse_ok("tax math aka m >_<");
}

#[test]
pub(crate) fn test_stdlib_module_call() {
    let out = run_ok("ngl math's abs 0 -_- 5 // >_<");
    assert_eq!(out, vec!["5"]);
}

#[test]
pub(crate) fn test_qualified_path_access() {
    // math's sqrt works; pi is not a stdlib function
    let out = run_ok("ngl math's sqrt 144 // >_<");
    assert_eq!(out, vec!["12"]);
}

// ══════════════════════════════════════════════════════════════════
// 11. FFI / EXTERN BLOCKS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_extern_block_parses() {
    parse_ok(
        r#"
        jailbreak {{rust}} {uwu}
            cook strlen |$_$ s| ~> d-_-b >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_extern_block_multiple_fns() {
    parse_ok(
        r#"
        jailbreak {{c}} {uwu}
            cook malloc |d-_-b size| ~> d-_-b >_<
            cook free |d-_-b ptr| >_<
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_public_extern_block() {
    parse_ok(
        r#"
        out jailbreak {{rust}} {uwu}
            cook helper || ~> d-_-b >_<
        {owo}
    "#,
    );
}

// ══════════════════════════════════════════════════════════════════
// 12. NUMERIC LITERALS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_hex_literal_execution() {
    let out = run_ok("ngl 0xFF >_<");
    assert_eq!(out, vec!["255"]);
}

#[test]
pub(crate) fn test_binary_literal_execution() {
    let out = run_ok("ngl 0b1010 >_<");
    assert_eq!(out, vec!["10"]);
}

#[test]
pub(crate) fn test_underscore_in_number() {
    let out = run_ok("ngl 1_000_000 >_<");
    assert_eq!(out, vec!["1000000"]);
}

#[test]
pub(crate) fn test_float_with_exponent() {
    let out = run_ok("ngl 1.5e2 >_<");
    assert_eq!(out, vec!["150"]);
}

#[test]
pub(crate) fn test_hex_literal_arithmetic() {
    let out = run_ok("ngl 0xFF +_+ 1 >_<");
    assert_eq!(out, vec!["256"]);
}

// ══════════════════════════════════════════════════════════════════
// 13. CHARACTER LITERALS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_char_literal_simple() {
    let out = run_ok("ngl 'a' >_<");
    assert_eq!(out, vec!["a"]);
}

#[test]
pub(crate) fn test_char_literal_escape() {
    let out = run_ok(r#"ngl '\n' ~~~> d-_-b >_<"#);
    assert_eq!(out, vec!["10"]); // newline = 10
}

#[test]
pub(crate) fn test_char_literal_unicode_escape() {
    let out = run_ok(r#"ngl '\u{2603}' >_<"#);
    assert_eq!(out, vec!["☃"]);
}

// ══════════════════════════════════════════════════════════════════
// 14. CLOSURES
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_closure_as_argument() {
    let out = run_ok(
        r#"
        jk arr ~> [1, 2, 3, 4, 5] >_<
        jk doubled ~> arr's map \~/ |d-_-b x| => x *_* 2 /~\ // >_<
        ngl doubled >_<
    "#,
    );
    assert_eq!(out, vec!["[2, 4, 6, 8, 10]"]);
}

#[test]
pub(crate) fn test_closure_filter() {
    let out = run_ok(concat!(
        r#"
        jk arr ~> [1, 2, 3, 4, 5, 6] >_<
        jk evens ~> arr's filter \~/ |d-_-b x| => x %_% 2 "#,
        "=_=",
        r#" 0 /~\ // >_<
        ngl evens >_<
    "#
    ));
    assert_eq!(out, vec!["[2, 4, 6]"]);
}

#[test]
pub(crate) fn test_closure_capture_variable() {
    let out = run_ok(
        r#"
        jk factor ~> 10 >_<
        jk mul ~> \~/ |d-_-b x| => x *_* factor /~\ >_<
        ngl mul 5 // >_<
    "#,
    );
    assert_eq!(out, vec!["50"]);
}

#[test]
pub(crate) fn test_closure_multi_arg() {
    let out = run_ok(
        r#"
        jk add ~> \~/ |d-_-b a, d-_-b b| => a +_+ b /~\ >_<
        ngl add 3 / 7 // >_<
    "#,
    );
    assert_eq!(out, vec!["10"]);
}

// ══════════════════════════════════════════════════════════════════
// 15. ADVANCED PATTERN MATCHING
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_match_nested_option() {
    let out = run_ok(
        r#"
        vibe_check bet(42) {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{none}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_match_result_patterns() {
    let out = run_ok(
        r#"
        vibe_check nice({{ok}}) {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
        vibe_check dang({{err}}) {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["ok", "err"]);
}

#[test]
pub(crate) fn test_match_tuple_pattern() {
    let out = run_ok(
        r#"
        jk pair ~> (1, {{hello}}) >_<
        vibe_check pair {uwu}
            |> (0, _) => ngl {{zero}} >_< xD
            |> (1, msg) => ngl msg >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["hello"]);
}

#[test]
pub(crate) fn test_grammar_match_wildcard() {
    let out = run_ok(
        r#"
        vibe_check 99 {uwu}
            |> 0 => ngl {{zero}} >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["other"]);
}

#[test]
pub(crate) fn test_match_with_string_literal() {
    let out = run_ok(
        r#"
        jk s ~> {{hello}} >_<
        vibe_check s {uwu}
            |> {{hello}} => ngl {{matched}} >_< xD
            |> _ => ngl {{nope}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["matched"]);
}

#[test]
pub(crate) fn test_match_with_bool_literal() {
    let out = run_ok(
        r#"
        vibe_check love {uwu}
            |> love => ngl {{yes}} >_< xD
            |> nah => ngl {{no}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["yes"]);
}

// ══════════════════════════════════════════════════════════════════
// 16. EXPRESSIONS AS VALUES
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_index_assignment() {
    let out = run_ok(
        r#"
        jk arr ~> [10, 20, 30] >_<
        arr@1 ~> 99 >_<
        ngl arr >_<
    "#,
    );
    assert_eq!(out, vec!["[10, 99, 30]"]);
}

#[test]
pub(crate) fn test_range_exclusive() {
    let out = run_ok(
        r#"
        jk sum ~> 0 >_<
        grind i <-- 0..5 {uwu}
            sum ~> sum +_+ i >_<
        {owo}
        ngl sum >_<
    "#,
    );
    assert_eq!(out, vec!["10"]); // 0+1+2+3+4
}

#[test]
pub(crate) fn test_grammar_range_inclusive() {
    let out = run_ok(
        r#"
        jk sum ~> 0 >_<
        grind i <-- 0..=5 {uwu}
            sum ~> sum +_+ i >_<
        {owo}
        ngl sum >_<
    "#,
    );
    assert_eq!(out, vec!["15"]); // 0+1+2+3+4+5
}

#[test]
pub(crate) fn test_length_operator() {
    let out = run_ok(
        r#"
        jk arr ~> [1, 2, 3] >_<
        ngl #arr >_<
        jk s ~> {{hello}} >_<
        ngl #s >_<
    "#,
    );
    assert_eq!(out, vec!["3", "5"]);
}

// ══════════════════════════════════════════════════════════════════
// 17. REFERENCES AND DEREF
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_ref_and_deref() {
    let out = run_ok(
        r#"
        jk x ~> 42 >_<
        jk r ~> &x >_<
        ngl *r >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_ref_mut_parses() {
    parse_ok(
        r#"
        jk x ~> 42 >_<
        jk r ~> &jk x >_<
    "#,
    );
}

#[test]
pub(crate) fn test_rebound_deep_clone() {
    let out = run_ok(
        r#"
        jk original ~> [1, 2, 3] >_<
        jk cloned ~> rebound original >_<
        yeet cloned / 4 // >_<
        ngl #original >_<
        ngl #cloned >_<
    "#,
    );
    assert_eq!(out, vec!["3", "4"]);
}

#[test]
pub(crate) fn test_rebound_struct() {
    let out = run_ok(
        r#"
        drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo}
        jk p1 ~> Point {| x: 1, y: 2 |} >_<
        jk p2 ~> rebound p1 >_<
        ngl p2's x >_<
    "#,
    );
    assert_eq!(out, vec!["1"]);
}

// ══════════════════════════════════════════════════════════════════
// 18. COPE (STDERR) AND READ-IN
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_cope_stderr_runs() {
    // cope outputs to stderr — at minimum it shouldn't error
    let out = run_ok(r#"cope {{error message}} >_<"#);
    assert!(out.is_empty() || out[0] == "error message");
}

#[test]
pub(crate) fn test_read_in_parses() {
    parse_ok("<<< name >_<");
}

#[test]
pub(crate) fn test_read_in_with_prompt_parses() {
    parse_ok(
        r#"
        ngl {{Enter name:}} >_<
        <<< user_input >_<
    "#,
    );
}

// ══════════════════════════════════════════════════════════════════
// 19. IMPLICIT CALL SYNTAX (SLASH CALLS)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_slash_call_single_arg() {
    let out = run_ok(
        r#"
        cook double |d-_-b x| ~> d-_-b {uwu}
            cooked x *_* 2 >_<
        {owo}
        ngl double 21 // >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}
#[test]
pub(crate) fn test_slash_call_zero_arg() {
    let out = run_ok(
        r#"
        cook answer || ~> d-_-b {uwu}
            cooked 42 >_<
        {owo}
        ngl answer // >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_slash_call_nested() {
    let out = run_ok(
        r#"
        cook double |d-_-b x| ~> d-_-b {uwu} cooked x *_* 2 >_< {owo}
        cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}
        ngl add double 3 // / 4 // >_<
    "#,
    );
    assert_eq!(out, vec!["10"]); // double(3) + 4 = 6 + 4 = 10
}

#[test]
pub(crate) fn test_method_call_via_possessive() {
    let out = run_ok(
        r#"
        jk s ~> {{hello world}} >_<
        ngl s' split {{ }} // >_<
    "#,
    );
    assert_eq!(out, vec!["[hello, world]"]);
}

// ══════════════════════════════════════════════════════════════════
// 20. COMMENTS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_grammar_single_line_comment() {
    let out = run_ok(
        r#"
        ~//~ This is a comment
        ngl 42 >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_grammar_block_comment() {
    let out = run_ok("~/~ This is\n        a block comment ~\\~\n        ngl 42 >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_grammar_nested_block_comment() {
    let out = run_ok("~/~ outer ~/~ inner ~\\~ still outer ~\\~\n        ngl 42 >_<");
    assert_eq!(out, vec!["42"]);
}

// ══════════════════════════════════════════════════════════════════
// 21. ENUM DECLARATION AND USAGE
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_enum_declaration_parses() {
    parse_ok(
        r#"
        mood Direction {uwu}
            Up,
            Down,
            Left,
            Right,
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_enum_with_data_parses() {
    parse_ok(
        r#"
        mood Shape {uwu}
            Circle(d-__-b),
            Rectangle(d-__-b, d-__-b),
            Point,
        {owo}
    "#,
    );
}

#[test]
pub(crate) fn test_enum_match_option() {
    let out = run_ok(
        r#"
        jk val ~> bet(42) >_<
        vibe_check val {uwu}
            |> bet(x) => ngl x >_< xD
            |> nope => ngl 0 >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
pub(crate) fn test_enum_option_none_match() {
    let out = run_ok(
        r#"
        jk val ~> nope >_<
        vibe_check val {uwu}
            |> bet(x) => ngl x >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["nothing"]);
}

// ══════════════════════════════════════════════════════════════════
// 22. YOLO (INFINITE LOOP)
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_yolo_with_break() {
    let out = run_ok(
        r#"
        jk i ~> 0 >_<
        yolo {uwu}
            vibe i <=/3 3 {uwu} dip >_< {owo}
            i ~> i +_+ 1 >_<
        {owo}
        ngl i >_<
    "#,
    );
    assert_eq!(out, vec!["3"]);
}

#[test]
pub(crate) fn test_yolo_with_counter() {
    let out = run_ok(concat!(
        r#"
        jk count ~> 0 >_<
        yolo {uwu}
            count ~> count +_+ 1 >_<
            vibe count "#,
        "=_=",
        r#" 5 {uwu} dip >_< {owo}
        {owo}
        ngl count >_<
    "#
    ));
    assert_eq!(out, vec!["5"]);
}

// ══════════════════════════════════════════════════════════════════
// 23. HASHMAP OPERATIONS
// ══════════════════════════════════════════════════════════════════

#[test]
pub(crate) fn test_hashmap_creation() {
    let out = run_ok(
        r#"
        jk m ~> {| {{key}}: 42 |} >_<
        ngl m's get {{key}} // >_<
    "#,
    );
    // get returns Option-wrapped value
    assert_eq!(out, vec!["bet(42)"]);
}

#[test]
pub(crate) fn test_hashmap_insert_and_len() {
    let out = run_ok(
        r#"
        jk m ~> {| {{a}}: 1 |} >_<
        m's insert {{b}} / 2 // >_<
        ngl m's len // >_<
    "#,
    );
    assert_eq!(out, vec!["2"]);
}

#[test]
pub(crate) fn test_empty_hashmap() {
    let out = run_ok(
        r#"
        jk m ~> {| |} >_<
        ngl m's len // >_<
    "#,
    );
    assert_eq!(out, vec!["0"]);
}

// ══════════════════════════════════════════════════════════════════
// 24. THRUST (YEET) AND WITHDRAW
// ══════════════════════════════════════════════════════════════════

#[path = "submodules/grammar_coverage_tests_p2.rs"]
mod grammar_coverage_tests_p2;
