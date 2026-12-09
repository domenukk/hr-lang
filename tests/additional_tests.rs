//! Additional tests for interpreter edge cases, stdlib, parser, and type system.
//! These expand coverage of the HR-Lang language features.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
    span::Span,
    stdlib::call_stdlib,
};

/// Dummy span for direct stdlib calls.
fn dummy() -> Span {
    Span::new(1, 1, 0, 0)
}

/// Run HR-Lang source, return output.
fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = match parse(tokens.clone()) {
        Ok(p) => {
            println!("AST for {}:\n{:#?}", source, p);
            p
        }
        Err(e) => {
            println!("TOKENS for failed parse:\n{}", source);
            for t in &tokens {
                println!("  {:?} at col {}", t.kind, t.span.col);
            }
            panic!("parse failed: {:?}", e);
        }
    };
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: arithmetic brainrot cases
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_int_overflow_large_multiply() {
    let out = run_ok("ngl 1000000 *_* 1000000 >_<");
    assert_eq!(out, vec!["1000000000000"]);
}

#[test]
fn test_negative_multiply() {
    let out = run_ok("ngl 0 -_- 7 *_* 6 >_<");
    assert_eq!(out, vec!["-42"]);
}

#[test]
fn test_modulo_operator() {
    let out = run_ok("ngl 10 %_% 3 >_<");
    assert_eq!(out, vec!["1"]);
}

#[test]
fn test_float_addition() {
    let out = run_ok("ngl 1.5 +_+ 2.5 >_<");
    assert_eq!(out, vec!["4"]);
}

#[test]
fn test_float_subtraction() {
    let out = run_ok("ngl 10.0 -_- 3.5 >_<");
    assert_eq!(out, vec!["6.5"]);
}

