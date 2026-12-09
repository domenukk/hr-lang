//! End-to-end release speed & correctness benchmarks across all HR-Lang stages and backends.
//!
//! Run in release mode for empirical speed verification:
//!   cargo test --offline --release --features codegen --test release_speed_benchmarks -- --nocapture --test-threads=2

#[cfg(feature = "codegen")]
use std::ffi::{CStr, CString};
#[cfg(feature = "codegen")]
use std::os::raw::c_char;
use std::{hint::black_box, time::Instant};

use hr_lang::{
    borrow_checker, consent, formatter, interpreter, lexer, optimizer, parser, types, wasm_codegen,
};

#[cfg(feature = "codegen")]
extern "C" {
    fn hr_int_to_str(val: i64) -> *mut c_char;
    fn hr_bool_to_str(val: i64) -> *mut c_char;
    fn hr_str_slice(s: *const c_char, start: i64, end: i64) -> *mut c_char;
    fn hr_str_pad_start(s: *const c_char, width: i64, pad: *const c_char) -> *mut c_char;
    fn hr_str_pad_end(s: *const c_char, width: i64, pad: *const c_char) -> *mut c_char;
    fn hr_str_repeat(s: *const c_char, count: i64) -> *mut c_char;
    fn hr_str_reverse(s: *const c_char) -> *mut c_char;
    fn hr_float_to_str(val: f64) -> *mut c_char;
    fn hr_str_free(ptr: *mut c_char);
}

const SORTING_SRC: &str = include_str!("../examples/sorting.hr");
const CALCULATOR_SRC: &str = include_str!("../examples/calculator.hr");

const FIB20_NO_PRINT_SRC: &str = r#"
cook fib |d-_-b n| ~> d-_-b {uwu}
    vibe n <=3 1 {uwu}
        cooked n >_<
    {owo}
    jk ra ~> fib n -_- 1 // >_<
    jk rb ~> fib n -_- 2 // >_<
    cooked ra +_+ rb >_<
{owo}

fib 20 // >_<
"#;

const WHILE_LOOP_10K_SRC: &str = r#"
jk acc ~> 0 >_<
jk i ~> 0 >_<
doomscroll i <3 10000 {uwu}
    acc ~> acc +_+ i >_<
    i ~> i +_+ 1 >_<
{owo}
acc >_<
"#;

const STRUCT_METHOD_1K_SRC: &str = r#"
drip Counter {uwu}
    d-_-b value >_<
    d-_-b step >_<
{owo}

lock_in Counter {uwu}
    cook bump |me, d-_-b delta| ~> d-_-b {uwu}
        my value ~> my value +_+ my step +_+ delta >_<
        cooked my value >_<
    {owo}
{owo}

jk c ~> Counter {| value: 0, step: 2 |} >_<
jk total ~> 0 >_<
grind i <-- 0..1000 {uwu}
    total ~> total +_+ c's bump i // >_<
{owo}
total >_<
"#;

#[cfg(feature = "codegen")]
const HOT_JIT_CALLS_SRC: &str = r#"
cook mix_step |d-_-b x, d-_-b round| ~> d-_-b {uwu}
    jk v ~> x +_+ round >_<
    jk k ~> 0 >_<
    doomscroll k <3 50 {uwu}
        v ~> (v *_* 3 +_+ k) %_% 1000003 >_<
        k ~> k +_+ 1 >_<
    {owo}
    cooked v >_<
{owo}

jk state ~> 7 >_<
grind r <-- 0..200 {uwu}
    state ~> mix_step state / r // >_<
{owo}
state >_<
"#;

