//! Milestone 2 Iteration 3 Challenger 1: Comprehensive 3-Way Differential Execution Battery
//!
//! Validates bit-identical execution and absence of panics/segfaults across:
//! 1. AST Interpreter (`run_interp`)
//! 2. Cranelift JIT (`run_cranelift` via `hr-codegen-cl`)
//! 3. LLVM Native JIT (`run_llvm` via `inkwell`)

use std::{path::PathBuf, process::Command};

#[cfg(feature = "codegen")]
use hr_lang::codegen;
use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

fn cl_runner_path() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let find_existing = || {
        let mut candidates = Vec::new();
        if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
            candidates.push(PathBuf::from(target_dir).join("debug/examples/cl_jit_runner"));
        }
        candidates.push(manifest_dir.join("target/debug/examples/cl_jit_runner"));
        candidates.push(manifest_dir.join("hr-codegen-cl/target/debug/examples/cl_jit_runner"));
        candidates.into_iter().find(|p| p.exists())
    };

    if let Some(p) = find_existing() {
        return p;
    }

    let mut cmd = Command::new("cargo");
    cmd.args([
        "build",
        "--manifest-path",
        "hr-codegen-cl/Cargo.toml",
        "--example",
        "cl_jit_runner",
    ])
    .current_dir(&manifest_dir);
    if let Some(target_dir) = std::env::var_os("CARGO_TARGET_DIR") {
        cmd.env("CARGO_TARGET_DIR", target_dir);
    }
    let status = cmd.status().expect("Failed to build cl_jit_runner");
    assert!(status.success(), "Building cl_jit_runner failed");

    find_existing().unwrap_or_else(|| {
        panic!("cl_jit_runner executable not found after build");
    })
}

fn run_interp(source: &str) -> i64 {
    let tokens = tokenize(source).expect("Lexer failed");
    let program = parse(tokens).expect("Parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("Interpreter failed");
    match val {
        Value::Int(n) => n,
        Value::Void => {
            // Invoke main function if defined
            let call_tokens = tokenize("main // >_<").expect("Lexer for main call failed");
            let call_prog = parse(call_tokens).expect("Parser for main call failed");
            let call_val = interpret_with_env(&call_prog, &mut env).expect("Calling main failed");
            match call_val {
                Value::Int(n) => n,
                other => panic!("Expected Int from main, got {other:?}"),
            }
        }
        other => panic!("Expected Int, got {other:?}"),
    }
}

#[cfg(feature = "codegen")]
fn run_llvm(source: &str) -> Result<i64, String> {
    let tokens = tokenize(source).map_err(|e| format!("Lexer error: {e:?}"))?;
    let program = parse(tokens).map_err(|e| format!("Parser error: {e:?}"))?;
    codegen::jit_run(&program).map_err(|e| format!("LLVM error: {e:?}"))
}

fn run_cranelift(source: &str) -> i64 {
    let runner = cl_runner_path();
    let mut child = Command::new(runner)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Failed to spawn cl_jit_runner");

    use std::io::Write;
    {
        let stdin = child.stdin.as_mut().expect("Failed to open stdin");
        stdin
            .write_all(source.as_bytes())
            .expect("Failed to write to stdin");
    }

    let output = child
        .wait_with_output()
        .expect("Failed to wait on cl_jit_runner");
    assert!(
        output.status.success(),
        "Cranelift JIT execution failed (status: {:?}):\nstdout: {}\nstderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let out_str = String::from_utf8_lossy(&output.stdout);
    out_str.trim().parse::<i64>().unwrap_or_else(|err| {
        panic!("Failed to parse Cranelift JIT output as i64: '{out_str}' ({err})")
    })
}

fn assert_differential_parity(source: &str, expected: i64) {
    let interp_val = run_interp(source);
    assert_eq!(
        interp_val, expected,
        "Interpreter mismatch: got {interp_val}, expected {expected}"
    );

    let cl_val = run_cranelift(source);
    assert_eq!(
        cl_val, expected,
        "Cranelift JIT mismatch: got {cl_val}, expected {expected}"
    );

    #[cfg(feature = "codegen")]
    {
        let llvm_res = run_llvm(source).expect("LLVM Native execution failed");
        assert_eq!(
            llvm_res, expected,
            "LLVM Native mismatch: got {llvm_res}, expected {expected}"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// 1. Single-level deref field read and mutation
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_single_deref_field_read_and_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 42, y: 100 |} >_<\n        jk r ~> &jk pt >_<\n        (*r)'s y ~> 250 >_<\n        fr rx ~> (*r)'s x +_+ (*r)'s y >_<\n        cooked rx +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // (42 + 250) * 2 = 584
    assert_differential_parity(source, 584);
}

// ─────────────────────────────────────────────────────────────────────────────
// 2. Two-level chained dereference field read and mutation (**rr)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_two_level_chained_deref_field_read_and_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        (**rr)'s x ~> 99 >_<\n        (**rr)'s y ~> 188 >_<\n        fr s2 ~> (**rr)'s x +_+ (**rr)'s y >_<\n        fr s1 ~> (*r)'s x +_+ (*r)'s y >_<\n        cooked s2 +_+ s1 +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // (99 + 188) * 3 = 287 * 3 = 861
    assert_differential_parity(source, 861);
}

// ─────────────────────────────────────────────────────────────────────────────
// 3. Triple-level chained dereference field read and mutation (***r3)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_triple_level_chained_deref_field_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        (***r3)'s x ~> 777 >_<\n        (***r3)'s y ~> 888 >_<\n        cooked (***r3)'s x +_+ (***r3)'s y +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // (777 + 888) * 2 = 1665 * 2 = 3330
    assert_differential_parity(source, 3330);
}

// ─────────────────────────────────────────────────────────────────────────────
// 4. Quadruple-level chained dereference read and mutation (****r4)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_quadruple_level_chained_deref_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 1, y: 2 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        jk r4 ~> &jk r3 >_<\n        (****r4)'s x ~> 1234 >_<\n        (****r4)'s y ~> 5678 >_<\n        cooked (****r4)'s x +_+ (****r4)'s y +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // (1234 + 5678) * 2 = 6912 * 2 = 13824
    assert_differential_parity(source, 13824);
}

