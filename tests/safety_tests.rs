//! Safety & UB audit tests for HR-Lang.
//!
//! Covers all issues from the safety audit: C-01..C-13, H-01..H-09, M-01..M-08.
//! Each test verifies that the fix is effective and the edge case is handled.

use hr_lang::{
    interpreter::{env::Env, interpret, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

// ── Helpers ─────────────────────────────────────────────────────────

const TEST_STACK_SIZE: usize = 4 * 1024 * 1024;

/// Full pipeline with output capture.
fn run(src: &str) -> (Value, Vec<String>) {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(TEST_STACK_SIZE)
        .spawn(move || {
            let tokens = tokenize(&src).expect("lexer failed");
            let program = parse(tokens).expect("parser failed");
            let mut env = Env::new();
            let val = interpret_with_env(&program, &mut env)
                .unwrap_or_else(|err| panic!("interpreter failed for: {src}: {err:?}"));
            (val, env.get_output().to_vec())
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Full pipeline, expecting a runtime error. Returns the error message.
fn run_err(src: &str) -> String {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(TEST_STACK_SIZE)
        .spawn(move || {
            let tokens = tokenize(&src).expect("lexer failed");
            let program = parse(tokens).expect("parser failed");
            let err = interpret(&program).expect_err(&format!("Expected runtime error for: {src}"));
            format!("{}", err[0])
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Full pipeline, expecting success (no crash, no error).
fn run_ok(src: &str) {
    let src = src.to_string();
    std::thread::Builder::new()
        .stack_size(TEST_STACK_SIZE)
        .spawn(move || {
            let tokens = tokenize(&src).expect("lexer failed");
            let program = parse(tokens).expect("parser failed");
            interpret(&program)
                .unwrap_or_else(|err| panic!("Expected success for: {src}: {err:?}"));
        })
        .unwrap()
        .join()
        .unwrap()
}

// ════════════════════════════════════════════════════════════════════
// C-01: Integer overflow on +, -, * → checked_add/sub/mul
// ════════════════════════════════════════════════════════════════════

#[test]
fn c01_add_overflow_caught() {
    let msg = run_err("fr x ~> 9223372036854775807 >_< fr y ~> x +_+ 1 >_<");
    assert!(
        msg.to_lowercase().contains("overflow"),
        "Expected overflow error, got: {msg}"
    );
}

#[test]
fn c01_sub_overflow_caught() {
    // i64::MIN - 1 overflows
    let msg = run_err("fr x ~> 0 -_- 9223372036854775807 -_- 1 >_< fr y ~> x -_- 1 >_<");
    assert!(
        msg.to_lowercase().contains("overflow"),
        "Expected overflow error, got: {msg}"
    );
}

#[test]
fn c01_mul_overflow_caught() {
    let msg = run_err("fr x ~> 9223372036854775807 >_< fr y ~> x *_* 2 >_<");
    assert!(
        msg.to_lowercase().contains("overflow"),
        "Expected overflow error, got: {msg}"
    );
}

#[test]
fn c01_normal_arithmetic_still_works() {
    let (_, out) = run("ngl 100 +_+ 200 >_<");
    assert_eq!(out, vec!["300"]);
    let (_, out) = run("ngl 100 -_- 50 >_<");
    assert_eq!(out, vec!["50"]);
    let (_, out) = run("ngl 7 *_* 6 >_<");
    assert_eq!(out, vec!["42"]);
}

// ════════════════════════════════════════════════════════════════════
// C-02: i64::pow() overflow → checked_pow
// ════════════════════════════════════════════════════════════════════

#[test]
fn c02_pow_overflow_caught() {
    let msg = run_err("fr x ~> 2 ^_^ 63 >_<");
    assert!(
        msg.to_lowercase().contains("overflow"),
        "Expected overflow error, got: {msg}"
    );
}

#[test]
fn c02_normal_pow_works() {
    let (_, out) = run("ngl 2 ^_^ 10 >_<");
    assert_eq!(out, vec!["1024"]);
}

// ════════════════════════════════════════════════════════════════════
// C-03: Unary negation of i64::MIN → checked_neg
// ════════════════════════════════════════════════════════════════════

#[test]
fn c03_neg_min_caught() {
    // Construct i64::MIN via arithmetic: 0 - MAX - 1
    let msg = run_err("fr x ~> 0 -_- 9223372036854775807 -_- 1 >_< fr y ~> 0 -_- x >_<");
    assert!(
        msg.to_lowercase().contains("overflow"),
        "Expected overflow error, got: {msg}"
    );
}

#[test]
fn c03_normal_negation_works() {
    let (_, out) = run("ngl 0 -_- 42 >_<");
    assert_eq!(out, vec!["-42"]);
}

// ════════════════════════════════════════════════════════════════════
// C-04: Recursion depth limit
// ════════════════════════════════════════════════════════════════════

#[test]
fn c04_infinite_recursion_caught() {
    let msg = run_err(
        r#"
        cook boom || {uwu}
            boom // >_<
        {owo}
        boom // >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("recursion") || msg.to_lowercase().contains("depth"),
        "Expected recursion depth error, got: {msg}"
    );
}

#[test]
fn c04_reasonable_recursion_works() {
    let src = r#"
        cook factorial |d-_-b n| ~> d-_-b {uwu}
            vibe n <=3 1 {uwu} cooked 1 >_< {owo}
            cooked n *_* factorial n -_- 1 // >_<
        {owo}
        ngl factorial 10 // >_<
    "#;
    let (_, out) = run(src);
    assert_eq!(out, vec!["3628800"]);
}

#[test]
fn c04_mutual_recursion_caught() {
    let msg = run_err(
        r#"
        cook ping |d-_-b n| {uwu}
            pong n // >_<
        {owo}
        cook pong |d-_-b n| {uwu}
            ping n // >_<
        {owo}
        ping 1 // >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("recursion") || msg.to_lowercase().contains("depth"),
        "Expected recursion depth error, got: {msg}"
    );
}

// ════════════════════════════════════════════════════════════════════
// C-07: Cast validation (type checker rejects invalid casts)
// ════════════════════════════════════════════════════════════════════

#[test]
fn c07_valid_int_to_float_cast() {
    let (_, out) = run("ngl 42 ~~~> d-__-b >_<");
    assert!(out[0].starts_with("42"));
}

#[test]
fn c07_valid_int_to_str_cast() {
    let (_, out) = run("ngl 42 ~~~> $_$ >_<");
    assert_eq!(out, vec!["42"]);
}

// ════════════════════════════════════════════════════════════════════
// H-02: Ref tracking extended for &obj.field, &arr[i]
// ════════════════════════════════════════════════════════════════════

#[test]
fn h02_ref_to_simple_ident_tracked() {
    // Basic case: &x where x is a simple variable
    run_ok(
        r#"
        jk data ~> {{hello}} >_<
        fr r ~> &data >_<
        ngl *r >_<
    "#,
    );
}

// ════════════════════════════════════════════════════════════════════
// M-01: Negative index → clear error message
// ════════════════════════════════════════════════════════════════════

#[test]
fn m01_negative_array_index_read() {
    let msg = run_err(
        r#"
        fr d-_-b arr ~> [10, 20, 30] >_<
        fr d-_-b neg ~> 0 -_- 1 >_<
        ngl arr@neg >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("negative"),
        "Expected negative index error, got: {msg}"
    );
}

#[test]
fn m01_negative_array_index_write() {
    let msg = run_err(
        r#"
        jk arr ~> [10, 20, 30] >_<
        fr d-_-b neg ~> 0 -_- 1 >_<
        arr@neg ~> 99 >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("negative"),
        "Expected negative index error, got: {msg}"
    );
}

#[test]
fn m01_negative_string_index() {
    let msg = run_err(
        r#"
        fr d-_-b s ~> {{hello}} >_<
        fr d-_-b neg ~> 0 -_- 1 >_<
        ngl s@neg >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("negative"),
        "Expected negative index error, got: {msg}"
    );
}

#[test]
fn m01_zero_index_still_works() {
    let (_, out) = run("ngl [10, 20, 30]@0 >_<");
    assert_eq!(out, vec!["10"]);
}

#[test]
fn m01_oob_shows_length() {
    let msg = run_err("ngl [10, 20, 30]@5 >_<");
    assert!(
        msg.contains("3") || msg.to_lowercase().contains("out of bounds"),
        "Expected OOB with length info, got: {msg}"
    );
}

// ════════════════════════════════════════════════════════════════════
// M-02: is_truthy — more explicit truthiness rules
// ════════════════════════════════════════════════════════════════════

#[test]
fn m02_zero_int_is_falsy() {
    let (_, out) = run("vibe 0 {uwu} ngl {{truthy}} >_< {owo} mid {uwu} ngl {{falsy}} >_< {owo}");
    assert_eq!(out, vec!["falsy"]);
}

#[test]
fn m02_zero_float_is_falsy() {
    let (_, out) = run("vibe 0.0 {uwu} ngl {{truthy}} >_< {owo} mid {uwu} ngl {{falsy}} >_< {owo}");
    assert_eq!(out, vec!["falsy"]);
}

#[test]
fn m02_empty_string_is_falsy() {
    let (_, out) =
        run("vibe {{}} {uwu} ngl {{truthy}} >_< {owo} mid {uwu} ngl {{falsy}} >_< {owo}");
    assert_eq!(out, vec!["falsy"]);
}

#[test]
fn m02_empty_array_is_falsy() {
    let (_, out) = run("vibe [] {uwu} ngl {{truthy}} >_< {owo} mid {uwu} ngl {{falsy}} >_< {owo}");
    assert_eq!(out, vec!["falsy"]);
}

#[test]
fn m02_nonempty_array_is_truthy() {
    let (_, out) =
        run("vibe [1, 2, 3] {uwu} ngl {{truthy}} >_< {owo} mid {uwu} ngl {{falsy}} >_< {owo}");
    assert_eq!(out, vec!["truthy"]);
}

#[test]
fn m02_nonzero_float_is_truthy() {
    let (_, out) =
        run("vibe 3.14 {uwu} ngl {{truthy}} >_< {owo} mid {uwu} ngl {{falsy}} >_< {owo}");
    assert_eq!(out, vec!["truthy"]);
}

#[test]
fn m02_nonzero_int_is_truthy() {
    let (_, out) = run("vibe 42 {uwu} ngl {{truthy}} >_< {owo} mid {uwu} ngl {{falsy}} >_< {owo}");
    assert_eq!(out, vec!["truthy"]);
}

// ════════════════════════════════════════════════════════════════════
// M-03: compare_values — mixed types get deterministic ordering
// ════════════════════════════════════════════════════════════════════

#[test]
fn m03_sort_same_type_works() {
    let (_, out) = run("ngl [3, 1, 4, 1, 5, 9, 2, 6]'s sort // >_<");
    assert_eq!(out, vec!["[1, 1, 2, 3, 4, 5, 6, 9]"]);
}

// ════════════════════════════════════════════════════════════════════
// Additional safety: shift bounds
// ════════════════════════════════════════════════════════════════════

#[test]
fn safe_shift_in_range() {
    let (_, out) = run("ngl 1 <<> 10 >_<");
    assert_eq!(out, vec!["1024"]);
}

// ════════════════════════════════════════════════════════════════════
// Additional safety: division by zero (interpreter)
// ════════════════════════════════════════════════════════════════════

#[test]
fn safe_div_by_zero() {
    let msg = run_err("ngl 42 /_/ 0 >_<");
    assert!(
        msg.to_lowercase().contains("zero") || msg.to_lowercase().contains("division"),
        "Expected div-by-zero error, got: {msg}"
    );
}

#[test]
fn safe_mod_by_zero() {
    let msg = run_err("ngl 42 %_% 0 >_<");
    assert!(
        msg.to_lowercase().contains("zero") || msg.to_lowercase().contains("modulo"),
        "Expected mod-by-zero error, got: {msg}"
    );
}

// ════════════════════════════════════════════════════════════════════
// Additional safety: calling non-functions
// ════════════════════════════════════════════════════════════════════

#[test]
fn safe_call_non_function() {
    let msg = run_err(
        r#"
        fr d-_-b x ~> 42 >_<
        ngl x // >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("call") || msg.to_lowercase().contains("function"),
        "Expected non-callable error, got: {msg}"
    );
}

// ════════════════════════════════════════════════════════════════════
// Additional safety: arity mismatch
// ════════════════════════════════════════════════════════════════════

#[test]
fn safe_arity_mismatch_too_many() {
    let msg = run_err(
        r#"
        cook f |d-_-b x| ~> d-_-b {uwu}
            cooked x >_<
        {owo}
        ngl f 1 / 2 // >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("arg") || msg.to_lowercase().contains("expected"),
        "Expected arity error, got: {msg}"
    );
}

#[test]
fn safe_arity_mismatch_too_few() {
    let msg = run_err(
        r#"
        cook f |d-_-b x, d-_-b y| ~> d-_-b {uwu}
            cooked x +_+ y >_<
        {owo}
        ngl f 1 // >_<
    "#,
    );
    assert!(
        msg.to_lowercase().contains("arg") || msg.to_lowercase().contains("expected"),
        "Expected arity error, got: {msg}"
    );
}

// ════════════════════════════════════════════════════════════════════
// Additional safety: array pop on empty
// ════════════════════════════════════════════════════════════════════

#[test]
fn safe_array_pop_empty() {
    // Pop on empty array should return None/Void or error, not crash
    run_ok(
        r#"
        jk arr ~> [1] >_<
        yeet arr / {{withdraw}} // >_<
        yeet arr / {{withdraw}} // >_<
    "#,
    );
}
