//! Performance benchmarks for HR-Lang: compilation, FFI, handle registry, interpreter.
//!
//! Run with:
//!   cargo test --release --features codegen -p hr-lang perf_ -- --nocapture
//!
//! These tests focus on the compiled path, Rust FFI boundary overhead,
//! and handle registry (global Mutex<HashMap>) performance.

#[cfg(feature = "codegen")]
use std::os::raw::c_char;
use std::{ffi::CString, time::Instant};

#[cfg(feature = "codegen")]
use hr_lang::codegen;
use hr_lang::{interpreter, lexer, parser};

/// Helper: lex + parse source code into a Program.
fn parse_source(source: &str) -> hr_lang::ast::Program {
    let tokens = lexer::tokenize(source).expect("lex failed");
    parser::parse(tokens).expect("parse failed")
}

// ═══════════════════════════════════════════════════════════════════
//  FFI FUNCTION DECLARATIONS
//  These are #[no_mangle] extern "C" symbols compiled into the test binary
//  from codegen/runtime.rs (JIT mode). We can call them directly.
// ═══════════════════════════════════════════════════════════════════
#[cfg(feature = "codegen")]
extern "C" {
    fn hr_str_concat(a: *const c_char, b: *const c_char) -> *mut c_char;
    fn hr_str_eq(a: *const c_char, b: *const c_char) -> i64;
    fn hr_int_to_str(val: i64) -> *mut c_char;
    fn hr_str_free(ptr: *mut c_char);
    fn hr_str_dup(ptr: *const c_char) -> *mut c_char;
    fn hr_struct_new() -> i64;
    fn hr_struct_set_field(handle: i64, field: *const c_char, value: i64);
    fn hr_struct_get_field(handle: i64, field: *const c_char) -> i64;
    fn hr_clone(handle: i64) -> i64;
}

// ═══════════════════════════════════════════════════════════════════
//  CODEGEN COMPILATION BENCHMARKS
// ═══════════════════════════════════════════════════════════════════

/// Measures LLVM codegen IR emission time for fibonacci.
#[cfg(feature = "codegen")]
#[test]
fn perf_codegen_compile_fibonacci() {
    let source = include_str!("../examples/fibonacci.hr");
    let program = parse_source(source);

    const WARM_UP: usize = 2;
    const ITERATIONS: usize = 10;

    for _ in 0..WARM_UP {
        let ctx = inkwell::context::Context::create();
        let mut cg = codegen::Codegen::new(&ctx, "bench", false);
        cg.compile_program(&program)
            .expect("warmup compile_program");
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let ctx = inkwell::context::Context::create();
        let mut cg = codegen::Codegen::new(&ctx, "bench", false);
        cg.compile_program(&program).expect("compile failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!(
        "Codegen compile (fibonacci): {per_iter_us:.1} µs ({:.2} ms)",
        per_iter_us / 1000.0
    );
    assert!(
        per_iter_us < 100_000.0,
        "Codegen too slow: {per_iter_us:.1} µs"
    );
}

/// Measures LLVM codegen IR emission time for sorting (larger program).
#[cfg(feature = "codegen")]
#[test]
fn perf_codegen_compile_sorting() {
    let source = include_str!("../examples/sorting.hr");
    let program = parse_source(source);

    const WARM_UP: usize = 2;
    const ITERATIONS: usize = 10;

    for _ in 0..WARM_UP {
        let ctx = inkwell::context::Context::create();
        let mut cg = codegen::Codegen::new(&ctx, "bench", false);
        cg.compile_program(&program)
            .expect("warmup compile_program");
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let ctx = inkwell::context::Context::create();
        let mut cg = codegen::Codegen::new(&ctx, "bench", false);
        cg.compile_program(&program).expect("compile failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!(
        "Codegen compile (sorting): {per_iter_us:.1} µs ({:.2} ms)",
        per_iter_us / 1000.0
    );
    assert!(
        per_iter_us < 200_000.0,
        "Codegen too slow: {per_iter_us:.1} µs"
    );
}

// NOTE: perf_codegen_emit_object and perf_codegen_opt_levels tests removed —
// `compile_to_object` is not yet implemented. The current API is
// `codegen::compile` (produces a linked binary, not just an object file).

// ═══════════════════════════════════════════════════════════════════
//  FFI STRING CROSSING OVERHEAD
//  These benchmark the actual extern "C" functions that compiled HR
//  binaries call across the Rust FFI boundary.
// ═══════════════════════════════════════════════════════════════════

/// Measures CString alloc/free cycle throughput (baseline for FFI cost).
#[test]
fn perf_cstring_allocation_throughput() {
    const ITERATIONS: usize = 100_000;
    let test_strings = [
        "hello world",
        "a short string",
        "a somewhat longer string that represents typical HR output messages",
        "x",
        "",
    ];

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        for s in &test_strings {
            let cs = CString::new(*s).unwrap();
            let raw = cs.into_raw();
            unsafe {
                drop(CString::from_raw(raw));
            }
        }
    }
    let elapsed = start.elapsed();
    let total_ops = ITERATIONS * test_strings.len();
    let per_op_ns = elapsed.as_nanos() as f64 / total_ops as f64;

    eprintln!(
        "CString alloc+free: {per_op_ns:.1} ns/op ({total_ops} ops in {:.2} ms)",
        elapsed.as_millis()
    );
    assert!(per_op_ns < 500.0, "CString ops too slow: {per_op_ns:.1} ns");
}

/// Measures str_concat FFI round-trip.
#[cfg(feature = "codegen")]
#[test]
fn perf_str_concat_ffi() {
    const ITERATIONS: usize = 50_000;

    let a = CString::new("Hello, ").unwrap();
    let b = CString::new("World!").unwrap();

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let result = unsafe { hr_str_concat(a.as_ptr(), b.as_ptr()) };
        assert!(!result.is_null());
        unsafe { hr_str_free(result) };
    }
    let elapsed = start.elapsed();
    let per_op_ns = elapsed.as_nanos() as f64 / ITERATIONS as f64;

    eprintln!(
        "FFI str_concat: {per_op_ns:.1} ns/op ({ITERATIONS} ops in {:.2} ms)",
        elapsed.as_millis()
    );
    assert!(per_op_ns < 2000.0, "str_concat too slow: {per_op_ns:.1} ns");
}