#[test]
fn bench_frontend_and_static_analysis_stages() {
    const WARMUP: usize = 5;
    const ITERS: usize = 50;

    let combined_src = format!("{SORTING_SRC}\n{CALCULATOR_SRC}");

    for _ in 0..WARMUP {
        let toks = lexer::tokenize(black_box(&combined_src)).expect("lex failed");
        let mut prog = parser::parse(toks).expect("parse failed");
        types::check(&prog).expect("type check failed");
        consent::check_consent(&prog).expect("consent check failed");
        borrow_checker::check_program(&prog).expect("borrow check failed");
        optimizer::optimize(&mut prog);
        black_box(&prog);
    }

    let t_lex = Instant::now();
    let mut sample_tokens = Vec::new();
    for _ in 0..ITERS {
        sample_tokens = lexer::tokenize(black_box(&combined_src)).expect("lex failed");
        black_box(&sample_tokens);
    }
    let lex_us = t_lex.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;

    let t_parse = Instant::now();
    let mut sample_prog = hr_lang::ast::Program { items: Vec::new() };
    for _ in 0..ITERS {
        let toks = sample_tokens.clone();
        sample_prog = parser::parse(black_box(toks)).expect("parse failed");
        black_box(&sample_prog);
    }
    let parse_us = t_parse.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;

    let t_types = Instant::now();
    for _ in 0..ITERS {
        types::check(black_box(&sample_prog)).expect("type check failed");
    }
    let types_us = t_types.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;

    let t_consent = Instant::now();
    for _ in 0..ITERS {
        consent::check_consent(black_box(&sample_prog)).expect("consent check failed");
    }
    let consent_us = t_consent.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;

    let t_borrow = Instant::now();
    for _ in 0..ITERS {
        borrow_checker::check_program(black_box(&sample_prog)).expect("borrow check failed");
    }
    let borrow_us = t_borrow.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;

    let unopt_prog = sample_prog.clone();
    let t_opt = Instant::now();
    for _ in 0..ITERS {
        let mut p = unopt_prog.clone();
        optimizer::optimize(&mut p);
        black_box(&p);
    }
    let opt_us = t_opt.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;

    let t_fmt = Instant::now();
    for _ in 0..ITERS {
        let formatted = formatter::format_source(black_box(SORTING_SRC));
        assert!(!formatted.is_empty());
        black_box(formatted);
    }
    let fmt_us = t_fmt.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;

    eprintln!("STAGE_BENCH lex_combined_us={lex_us:.2}");
    eprintln!("STAGE_BENCH parse_combined_us={parse_us:.2}");
    eprintln!("STAGE_BENCH types_combined_us={types_us:.2}");
    eprintln!("STAGE_BENCH consent_combined_us={consent_us:.2}");
    eprintln!("STAGE_BENCH borrow_combined_us={borrow_us:.2}");
    eprintln!("STAGE_BENCH optimizer_combined_us={opt_us:.2}");
    eprintln!("STAGE_BENCH formatter_sorting_us={fmt_us:.2}");

    assert!(lex_us < 50_000.0);
    assert!(parse_us < 50_000.0);
    assert!(types_us < 50_000.0);
    assert!(consent_us < 50_000.0);
    assert!(borrow_us < 50_000.0);
}