// ─────────────────────────────────────────────────────────────────────────────
// 5. Penta-level chained dereference read and mutation (*****r5)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_penta_level_chained_deref_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 5, y: 15 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        jk r4 ~> &jk r3 >_<\n        jk r5 ~> &jk r4 >_<\n        (*****r5)'s x ~> 9999 >_<\n        (*****r5)'s y ~> 1111 >_<\n        cooked (*****r5)'s x +_+ (*****r5)'s y +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // (9999 + 1111) * 2 = 11110 * 2 = 22220
    assert_differential_parity(source, 22220);
}

// ─────────────────────────────────────────────────────────────────────────────
// 6. Multi-level scalar dereference and mutation (*****r5 ~> val)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_multilevel_scalar_deref_mutation() {
    let source = "\n    cook main || ~> d-_-b {uwu}\n        jk x ~> 42 >_<\n        jk r1 ~> &jk x >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n        jk r4 ~> &jk r3 >_<\n        jk r5 ~> &jk r4 >_<\n        *****r5 ~> 1337 >_<\n        fr v5 ~> *****r5 >_<\n        fr v4 ~> ****r4 >_<\n        fr v3 ~> ***r3 >_<\n        fr v2 ~> **r2 >_<\n        fr v1 ~> *r1 >_<\n        cooked v5 +_+ v4 +_+ v3 +_+ v2 +_+ v1 +_+ x >_<\n    {owo}\n    ";
    // 1337 * 6 = 8022
    assert_differential_parity(source, 8022);
}

