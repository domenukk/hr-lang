//! Integration tests for AST Interpreter Pointer & Reference Semantics (Feature 8).
//!
//! Validates:
//! 1. Dereference assignment (*r ~> val)
//! 2. Function parameter by-reference mutation (cook f |&jk d-_-b n| ... f &jk counter //)
//! 3. Reborrowing (&jk *r)
//! 4. Struct field direct reference mutation (*rx ~> val)
//! 5. Reference field assignment (r's x ~> val) auto-dereferencing
//! 6. Explicit dereference field assignment ((*r)'s x ~> val)
//! 7. Deep nested projections (obj's inner's val ~> val, r's inner's val ~> val)
//! 8. Immutable reference mutation rejection (structured error)
//! 9. Disjoint field concurrent borrows mutation (*rx ~> 100, *ry ~> 200)
//! 10. Scope shadowing & parameter name collision resilience (callee param name == caller var name)
//! 11. Consecutive mutations through reference
//! 12. Immutable field mutation rejection
//! 13. Array element projection mutation (*r ~> val on arr@1)

use hr_lang::{
    error::HrError,
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

fn run_with_output(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

fn run_err(src: &str) -> String {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    match interpret_with_env(&program, &mut env) {
        Ok(_) => panic!("Expected interpreter error, but execution succeeded"),
        Err(errs) => errs
            .iter()
            .map(HrError::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

// ── Test Case 1: Direct Dereference Mutation (*r ~> val) ─────────────────────

#[test]
fn test_interpreter_deref_assignment() {
    let (_, out) = run_with_output(
        "jk mut x ~> 10 >_< \n         jk r ~> &jk x >_< \n         *r ~> 42 >_< \n         ngl x >_< \n         ngl *r >_<",
    );
    assert_eq!(out, vec!["42", "42"]);
}

// ── Test Case 2: Function Parameter By-Reference Mutation ────────────────────

#[test]
fn test_interpreter_function_by_reference_mutation() {
    let (_, out) = run_with_output(
        "cook increment |&jk d-_-b n| {uwu} \n             *n ~> *n +_+ 1 >_< \n         {owo} \n         jk mut counter ~> 100 >_< \n         increment &jk counter // >_< \n         ngl counter >_<",
    );
    assert_eq!(out, vec!["101"]);
}

// ── Test Case 3: Reborrowing (&wet *r) ───────────────────────────────────────

#[test]
fn test_interpreter_reborrowing_mutation() {
    let (_, out) = run_with_output(
        "cook set_val |&jk d-_-b target, d-_-b val| {uwu} \n             *target ~> val >_< \n         {owo} \n         jk mut a ~> 5 >_< \n         jk r ~> &jk a >_< \n         set_val &jk *r / 99 // >_< \n         ngl a >_<",
    );
    assert_eq!(out, vec!["99"]);
}

// ── Test Case 4: Struct Field Direct Reference Mutation (*rx ~> val) ─────────

#[test]
fn test_interpreter_struct_field_borrow_mutation() {
    let (_, out) = run_with_output(
        "drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo} \n         jk mut pt ~> Point {| x: 10, y: 20 |} >_< \n         jk rx ~> &jk pt's x >_< \n         *rx ~> 50 >_< \n         ngl pt's x >_< \n         ngl pt's y >_<",
    );
    assert_eq!(out, vec!["50", "20"]);
}

// ── Test Case 5: Reference Field Assignment (r's field ~> val) ───────────────

#[test]
fn test_interpreter_reference_field_assignment() {
    let (_, out) = run_with_output(
        "drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo} \n         jk mut pt ~> Point {| x: 1, y: 2 |} >_< \n         jk r ~> &jk pt >_< \n         r's x ~> 100 >_< \n         ngl pt's x >_< \n         ngl r's x >_<",
    );
    assert_eq!(out, vec!["100", "100"]);
}

// ── Test Case 6: Explicit Dereference Field Assignment ((*r)'s field ~> val) ─

#[test]
fn test_interpreter_explicit_deref_field_assignment() {
    let (_, out) = run_with_output(
        "drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo} \n         jk mut pt ~> Point {| x: 1, y: 2 |} >_< \n         jk r ~> &jk pt >_< \n         (*r)'s y ~> 200 >_< \n         ngl pt's y >_< \n         ngl (*r)'s y >_<",
    );
    assert_eq!(out, vec!["200", "200"]);
}

// ── Test Case 7: Deep Nested Projections (a's b's c ~> val) ──────────────────

#[test]
fn test_interpreter_deep_nested_projections() {
    let (_, out) = run_with_output(
        "drip Inner {uwu} d-_-b val >_< {owo} \n         drip Outer {uwu} Inner inner >_< {owo} \n         jk mut obj ~> Outer {| inner: Inner {| val: 10 |} |} >_< \n         obj's inner's val ~> 42 >_< \n         ngl obj's inner's val >_< \n         jk r ~> &jk obj >_< \n         r's inner's val ~> 99 >_< \n         ngl obj's inner's val >_< \n         jk r_val ~> &jk obj's inner's val >_< \n         *r_val ~> 777 >_< \n         ngl obj's inner's val >_<",
    );
    assert_eq!(out, vec!["42", "99", "777"]);
}

// ── Test Case 8: Immutable Reference Mutation Rejection ──────────────────────

#[test]
fn test_interpreter_immutable_reference_rejects_mutation() {
    let err_msg = run_err(
        "jk x ~> 10 >_< \
         jk r ~> &x >_< \
         *r ~> 20 >_<",
    );
    assert!(
        err_msg.contains("Cannot mutate through an immutable reference"),
        "Expected immutability error, got: {err_msg}"
    );
}

// ── Test Case 9: Disjoint Field Concurrent Borrows Mutation ──────────────────

#[test]
fn test_interpreter_disjoint_field_borrows() {
    let (_, out) = run_with_output(
        "drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo} \n         jk mut pt ~> Point {| x: 10, y: 20 |} >_< \n         jk rx ~> &jk pt's x >_< \n         jk ry ~> &jk pt's y >_< \n         *rx ~> 100 >_< \n         *ry ~> 200 >_< \n         ngl pt's x >_< \n         ngl pt's y >_<",
    );
    assert_eq!(out, vec!["100", "200"]);
}

// ── Test Case 10: Scope Shadowing & Parameter Name Collision Resilience ───────

#[test]
fn test_interpreter_parameter_shadowing_collision() {
    let (_, out) = run_with_output(
        "cook mutate_p |&jk d-_-b p| {uwu} \n             *p ~> 42 >_< \n         {owo} \n         jk mut p ~> 10 >_< \n         mutate_p &jk p // >_< \n         ngl p >_<",
    );
    assert_eq!(out, vec!["42"]);
}

// ── Test Case 11: Consecutive Mutations Through Same Reference ──────────────

#[test]
fn test_interpreter_consecutive_mutations_through_reference() {
    let (_, out) = run_with_output(
        "jk mut val ~> 0 >_< \n         jk r ~> &jk val >_< \n         *r ~> *r +_+ 10 >_< \n         *r ~> *r *_* 2 >_< \n         ngl val >_< \n         ngl *r >_<",
    );
    assert_eq!(out, vec!["20", "20"]);
}

// ── Test Case 12: Immutable Field Mutation Rejection ─────────────────────────

#[test]
fn test_interpreter_immutable_field_mutation_rejection() {
    let err_msg = run_err(
        "drip Point {uwu} d-_-b x >_< d-_-b y >_< {owo} \
         jk pt ~> Point {| x: 1, y: 2 |} >_< \
         jk r ~> &pt >_< \
         r's x ~> 100 >_<",
    );
    assert!(
        err_msg.contains("Cannot mutate field through an immutable reference"),
        "Expected immutability error on field, got: {err_msg}"
    );
}

// ── Test Case 13: Array Element Projection Mutation ─────────────────────────

#[test]
fn test_interpreter_array_element_projection_mutation() {
    let (_, out) = run_with_output(
        "jk mut arr ~> [10, 20, 30] >_< \n         jk r ~> &jk arr@1 >_< \n         *r ~> 99 >_< \n         ngl arr@1 >_<",
    );
    assert_eq!(out, vec!["99"]);
}