#[test]
fn bench_interpreter_hot_workloads() {
    let fib_prog = {
        let toks = lexer::tokenize(FIB20_NO_PRINT_SRC).expect("lex fib");
        let mut p = parser::parse(toks).expect("parse fib");
        optimizer::optimize(&mut p);
        p
    };
    let while_prog = {
        let toks = lexer::tokenize(WHILE_LOOP_10K_SRC).expect("lex while");
        let mut p = parser::parse(toks).expect("parse while");
        optimizer::optimize(&mut p);
        p
    };
    let struct_prog = {
        let toks = lexer::tokenize(STRUCT_METHOD_1K_SRC).expect("lex struct");
        let mut p = parser::parse(toks).expect("parse struct");
        optimizer::optimize(&mut p);
        p
    };

    // Warm up and verify exact outputs
    let fib_val = interpreter::interpret(&fib_prog).expect("fib20 failed");
    assert_eq!(format!("{fib_val}"), "6765");
    let while_val = interpreter::interpret(&while_prog).expect("while10k failed");
    assert_eq!(format!("{while_val}"), "49995000");
    let struct_val = interpreter::interpret(&struct_prog).expect("struct1k failed");
    assert!(matches!(struct_val, interpreter::value::Value::Int(n) if n > 0));

    const FIB_ITERS: usize = 10;
    let t_fib = Instant::now();
    for _ in 0..FIB_ITERS {
        let v = interpreter::interpret(black_box(&fib_prog)).expect("fib20");
        black_box(v);
    }
    let fib20_us = t_fib.elapsed().as_secs_f64() * 1_000_000.0 / FIB_ITERS as f64;

    const WHILE_ITERS: usize = 25;
    let t_while = Instant::now();
    for _ in 0..WHILE_ITERS {
        let v = interpreter::interpret(black_box(&while_prog)).expect("while10k");
        black_box(v);
    }
    let while10k_us = t_while.elapsed().as_secs_f64() * 1_000_000.0 / WHILE_ITERS as f64;

    const STRUCT_ITERS: usize = 25;
    let t_struct = Instant::now();
    for _ in 0..STRUCT_ITERS {
        let v = interpreter::interpret(black_box(&struct_prog)).expect("struct1k");
        black_box(v);
    }
    let struct1k_us = t_struct.elapsed().as_secs_f64() * 1_000_000.0 / STRUCT_ITERS as f64;

    eprintln!("STAGE_BENCH interp_fib20_us={fib20_us:.2}");
    eprintln!("STAGE_BENCH interp_while10k_us={while10k_us:.2}");
    eprintln!("STAGE_BENCH interp_struct_method1k_us={struct1k_us:.2}");
}

#[test]
fn bench_wasm_binary_codegen() {
    let wasm_src = r#"
cook compute_checksum |d-_-b limit| ~> d-_-b {uwu}
    jk acc ~> 1 >_<
    jk i ~> 1 >_<
    doomscroll i <=3 limit {uwu}
        acc ~> (acc *_* 31 +_+ i) &> 2147483647 >_<
        i ~> i +_+ 1 >_<
    {owo}
    cooked acc >_<
{owo}
"#;

    let bytes = wasm_codegen::compile_source_to_wasm(wasm_src).expect("wasm compile failed");
    assert_eq!(&bytes[..4], b"\0asm");

    const ITERS: usize = 100;
    let t0 = Instant::now();
    for _ in 0..ITERS {
        let out =
            wasm_codegen::compile_source_to_wasm(black_box(wasm_src)).expect("wasm compile failed");
        black_box(out);
    }
    let wasm_us = t0.elapsed().as_secs_f64() * 1_000_000.0 / ITERS as f64;
    eprintln!("STAGE_BENCH wasm_codegen_us={wasm_us:.2}");
    assert!(wasm_us < 50_000.0);
}

