// ── R1: Runtime RefMut distinction tests ────────────────────────
//
// These tests verify that `&expr` (fr fling / immutable ref) and
// `&jk expr` (jk fling / mutable ref) produce distinct runtime values.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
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

// ── Immutable reference creation ────────────────────────────────

#[test]
fn test_immutable_ref_creation() {
    // `&x` should create an immutable reference that can be printed
    let (_, out) = run_with_output("fr d-_-b x ~> 42 >_< fr d-_-b r ~> &x >_< ngl *r >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_immutable_ref_display_format() {
    // The display of an immutable ref should show `&value`
    let (_, out) = run_with_output("fr d-_-b x ~> 10 >_< fr d-_-b r ~> &x >_< ngl r >_<");
    assert_eq!(out, vec!["&10"]);
}

// ── Mutable reference creation ──────────────────────────────────

#[test]
fn test_mutable_ref_creation() {
    // `&jk x` should create a mutable reference that can be dereferenced
    let (_, out) = run_with_output("jk x ~> 42 >_< jk r ~> &jk x >_< ngl *r >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_mutable_ref_display_format() {
    // The display of a mutable ref should show `&jk value`
    let (_, out) = run_with_output("jk x ~> 10 >_< jk r ~> &jk x >_< ngl r >_<");
    assert_eq!(out, vec!["&jk 10"]);
}

// ── Display distinction ─────────────────────────────────────────

#[test]
fn test_ref_and_refmut_display_differ() {
    // Immutable and mutable refs should display differently
    let (_, out) = run_with_output(
        "jk x ~> 42 >_< fr d-_-b r_imm ~> &x >_< jk r_mut ~> &jk x >_< ngl r_imm >_< ngl r_mut >_<",
    );
    assert_eq!(out[0], "&42");
    assert_eq!(out[1], "&jk 42");
    assert_ne!(out[0], out[1], "Ref and RefMut should display differently");
}

// ── Deref works for both ────────────────────────────────────────

#[test]
fn test_deref_immutable_ref() {
    let (_, out) = run_with_output("fr d-_-b x ~> 99 >_< fr d-_-b r ~> &x >_< ngl *r >_<");
    assert_eq!(out, vec!["99"]);
}

#[test]
fn test_deref_mutable_ref() {
    let (_, out) = run_with_output("jk x ~> 99 >_< jk r ~> &jk x >_< ngl *r >_<");
    assert_eq!(out, vec!["99"]);
}

// ── Multiple shared immutable refs ──────────────────────────────

#[test]
fn test_multiple_immutable_refs() {
    // Multiple immutable references to the same value should coexist
    let (_, out) = run_with_output(
        "fr d-_-b x ~> 7 >_< fr d-_-b r1 ~> &x >_< fr d-_-b r2 ~> &x >_< ngl *r1 >_< ngl *r2 >_<",
    );
    assert_eq!(out, vec!["7", "7"]);
}

// ── Ref to different types ──────────────────────────────────────

#[test]
fn test_ref_to_string() {
    let (_, out) = run_with_output("fr d-_-b s ~> {{hello}} >_< fr d-_-b r ~> &s >_< ngl *r >_<");
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_refmut_to_string() {
    let (_, out) = run_with_output("jk s ~> {{hello}} >_< jk r ~> &jk s >_< ngl *r >_<");
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_ref_to_bool() {
    let (_, out) = run_with_output("fr d-_-b b ~> love >_< fr d-_-b r ~> &b >_< ngl *r >_<");
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_ref_to_array() {
    let (_, out) = run_with_output("fr d-_-b a ~> [1, 2, 3] >_< fr d-_-b r ~> &a >_< ngl *r >_<");
    assert_eq!(out, vec!["[1, 2, 3]"]);
}

// ── Nested refs ─────────────────────────────────────────────────

#[test]
fn test_nested_immutable_ref() {
    // Reference to a reference should work
    let (_, out) = run_with_output(
        "fr d-_-b x ~> 42 >_< fr d-_-b r1 ~> &x >_< fr d-_-b r2 ~> &r1 >_< ngl *r2 >_<",
    );
    assert_eq!(out, vec!["&42"]);
}

// ── Value type names ────────────────────────────────────────────

#[test]
fn test_ref_value_type_names_differ() {
    // Value::Ref and Value::RefMut should have different type_name output
    use std::sync::{Arc, Mutex};

    let ref_val = Value::Ref(Arc::new(Mutex::new(Value::Int(1))).into());
    let refmut_val = Value::RefMut(Arc::new(Mutex::new(Value::Int(1))).into());

    assert_eq!(ref_val.type_name(), "&ref");
    assert_eq!(refmut_val.type_name(), "&jk ref");
    assert_ne!(
        ref_val.type_name(),
        refmut_val.type_name(),
        "Ref and RefMut type names must differ"
    );
}

// ── Deep clone ──────────────────────────────────────────────────

#[test]
fn test_ref_deep_clone() {
    use std::sync::{Arc, Mutex};

    let original = Value::Ref(Arc::new(Mutex::new(Value::Int(42))).into());
    let cloned = original.deep_clone();
    assert!(
        matches!(cloned, Value::Ref(_)),
        "Deep clone of Ref should be Ref"
    );
}

#[test]
fn test_refmut_deep_clone() {
    use std::sync::{Arc, Mutex};

    let original = Value::RefMut(Arc::new(Mutex::new(Value::Int(42))).into());
    let cloned = original.deep_clone();
    assert!(
        matches!(cloned, Value::RefMut(_)),
        "Deep clone of RefMut should be RefMut"
    );
}

// ── Display format ──────────────────────────────────────────────

#[test]
fn test_ref_display_format_direct() {
    use std::sync::{Arc, Mutex};

    let ref_val = Value::Ref(Arc::new(Mutex::new(Value::Int(42))).into());
    assert_eq!(format!("{ref_val}"), "&42");
}

#[test]
fn test_refmut_display_format_direct() {
    use std::sync::{Arc, Mutex};

    let refmut_val = Value::RefMut(Arc::new(Mutex::new(Value::Int(42))).into());
    assert_eq!(format!("{refmut_val}"), "&jk 42");
}

#[test]
fn test_refmut_display_with_string_value() {
    use std::sync::{Arc, Mutex};

    let refmut_val = Value::RefMut(Arc::new(Mutex::new(Value::Str("hello".to_string()))).into());
    assert_eq!(format!("{refmut_val}"), "&jk hello");
}
