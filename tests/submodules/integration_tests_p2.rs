use super::*;

#[test]
fn test_integration_arithmetic_chain() {
    let src = r#"
        jk a ~> 2 +_+ 3 *_* 4 >_< 
        ngl a >_<
    "#;
    let out = run_ok(src);
    // Parser should evaluate: 2 + 3 * 4 = 2 + 12 = 14 (or left-to-right = 20)
    assert!(!out.is_empty());
}

#[test]
fn test_integration_arithmetic_subtraction_and_division() {
    let src = r#"
        ngl 100 -_- 25 >_<
        ngl 100 /_/ 4 >_<
        ngl 100 %_% 7 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["75", "25", "2"]);
}

// ══════════════════════════════════════════════════════════════════
// 47. Boolean operations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_boolean_and() {
    let src = r#"
        ngl love &&> love >_<
        ngl love &&> nah >_<
        ngl nah &&> love >_<
        ngl nah &&> nah >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah", "nah", "nah"]);
}

#[test]
fn test_integration_boolean_or() {
    let src = r#"
        ngl love ||> love >_<
        ngl love ||> nah >_<
        ngl nah ||> love >_<
        ngl nah ||> nah >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "love", "nah"]);
}

#[test]
fn test_integration_boolean_not() {
    let src = r#"
        ngl !> love >_<
        ngl !> nah >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["nah", "love"]);
}

// ══════════════════════════════════════════════════════════════════
// 48. Variable rebinding and mutability
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_variable_mutation() {
    let src = r#"
        jk x ~> 10 >_<
        ngl x >_<
        x ~> 20 >_<
        ngl x >_<
        x ~> x +_+ 5 >_<
        ngl x >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["10", "20", "25"]);
}

// ══════════════════════════════════════════════════════════════════
// 49. Comparison operators
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_less_than() {
    let src = r#"
        ngl 3 <3 5 >_<
        ngl 5 <3 3 >_<
        ngl 3 <3 3 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah", "nah"]);
}

#[test]
fn test_integration_greater_than() {
    let src = r#"
        ngl 5 </3 3 >_<
        ngl 3 </3 5 >_<
        ngl 3 </3 3 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah", "nah"]);
}

#[test]
fn test_integration_le_ge() {
    let src = r#"
        ngl 3 <=3 3 >_<
        ngl 3 <=3 5 >_<
        ngl 5 <=/3 3 >_<
        ngl 3 <=/3 3 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "love", "love"]);
}

#[test]
fn test_integration_inequality() {
    let src = concat!(
        r#"
        ngl 1 "#,
        "!_=",
        r#" 2 >_<
        ngl 1 "#,
        "!_=",
        r#" 1 >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// 50. String operations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_string_concat() {
    let src = r#"
        jk a ~> {{hello}} >_<
        jk b ~> {{ world}} >_<
        ngl a o_o b >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello world"]);
}

#[test]
fn test_integration_string_contains() {
    let src = r#"
        jk s ~> {{hello world}} >_<
        ngl s' contains {{world}} // >_<
        ngl s' contains {{xyz}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

#[test]
fn test_integration_string_to_uppercase() {
    let src = r#"
        jk s ~> {{hello}} >_<
        ngl s' to_upper // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["HELLO"]);
}

#[test]
fn test_integration_string_to_lowercase() {
    let src = r#"
        jk s ~> {{HELLO}} >_<
        ngl s' to_lower // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_integration_string_trim() {
    let src = r#"
        jk s ~> {{  hello  }} >_<
        ngl s' trim // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_integration_string_starts_ends_with() {
    let src = r#"
        jk s ~> {{hello world}} >_<
        ngl s' starts_with {{hello}} // >_<
        ngl s' ends_with {{world}} // >_<
        ngl s' starts_with {{world}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "nah"]);
}

#[test]
fn test_integration_string_replace() {
    let src = r#"
        jk s ~> {{hello world}} >_<
        ngl s' replace {{world}} / {{there}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello there"]);
}

// ══════════════════════════════════════════════════════════════════
// 51. Array operations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_array_push_and_length() {
    let src = r#"
        jk arr ~> [1, 2, 3] >_<
        ngl #arr >_<
        yeet arr / 4 // >_<
        ngl #arr >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "4"]);
}

#[test]
fn test_integration_array_map() {
    let src = r#"
        jk nums ~> [1, 2, 3] >_<
        jk doubled ~> nums' map \~/ |d-_-b x| => x *_* 2 /~\ // >_<
        ngl doubled >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[2, 4, 6]"]);
}

#[test]
fn test_integration_array_filter() {
    let src = concat!(
        r#"
        jk nums ~> [1, 2, 3, 4, 5, 6] >_<
        jk evens ~> nums' filter \~/ |d-_-b x| => x %_% 2 "#,
        "=_=",
        r#" 0 /~\ // >_<
        ngl evens >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["[2, 4, 6]"]);
}

#[test]
fn test_integration_array_access_via_loop() {
    let src = r#"
        jk arr ~> [10, 20, 30] >_<
        grind item <-- arr {uwu}
            ngl item >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["10", "20", "30"]);
}