#[cfg(feature = "codegen")]
#[test]
fn bench_adaptive_jit_and_runtime_str_ops() {
    let hot_prog = {
        let toks = lexer::tokenize(HOT_JIT_CALLS_SRC).expect("lex hot");
        let mut p = parser::parse(toks).expect("parse hot");
        optimizer::optimize(&mut p);
        p
    };

    let interp_ref = interpreter::interpret(&hot_prog).expect("interp hot");
    let mut jit_cache = hr_lang::jit::JitCache::new();
    // Prime JIT compilation over first run (crosses 50-call threshold and compiles mix_step)
    let jit_first = interpreter::interpret_with_jit(&hot_prog, &mut jit_cache).expect("jit warm");
    assert_eq!(format!("{interp_ref}"), format!("{jit_first}"));

    const HOT_ITERS: usize = 10;
    let t_interp = Instant::now();
    for _ in 0..HOT_ITERS {
        let v = interpreter::interpret(black_box(&hot_prog)).expect("interp hot");
        black_box(v);
    }
    let hot_interp_us = t_interp.elapsed().as_secs_f64() * 1_000_000.0 / HOT_ITERS as f64;

    let t_jit = Instant::now();
    for _ in 0..HOT_ITERS {
        let v = interpreter::interpret_with_jit(black_box(&hot_prog), &mut jit_cache)
            .expect("jit warm");
        black_box(v);
    }
    let hot_jit_us = t_jit.elapsed().as_secs_f64() * 1_000_000.0 / HOT_ITERS as f64;

    const STR_ITERS: usize = 100_000;
    let sample_str =
        CString::new("The quick brown fox jumps over the lazy dog in HR-OS").expect("cstring");
    let pad_str = CString::new("0").expect("pad");

    let t_slice = Instant::now();
    for _ in 0..STR_ITERS {
        let p = unsafe { hr_str_slice(black_box(sample_str.as_ptr()), 4, 19) };
        assert!(!p.is_null());
        unsafe { hr_str_free(p) };
    }
    let slice_ns = t_slice.elapsed().as_nanos() as f64 / STR_ITERS as f64;

    let t_pad = Instant::now();
    for _ in 0..STR_ITERS {
        let p = unsafe { hr_str_pad_start(black_box(pad_str.as_ptr()), 16, pad_str.as_ptr()) };
        assert!(!p.is_null());
        unsafe { hr_str_free(p) };
    }
    let pad_ns = t_pad.elapsed().as_nanos() as f64 / STR_ITERS as f64;

    let t_float = Instant::now();
    for i in 0..STR_ITERS {
        let p = unsafe { hr_float_to_str(black_box((i as f64) * 0.25 + 1.5)) };
        assert!(!p.is_null());
        unsafe { hr_str_free(p) };
    }
    let float_ns = t_float.elapsed().as_nanos() as f64 / STR_ITERS as f64;

    eprintln!("STAGE_BENCH hot_mix_interp_us={hot_interp_us:.2}");
    eprintln!("STAGE_BENCH hot_mix_jit_warm_us={hot_jit_us:.2}");
    eprintln!("STAGE_BENCH ffi_str_slice_ns={slice_ns:.2}");
    eprintln!("STAGE_BENCH ffi_str_pad_start_ns={pad_ns:.2}");
    eprintln!("STAGE_BENCH ffi_float_to_str_ns={float_ns:.2}");
}

#[cfg(feature = "codegen")]
unsafe fn take_c_string(ptr: *mut c_char) -> String {
    assert!(!ptr.is_null(), "expected non-null runtime C string");
    let s = unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .expect("valid UTF-8")
        .to_string();
    unsafe { hr_str_free(ptr) };
    s
}

#[cfg(feature = "codegen")]
#[test]
fn test_runtime_string_ffi_edge_cases_and_utf8() {
    unsafe {
        assert_eq!(take_c_string(hr_int_to_str(0)), "0");
        assert_eq!(take_c_string(hr_int_to_str(-1)), "-1");
        assert_eq!(
            take_c_string(hr_int_to_str(i64::MAX)),
            "9223372036854775807"
        );
        assert_eq!(
            take_c_string(hr_int_to_str(i64::MIN)),
            "-9223372036854775808"
        );
        assert_eq!(take_c_string(hr_bool_to_str(1)), "love");
        assert_eq!(take_c_string(hr_bool_to_str(0)), "nah");

        let ascii = CString::new("abcdef").expect("ascii");
        assert_eq!(take_c_string(hr_str_slice(ascii.as_ptr(), 1, 4)), "bcd");
        assert_eq!(take_c_string(hr_str_slice(ascii.as_ptr(), -5, 2)), "ab");
        assert_eq!(take_c_string(hr_str_slice(ascii.as_ptr(), 4, 99)), "ef");
        assert_eq!(take_c_string(hr_str_slice(ascii.as_ptr(), 5, 2)), "");

        let utf8 = CString::new("a🗿é🦀z").expect("utf8");
        assert_eq!(take_c_string(hr_str_slice(utf8.as_ptr(), 1, 4)), "🗿é🦀");
        assert_eq!(take_c_string(hr_str_slice(utf8.as_ptr(), 0, 99)), "a🗿é🦀z");
        assert_eq!(take_c_string(hr_str_reverse(utf8.as_ptr())), "z🦀é🗿a");

        let pad_emoji = CString::new("⭐").expect("pad emoji");
        let core = CString::new("é7").expect("core");
        assert_eq!(
            take_c_string(hr_str_pad_start(core.as_ptr(), 5, pad_emoji.as_ptr())),
            "⭐⭐⭐é7"
        );
        assert_eq!(
            take_c_string(hr_str_pad_end(core.as_ptr(), 4, pad_emoji.as_ptr())),
            "é7⭐⭐"
        );
        assert_eq!(
            take_c_string(hr_str_repeat(pad_emoji.as_ptr(), 3)),
            "⭐⭐⭐"
        );
        assert_eq!(take_c_string(hr_str_repeat(pad_emoji.as_ptr(), 0)), "");
        assert_eq!(take_c_string(hr_str_repeat(pad_emoji.as_ptr(), -3)), "");
    }
}