/// Measures str_eq FFI round-trip.
#[cfg(feature = "codegen")]
#[test]
fn perf_str_eq_ffi() {
    const ITERATIONS: usize = 200_000;

    let a = CString::new("hello world test string").unwrap();
    let b = CString::new("hello world test string").unwrap();
    let c = CString::new("different string value!").unwrap();

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        std::hint::black_box(unsafe { hr_str_eq(a.as_ptr(), b.as_ptr()) });
        std::hint::black_box(unsafe { hr_str_eq(a.as_ptr(), c.as_ptr()) });
    }
    let elapsed = start.elapsed();
    let total_ops = ITERATIONS * 2;
    let per_op_ns = elapsed.as_nanos() as f64 / total_ops as f64;

    eprintln!(
        "FFI str_eq: {per_op_ns:.1} ns/op ({total_ops} ops in {:.2} ms)",
        elapsed.as_millis()
    );
    assert!(per_op_ns < 500.0, "str_eq too slow: {per_op_ns:.1} ns");
}

/// Measures int_to_str conversion (frequently called during string interpolation).
#[cfg(feature = "codegen")]
#[test]
fn perf_int_to_str_ffi() {
    const ITERATIONS: usize = 100_000;

    let start = Instant::now();
    for i in 0..ITERATIONS as i64 {
        let ptr = unsafe { hr_int_to_str(i) };
        assert!(!ptr.is_null());
        unsafe { hr_str_free(ptr) };
    }
    let elapsed = start.elapsed();
    let per_op_ns = elapsed.as_nanos() as f64 / ITERATIONS as f64;

    eprintln!(
        "FFI int_to_str: {per_op_ns:.1} ns/op ({ITERATIONS} ops in {:.2} ms)",
        elapsed.as_millis()
    );
    assert!(per_op_ns < 500.0, "int_to_str too slow: {per_op_ns:.1} ns");
}

/// Measures str_dup + free (common for pass-by-value string semantics).
#[cfg(feature = "codegen")]
#[test]
fn perf_str_dup_ffi() {
    const ITERATIONS: usize = 100_000;
    let original = CString::new("a typical string value in an HR program").unwrap();

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let dup = unsafe { hr_str_dup(original.as_ptr()) };
        unsafe { hr_str_free(dup) };
    }
    let elapsed = start.elapsed();
    let per_op_ns = elapsed.as_nanos() as f64 / ITERATIONS as f64;

    eprintln!(
        "FFI str_dup+free: {per_op_ns:.1} ns/op ({ITERATIONS} ops in {:.2} ms)",
        elapsed.as_millis()
    );
    assert!(per_op_ns < 500.0, "str_dup too slow: {per_op_ns:.1} ns");
}

/// Measures struct handle operations via JIT runtime (global Mutex<HashMap>).
#[cfg(feature = "codegen")]
#[test]
fn perf_struct_handle_ffi() {
    const ITERATIONS: usize = 10_000;

    let field = CString::new("name").unwrap();
    let value = CString::new("Alice").unwrap();

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let h = unsafe { hr_struct_new() };
        unsafe { hr_struct_set_field(h, field.as_ptr(), value.as_ptr() as i64) };
        let val = unsafe { hr_struct_get_field(h, field.as_ptr()) };
        std::hint::black_box(val); // prevent optimize-away
                                   // Clone the struct
        let h2 = unsafe { hr_clone(h) };
        std::hint::black_box(h2); // prevent optimize-away
    }
    let elapsed = start.elapsed();
    let per_op_ns = elapsed.as_nanos() as f64 / ITERATIONS as f64;

    eprintln!(
        "FFI struct (new+set+get+clone): {per_op_ns:.1} ns/cycle ({ITERATIONS} cycles in {:.2} ms)",
        elapsed.as_millis()
    );
    eprintln!("  Per registry op: {:.1} ns", per_op_ns / 4.0);
    assert!(
        per_op_ns < 50_000.0,
        "Struct handle ops too slow: {per_op_ns:.1} ns"
    );
}

