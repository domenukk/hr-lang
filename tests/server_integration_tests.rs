//! Server integration tests and additional HR-Lang edge case tests.
//! These tests exercise more complex scenarios and cover features
//! not tested elsewhere.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
    span::Span,
    stdlib::call_stdlib,
};

/// Dummy span for stdlib calls.
fn dummy() -> Span {
    Span::new(1, 1, 0, 0)
}

/// Run HR-Lang source, return output.
fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

/// Run source expecting error.
fn run_err(source: &str) {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    assert!(
        hr_lang::interpreter::interpret(&program).is_err(),
        "Expected error for: {source}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: complex scenarios
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_closure_captures_variable() {
    let out = run_ok(
        r#"
        jk x ~> 10 >_<
        cook add_x |d-_-b n| ~> d-_-b {uwu}
            cooked n +_+ x >_<
        {owo}
        ngl add_x 5 // >_<
    "#,
    );
    assert_eq!(out, vec!["15"]);
}

#[test]
fn test_nested_function_calls() {
    let out = run_ok(
        r#"
        cook double |d-_-b n| ~> d-_-b {uwu}
            cooked n *_* 2 >_<
        {owo}
        cook add_one |d-_-b n| ~> d-_-b {uwu}
            cooked n +_+ 1 >_<
        {owo}
        ngl double add_one 4 // // >_<
    "#,
    );
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_fibonacci_iterative() {
    let out = run_ok(
        r#"
        jk a ~> 0 >_<
        jk b ~> 1 >_<
        grind i <-- 0..10 {uwu}
            jk tmp ~> b >_<
            b ~> a +_+ b >_<
            a ~> tmp >_<
        {owo}
        ngl a >_<
    "#,
    );
    assert_eq!(out, vec!["55"]);
}

#[test]
fn test_power_function() {
    let out = run_ok(
        r#"
        cook power |d-_-b base, d-_-b exp| ~> d-_-b {uwu}
            jk result ~> 1 >_<
            grind i <-- 0..exp {uwu}
                result ~> result *_* base >_<
            {owo}
            cooked result >_<
        {owo}
        ngl power 2 / 8 // >_<
    "#,
    );
    assert_eq!(out, vec!["256"]);
}

#[test]
fn test_gcd_recursive() {
    let out = run_ok(concat!(
        r#"
        cook gcd |d-_-b a, d-_-b b| ~> d-_-b {uwu}
            vibe b "#,
        "=_=",
        r#" 0 {uwu} cooked a >_< {owo}
            cooked gcd b / a %_% b // >_<
        {owo}
        ngl gcd 48 / 18 // >_<
    "#
    ));
    assert_eq!(out, vec!["6"]);
}

#[test]
fn test_max_of_array() {
    let out = run_ok(
        r#"
        jk arr ~> [3, 7, 2, 9, 4, 1] >_<
        jk mx ~> arr@0 >_<
        grind i <-- 1..#arr {uwu}
            vibe arr@i </3 mx {uwu}
                mx ~> arr@i >_<
            {owo}
        {owo}
        ngl mx >_<
    "#,
    );
    assert_eq!(out, vec!["9"]);
}

#[test]
fn test_sum_of_array() {
    let out = run_ok(
        r#"
        jk arr ~> [10, 20, 30, 40, 50] >_<
        jk total ~> 0 >_<
        grind i <-- 0..#arr {uwu}
            total ~> total +_+ arr@i >_<
        {owo}
        ngl total >_<
    "#,
    );
    assert_eq!(out, vec!["150"]);
}

#[test]
fn test_string_reverse() {
    let out = run_ok(
        r#"
        jk arr ~> [5, 4, 3, 2, 1] >_<
        jk reversed ~> [] >_<
        grind i <-- 0..#arr {uwu}
            yeet reversed / arr@(#arr -_- 1 -_- i) // >_<
        {owo}
        ngl reversed@0 >_<
        ngl reversed@4 >_<
    "#,
    );
    assert_eq!(out, vec!["1", "5"]);
}

#[test]
fn test_nested_if_chain() {
    let out = run_ok(concat!(
        r#"
        cook classify |d-_-b n| ~> $_$ {uwu}
            vibe n <3 0 {uwu} cooked {{negative}} >_< {owo}
            vibe n "#,
        "=_=",
        r#" 0 {uwu} cooked {{zero}} >_< {owo}
            vibe n <3 10 {uwu} cooked {{small}} >_< {owo}
            vibe n <3 100 {uwu} cooked {{medium}} >_< {owo}
            cooked {{large}} >_<
        {owo}
        ngl classify 0 -_- 5 // >_<
        ngl classify 0 // >_<
        ngl classify 5 // >_<
        ngl classify 50 // >_<
        ngl classify 200 // >_<
    "#
    ));
    assert_eq!(out, vec!["negative", "zero", "small", "medium", "large"]);
}

#[test]
fn test_option_unwrap_or() {
    let out = run_ok(
        r#"
        jk val ~> bet(42) >_<
        jk none_val ~> nope >_<
        vibe_check val {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{default}} >_< xD
        {owo}
        vibe_check none_val {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{default}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["42", "default"]);
}

#[test]
fn test_result_pattern_matching() {
    let out = run_ok(
        r#"
        jk ok_val ~> nice(100) >_<
        jk err_val ~> dang({{fail}}) >_<
        vibe_check ok_val {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
        vibe_check err_val {uwu}
            |> nice(v) => ngl v >_< xD
            |> dang(e) => ngl e >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["100", "fail"]);
}

#[test]
fn test_multiple_returns_in_function() {
    let out = run_ok(
        r#"
        cook abs_val |d-_-b n| ~> d-_-b {uwu}
            vibe n <3 0 {uwu}
                cooked 0 -_- n >_<
            {owo}
            cooked n >_<
        {owo}
        ngl abs_val 5 // >_<
        ngl abs_val 0 -_- 3 // >_<
        ngl abs_val 0 // >_<
    "#,
    );
    assert_eq!(out, vec!["5", "3", "0"]);
}

#[test]
fn test_null_value() {
    let out = run_ok(
        r#"
        jk v ~> nope >_<
        vibe_check v {uwu}
            |> bet(x) => ngl x >_< xD
            |> nope => ngl {{nothing}} >_< xD
        {owo}
    "#,
    );
    assert_eq!(out, vec!["nothing"]);
}

#[test]
fn test_empty_string_operations() {
    let out = run_ok(
        r#"
        jk s ~> {{}} >_<
        ngl str's len s // >_<
        ngl str's trim s // >_<
        ngl str's to_upper s // >_<
    "#,
    );
    assert_eq!(out, vec!["0", "", ""]);
}

#[test]
fn test_integer_comparison_chain() {
    let out = run_ok(
        r#"
        jk a ~> 5 >_<
        jk b ~> 10 >_<
        jk c ~> 15 >_<
        ngl a <3 b >_<
        ngl b <3 c >_<
        ngl a <3 c >_<
    "#,
    );
    assert_eq!(out, vec!["love", "love", "love"]);
}

#[test]
fn test_string_equality() {
    let out = run_ok(concat!(
        r#"
        ngl {{hello}} "#,
        "=_=",
        r#" {{hello}} >_<
        ngl {{hello}} "#,
        "=_=",
        r#" {{world}} >_<
        ngl {{hello}} "#,
        "!_=",
        r#" {{world}} >_<
    "#
    ));
    assert_eq!(out, vec!["love", "nah", "love"]);
}

#[test]
fn test_complex_expression() {
    let out = run_ok(
        r#"
        jk result ~> (2 +_+ 3) *_* (4 +_+ 1) >_<
        ngl result >_<
    "#,
    );
    assert_eq!(out, vec!["25"]);
}

#[test]
fn test_multiline_string_concat() {
    let out = run_ok(
        r#"
        jk line1 ~> {{Hello}} >_<
        jk line2 ~> {{World}} >_<
        jk combined ~> line1 o_o {{ }} o_o line2 >_<
        ngl combined >_<
    "#,
    );
    assert_eq!(out, vec!["Hello World"]);
}

#[test]
fn test_array_of_results() {
    let out = run_ok(
        r#"
        jk results ~> [nice(1), dang({{err}}), nice(3)] >_<
        ngl #results >_<
    "#,
    );
    assert_eq!(out, vec!["3"]);
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: more HTTP tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_status_text_201() {
    let result = call_stdlib("http", "status_text", &[Value::Int(201)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "Created");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_status_text_204() {
    let result = call_stdlib("http", "status_text", &[Value::Int(204)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "No Content");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_status_text_302() {
    let result = call_stdlib("http", "status_text", &[Value::Int(302)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "Found");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_status_text_304() {
    let result = call_stdlib("http", "status_text", &[Value::Int(304)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "Not Modified");
    } else {
        panic!("Expected Str");
    }
}
#[test]
fn test_http_status_text_502() {
    let result = call_stdlib("http", "status_text", &[Value::Int(502)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "Bad Gateway");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_status_text_503() {
    let result = call_stdlib("http", "status_text", &[Value::Int(503)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "Service Unavailable");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_format_response_json() {
    let result = call_stdlib(
        "http",
        "format_response",
        &[
            Value::Int(200),
            Value::Str("application/json".into()),
            Value::Str("{\"ok\":true}".into()),
        ],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("200 OK"));
        assert!(s.contains("application/json"));
        assert!(s.contains("{\"ok\":true}"));
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_format_response_500() {
    let result = call_stdlib(
        "http",
        "format_response",
        &[
            Value::Int(500),
            Value::Str("text/plain".into()),
            Value::Str("error".into()),
        ],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("500 Internal Server Error"));
    } else {
        panic!("Expected Str");
    }
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: math brainrot cases
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_math_min_equal() {
    let result = call_stdlib("math", "min", &[Value::Int(5), Value::Int(5)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(5)));
}

#[test]
fn test_math_max_equal() {
    let result = call_stdlib("math", "max", &[Value::Int(5), Value::Int(5)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(5)));
}

#[test]
fn test_math_min_negative() {
    let result = call_stdlib("math", "min", &[Value::Int(-10), Value::Int(-5)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(-10)));
}

#[test]
fn test_math_max_negative() {
    let result = call_stdlib("math", "max", &[Value::Int(-10), Value::Int(-5)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(-5)));
}

#[test]
fn test_math_pow_one_exponent() {
    let result = call_stdlib("math", "pow", &[Value::Int(42), Value::Int(1)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(42)));
}

#[test]
fn test_math_sqrt_large() {
    let result = call_stdlib("math", "sqrt", &[Value::Int(10000)], dummy()).unwrap();
    if let Value::Float(f) = result {
        assert!((f - 100.0).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: str brainrot cases
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_str_len_unicode() {
    let result = call_stdlib("str", "len", &[Value::Str("héllo".into())], dummy()).unwrap();
    if let Value::Int(n) = result {
        assert!(n >= 5, "Unicode string should have length >= 5: {n}");
    } else {
        panic!("Expected Int");
    }
}

#[test]
fn test_str_contains_self() {
    let result = call_stdlib(
        "str",
        "contains",
        &[Value::Str("hello".into()), Value::Str("hello".into())],
        dummy(),
    )
    .unwrap();
    assert!(matches!(result, Value::Bool(true)));
}

#[test]
fn test_str_replace_empty_to_something() {
    let result = call_stdlib(
        "str",
        "replace",
        &[
            Value::Str("abc".into()),
            Value::Str("b".into()),
            Value::Str("".into()),
        ],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "ac");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_split_empty_string() {
    let result = call_stdlib(
        "str",
        "split",
        &[Value::Str(String::new()), Value::Str(",".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Array(arr) = result {
        assert_eq!(arr.lock().unwrap().len(), 1);
    } else {
        panic!("Expected Array");
    }
}

#[test]
fn test_str_to_upper_numbers_unchanged() {
    let result = call_stdlib("str", "to_upper", &[Value::Str("abc123".into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "ABC123");
    } else {
        panic!("Expected Str");
    }
}

// ══════════════════════════════════════════════════════════════════
// Stdlib: io MIME brainrot cases
// ══════════════════════════════════════════════════════════════════
#[test]
fn test_io_mime_type_xml() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("data.xml".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "application/xml");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_mime_type_csv() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("data.csv".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "text/csv");
    } else {
        panic!("Expected Str");
    }
}

// ══════════════════════════════════════════════════════════════════
// Interpreter: error cases
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_error_undefined_variable() {
    run_err("ngl undefined_var_xyz >_<");
}

#[test]
fn test_error_index_out_of_bounds() {
    run_err(
        r#"
        jk arr ~> [1, 2, 3] >_<
        ngl arr@10 >_<
    "#,
    );
}
// ══════════════════════════════════════════════════════════════════
// Interpreter: more HR-lang-specific features
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_constant_declaration() {
    let out = run_ok(
        r#"
        og d-_-b MAX_SIZE ~> 1024 >_<
        ngl MAX_SIZE >_<
    "#,
    );
    assert_eq!(out, vec!["1024"]);
}

#[test]
fn test_constant_string() {
    let out = run_ok(
        r#"
        og $_$ GREETING ~> {{Hello}} >_<
        ngl GREETING >_<
    "#,
    );
    assert_eq!(out, vec!["Hello"]);
}

#[test]
fn test_multiple_spit_statements() {
    let out = run_ok(
        r#"
        ngl {{one}} >_<
        ngl {{two}} >_<
        ngl {{three}} >_<
    "#,
    );
    assert_eq!(out, vec!["one", "two", "three"]);
}

#[test]
fn test_nested_blocks() {
    let out = run_ok(
        r#"
        jk x ~> 1 >_<
        {uwu}
            jk y ~> 2 >_<
            {uwu}
                jk z ~> 3 >_<
                ngl x +_+ y +_+ z >_<
            {owo}
        {owo}
    "#,
    );
    assert_eq!(out, vec!["6"]);
}

#[test]
fn test_fmt_format_via_interpreter() {
    let out = run_ok(
        r#"
        jk name ~> {{HR}} >_<
        jk msg ~> fmt's format {{Hello, {}!}} / name // >_<
        ngl msg >_<
    "#,
    );
    assert_eq!(out, vec!["Hello, HR!"]);
}

#[test]
fn test_cast_int_to_string() {
    let out = run_ok(
        r#"
        jk n ~> 42 >_<
        jk s ~> n ~~~> $_$ >_<
        ngl s >_<
    "#,
    );
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_str_split_via_interpreter() {
    let out = run_ok(
        r#"
        jk parts ~> str's split {{a,b,c}} / {{,}} // >_<
        ngl #parts >_<
        ngl parts@0 >_<
        ngl parts@1 >_<
        ngl parts@2 >_<
    "#,
    );
    assert_eq!(out, vec!["3", "a", "b", "c"]);
}

#[test]
fn test_str_contains_via_interpreter() {
    let out = run_ok(
        r#"
        ngl str's contains {{hello world}} / {{world}} // >_<
        ngl str's contains {{hello world}} / {{xyz}} // >_<
    "#,
    );
    assert_eq!(out, vec!["love", "nah"]);
}

#[test]
fn test_str_replace_via_interpreter() {
    let out = run_ok(
        r#"
        ngl str's replace {{hello world}} / {{world}} / {{HR}} // >_<
    "#,
    );
    assert_eq!(out, vec!["hello HR"]);
}

#[test]
fn test_math_abs_via_interpreter() {
    let out = run_ok(
        r#"
        ngl math's abs 0 -_- 42 // >_<
        ngl math's abs 42 // >_<
    "#,
    );
    assert_eq!(out, vec!["42", "42"]);
}