// ─────────────────────────────────────────────────────────────────────────────
// 7. Chained dereference field mutation inside a loop
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_chained_deref_loop_mutation() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 0, y: 0 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        jk i ~> 0 >_<\n        doomscroll i <3 250 {uwu}\n            (**rr)'s x ~> (**rr)'s x +_+ 4 >_<\n            (**rr)'s y ~> (**rr)'s y +_+ 5 >_<\n            i ~> i +_+ 1 >_<\n        {owo}\n        fr via_ref ~> (**rr)'s x +_+ (**rr)'s y >_<\n        cooked via_ref +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // x = 1000, y = 1250; (1000 + 1250) * 2 = 4500
    assert_differential_parity(source, 4500);
}

// ─────────────────────────────────────────────────────────────────────────────
// 8. Three structs with different field offsets accessed via chained derefs
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_three_structs_different_offsets_chained_derefs() {
    let source = "\n    drip S1 {uwu}\n        d-_-b target >_<\n        d-_-b s1_val >_<\n    {owo}\n\n    drip S2 {uwu}\n        d-_-b pad1 >_<\n        d-_-b target >_<\n        d-_-b s2_val >_<\n    {owo}\n\n    drip S3 {uwu}\n        d-_-b pad1 >_<\n        d-_-b pad2 >_<\n        d-_-b pad3 >_<\n        d-_-b target >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk a ~> S1 {| target: 10, s1_val: 20 |} >_<\n        jk b ~> S2 {| pad1: 100, target: 200, s2_val: 300 |} >_<\n        jk c ~> S3 {| pad1: 1000, pad2: 2000, pad3: 3000, target: 4000 |} >_<\n\n        jk ra ~> &jk a >_<\n        jk rb ~> &jk b >_<\n        jk rc ~> &jk c >_<\n\n        jk rra ~> &jk ra >_<\n        jk rrb ~> &jk rb >_<\n        jk rrc ~> &jk rc >_<\n\n        (**rra)'s target ~> 111 >_<\n        (**rrb)'s target ~> 222 >_<\n        (**rrc)'s target ~> 333 >_<\n\n        fr targets ~> (**rra)'s target +_+ (**rrb)'s target +_+ (**rrc)'s target >_<\n        cooked targets +_+ a's s1_val +_+ b's pad1 +_+ b's s2_val +_+ c's pad3 >_<\n    {owo}\n    ";
    // 111 + 222 + 333 + 20 + 100 + 300 + 3000 = 4086
    assert_differential_parity(source, 4086);
}

// ─────────────────────────────────────────────────────────────────────────────
// 9. Nested structs accessed and mutated via chained dereferences
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_nested_struct_chained_deref_deep_mutation() {
    let source = "\n    drip Inner {uwu}\n        d-_-b a >_<\n        d-_-b b >_<\n    {owo}\n\n    drip Middle {uwu}\n        d-_-b m_id >_<\n        Inner inner >_<\n        d-_-b m_tag >_<\n    {owo}\n\n    drip Outer {uwu}\n        d-_-b o_id >_<\n        Middle mid >_<\n        d-_-b o_tag >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk obj ~> Outer {|\n            o_id: 1,\n            mid: Middle {| m_id: 10, inner: Inner {| a: 100, b: 200 |}, m_tag: 300 |},\n            o_tag: 5000\n        |} >_<\n\n        jk r1 ~> &jk obj >_<\n        jk r2 ~> &jk r1 >_<\n\n        (**r2)'s mid's inner's a ~> 1111 >_<\n        (**r2)'s mid's inner's b ~> 2222 >_<\n        (**r2)'s mid's m_tag ~> 3333 >_<\n        (**r2)'s o_tag ~> 4444 >_<\n\n        fr ref_sum ~> (**r2)'s mid's inner's a +_+ (**r2)'s mid's inner's b +_+ (**r2)'s mid's m_tag +_+ (**r2)'s o_tag >_<\n        cooked ref_sum +_+ obj's mid's inner's a +_+ obj's o_id >_<\n    {owo}\n    ";
    // 1111 + 2222 + 3333 + 4444 + 1111 + 1 = 12222
    assert_differential_parity(source, 12222);
}