#[test]
fn test_interpreter_struct_writeback_crashout_and_mutability_guards() {
    // 1. Struct method mutation with active Crashout trait impl (exercises clone writeback path)
    let crashout_src = r#"
drip Guarded {uwu}
    d-_-b count >_<
{owo}

lock_in Guarded's Crashout {uwu}
    cook on_crashout |me| {uwu}
        ngl {{drop:}} o_o my count ~~~> $_$ >_<
    {owo}
{owo}

lock_in Guarded {uwu}
    cook add |me, d-_-b delta| ~> d-_-b {uwu}
        my count ~> my count +_+ delta >_<
        cooked my count >_<
    {owo}
{owo}

jk g ~> Guarded {| count: 10 |} >_<
jk r1 ~> g's add 5 // >_<
jk r2 ~> g's add 7 // >_<
ngl r1 +_+ r2 +_+ g's count >_<
"#;
    let toks = lexer::tokenize(crashout_src).expect("lex crashout");
    let prog = parser::parse(toks).expect("parse crashout");
    let mut env = interpreter::env::Env::new();
    interpreter::interpret_with_env(&prog, &mut env).expect("run crashout");
    assert!(
        env.get_output().iter().any(|line| line == "59"),
        "expected 15 + 22 + 22 = 59 in output, got: {:?}",
        env.get_output()
    );

    // 2. Immutable `fr` struct variable must still reject in-place field assignment
    let immut_src = r#"
drip Boxed {uwu}
    d-_-b v >_<
{owo}
fr b ~> Boxed {| v: 1 |} >_<
b's v ~> 2 >_<
"#;
    let immut_prog = parser::parse(lexer::tokenize(immut_src).expect("lex")).expect("parse");
    let err = interpreter::interpret(&immut_prog).expect_err("fr struct field mutation must fail");
    assert!(
        err[0].message.contains("immutable"),
        "unexpected error: {}",
        err[0].message
    );
}

#[cfg(feature = "codegen")]
#[test]
fn test_warm_jit_cache_dispatches_on_first_call_below_threshold() {
    let warm_prog = {
        let toks = lexer::tokenize(HOT_JIT_CALLS_SRC).expect("lex");
        let mut p = parser::parse(toks).expect("parse");
        optimizer::optimize(&mut p);
        p
    };
    let mut jit_cache = hr_lang::jit::JitCache::new();
    let warm_res =
        interpreter::interpret_with_jit(&warm_prog, &mut jit_cache).expect("prime cache");
    std::hint::black_box(warm_res);
    assert!(
        jit_cache.has("mix_step"),
        "mix_step must be compiled in JitCache"
    );

    // Second program calls `mix_step` only 3 times (< 50 threshold), which still hits the warm
    // native trampoline immediately on call #1 and produces identical results to the interpreter.
    let short_src = r#"
cook mix_step |d-_-b x, d-_-b round| ~> d-_-b {uwu}
    jk v ~> x +_+ round >_<
    jk k ~> 0 >_<
    doomscroll k <3 50 {uwu}
        v ~> (v *_* 3 +_+ k) %_% 1000003 >_<
        k ~> k +_+ 1 >_<
    {owo}
    cooked v >_<
{owo}

jk s ~> 7 >_<
s ~> mix_step s / 0 // >_<
s ~> mix_step s / 1 // >_<
s ~> mix_step s / 2 // >_<
s >_<
"#;
    let short_prog = parser::parse(lexer::tokenize(short_src).expect("lex")).expect("parse");
    let expected = interpreter::interpret(&short_prog).expect("interp short");
    let actual =
        interpreter::interpret_with_jit(&short_prog, &mut jit_cache).expect("warm jit short");
    assert_eq!(format!("{expected}"), format!("{actual}"));
}

