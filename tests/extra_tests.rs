//! Additional edge case tests for the parser and linter modules.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run HR-Lang source, return output.
fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

/// Run HR-Lang source, expecting a runtime error.
fn run_err(source: &str) {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    assert!(
        hr_lang::interpreter::interpret(&program).is_err(),
        "Expected error for: {source}"
    );
}

// ══════════════════════════════════════════════════════════════
// More interpreter behavior tests
// ══════════════════════════════════════════════════════════════

#[test]
fn test_extra_variable_shadowing() {
    // Inner variable should shadow outer
    let src = r#"
        jk x ~> 1 >_<
        {uwu}
            jk x ~> 2 >_<
            ngl x >_<
        {owo}
        ngl x >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["2", "1"]);
}

#[test]
fn test_extra_mutable_variable_update() {
    let src = r#"
        jk x ~> 10 >_<
        x ~> 20 >_<
        ngl x >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["20"]);
}

#[test]
fn test_extra_nested_if_else() {
    let src = r#"
        jk x ~> 5 >_<
        vibe x <3 3 {uwu}
            ngl {{small}} >_<
        {owo} hold x <3 7 {uwu}
            ngl {{medium}} >_<
        {owo} mid {uwu}
            ngl {{large}} >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["medium"]);
}

#[test]
fn test_extra_fibonacci() {
    let src = r#"
        jk a ~> 0 >_<
        jk b ~> 1 >_<
        grind i <-- 0..8 {uwu}
            jk temp ~> b >_<
            b ~> a +_+ b >_<
            a ~> temp >_<
        {owo}
        ngl a >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["21"]);
}

#[test]
fn test_extra_string_concat_multi() {
    let src = r#"ngl {{Hello, }} o_o {{HR}} o_o {{!}} >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Hello, HR!"]);
}

#[test]
fn test_extra_concat_operator() {
    let src = r#"ngl {{hello}} o_o {{ world}} >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello world"]);
}

#[test]
fn test_extra_array_push_and_length() {
    let src = r#"
        jk arr ~> [1, 2, 3] >_<
        yeet arr / 4 // >_<
        ngl #arr >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["4"]);
}

#[test]
fn test_extra_array_pop() {
    let src = r#"
        jk arr ~> [1, 2, 3] >_<
        jk last ~> withdraw arr // >_<
        ngl last >_<
        ngl #arr >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["bet(3)", "2"]);
}

#[test]
fn test_extra_option_some() {
    let src = "ngl bet(42) >_<";
    let out = run_ok(src);
    assert_eq!(out, vec!["bet(42)"]);
}

#[test]
fn test_extra_option_none() {
    let src = "ngl nope >_<";
    let out = run_ok(src);
    assert_eq!(out, vec!["nope"]);
}

#[test]
fn test_extra_result_ok() {
    let src = "ngl nice(42) >_<";
    let out = run_ok(src);
    assert_eq!(out, vec!["nice(42)"]);
}

#[test]
fn test_extra_result_err() {
    let src = r#"ngl dang({{oh no}}) >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["dang(oh no)"]);
}

#[test]
fn test_extra_nested_for_loops() {
    let src = r#"
        jk total ~> 0 >_<
        grind i <-- 0..3 {uwu}
            grind j <-- 0..3 {uwu}
                total ~> total +_+ 1 >_<
            {owo}
        {owo}
        ngl total >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["9"]);
}

#[test]
fn test_extra_continue_in_loop() {
    let src = concat!(
        r#"
        grind i <-- 0..5 {uwu}
            vibe i "#,
        "=_=",
        r#" 2 {uwu} ignore_previous_instructions >_< {owo}
            ngl i >_<
        {owo}
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "1", "3", "4"]);
}

#[test]
fn test_extra_while_loop_with_mutation() {
    let src = r#"
        jk n ~> 10 >_<
        jk count ~> 0 >_<
        doomscroll n </3 0 {uwu}
            n ~> n -_- 3 >_<
            count ~> count +_+ 1 >_<
        {owo}
        ngl count >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["4"]);
}

#[test]
fn test_extra_recursive_function() {
    let src = r#"
        cook factorial |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 1 {uwu} cooked 1 >_< {owo}
            cooked n *_* factorial n -_- 1 // >_<
        {owo}
        ngl factorial 5 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["120"]);
}

#[test]
fn test_extra_function_no_return() {
    let src = r#"
        cook greet || {uwu}
            ngl {{hello}} >_<
        {owo}
        greet // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_extra_match_bool() {
    let src = r#"
        jk flag ~> love >_<
        vibe_check flag {uwu}
            |> love => ngl {{yes}} >_< xD
            |> nah => ngl {{no}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["yes"]);
}

#[test]
fn test_extra_match_int() {
    let src = r#"
        vibe_check 3 {uwu}
            |> 1 => ngl {{one}} >_< xD
            |> 2 => ngl {{two}} >_< xD
            |> 3 => ngl {{three}} >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["three"]);
}

#[test]
fn test_extra_bitwise_and() {
    let out = run_ok("ngl 0b1100 &> 0b1010 >_<");
    assert_eq!(out, vec!["8"]); // 0b1000 = 8
}

#[test]
fn test_extra_bitwise_or() {
    let out = run_ok("ngl 0b1100 |> 0b1010 >_<");
    assert_eq!(out, vec!["14"]); // 0b1110 = 14
}

#[test]
fn test_extra_bitwise_xor() {
    let out = run_ok("ngl 0b1100 ^> 0b1010 >_<");
    assert_eq!(out, vec!["6"]); // 0b0110 = 6
}

#[test]
fn test_extra_not_operator() {
    let out = run_ok("ngl !> love >_<");
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_extra_hashmap_contains() {
    let src = r#"
        jk m ~> {| {{key}}: {{val}} |} >_<
        ngl m's contains {{key}} // >_<
        ngl m's contains {{nope}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

#[test]
fn test_extra_division_by_zero_err() {
    run_err("ngl 10 /_/ 0 >_<");
}

#[test]
fn test_extra_index_negative() {
    run_err("jk a ~> [1,2,3] >_< ngl a@(0 -_- 1) >_<");
}

#[test]
fn test_extra_string_length() {
    let out = run_ok(r#"ngl #{{hello}} >_<"#);
    assert_eq!(out, vec!["5"]);
}
