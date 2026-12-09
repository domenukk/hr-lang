//! Performance benchmark tests for HR-Lang compiler components.
//!
//! These tests measure parser, lexer, and interpreter throughput.
//! Run with: `cargo test --release --features codegen -p hr-lang benchmark_ -- --nocapture`

use std::time::Instant;

use hr_lang::{interpreter, lexer, parser};

/// Helper: lex + parse source code into a Program.
fn parse_source(source: &str) -> hr_lang::ast::Program {
    let tokens = lexer::tokenize(source).expect("lex failed");
    parser::parse(tokens).expect("parse failed")
}

// ── Lexer throughput ────────────────────────────────────────────────

/// Measures how fast the lexer can tokenize the server source (~735 lines).
#[test]
fn benchmark_lexer_throughput_server() {
    let source = include_str!("../projects/hr-nginx/server.hr");
    let line_count = source.lines().count();

    const WARM_UP: usize = 5;
    const ITERATIONS: usize = 50;

    // Warm up
    for _ in 0..WARM_UP {
        let tokens = lexer::tokenize(source).expect("warmup lex should succeed");
        std::hint::black_box(tokens);
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let tokens = lexer::tokenize(source).expect("lexer should not fail on valid source");
        // Prevent the compiler from optimizing away the work.
        assert!(!tokens.is_empty());
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;
    let lines_per_sec = (line_count as f64 / per_iter_us) * 1_000_000.0;

    eprintln!(
        "Lexer: {:.1} µs/iteration ({} lines), {:.0} lines/sec",
        per_iter_us, line_count, lines_per_sec
    );
    // Sanity: lexing 735 lines should take less than 10ms
    assert!(
        per_iter_us < 10_000.0,
        "Lexer too slow: {per_iter_us:.1} µs"
    );
}

/// Measures lexer throughput on a tiny file to see per-invocation overhead.
#[test]
fn benchmark_lexer_throughput_hello() {
    let source = include_str!("../examples/hello.hr");
    let line_count = source.lines().count();

    const ITERATIONS: usize = 500;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let tokens = lexer::tokenize(source).expect("lexer should not fail");
        assert!(!tokens.is_empty());
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!(
        "Lexer (hello): {:.1} µs/iteration ({} lines)",
        per_iter_us, line_count
    );
    assert!(per_iter_us < 1_000.0, "Lexer too slow on hello.hr");
}

// ── Parser throughput ───────────────────────────────────────────────

/// Measures how fast the parser can parse the server source.
#[test]
fn benchmark_parser_throughput_server() {
    let source = include_str!("../projects/hr-nginx/server.hr");
    let line_count = source.lines().count();

    const WARM_UP: usize = 3;
    const ITERATIONS: usize = 30;

    for _ in 0..WARM_UP {
        std::hint::black_box(parse_source(source));
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let program = parse_source(source);
        assert!(!program.items.is_empty());
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;
    let lines_per_sec = (line_count as f64 / per_iter_us) * 1_000_000.0;

    eprintln!(
        "Parser (lex+parse): {:.1} µs/iteration ({} lines), {:.0} lines/sec",
        per_iter_us, line_count, lines_per_sec
    );
    // Parsing 735 lines should take less than 50ms
    assert!(
        per_iter_us < 50_000.0,
        "Parser too slow: {per_iter_us:.1} µs"
    );
}

// ── Interpreter throughput ──────────────────────────────────────────

/// Measures interpreter throughput on a compute-intensive example (fibonacci).
#[test]
fn benchmark_interpreter_fibonacci() {
    let source = include_str!("../examples/fibonacci.hr");

    const WARM_UP: usize = 2;
    const ITERATIONS: usize = 20;

    for _ in 0..WARM_UP {
        let program = parse_source(source);
        let res = interpreter::interpret(&program).expect("warmup fibonacci should succeed");
        std::hint::black_box(res);
    }

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let program = parse_source(source);
        let result = interpreter::interpret(&program);
        assert!(result.is_ok(), "fibonacci should succeed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Interpreter (fibonacci): {:.1} µs/iteration", per_iter_us);
    // Fibonacci computation should complete in under 100ms per run
    assert!(
        per_iter_us < 100_000.0,
        "Interpreter too slow: {per_iter_us:.1} µs"
    );
}

/// Measures full pipeline (lex + parse + interpret) on the fizzbuzz example.
#[test]
fn benchmark_full_pipeline_fizzbuzz() {
    let source = include_str!("../examples/fizzbuzz.hr");

    const ITERATIONS: usize = 20;

    let start = Instant::now();
    for _ in 0..ITERATIONS {
        let program = parse_source(source);
        let result = interpreter::interpret(&program);
        assert!(result.is_ok(), "fizzbuzz should succeed");
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_micros() as f64 / ITERATIONS as f64;

    eprintln!("Full pipeline (fizzbuzz): {:.1} µs/iteration", per_iter_us);
    assert!(
        per_iter_us < 50_000.0,
        "Pipeline too slow: {per_iter_us:.1} µs"
    );
}