// ─────────────────────────────────────────────────────────────────────────────
// 10. Interleaved mutations across different reference levels
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_interleaved_mutations_and_reborrows() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r ~> &jk pt >_<\n        jk rr ~> &jk r >_<\n        (**rr)'s x ~> 100 >_<\n        (*r)'s y ~> 200 >_<\n        jk rr2 ~> &jk r >_<\n        (**rr2)'s x ~> (**rr2)'s x +_+ (**rr2)'s y >_<\n        cooked pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // (**rr)->x = 100; (*r)->y = 200; (**rr2)->x = 100 + 200 = 300.
    // pt->x = 300, pt->y = 200. Sum = 500.
    assert_differential_parity(source, 500);
}

// ─────────────────────────────────────────────────────────────────────────────
// 11. Multiple sequential reference chains to the same underlying struct
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_multiple_reference_chains_to_same_struct() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 1, y: 2 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk rr1 ~> &jk r1 >_<\n        (**rr1)'s x ~> 50 >_<\n        fr rx ~> (**rr1)'s x >_<\n        jk r2 ~> &jk pt >_<\n        jk rr2 ~> &jk r2 >_<\n        (**rr2)'s y ~> 60 >_<\n        fr ry ~> (**rr2)'s y >_<\n        cooked rx +_+ ry +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // (50 + 60) * 2 = 220
    assert_differential_parity(source, 220);
}

// ─────────────────────────────────────────────────────────────────────────────
// 12. Function calls with multi-level reference parameters
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_function_calls_with_multilevel_reference_params() {
    let source = "\n    drip Point {uwu}\n        d-_-b x >_<\n        d-_-b y >_<\n    {owo}\n\n    cook mutate_lvl2 |&jk &jk Point rr, d-_-b delta| ~> d-_-b {uwu}\n        (**rr)'s x ~> (**rr)'s x +_+ delta >_<\n        cooked (**rr)'s x >_<\n    {owo}\n\n    cook mutate_lvl3 |&jk &jk &jk Point r3, d-_-b delta| ~> d-_-b {uwu}\n        (***r3)'s y ~> (***r3)'s y +_+ delta >_<\n        cooked (***r3)'s y >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk pt ~> Point {| x: 10, y: 20 |} >_<\n        jk r1 ~> &jk pt >_<\n        jk r2 ~> &jk r1 >_<\n        fr d-_-b new_x ~> mutate_lvl2 r2 / 90 // >_<\n        jk r2b ~> &jk r1 >_<\n        jk r3 ~> &jk r2b >_<\n        fr d-_-b new_y ~> mutate_lvl3 r3 / 80 // >_<\n\n        cooked new_x +_+ new_y +_+ pt's x +_+ pt's y >_<\n    {owo}\n    ";
    // new_x = 100, new_y = 100, pt->x = 100, pt->y = 100 -> 400
    assert_differential_parity(source, 400);
}

// ─────────────────────────────────────────────────────────────────────────────
// 13. Boundary values mutated through triple-level chained dereferences
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn test_diff_boundary_values_chained_mutations() {
    let source = "\n    drip Limits {uwu}\n        d-_-b min_val >_<\n        d-_-b zero_val >_<\n        d-_-b neg_val >_<\n    {owo}\n\n    cook main || ~> d-_-b {uwu}\n        jk lim ~> Limits {| min_val: 0, zero_val: 999, neg_val: 999 |} >_<\n        jk r1 ~> &jk lim >_<\n        jk r2 ~> &jk r1 >_<\n        jk r3 ~> &jk r2 >_<\n\n        (***r3)'s min_val ~> 1000000000 >_<\n        (***r3)'s zero_val ~> 0 >_<\n        (***r3)'s neg_val ~> 0 -_- 500000 >_<\n\n        fr ref_total ~> (***r3)'s min_val +_+ (***r3)'s zero_val +_+ (***r3)'s neg_val >_<\n        cooked ref_total +_+ lim's min_val +_+ lim's neg_val >_<\n    {owo}\n    ";
    // (1000000000 + 0 - 500000) * 2 = 999500000 * 2 = 1999000000
    assert_differential_parity(source, 1999000000);
}