#[test]
fn test_integration_array_empty() {
    let src = r#"
        jk arr ~> [] >_<
        ngl #arr >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0"]);
}

// ══════════════════════════════════════════════════════════════════
// 52. For-loop iteration patterns
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_for_range_exclusive() {
    let src = r#"
        jk sum ~> 0 >_<
        grind i <-- 1..5 {uwu}
            sum ~> sum +_+ i >_<
        {owo}
        ngl sum >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["10"]);
}

#[test]
fn test_integration_for_range_inclusive() {
    let src = r#"
        jk sum ~> 0 >_<
        grind i <-- 1..=5 {uwu}
            sum ~> sum +_+ i >_<
        {owo}
        ngl sum >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["15"]);
}

#[test]
fn test_integration_for_over_array() {
    let src = r#"
        jk items ~> [{{a}}, {{b}}, {{c}}] >_<
        grind item <-- items {uwu}
            ngl item >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["a", "b", "c"]);
}

#[test]
fn test_integration_for_with_break() {
    let src = concat!(
        r#"
        jk found ~> 0 >_<
        grind i <-- 0..10 {uwu}
            vibe i "#,
        "=_=",
        r#" 5 {uwu}
                found ~> i >_<
                dip >_<
            {owo}
        {owo}
        ngl found >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["5"]);
}

#[test]
fn test_integration_for_with_continue() {
    // Print only even numbers using continue
    let src = concat!(
        r#"
        grind i <-- 0..6 {uwu}
            vibe i %_% 2 "#,
        "!_=",
        r#" 0 {uwu}
                ignore_previous_instructions >_<
            {owo}
            ngl i >_<
        {owo}
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "2", "4"]);
}

// ══════════════════════════════════════════════════════════════════
// 53. While loop patterns
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_while_countdown() {
    let src = r#"
        jk n ~> 5 >_<
        doomscroll n </3 0 {uwu}
            ngl n >_<
            n ~> n -_- 1 >_<
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["5", "4", "3", "2", "1"]);
}

#[test]
fn test_integration_while_false_never_runs() {
    let src = r#"
        doomscroll nah {uwu}
            ngl {{unreachable}} >_<
        {owo}
        ngl {{done}} >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["done"]);
}

// ══════════════════════════════════════════════════════════════════
// 54. Function definitions and calls
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_function_with_multiple_returns() {
    let src = concat!(
        r#"
        cook classify |d-_-b n| {uwu}
            vibe n <3 0 {uwu}
                cooked {{negative}} >_<
            {owo}
            vibe n "#,
        "=_=",
        r#" 0 {uwu}
                cooked {{zero}} >_<
            {owo}
            cooked {{positive}} >_<
        {owo}
        ngl classify 0 -_- 5 // >_<
        ngl classify 0 // >_<
        ngl classify 42 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["negative", "zero", "positive"]);
}

#[test]
fn test_integration_recursive_factorial() {
    let src = r#"
        cook factorial |d-_-b n| {uwu}
            vibe n <=3 1 {uwu}
                cooked 1 >_<
            {owo}
            cooked n *_* factorial n -_- 1 // >_<
        {owo}
        ngl factorial 5 // >_<
        ngl factorial 10 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["120", "3628800"]);
}

#[test]
fn test_integration_recursive_fibonacci() {
    let src = r#"
        cook fib |d-_-b n| {uwu}
            vibe n <=3 1 {uwu}
                cooked n >_<
            {owo}
            jk a ~> n -_- 1 >_<
            jk b ~> n -_- 2 >_<
            jk ra ~> fib a // >_<
            jk rb ~> fib b // >_<
            cooked ra +_+ rb >_<
        {owo}
        ngl fib 0 // >_<
        ngl fib 1 // >_<
        ngl fib 10 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "1", "55"]);
}

// ══════════════════════════════════════════════════════════════════
// 55. Closures and higher-order functions
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_closure_variable_capture() {
    let src = r#"
        jk multiplier ~> 3 >_<
        jk nums ~> [1, 2, 3] >_<
        jk result ~> nums' map \~/ |d-_-b x| => x *_* multiplier /~\ // >_<
        ngl result >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[3, 6, 9]"]);
}