// ═══════════════════════════════════════════════════════════════════
//  FULL PIPELINE CHECK BENCHMARKS
// ═══════════════════════════════════════════════════════════════════

/// Full pipeline: lex → parse → type check → consent check.
#[test]
fn perf_full_check_pipeline() {
    let source = include_str!("../examples/fibonacci.hr");

    const ITERATIONS: usize = 20;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let tokens = lexer::tokenize(source).expect("lex failed");
        let program = parser::parse(tokens).expect("parse failed");
        hr_lang::types::check(&program).expect("type check failed");
        hr_lang::consent::check_consent(&program).expect("consent check failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Full check pipeline (fibonacci): {per_iter_us:.1} µs/iteration");
    assert!(
        per_iter_us < 50_000.0,
        "Check pipeline too slow: {per_iter_us:.1} µs"
    );
}

// ═══════════════════════════════════════════════════════════════════
//  INTERPRETER WORKLOAD BENCHMARKS
//  These characterize different workload patterns to find bottlenecks.
// ═══════════════════════════════════════════════════════════════════

/// Fibonacci with pre-parsed AST (pure interpretation cost).
#[test]
fn perf_interpreted_fibonacci_no_reparse() {
    let source = include_str!("../examples/fibonacci.hr");
    let program = parse_source(source);

    const ITERATIONS: usize = 50;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        interpreter::interpret(&program).expect("interpret failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Interpreted fibonacci (no re-parse): {per_iter_us:.1} µs/iteration");
}

/// Recursive function call overhead: fib(20) = 6765, ~21k calls.
#[test]
fn perf_interpreter_recursive_fib20() {
    // Recursive fib(20) generates ~21k call frames. The Crashout custom-drop
    // feature adds extra stack frames on each scope exit, which overflows the
    // default 8 MB thread stack. Run on a thread with a 16 MB stack.
    const STACK_SIZE: usize = 16 * 1024 * 1024;
    let child = std::thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(|| {
            let source = r#"
cook fib |d-_-b n| ~> d-_-b {uwu}
    vibe n <=3 1 {uwu}
        cooked n >_<
    {owo}
    jk ra ~> fib n -_- 1 // >_<
    jk rb ~> fib n -_- 2 // >_<
    cooked ra +_+ rb >_<
{owo}

jk result ~> fib 20 // >_<
ngl result >_<
"#;

            let program = parse_source(source);

            const ITERATIONS: usize = 5;

            let start = Instant::now();
            for _ in 0..ITERATIONS {
                interpreter::interpret(&program).expect("interpret failed");
            }
            let elapsed = start.elapsed();
            let per_iter_ms = elapsed.as_millis() as f64 / ITERATIONS as f64;

            eprintln!("Interpreter fib 20 // [~21k calls]: {per_iter_ms:.1} ms/iteration");
        })
        .expect("failed to spawn thread");

    child.join().expect("thread panicked");
}

/// Loop-heavy workload: sum 0..1000.
#[test]
fn perf_interpreter_loop_sum() {
    let source = r#"
jk sum ~> 0 >_<
grind i <-- 0..1000 {uwu}
    sum ~> sum +_+ i >_<
{owo}
ngl sum >_<
"#;
    let program = parse_source(source);

    const ITERATIONS: usize = 20;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        interpreter::interpret(&program).expect("interpret failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Interpreter loop 1000 iters //: {per_iter_us:.1} µs/iteration");
}

/// String concatenation workload.
#[test]
fn perf_interpreter_string_concat() {
    // HR-lang concat is o_o (BinOp::Concat)
    let source =
        "jk s ~> {{}} >_<\ngrind i <-- 0..100 {uwu}\n    s ~> s o_o {{x}} >_<\n{owo}\nngl #s >_<\n";
    let program = parse_source(source);

    const ITERATIONS: usize = 20;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        interpreter::interpret(&program).expect("interpret failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Interpreter string concat 100x //: {per_iter_us:.1} µs/iteration");
}

/// Array push/len workload.
#[test]
fn perf_interpreter_array_push() {
    let source = r#"
jk arr ~> [0] >_<
withdraw arr // >_<
grind i <-- 0..500 {uwu}
    yeet arr / i // >_<
{owo}
ngl #arr >_<
"#;
    let program = parse_source(source);

    const ITERATIONS: usize = 20;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        interpreter::interpret(&program).expect("interpret failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Interpreter array push 500x //: {per_iter_us:.1} µs/iteration");
}

/// Hashmap workload.
#[test]
fn perf_interpreter_hashmap_ops() {
    // Use hashmap literal syntax and index-based set
    let source = include_str!("../examples/calculator.hr");
    let program = parse_source(source);

    const ITERATIONS: usize = 20;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        interpreter::interpret(&program).expect("interpret failed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Interpreter calculator program: {per_iter_us:.1} µs/iteration");
}
