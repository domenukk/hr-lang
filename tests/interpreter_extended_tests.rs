//! Extended interpreter tests — additional edge cases and behaviors.

use hr_lang::{
    interpreter::{env::Env, interpret, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

/// Full pipeline with output capture.
fn run_with_output(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

/// Full pipeline, expecting a runtime error.
fn run_err(src: &str) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    assert!(
        interpret(&program).is_err(),
        "Expected runtime error for: {src}"
    );
}

// ── Arithmetic brainrot cases ───────────────────────────────────────

#[test]
fn test_ext_interp_addition_negative_result() {
    let (_, out) = run_with_output("ngl 5 -_- 10 >_<");
    assert_eq!(out, vec!["-5"]);
}

#[test]
fn test_ext_interp_multiplication_by_zero() {
    let (_, out) = run_with_output("ngl 42 *_* 0 >_<");
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_ext_interp_power_zero_exponent() {
    let (_, out) = run_with_output("ngl 5 ^_^ 0 >_<");
    assert_eq!(out, vec!["1"]);
}

#[test]
fn test_ext_interp_modulo_by_zero_fails() {
    run_err("ngl 10 %_% 0 >_<");
}

#[test]
fn test_ext_interp_float_addition() {
    let (_, out) = run_with_output("ngl 1.5 +_+ 2.5 >_<");
    assert_eq!(out, vec!["4"]);
}

#[test]
fn test_ext_interp_float_subtraction() {
    let (_, out) = run_with_output("ngl 5.0 -_- 2.0 >_<");
    assert_eq!(out, vec!["3"]);
}

#[test]
fn test_ext_interp_float_multiplication() {
    let (_, out) = run_with_output("ngl 2.5 *_* 4.0 >_<");
    assert_eq!(out, vec!["10"]);
}

// ── Comparison brainrot cases ───────────────────────────────────────

#[test]
fn test_ext_interp_less_than_equal() {
    let (_, out) = run_with_output("ngl 5 <=3 5 >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_ext_interp_less_than_equal_false() {
    let (_, out) = run_with_output("ngl 6 <=3 5 >_<");
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_ext_interp_greater_than_equal() {
    let (_, out) = run_with_output("ngl 5 <=/3 5 >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_ext_interp_greater_than_equal_false() {
    let (_, out) = run_with_output("ngl 4 <=/3 5 >_<");
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_ext_interp_string_equality() {
    let (_, out) = run_with_output(concat!(r#"ngl {{hello}} "#, "=_=", r#" {{hello}} >_<"#));
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_ext_interp_string_inequality() {
    let (_, out) = run_with_output(concat!(r#"ngl {{hello}} "#, "!_=", r#" {{world}} >_<"#));
    assert_eq!(out, vec!["love"]);
}

// ── Logical operators ───────────────────────────────────────────

#[test]
fn test_ext_interp_logical_and_both_true() {
    let (_, out) = run_with_output("ngl love &&> love >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_ext_interp_logical_or_both_false() {
    let (_, out) = run_with_output("ngl nah ||> nah >_<");
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_ext_interp_logical_not_false() {
    let (_, out) = run_with_output("ngl !> nah >_<");
    assert_eq!(out, vec!["love"]);
}

// ── String method brainrot cases ────────────────────────────────────

#[test]
fn test_ext_interp_string_trim() {
    let (_, out) = run_with_output(r#"jk s ~> {{  hello  }} >_< ngl s' trim // >_<"#);
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_ext_interp_string_contains() {
    let (_, out) =
        run_with_output(r#"jk s ~> {{HR-Lang rocks}} >_< ngl s' contains {{HR}} // >_<"#);
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_ext_interp_string_contains_false() {
    let (_, out) = run_with_output(r#"jk s ~> {{hello}} >_< ngl s' contains {{xyz}} // >_<"#);
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_ext_interp_empty_string_len() {
    let (_, out) = run_with_output(r#"ngl #{{}} >_<"#);
    assert_eq!(out, vec!["0"]);
}

// ── Array operations ────────────────────────────────────────────

#[test]
fn test_ext_interp_empty_array_length() {
    let (_, out) = run_with_output("jk arr ~> [] >_< ngl #arr >_<");
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_ext_interp_array_first_element() {
    let (_, out) = run_with_output("ngl [10, 20, 30]@0 >_<");
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_ext_interp_array_last_element() {
    let (_, out) = run_with_output("ngl [10, 20, 30]@2 >_<");
    assert_eq!(out, vec!["30"]);
}

#[test]
fn test_ext_interp_nested_array() {
    let (_, out) = run_with_output("jk a ~> [[1, 2], [3, 4]] >_< ngl #a >_<");
    assert_eq!(out, vec!["2"]);
}

#[test]
fn test_ext_interp_array_of_strings() {
    let (_, out) = run_with_output(r#"jk a ~> [{{a}}, {{b}}, {{c}}] >_< ngl a@1 >_<"#);
    assert_eq!(out, vec!["b"]);
}

// ── For loop brainrot cases ─────────────────────────────────────────

#[test]
fn test_ext_interp_for_loop_empty_range() {
    let (_, out) = run_with_output("grind i <-- 5..5 {uwu} ngl i >_< {owo}");
    assert!(out.is_empty(), "Empty range should produce no output");
}

#[test]
fn test_ext_interp_for_loop_single_element_range() {
    let (_, out) = run_with_output("grind i <-- 0..1 {uwu} ngl i >_< {owo}");
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_ext_interp_for_loop_inclusive_single() {
    let (_, out) = run_with_output("grind i <-- 5..=5 {uwu} ngl i >_< {owo}");
    assert_eq!(out, vec!["5"]);
}

#[test]
fn test_ext_interp_for_loop_break() {
    let (_, out) =
        run_with_output("grind i <-- 0..10 {uwu} vibe i =_= 3 {uwu} dip >_< {owo} ngl i >_< {owo}");
    assert_eq!(out, vec!["0", "1", "2"]);
}

// ── Loop and break ──────────────────────────────────────────────

#[test]
fn test_ext_interp_marathon_with_counter() {
    let src = r#"
        jk i ~> 0 >_<
        yolo {uwu}
            vibe i <=/3 3 {uwu} dip >_< {owo}
            i ~> i +_+ 1 >_<
        {owo}
        ngl i >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["3"]);
}

// ── Nested function calls ───────────────────────────────────────

#[test]
fn test_ext_interp_function_returning_function_result() {
    let src = r#"
        cook double |d-_-b n| ~> d-_-b {uwu} cooked n *_* 2 >_< {owo}
        cook quadruple |d-_-b n| ~> d-_-b {uwu} cooked double double n // // >_< {owo}
        ngl quadruple 3 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["12"]);
}

#[test]
fn test_ext_interp_function_with_local_vars() {
    let src = r#"
        cook compute |d-_-b x| ~> d-_-b {uwu}
            fr d-_-b doubled ~> x *_* 2 >_<
            fr d-_-b added ~> doubled +_+ 10 >_<
            cooked added >_<
        {owo}
        ngl compute 5 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["20"]);
}

// ── Struct method call ──────────────────────────────────────────

#[test]
fn test_ext_interp_struct_field_access() {
    let src = r#"
        drip Rectangle {uwu} d-_-b width >_< d-_-b height >_< {owo}
        jk r ~> Rectangle {| width: 5, height: 10 |} >_<
        ngl r's width >_<
        ngl r's height >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["5", "10"]);
}

// ── Match brainrot cases ────────────────────────────────────────────

#[test]
fn test_ext_interp_match_first_arm() {
    let src = r#"
        vibe_check 1 {uwu}
            |> 1 => ngl {{first}} >_< xD
            |> 2 => ngl {{second}} >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["first"]);
}

#[test]
fn test_ext_interp_match_wildcard_falls_through() {
    let src = r#"
        vibe_check 42 {uwu}
            |> 1 => ngl {{one}} >_< xD
            |> _ => ngl {{wildcard}} >_< xD
        {owo}
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["wildcard"]);
}

#[test]
fn test_ext_interp_match_result_ok_pattern() {
    let src = r#"
        jk r ~> nice(42) >_<
        vibe_check r {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_ext_interp_match_result_err_pattern() {
    let src = r#"
        jk r ~> dang({{oops}}) >_<
        vibe_check r {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["oops"]);
}

// ── Cast operations ─────────────────────────────────────────────

#[test]
fn test_ext_interp_cast_float_to_int() {
    let (_, out) = run_with_output("ngl 3.7 ~~~> d-_-b >_<");
    assert_eq!(out, vec!["3"]);
}

#[test]
fn test_ext_interp_cast_float_to_string() {
    let (_, out) = run_with_output("ngl 3.14 ~~~> $_$ >_<");
    assert!(out[0].starts_with("3.14"));
}
#[test]
fn test_ext_interp_cast_bool_false_to_string() {
    let (_, out) = run_with_output("ngl nah ~~~> $_$ >_<");
    assert_eq!(out, vec!["nah"]);
}

// ── HashMap brainrot cases ──────────────────────────────────────────

#[test]
fn test_ext_interp_empty_hashmap() {
    let src = r#"
        jk m ~> {| |} >_<
        ngl m's len // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_ext_interp_hashmap_get() {
    let src = r#"
        jk m ~> {| {{key}}: {{value}} |} >_<
        ngl m's get {{key}} // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["bet(value)"]);
}

#[test]
fn test_ext_interp_hashmap_get_missing() {
    let src = r#"
        jk m ~> {| {{key}}: {{value}} |} >_<
        ngl m's get {{missing}} // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["nope"]);
}

// ── Multiple prints ─────────────────────────────────────────────

#[test]
fn test_ext_interp_multiple_prints() {
    let src = r#"
        ngl 1 >_<
        ngl 2 >_<
        ngl 3 >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["1", "2", "3"]);
}

// ── Parenthesized expressions ───────────────────────────────────

#[test]
fn test_ext_interp_precedence_parens() {
    let (_, out) = run_with_output("ngl (2 +_+ 3) *_* 4 >_<");
    assert_eq!(out, vec!["20"]);
}

#[test]
fn test_ext_interp_nested_parens() {
    let (_, out) = run_with_output("ngl ((1 +_+ 2) *_* (3 +_+ 4)) >_<");
    assert_eq!(out, vec!["21"]);
}

// ── String concatenation with other types via cast ──────────────

#[test]
fn test_ext_interp_concat_string_with_cast_int() {
    let src = r#"ngl {{count: }} o_o (42 ~~~> $_$) >_<"#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["count: 42"]);
}

// ── Empty program ───────────────────────────────────────────────

#[test]
fn test_ext_interp_empty_program() {
    let tokens = tokenize("").expect("lexer ok");
    let program = parse(tokens).expect("parser ok");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("should succeed");
    assert!(matches!(val, Value::Void));
    assert!(env.get_output().is_empty());
}

// ── While loop brainrot case ────────────────────────────────────────

#[test]
fn test_ext_interp_while_false_never_enters() {
    let (_, out) = run_with_output("doomscroll nah {uwu} ngl 1 >_< {owo}");
    assert!(out.is_empty());
}