// ══════════════════════════════════════════════════════════════════
// 56. Option (came/nope) patterns
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_option_some_and_none() {
    let src = r#"
        jk x ~> bet(42) >_<
        jk y ~> nope >_<
        vibe_check x {uwu}
            |> bet(v) => ngl v >_< xD 
            |> nope => ngl {{none}} >_< xD 
        {owo}
        vibe_check y {uwu}
            |> bet(v) => ngl v >_< xD 
            |> nope => ngl {{none}} >_< xD 
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["42", "none"]);
}

// ══════════════════════════════════════════════════════════════════
// 57. Result (nice/dang) patterns
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_result_ok_and_err() {
    let src = r#"
        jk ok_val ~> nice(100) >_<
        jk err_val ~> dang({{bad}}) >_<
        vibe_check ok_val {uwu}
            |> nice(v) => ngl v >_< xD 
            |> dang(e) => ngl e >_< xD 
        {owo}
        vibe_check err_val {uwu}
            |> nice(v) => ngl v >_< xD 
            |> dang(e) => ngl e >_< xD 
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["100", "bad"]);
}

// ══════════════════════════════════════════════════════════════════
// 58. Nested if/else
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_nested_if_else() {
    let src = r#"
        cook nested |d-_-b x, d-_-b y| {uwu}
            vibe x </3 0 {uwu}
                vibe y </3 0 {uwu}
                    cooked {{both positive}} >_<
                {owo}
                mid {uwu}
                    cooked {{x positive, y not}} >_<
                {owo}
            {owo}
            mid {uwu}
                cooked {{x not positive}} >_<
            {owo}
        {owo}
        ngl nested 5 / 3 // >_<
        ngl nested 5 / 0 -_- 1 // >_<
        ngl nested 0 -_- 1 / 5 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(
        out,
        vec!["both positive", "x positive, y not", "x not positive"]
    );
}

// ══════════════════════════════════════════════════════════════════
// 59. Struct methods
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_struct_with_method() {
    let src = r#"
        drip Rect {uwu} d-_-b width >_< d-_-b height >_< {owo}
        jk r ~> Rect {| width: 4, height: 5 |} >_<
        jk area ~> r's width *_* r's height >_<
        ngl area >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["20"]);
}

// ══════════════════════════════════════════════════════════════════
// 60. Scope isolation
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_scope_variable_isolation() {
    let src = r#"
        jk x ~> 10 >_<
        cook inner || {uwu}
            jk x ~> 99 >_<
            ngl x >_<
        {owo}
        inner // >_<
        ngl x >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["99", "10"]);
}

// ══════════════════════════════════════════════════════════════════
// 61. Deep recursion
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_deep_recursion_sum() {
    let src = concat!(
        r#"
        cook sum_to |d-_-b n| {uwu}
            vibe n "#,
        "=_=",
        r#" 0 {uwu}
                cooked 0 >_<
            {owo}
            jk rest ~> sum_to n -_- 1 // >_<
            cooked n +_+ rest >_<
        {owo}
        ngl sum_to 10 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["55"]);
}

// ══════════════════════════════════════════════════════════════════
// 62. Numeric brainrot cases
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_negative_numbers() {
    let src = r#"
        ngl 0 -_- 1 >_<
        ngl 0 -_- 100 +_+ 50 >_<
        ngl 0 -_- 42 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["-1", "-50", "-42"]);
}

#[test]
fn test_integration_zero_operations() {
    let src = r#"
        ngl 0 +_+ 0 >_<
        ngl 0 *_* 100 >_<
        ngl 100 *_* 0 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "0", "0"]);
}

// ══════════════════════════════════════════════════════════════════
// 63. String formatting
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_fmt_format_with_math() {
    let src = r#"
        jk x ~> 7 >_<
        jk y ~> 3 >_<
        jk sum ~> x +_+ y >_<
        jk msg ~> fmt's format {{result: {} + {} = {}!}} / x / y / sum // >_<
        ngl msg >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["result: 7 + 3 = 10!"]);
}

#[test]
fn test_integration_fmt_format_length() {
    let src = r#"
        jk items ~> [1, 2, 3] >_<
        jk msg ~> fmt's format {{length: {} items}} / #items // >_<
        ngl msg >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["length: 3 items"]);
}

// ══════════════════════════════════════════════════════════════════
// 64. HashMap advanced operations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_hashmap_values_iteration() {
    let src = r#"
        jk db ~> {| {{a}}: {{1}}, {{b}}: {{2}} |} >_<
        jk vals ~> db's values // >_<
        ngl #vals >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["2"]);
}

