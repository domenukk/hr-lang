//! Standalone CLI runner for Harness 2 (`fuzz_wasm_translate`):
//! coverage-guided `LibAFL` havoc fuzzer for `hr_wasm` validation and translation.

use std::process::ExitCode;

use hr_fuzz::{parse_fuzz_iters_env, registered_sancov_guards, run_wasm_translate_fuzzer};

const DEFAULT_WASM_ITERS: usize = 500;
const WASM_RNG_SEED: u64 = 0x5741_534D_2026;

fn main() -> ExitCode {
    let iters = match parse_fuzz_iters_env(DEFAULT_WASM_ITERS) {
        Ok(n) if n > 0 => n,
        Ok(_) => {
            eprintln!("FUZZ_ITERS must be greater than 0");
            return ExitCode::from(2);
        }
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };

    let stats = match run_wasm_translate_fuzzer(iters, WASM_RNG_SEED) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("fuzz_wasm_translate error: {err}");
            return ExitCode::from(1);
        }
    };

    println!(
        "fuzz_wasm_translate: rounds={} executions={} seeds={} corpus_size={} covered_edges={} sancov_guards={} objectives={}",
        stats.rounds,
        stats.executions,
        stats.seed_count,
        stats.corpus_size,
        stats.covered_edges,
        registered_sancov_guards(),
        stats.objectives
    );

    if stats.objectives > 0 || stats.covered_edges == 0 || stats.corpus_size <= stats.seed_count {
        eprintln!("fuzz_wasm_translate invariant failure: {stats:?}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