#[test]
fn test_dense_borrow_checker_wide_multiword_bitset_and_cli_bench() {
    // Declare 72 distinct local variables (> 64 bits -> multi-word BitSet liveness & ownership)
    let mut body_lines = String::from("cook wide_fn |d-_-b seed| ~> d-_-b {uwu}\n");
    for idx in 0..72 {
        body_lines.push_str(&format!("    jk v{idx} ~> seed +_+ {idx} >_<\n"));
    }
    body_lines.push_str("    fr r0 ~> &v0 >_<\n    fr r71 ~> &v71 >_<\n");
    body_lines.push_str("    cooked (*r0) +_+ (*r71) +_+ v35 >_<\n{owo}\nwide_fn 10 // >_<\n");

    let toks = lexer::tokenize(&body_lines).expect("lex wide_fn");
    let prog = parser::parse(toks).expect("parse wide_fn");
    types::check(&prog).expect("typecheck wide_fn");
    consent::check_consent(&prog).expect("consent wide_fn");
    borrow_checker::check_program(&prog).expect("borrow wide_fn");
    let val = interpreter::interpret(&prog).expect("interpret wide_fn");
    assert_eq!(format!("{val}"), "136");

    // Verify `hr-lang bench` CLI runs cleanly with p50/min reporting on sorting.hr
    let cli = hr_lang::cli::Cli {
        command: hr_lang::cli::Command::Bench {
            file: "examples/sorting.hr".to_string(),
            iterations: 3,
        },
    };
    assert_eq!(hr_lang::cli::run_cli(cli), Ok(()));
}

#[test]
fn test_optimizer_linear_scaling_on_deeply_nested_control_flow() {
    // 22-level nested `vibe` (`if`/`else`) block: an O(2^D) double-pass would traverse >4.1M nodes;
    // linear O(D) single-pass completes in microseconds.
    let mut nested = String::from("cook deep_vibe |d-_-b x| ~> d-_-b {uwu}\n    jk acc ~> x >_<\n");
    for d in 0..22 {
        nested.push_str(&format!(
            "    vibe acc </3 {d} {{uwu}}\n        acc ~> acc +_+ (1 +_+ 2) >_<\n"
        ));
    }
    for d in (0..22).rev() {
        nested.push_str(&format!(
            "    {{owo}} mid {{uwu}}\n        acc ~> acc +_+ {d} >_<\n    {{owo}}\n"
        ));
    }
    nested.push_str("    cooked acc >_<\n{owo}\ndeep_vibe 50 // >_<\n");

    let toks = lexer::tokenize(&nested).expect("lex deep_vibe");
    let prog = parser::parse(toks).expect("parse deep_vibe");
    let t0 = Instant::now();
    for _ in 0..20 {
        let mut p = prog.clone();
        optimizer::optimize(&mut p);
        black_box(&p);
    }
    let avg_us = t0.elapsed().as_secs_f64() * 1_000_000.0 / 20.0;
    eprintln!("STAGE_BENCH optimizer_deep22_us={avg_us:.2}");
    assert!(
        avg_us < 5_000.0,
        "22-level nested optimizer pass took {avg_us:.2} us (expected O(D) < 5,000 us)"
    );
}