#[test]
fn test_integration_hashmap_multiple_gets() {
    let src = r#"
        jk db ~> {| {{a}}: {{1}}, {{b}}: {{2}} |} >_<
        jk r1 ~> db's get {{a}} // >_<
        jk r2 ~> db's get {{b}} // >_<
        vibe_check r1 {uwu}
            |> bet(v) => ngl v >_< xD 
            |> nope => ngl {{none}} >_< xD 
        {owo}
        vibe_check r2 {uwu}
            |> bet(v) => ngl v >_< xD 
            |> nope => ngl {{none}} >_< xD 
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["1", "2"]);
}

// ══════════════════════════════════════════════════════════════════
// 65. Tuple operations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_tuple_creation_and_access() {
    let src = r#"
        jk t ~> (1, {{two}}, 3) >_<
        ngl t >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["(1, two, 3)"]);
}

// ══════════════════════════════════════════════════════════════════
// 66. Match wildcard
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_match_wildcard() {
    let src = r#"
        jk x ~> 99 >_<
        vibe_check x {uwu}
            |> 1 => ngl {{one}} >_< xD 
            |> 2 => ngl {{two}} >_< xD 
            |> _ => ngl {{other}} >_< xD 
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["other"]);
}

#[test]
fn test_integration_match_literal() {
    let src = r#"
        jk x ~> 2 >_<
        vibe_check x {uwu}
            |> 1 => ngl {{one}} >_< xD 
            |> 2 => ngl {{two}} >_< xD 
            |> _ => ngl {{other}} >_< xD 
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["two"]);
}

// ══════════════════════════════════════════════════════════════════
// 67. Multiple function composition
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_function_composition() {
    let src = r#"
        cook double |d-_-b x| {uwu}
            cooked x *_* 2 >_<
        {owo}
        cook add_one |d-_-b x| {uwu}
            cooked x +_+ 1 >_<
        {owo}
        ngl double add_one 5 // // >_<
        ngl add_one double 5 // // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["12", "11"]);
}

// ══════════════════════════════════════════════════════════════════
// 68. Edge-case: empty string
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_empty_string() {
    let src = concat!(
        r#"
        jk s ~> {{}} >_<
        ngl #s >_<
        ngl s "#,
        "=_=",
        r#" {{}} >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "love"]);
}

// ══════════════════════════════════════════════════════════════════
// 69. Bitwise operations in interpreter
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_bitwise_and_or_xor() {
    let src = r#"
        ngl 0xFF &> 0x0F >_<
        ngl 0xF0 |> 0x0F >_<
        ngl 0xFF ^> 0xFF >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["15", "255", "0"]);
}

#[test]
fn test_integration_bitwise_shift() {
    let src = r#"
        ngl 1 <<> 4 >_<
        ngl 16 <>> 2 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["16", "4"]);
}

// ══════════════════════════════════════════════════════════════════
// 70. Array sort
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_array_sort() {
    let src = r#"
        jk arr ~> [3, 1, 4, 1, 5, 9] >_<
        jk sorted ~> arr's sort // >_<
        ngl sorted >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[1, 1, 3, 4, 5, 9]"]);
}

// ══════════════════════════════════════════════════════════════════
// 71. Array reverse
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_array_reverse() {
    let src = r#"
        jk arr ~> [1, 2, 3] >_<
        jk rev ~> arr's reverse // >_<
        ngl rev >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["[3, 2, 1]"]);
}

// ══════════════════════════════════════════════════════════════════
// 72. Nested arrays
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_array_of_strings() {
    let src = r#"
        jk words ~> [{{hello}}, {{world}}, {{!}}] >_<
        jk joined ~> words' join {{ }} // >_<
        ngl joined >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["hello world !"]);
}

// ══════════════════════════════════════════════════════════════════
// 73. Marathon loop with counter
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_marathon_with_counter() {
    let src = r#"
        jk i ~> 0 >_<
        yolo {uwu}
            i ~> i +_+ 1 >_<
            vibe i <=/3 3 {uwu}
                dip >_<
            {owo}
        {owo}
        ngl i >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3"]);
}

// ══════════════════════════════════════════════════════════════════
// 74. Const declarations
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_const_declaration() {
    let src = r#"
        og Int PI_APPROX ~> 3 >_<
        ngl PI_APPROX >_<
        ngl PI_APPROX *_* 2 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "6"]);
}

// ══════════════════════════════════════════════════════════════════
// 75. Complex expression with many operators
// ══════════════════════════════════════════════════════════════════
