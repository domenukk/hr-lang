//! Standalone CLI runner for Harness 1 (`fuzz_hr_pipeline`):
//! coverage-guided `LibAFL` Nautilus grammar and differential fuzzer for HR-Lang.

use std::process::ExitCode;

use hr_fuzz::{hr_grammar::run_hr_pipeline_fuzzer, parse_fuzz_iters_env, registered_sancov_guards};

const DEFAULT_PIPELINE_ITERS: usize = 500;
const PIPELINE_RNG_SEED: u64 = 0x4852_F022_2026;

fn main() -> ExitCode {
    let iters = match parse_fuzz_iters_env(DEFAULT_PIPELINE_ITERS) {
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

    let stats = match run_hr_pipeline_fuzzer(iters, PIPELINE_RNG_SEED) {
        Ok(s) => s,
        Err(err) => {
            eprintln!("fuzz_hr_pipeline error: {err}");
            return ExitCode::from(1);
        }
    };

    println!(
        "fuzz_hr_pipeline: rounds={} executions={} seeds={} corpus_size={} covered_edges={} sancov_guards={} diff_checks={} objectives={}",
        stats.rounds,
        stats.executions,
        stats.seed_count,
        stats.corpus_size,
        stats.covered_edges,
        registered_sancov_guards(),
        stats.differential_checks,
        stats.objectives
    );

    if stats.objectives > 0 || stats.covered_edges == 0 || stats.corpus_size <= stats.seed_count {
        eprintln!("fuzz_hr_pipeline invariant failure: {stats:?}");
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