#[test]
fn test_fast_path_soundness_overflow_recursion_and_fmt_guards() {
    let eval_src = |src: &str| {
        let toks = lexer::tokenize(src).expect("lex");
        let prog = parser::parse(toks).expect("parse");
        interpreter::interpret(&prog)
    };

    // 1. Checked overflow & div-by-zero inside IntFnIr
    let fn_ovf = eval_src(
        "cook boom |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a *_* b >_< {owo}\n\
         boom 4000000000 / 4000000000 // >_<\n",
    )
    .expect_err("IntFnIr mul overflow must trap");
    assert!(fn_ovf[0].message.contains("overflow"));

    let fn_div0 = eval_src(
        "cook d0 |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a /_/ b >_< {owo}\n\
         d0 10 / 0 // >_<\n",
    )
    .expect_err("IntFnIr div by zero must trap");
    assert!(fn_div0[0].message.contains("zero"));

    let fn_shift = eval_src(
        "cook sh |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a <<> b >_< {owo}\n\
         sh 1 / 64 // >_<\n",
    )
    .expect_err("IntFnIr shift >= 64 must trap");
    assert!(fn_shift[0].message.contains("Shift amount"));

    // 2. Recursion limit inside IntFnIr SelfCall1
    let fn_rec = eval_src(
        "cook inf |d-_-b n| ~> d-_-b {uwu} cooked 1 +_+ inf n +_+ 1 // >_< {owo}\n\
         inf 0 // >_<\n",
    )
    .expect_err("IntFnIr recursion >= 30 must trap");
    assert!(fn_rec[0].message.contains("Recursion limit"));

    // 3. Checked overflow inside tight `doomscroll` loop
    let wh_ovf = eval_src(
        "jk x ~> 1 >_< jk i ~> 0 >_<\n\
         doomscroll i <3 70 {uwu} x ~> x *_* 2 >_< i ~> i +_+ 1 >_< {owo}\n",
    )
    .expect_err("tight while overflow must trap");
    assert!(wh_ovf[0].message.contains("overflow"));

    // 4. Checked overflow inside in-place struct method loop
    let meth_ovf = eval_src(
        "drip Acc {uwu} d-_-b v >_< {owo}\n\
         lock_in Acc {uwu}\n\
             cook dbl |me, d-_-b k| ~> d-_-b {uwu}\n\
                 my v ~> my v *_* 2 +_+ k >_< cooked my v >_<\n\
             {owo}\n\
         {owo}\n\
         jk a ~> Acc {| v: 1 |} >_< jk s ~> 0 >_<\n\
         grind i <-- 0..70 {uwu} s ~> s +_+ a's dbl i // >_< {owo}\n",
    )
    .expect_err("self method overflow must trap");
    assert!(meth_ovf[0].message.contains("overflow"));

    // 5. Single-pass fmt::format must not inject `{}` from arg 1 into arg 2
    let fmt_val = eval_src("fmt's format {{a={} b={}}} / {{x{}y}} / 99 // >_<\n")
        .expect("fmt::format single-pass");
    assert_eq!(format!("{fmt_val}"), "a=x{}y b=99");

    // 6. Verify hr_float_to_str & pad parity against std Display across dyadic & decimal edge cases
    #[cfg(feature = "codegen")]
    unsafe {
        for &v in &[
            0.0,
            -0.0,
            0.0625,
            -0.0625,
            0.125,
            0.1875,
            0.25,
            0.375,
            0.5,
            0.75,
            0.9375,
            -42.625,
            0.1,
            0.3,
            12345.6789,
            -900_000_000_000.0,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
        ] {
            assert_eq!(take_c_string(hr_float_to_str(v)), format!("{v}"));
        }
        let empty = CString::new("").expect("empty");
        let hi = CString::new("hi").expect("hi");
        assert_eq!(
            take_c_string(hr_str_pad_start(hi.as_ptr(), 5, empty.as_ptr())),
            "   hi"
        );
        assert_eq!(
            take_c_string(hr_str_pad_end(hi.as_ptr(), 5, std::ptr::null())),
            "hi   "
        );
    }
}