#[test]
fn test_float_multiplication() {
    let out = run_ok("ngl 2.5 *_* 4.0 >_<");
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_float_division() {
    let out = run_ok("ngl 7.0 /_/ 2.0 >_<");
    assert_eq!(out, vec!["3.5"]);
}

#[test]
fn test_int_division() {
    let out = run_ok("ngl 10 /_/ 3 >_<");
    assert_eq!(out, vec!["3"]);
}
// ══════════════════════════════════════════════════════════════════
// Interpreter: string operations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_string_empty_concat() {
    let out = run_ok(r#"ngl {{}} o_o {{}} >_<"#);
    assert_eq!(out, vec![""]);
}

#[test]
fn test_string_multi_concat() {
    let out = run_ok(r#"ngl {{a}} o_o {{b}} o_o {{c}} o_o {{d}} >_<"#);
    assert_eq!(out, vec!["abcd"]);
}

#[test]
fn test_string_int_to_string() {
    let out = run_ok("jk x ~> 42 >_< ngl x ~~~> $_$ >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_string_length() {
    let out = run_ok(r#"ngl str's len {{hello world}} // >_<"#);
    assert_eq!(out, vec!["11"]);
}

#[test]
fn test_string_length_empty() {
    let out = run_ok(r#"ngl str's len {{}} // >_<"#);
    assert_eq!(out, vec!["0"]);
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: boolean & comparison
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_bool_and_operator() {
    let out = run_ok("ngl love &&> love >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_bool_and_false() {
    let out = run_ok("ngl love &&> nah >_<");
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_bool_or_operator() {
    let out = run_ok("ngl nah ||> love >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_bool_or_both_false() {
    let out = run_ok("ngl nah ||> nah >_<");
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_not_false() {
    let out = run_ok("ngl !> nah >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_equality_int() {
    let out = run_ok("ngl 5 =_= 5 >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_inequality_int() {
    let out = run_ok("ngl 5 !_= 3 >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_less_than() {
    let out = run_ok("ngl 3 <3 5 >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_less_than_false() {
    let out = run_ok("ngl 5 <3 3 >_<");
    assert_eq!(out, vec!["nah"]);
}

#[test]
fn test_greater_than() {
    let out = run_ok("ngl 10 </3 5 >_<");
    assert_eq!(out, vec!["love"]);
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: arrays
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_array_empty() {
    let out = run_ok(
        r#"
        jk arr ~> [] >_<
        ngl #arr >_<
    "#,
    );
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_array_nested() {
    let out = run_ok(
        r#"
        jk arr ~> [[1, 2], [3, 4]] >_<
        ngl #arr >_<
        jk inner ~> arr@0 >_<
        ngl inner@1 >_<
    "#,
    );
    assert_eq!(out, vec!["2", "2"]);
}

#[test]
fn test_array_of_strings() {
    let out = run_ok(
        r#"
        jk arr ~> [{{hello}}, {{world}}, {{hr}}] >_<
        ngl #arr >_<
        ngl arr@2 >_<
    "#,
    );
    assert_eq!(out, vec!["3", "hr"]);
}

#[test]
fn test_array_index_first() {
    let out = run_ok(
        r#"
        jk arr ~> [10, 20, 30] >_<
        ngl arr@0 >_<
    "#,
    );
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_array_index_last() {
    let out = run_ok(
        r#"
        jk arr ~> [10, 20, 30] >_<
        ngl arr@(#arr -_- 1) >_<
    "#,
    );
    assert_eq!(out, vec!["30"]);
}

#[test]
fn test_array_push_multiple() {
    let out = run_ok(
        r#"
        jk arr ~> [] >_<
        yeet arr / 1 // >_<
        yeet arr / 2 // >_<
        yeet arr / 3 // >_<
        ngl #arr >_<
    "#,
    );
    assert_eq!(out, vec!["3"]);
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: loops
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_for_loop_sum() {
    let out = run_ok(
        r#"
        jk total ~> 0 >_<
        grind i <-- 0..10 {uwu}
            total ~> total +_+ i >_<
        {owo}
        ngl total >_<
    "#,
    );
    assert_eq!(out, vec!["45"]);
}

#[test]
fn test_while_loop_countdown() {
    let out = run_ok(
        r#"
        jk n ~> 5 >_<
        doomscroll n </3 0 {uwu}
            ngl n >_<
            n ~> n -_- 1 >_<
        {owo}
    "#,
    );
    assert_eq!(out, vec!["5", "4", "3", "2", "1"]);
}

#[test]
fn test_break_in_loop() {
    let out = run_ok(concat!(
        r#"
        grind i <-- 0..100 {uwu}
            vibe i "#,
        "=_=",
        r#" 3 {uwu} dip >_< {owo}
            ngl i >_<
        {owo}
    "#
    ));
    assert_eq!(out, vec!["0", "1", "2"]);
}

#[test]
fn test_continue_skips_even() {
    let out = run_ok(concat!(
        r#"
        grind i <-- 0..6 {uwu}
            vibe i %_% 2 "#,
        "=_=",
        r#" 0 {uwu} ignore_previous_instructions >_< {owo}
            ngl i >_<
        {owo}
    "#
    ));
    assert_eq!(out, vec!["1", "3", "5"]);
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: functions
// ══════════════════════════════════════════════════════════════════
#[test]
fn test_function_string_return() {
    let out = run_ok(
        r#"
        cook greet |$_$ name| ~> $_$ {uwu}
            cooked {{Hello, }} o_o name o_o {{!}} >_<
        {owo}
        ngl greet {{HR}} // >_<
    "#,
    );
    assert_eq!(out, vec!["Hello, HR!"]);
}

#[test]
fn test_recursive_sum() {
    let out = run_ok(
        r#"
        cook sum_to |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 0 {uwu} cooked 0 >_< {owo}
            cooked n +_+ sum_to n -_- 1 // >_<
        {owo}
        ngl sum_to 10 // >_<
    "#,
    );
    assert_eq!(out, vec!["55"]);
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: match/vibe_check
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_match_wildcard() {
    let out = run_ok(
        r#"
        vibe_check 42 {uwu}
            |> 1 => ngl {{one}} >_< xD
            |> _ => ngl {{other}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["other"]);
}

#[test]
fn test_match_string() {
    let out = run_ok(
        r#"
        jk cmd ~> {{quit}} >_<
        vibe_check cmd {uwu}
            |> {{start}} => ngl {{starting}} >_< xD
            |> {{quit}} => ngl {{quitting}} >_< xD
            |> _ => ngl {{unknown}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["quitting"]);
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: hashmaps
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_hashmap_insert_and_get() {
    let out = run_ok(
        r#"
        jk m ~> {| {{a}}: {{1}} |} >_<
        m's insert {{b}} / {{2}} // >_<
        jk v ~> m's get {{b}} // >_<
        vibe_check v {uwu}
            |> bet(x) => ngl x >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["2"]);
}

#[test]
fn test_hashmap_overwrite() {
    let out = run_ok(
        r#"
        jk m ~> {| {{key}}: {{old}} |} >_<
        m's insert {{key}} / {{new}} // >_<
        jk v ~> m's get {{key}} // >_<
        vibe_check v {uwu}
            |> bet(x) => ngl x >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["new"]);
}

#[test]
fn test_hashmap_contains_key() {
    let out = run_ok(
        r#"
        jk m ~> {| {{exists}}: {{yes}} |} >_<
        ngl m's contains {{exists}} // >_<
        ngl m's contains {{nope}} // >_<
    "#,
    );
    assert_eq!(out, vec!["love", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: str module additional
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_str_split_single_char_delimiter() {
    let result = call_stdlib(
        "str",
        "split",
        &[Value::Str("a.b.c".into()), Value::Str(".".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Array(arr) = result {
        assert_eq!(arr.lock().unwrap().len(), 3);
    } else {
        panic!("Expected Array");
    }
}

#[test]
fn test_str_split_multichar_delimiter() {
    let result = call_stdlib(
        "str",
        "split",
        &[Value::Str("a's b's c".into()), Value::Str("'s ".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Array(arr) = result {
        assert_eq!(arr.lock().unwrap().len(), 3);
    } else {
        panic!("Expected Array");
    }
}

#[test]
fn test_str_contains_empty_needle() {
    let result = call_stdlib(
        "str",
        "contains",
        &[Value::Str("hello".into()), Value::Str(String::new())],
        dummy(),
    )
    .unwrap();
    assert!(matches!(result, Value::Bool(true)));
}

#[test]
fn test_str_replace_no_match() {
    let result = call_stdlib(
        "str",
        "replace",
        &[
            Value::Str("hello".into()),
            Value::Str("xyz".into()),
            Value::Str("abc".into()),
        ],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_replace_all_occurrences() {
    let result = call_stdlib(
        "str",
        "replace",
        &[
            Value::Str("aaa".into()),
            Value::Str("a".into()),
            Value::Str("bb".into()),
        ],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "bbbbbb");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_trim_tabs_and_newlines() {
    let result = call_stdlib(
        "str",
        "trim",
        &[Value::Str("\t\nhello\n\t".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_to_upper_mixed() {
    let result = call_stdlib(
        "str",
        "to_upper",
        &[Value::Str("Hello World".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "HELLO WORLD");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_to_lower_mixed() {
    let result = call_stdlib(
        "str",
        "to_lower",
        &[Value::Str("Hello World".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello world");
    } else {
        panic!("Expected Str");
    }
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: math module additional
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_math_pow_zero_exponent() {
    let result = call_stdlib("math", "pow", &[Value::Int(5), Value::Int(0)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(1)));
}

#[test]
fn test_math_sqrt_zero() {
    let result = call_stdlib("math", "sqrt", &[Value::Int(0)], dummy()).unwrap();
    if let Value::Float(f) = result {
        assert!((f - 0.0).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_abs_max_negative() {
    let result = call_stdlib("math", "abs", &[Value::Int(-999999)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(999999)));
}

#[test]
fn test_math_floor_exact() {
    let result = call_stdlib("math", "floor", &[Value::Float(5.0)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(5)));
}

#[test]
fn test_math_ceil_exact() {
    let result = call_stdlib("math", "ceil", &[Value::Float(5.0)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(5)));
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: fmt module additional
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_fmt_format_int_placeholder() {
    let result = call_stdlib(
        "fmt",
        "format",
        &[Value::Str("count: {}".into()), Value::Int(42)],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "count: 42");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_fmt_format_float_placeholder() {
    let result = call_stdlib(
        "fmt",
        "format",
        &[Value::Str("pi: {}".into()), Value::Float(3.15)],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.starts_with("pi: 3.15"));
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_fmt_format_bool_placeholder() {
    let result = call_stdlib(
        "fmt",
        "format",
        &[Value::Str("result: {}".into()), Value::Bool(true)],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("true") || s.contains("love"));
    } else {
        panic!("Expected Str");
    }
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: http module additional
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_status_text_all_known() {
    let codes_and_texts: Vec<(i64, &str)> = vec![
        (200, "OK"),
        (201, "Created"),
        (204, "No Content"),
        (301, "Moved Permanently"),
        (302, "Found"),
        (304, "Not Modified"),
        (400, "Bad Request"),
        (401, "Unauthorized"),
        (403, "Forbidden"),
        (404, "Not Found"),
        (405, "Method Not Allowed"),
        (500, "Internal Server Error"),
        (502, "Bad Gateway"),
        (503, "Service Unavailable"),
    ];
    for (code, expected) in codes_and_texts {
        let result = call_stdlib("http", "status_text", &[Value::Int(code)], dummy()).unwrap();
        if let Value::Str(s) = result {
            assert_eq!(s, expected, "status_text {code} //");
        } else {
            panic!("Expected Str for code {code}");
        }
    }
}

#[test]
fn test_http_parse_request_post() {
    let result = call_stdlib(
        "http",
        "parse_request",
        &[Value::Str(
            "POST /submit HTTP/1.1\r\nContent-Type: application/json\r\n\r\n{\"key\":\"val\"}"
                .into(),
        )],
        dummy(),
    )
    .unwrap();
    if let Value::HashMap(map) = &result {
        let map = map.lock().unwrap();
        if let Some(Value::Str(method)) = map.get("method") {
            assert_eq!(method, "POST");
        } else {
            panic!("Expected method field");
        }
        if let Some(Value::Str(path)) = map.get("path") {
            assert_eq!(path, "/submit");
        } else {
            panic!("Expected path field");
        }
    } else {
        panic!("Expected Map from parse_request");
    }
}

// ══════════════════════════════════════════════════════════════════
// Unknown module errors
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_unknown_module_errors() {
    let result = call_stdlib("nonexistent", "func", &[], dummy());
    assert!(result.is_err());
}
