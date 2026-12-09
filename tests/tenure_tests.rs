// ── R3: Tenure (Lifetime) Runtime Tracking Tests ────────────────
//
// These tests verify that HR-Lang's tenure (lifetime) system catches
// dangling references at runtime — preventing former employees from
// being contacted after their contract expires! 📋🚫

use hr_lang::{
    interpreter::{env::Env, interpret, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

/// Full pipeline with output capture: returns (last_value, captured_output_lines).
fn run_with_output(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

/// Full pipeline, expecting a runtime error.
fn run_err(src: &str) -> String {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let result = interpret(&program);
    assert!(result.is_err(), "Expected runtime error for: {src}");
    let errors = result.unwrap_err();
    errors
        .iter()
        .map(|e| e.message.clone())
        .collect::<Vec<_>>()
        .join("; ")
}

// ── 1. Basic scope tracking works ───────────────────────────────

#[test]
fn test_scope_depth_increments_on_block() {
    // A reference created in an outer scope and used in an inner scope
    // should still be valid — no tenure violation.
    let (_, out) = run_with_output(
        "jk x ~> 42 >_< \
         jk r ~> &x >_< \
         {uwu} \
             ngl *r >_< \
         {owo}",
    );
    assert_eq!(out, vec!["42"]);
}

// ── 2. Ref to outer scope variable survives inner scope ─────────

#[test]
fn test_ref_survives_inner_scope() {
    // Creating a ref in outer scope and dereferencing in inner scope is fine.
    let (_, out) = run_with_output(
        "jk x ~> 100 >_< \
         jk r ~> &x >_< \
         {uwu} \
             ngl *r >_< \
         {owo} \
         ngl *r >_<",
    );
    assert_eq!(out, vec!["100", "100"]);
}

// ── 3. Dangling reference: ref to inner scope var ───────────────

#[test]
fn test_dangling_ref_to_inner_scope_detected() {
    // A variable in the outer scope holds a ref to an inner scope variable.
    // When the inner scope exits, this should be a tenure violation.
    let err_msg = run_err(
        "jk r ~> 0 >_< \
         {uwu} \
             jk x ~> 42 >_< \
             r ~> &x >_< \
         {owo}",
    );
    assert!(
        err_msg.contains("Tenure violation") || err_msg.contains("tenure"),
        "Expected tenure violation, got: {err_msg}"
    );
}

// ── 4. Function returning non-ref value (valid) ─────────────────

#[test]
fn test_function_returning_value_is_safe() {
    // Returning a non-reference value from a function is always OK.
    let (_, out) = run_with_output(
        "cook get_val || {uwu} \
             jk x ~> 42 >_< \
             cooked x >_< \
         {owo} \
         jk result ~> get_val // >_< \
         ngl result >_<",
    );
    assert_eq!(out, vec!["42"]);
}

// ── 5. Multiple refs to same outer var ──────────────────────────

#[test]
fn test_multiple_refs_to_outer_var() {
    // Multiple immutable refs to the same outer variable should be fine.
    let (_, out) = run_with_output(
        "jk x ~> 99 >_< \
         jk r1 ~> &x >_< \
         jk r2 ~> &x >_< \
         ngl *r1 >_< \
         ngl *r2 >_<",
    );
    assert_eq!(out, vec!["99", "99"]);
}

// ── 6. Ref to variable in same scope ────────────────────────────

#[test]
fn test_ref_to_same_scope_var() {
    // A ref to a variable in the same scope is fine — they have the
    // same tenure (lifetime).
    let (_, out) = run_with_output(
        "jk x ~> 77 >_< \
         jk r ~> &x >_< \
         ngl *r >_<",
    );
    assert_eq!(out, vec!["77"]);
}

// ── 7. Nested blocks with refs ──────────────────────────────────

#[test]
fn test_nested_blocks_ref_valid() {
    // Ref created in outer scope, used across multiple nested blocks.
    let (_, out) = run_with_output(
        "jk x ~> 10 >_< \
         jk r ~> &x >_< \
         {uwu} \
             {uwu} \
                 ngl *r >_< \
             {owo} \
         {owo}",
    );
    assert_eq!(out, vec!["10"]);
}

// ── 8. Mutable ref (&jk) dangling detection ─────────────────────

#[test]
fn test_dangling_mutable_ref_detected() {
    // Same as test 3 but with a mutable reference (&jk).
    let err_msg = run_err(
        "jk r ~> 0 >_< \
         {uwu} \
             jk x ~> 42 >_< \
             r ~> &jk x >_< \
         {owo}",
    );
    assert!(
        err_msg.contains("Tenure violation") || err_msg.contains("tenure"),
        "Expected tenure violation for mutable ref, got: {err_msg}"
    );
}

// ── 9. Ref in function params (valid usage) ─────────────────────

#[test]
fn test_ref_passed_to_function_valid() {
    // Passing a dereferenced value to a function is fine.
    let (_, out) = run_with_output(
        "cook read_val |d-_-b r| {uwu} \
             ngl r >_< \
         {owo} \
         jk x ~> 55 >_< \
         read_val x // >_<",
    );
    assert_eq!(out, vec!["55"]);
}

// ── 10. Scope depth tracks correctly across function calls ──────

#[test]
fn test_scope_depth_resets_after_function() {
    // After a function call returns, scope depth should be back to
    // the caller's level.
    let (_, out) = run_with_output(
        "cook inner || {uwu} \
             jk local ~> 999 >_< \
             cooked local >_< \
         {owo} \
         jk x ~> 42 >_< \
         jk r ~> &x >_< \
         jk result ~> inner // >_< \
         ngl *r >_< \
         ngl result >_<",
    );
    assert_eq!(out, vec!["42", "999"]);
}

// ── 11. Env tracks ref origins correctly ────────────────────────

#[test]
fn test_env_ref_origin_tracking() {
    // Unit test: directly test the Env's ref origin tracking.
    let mut env = Env::new();
    env.push_scope(); // depth 1

    env.define("x", Value::Int(42), false, false);
    env.track_ref_origin("r", "x", 1);

    let origin = env.get_ref_origin("r");
    assert!(origin.is_some(), "Ref origin should be tracked");
    assert_eq!(origin.unwrap().referent_scope, 1);
    assert_eq!(origin.unwrap().referent_name, "x");
}

// ── 12. value_contains_ref detects nested refs ──────────────────

#[test]
fn test_value_contains_ref_detection() {
    use std::sync::{Arc, Mutex};

    // Plain value: no ref
    assert!(!Env::value_contains_ref(&Value::Int(42)));
    assert!(!Env::value_contains_ref(&Value::Str("hello".into())));
    assert!(!Env::value_contains_ref(&Value::Void));

    // Direct ref: contains ref
    let ref_val = Value::Ref(Arc::new(Mutex::new(Value::Int(42))).into());
    assert!(Env::value_contains_ref(&ref_val));

    // RefMut: contains ref
    let refmut_val = Value::RefMut(Arc::new(Mutex::new(Value::Int(42))).into());
    assert!(Env::value_contains_ref(&refmut_val));

    // Nested in Option(Some): contains ref
    let option_ref = Value::Option(Some(Box::new(ref_val.clone())));
    assert!(Env::value_contains_ref(&option_ref));

    // Nested in tuple: contains ref
    let tuple_ref = Value::Tuple(vec![Value::Int(1), ref_val]);
    assert!(Env::value_contains_ref(&tuple_ref));

    // Option(None): no ref
    assert!(!Env::value_contains_ref(&Value::Option(None)));
}
