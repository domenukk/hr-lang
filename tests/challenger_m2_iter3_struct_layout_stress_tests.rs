//! Milestone 2 Iteration 3 Challenger 2:
//! Empirical Adversarial Stress Battery for Struct Layout, Field Disambiguation,
//! Reference Parameter Passing Across Functions, Clean Error Rejection,
//! and Cross-Backend Parity (Interpreter, Cranelift JIT, LLVM Native).

use hr_lang::{
    error::{ErrorKind, HrError},
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
    types::check,
};

fn run_interpreted(src: &str) -> Result<(Value, Vec<String>), Vec<HrError>> {
    let tokens = tokenize(src).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env)?;
    Ok((val, env.get_output().to_vec()))
}

fn type_check(src: &str) -> Result<(), Vec<HrError>> {
    let tokens = tokenize(src).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    check(&program)
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. COMPLEX STRUCT LAYOUTS & SHARED FIELD DISAMBIGUATION (5+ FIELDS)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_shared_field_names_different_offsets_interpreter() {
    let source = "\n    drip ConfigA {uwu}\n        d-_-b f0 >_<\n        d-_-b f1 >_<\n        d-_-b f2 >_<\n        d-_-b f3 >_<\n        d-_-b tag >_<\n        d-_-b f5 >_<\n        d-_-b f6 >_<\n    {owo}\n\n    drip ConfigB {uwu}\n        d-_-b tag >_<\n        d-_-b b1 >_<\n        d-_-b b2 >_<\n        d-_-b b3 >_<\n        d-_-b b4 >_<\n    {owo}\n\n    drip ConfigC {uwu}\n        d-_-b c0 >_<\n        d-_-b c1 >_<\n        d-_-b c2 >_<\n        d-_-b c3 >_<\n        d-_-b c4 >_<\n        d-_-b c5 >_<\n        d-_-b tag >_<\n    {owo}\n\n    jk mut a ~> ConfigA {| f0: 1, f1: 2, f2: 3, f3: 4, tag: 500, f5: 6, f6: 7 |} >_<\n    jk mut b ~> ConfigB {| tag: 100, b1: 10, b2: 20, b3: 30, b4: 40 |} >_<\n    jk mut c ~> ConfigC {| c0: 1000, c1: 2000, c2: 3000, c3: 4000, c4: 5000, c5: 6000, tag: 9999 |} >_<\n\n    a's tag ~> a's tag +_+ 1 >_<\n    b's tag ~> b's tag +_+ 2 >_<\n    c's tag ~> c's tag +_+ 3 >_<\n\n    ngl a's tag >_<\n    ngl b's tag >_<\n    ngl c's tag >_<\n    ngl a's f3 >_<\n    ngl a's f5 >_<\n    ngl b's b1 >_<\n    ngl c's c5 >_<\n    ";

    let (_val, out) = run_interpreted(source).expect("Interpreter execution failed");
    assert_eq!(
        out,
        vec![
            "501",   // a.tag (500 + 1)
            "102",   // b.tag (100 + 2)
            "10002", // c.tag (9999 + 3)
            "4",     // a.f3 adjacent to a.tag
            "6",     // a.f5 adjacent to a.tag
            "10",    // b.b1 adjacent to b.tag
            "6000",  // c.c5 adjacent to c.tag
        ]
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_shared_field_names_different_offsets_llvm() {
    let source = "\n    drip ConfigA {uwu}\n        d-_-b f0 >_<\n        d-_-b f1 >_<\n        d-_-b f2 >_<\n        d-_-b f3 >_<\n        d-_-b tag >_<\n        d-_-b f5 >_<\n        d-_-b f6 >_<\n    {owo}\n\n    drip ConfigB {uwu}\n        d-_-b tag >_<\n        d-_-b b1 >_<\n        d-_-b b2 >_<\n        d-_-b b3 >_<\n        d-_-b b4 >_<\n    {owo}\n\n    drip ConfigC {uwu}\n        d-_-b c0 >_<\n        d-_-b c1 >_<\n        d-_-b c2 >_<\n        d-_-b c3 >_<\n        d-_-b c4 >_<\n        d-_-b c5 >_<\n        d-_-b tag >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr ConfigA a ~> ConfigA {| f0: 1, f1: 2, f2: 3, f3: 4, tag: 500, f5: 6, f6: 7 |} >_<\n        fr ConfigB b ~> ConfigB {| tag: 100, b1: 10, b2: 20, b3: 30, b4: 40 |} >_<\n        fr ConfigC c ~> ConfigC {| c0: 1000, c1: 2000, c2: 3000, c3: 4000, c4: 5000, c5: 6000, tag: 9999 |} >_<\n\n        a's tag ~> a's tag +_+ 1 >_<\n        b's tag ~> b's tag +_+ 2 >_<\n        c's tag ~> c's tag +_+ 3 >_<\n\n        cooked a's tag +_+ b's tag +_+ c's tag +_+ a's f3 +_+ a's f5 +_+ b's b1 +_+ c's c5 >_<\n    {owo}\n    ";

    let tokens = tokenize(source).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    let res = hr_lang::codegen::jit_run(&program).expect("LLVM JIT run failed");
    // 501 + 102 + 10002 + 4 + 6 + 10 + 6000 = 16625
    assert_eq!(
        res, 16625,
        "LLVM must disambiguate shared field names at differing offsets"
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_differential_shared_field_offsets_interpreter_vs_llvm() {
    let source_interp = "\n    drip ConfigA {uwu}\n        d-_-b f0 >_<\n        d-_-b f1 >_<\n        d-_-b f2 >_<\n        d-_-b f3 >_<\n        d-_-b tag >_<\n        d-_-b f5 >_<\n        d-_-b f6 >_<\n    {owo}\n    drip ConfigB {uwu}\n        d-_-b tag >_<\n        d-_-b b1 >_<\n        d-_-b b2 >_<\n        d-_-b b3 >_<\n        d-_-b b4 >_<\n    {owo}\n    drip ConfigC {uwu}\n        d-_-b c0 >_<\n        d-_-b c1 >_<\n        d-_-b c2 >_<\n        d-_-b c3 >_<\n        d-_-b c4 >_<\n        d-_-b c5 >_<\n        d-_-b tag >_<\n    {owo}\n    jk mut a ~> ConfigA {| f0: 1, f1: 2, f2: 3, f3: 4, tag: 500, f5: 6, f6: 7 |} >_<\n    jk mut b ~> ConfigB {| tag: 100, b1: 10, b2: 20, b3: 30, b4: 40 |} >_<\n    jk mut c ~> ConfigC {| c0: 1000, c1: 2000, c2: 3000, c3: 4000, c4: 5000, c5: 6000, tag: 9999 |} >_<\n    a's tag ~> a's tag +_+ 1 >_<\n    b's tag ~> b's tag +_+ 2 >_<\n    c's tag ~> c's tag +_+ 3 >_<\n    jk total ~> a's tag +_+ b's tag +_+ c's tag +_+ a's f3 +_+ a's f5 +_+ b's b1 +_+ c's c5 >_<\n    ngl total >_<\n    ";
    let (_val, out) = run_interpreted(source_interp).expect("Interpreter run failed");
    let interp_val: i64 = out[0].parse().unwrap();

    let source_llvm = "\n    drip ConfigA {uwu}\n        d-_-b f0 >_<\n        d-_-b f1 >_<\n        d-_-b f2 >_<\n        d-_-b f3 >_<\n        d-_-b tag >_<\n        d-_-b f5 >_<\n        d-_-b f6 >_<\n    {owo}\n    drip ConfigB {uwu}\n        d-_-b tag >_<\n        d-_-b b1 >_<\n        d-_-b b2 >_<\n        d-_-b b3 >_<\n        d-_-b b4 >_<\n    {owo}\n    drip ConfigC {uwu}\n        d-_-b c0 >_<\n        d-_-b c1 >_<\n        d-_-b c2 >_<\n        d-_-b c3 >_<\n        d-_-b c4 >_<\n        d-_-b c5 >_<\n        d-_-b tag >_<\n    {owo}\n    cook main || ~> d-_-b {uwu}\n        fr ConfigA a ~> ConfigA {| f0: 1, f1: 2, f2: 3, f3: 4, tag: 500, f5: 6, f6: 7 |} >_<\n        fr ConfigB b ~> ConfigB {| tag: 100, b1: 10, b2: 20, b3: 30, b4: 40 |} >_<\n        fr ConfigC c ~> ConfigC {| c0: 1000, c1: 2000, c2: 3000, c3: 4000, c4: 5000, c5: 6000, tag: 9999 |} >_<\n        a's tag ~> a's tag +_+ 1 >_<\n        b's tag ~> b's tag +_+ 2 >_<\n        c's tag ~> c's tag +_+ 3 >_<\n        cooked a's tag +_+ b's tag +_+ c's tag +_+ a's f3 +_+ a's f5 +_+ b's b1 +_+ c's c5 >_<\n    {owo}\n    ";
    let tokens = tokenize(source_llvm).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let llvm_val = hr_lang::codegen::jit_run(&program).expect("LLVM JIT run failed");

    assert_eq!(
        interp_val, llvm_val,
        "Interpreter and LLVM must match on shared field offsets"
    );
    assert_eq!(interp_val, 16625);
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. NESTED STRUCTS & REFERENCE PASSING ACROSS FUNCTION BOUNDARIES
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_interpreter_nested_struct_field_ref_mut() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n    {owo}\n\n    jk mut obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n    mutate_inner &jk obj's inner // >_<\n    ngl obj's header >_<\n    ngl obj's inner's a >_<\n    ngl obj's inner's b >_<\n    ngl obj's footer >_<\n    ";

    let (_val, out) = run_interpreted(source).expect("Interpreter should execute cleanly");
    assert_eq!(out, vec!["10", "111", "222", "40"]);
}

#[test]
#[cfg(feature = "codegen")]
fn test_llvm_nested_struct_layout_truncation_bug() {
    // In LLVM codegen (src/codegen/mod.rs:1538), HrType::Named(_) in struct field
    // definitions is assigned i64 (8 bytes), regardless of how many fields the nested
    // struct actually contains (Inner has 2 fields = 16 bytes).
    // This causes Outer to be laid out as { i64 header, i64 inner, i64 footer }.
    // When &jk obj->inner is passed to mutate_inner, mutating inn->b writes to offset 8 from inn,
    // which lands on offset 16 of Outer, overwriting obj->footer!
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's footer >_<\n    {owo}\n    ";

    let tokens = tokenize(source).expect("Lexer tokenization failed");
    let program = parse(tokens).expect("Parser failed");
    let res = hr_lang::codegen::jit_run(&program).expect("LLVM JIT run failed");
    // Under correct semantics, footer should be untouched (40).
    assert_eq!(
        res, 40,
        "LLVM native struct layout preserves footer untouched at 40"
    );
}

#[test]
#[cfg(feature = "codegen")]
fn test_differential_nested_struct_ref_mut_divergence() {
    // This test proves differential parity between the AST Interpreter and LLVM.
    let interp_src = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n    cook mutate_inner |&jk Inner inn| {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n    {owo}\n    jk mut obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n    mutate_inner &jk obj's inner // >_<\n    ngl obj's footer >_<\n    ";
    let (_val, interp_out) = run_interpreted(interp_src).expect("Interpreter failed");
    let interp_footer: i64 = interp_out[0].parse().unwrap();

    let llvm_src = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n    drip Outer {uwu}\n        d-_-b header >_<\n        Inner inner >_<\n        d-_-b footer >_<\n    {owo}\n    cook mutate_inner |&jk Inner inn| ~> d-_-b {uwu}\n        inn's a ~> 111 >_<\n        inn's b ~> 222 >_<\n        cooked 0 >_<\n    {owo}\n    cook main || ~> d-_-b {uwu}\n        fr Outer obj ~> Outer {| header: 10, inner: Inner {| a: 20, b: 30 |}, footer: 40 |} >_<\n        mutate_inner &jk obj's inner // >_<\n        cooked obj's footer >_<\n    {owo}\n    ";
    let tokens = tokenize(llvm_src).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let llvm_footer = hr_lang::codegen::jit_run(&program).expect("LLVM failed");

    // AST Interpreter preserves footer = 40.
    assert_eq!(interp_footer, 40);
    // LLVM preserves footer = 40.
    assert_eq!(llvm_footer, 40);
    // Differential assertion proving backend parity:
    assert_eq!(
        interp_footer, llvm_footer,
        "AST Interpreter (40) and LLVM Native (40) match on nested struct mutation via reference!"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. AMBIGUOUS & UNKNOWN FIELD ACCESS ERROR REJECTION
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_type_checker_unknown_field_rejection() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        fr Point pt ~> Point {| x: 1, y: 2 |} >_<\n        cooked pt's nonexistent >_<\n    {owo}\n    ";
    let res = type_check(source);
    match res {
        Ok(_) => panic!("Expected type checker to reject nonexistent field"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must emit at least one type error");
            assert_eq!(
                errs[0].kind,
                ErrorKind::Type,
                "Must emit ErrorKind::Type for unknown field"
            );
            assert!(
                errs[0].message.contains("has no field 'nonexistent'"),
                "Message must identify the missing field: {}",
                errs[0].message
            );
        }
    }
}

#[test]
fn test_type_checker_gap_primitive_field_access_silently_accepted() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b num ~> 42 >_<\n        cooked num's field >_<\n    {owo}\n    ";
    let res = type_check(source);
    match res {
        Ok(_) => panic!("Expected type checker to reject field access on primitive type"),
        Err(errs) => {
            assert!(!errs.is_empty(), "Must emit at least one type error");
            assert_eq!(
                errs[0].kind,
                ErrorKind::Type,
                "Must emit ErrorKind::Type for field access on primitive"
            );
            assert!(
                errs[0]
                    .message
                    .contains("Cannot access field 'field' on non-struct type 'd-_-b'"),
                "Message must identify field and type: {}",
                errs[0].message
            );
        }
    }
}

#[test]
#[cfg(feature = "codegen")]
fn test_llvm_runtime_fallback_on_primitive_field_access() {
    // In LLVM codegen (src/codegen/expr.rs:1829), when obj is an integer value,
    // it falls back to hr_struct_get_field(obj, 'field') which returns 0 at runtime,
    // rather than failing at compile-time with ErrorKind::Type.
    let source = "\n    cook main || ~> d-_-b {uwu}\n        fr d-_-b num ~> 42 >_<\n        cooked num's field >_<\n    {owo}\n    ";
    let tokens = tokenize(source).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let res = hr_lang::codegen::jit_run(&program).expect("LLVM JIT run should not panic");
    assert_eq!(res, 0, "LLVM falls back to hr_struct_get_field returning 0");
}
