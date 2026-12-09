//! Interactive REPL and benchmark subcommands for the HR-Lang CLI.

use std::time::Instant;

use colored::Colorize;

use super::{print_errors, read_source};
use crate::{error::HrResult, interpreter, lexer, parser};

// ── REPL ─────────────────────────────────────────────────────────

pub(super) fn cmd_repl() -> Result<(), i32> {
    eprintln!(
        "{}",
        r#"
   ╔══════════════════════════════════════════════════════════════╗
   ║                                                              ║
   ║   █  █ █▀▀▄     █     ▄▀▄ █▄ █ ▄▀▀     █▀▀█ █▀▀ █▀▀▄ █    ║
   ║   █▀▀█ █▀▀▄  ▀  █     █▀█ █ ▀█ █ ▀▄     █▀▀▄ █▀▀ █▀▀  █    ║
   ║   █  █ █  █     █▄▄█ █ █ █  █  ▀▄▄     █  █ █▄▄ █    █▄▄  ║
   ║                                                              ║
   ║   Welcome to HR-Lang REPL v0.1.0                             ║
   ║   "Where every bug is a workplace incident" 🏢               ║
   ║                                                              ║
   ║   Type 'help' for the employee handbook.                     ║
   ║   Type 'dip' to clock out.                                ║
   ║                                                              ║
   ╚══════════════════════════════════════════════════════════════╝
"#
        .cyan()
        .bold()
    );
    eprintln!("{}", "📋 HR Notice: All interactions in this REPL are being monitored. Anything you type can and will be used against you in your performance review.".yellow());
    eprintln!();

    let mut env = interpreter::env::Env::new();

    loop {
        let prompt = format!("{} ", "HR>".green().bold());
        if !super::write_stdout_gracefully(&prompt)? {
            return Ok(());
        }

        let mut input = String::new();
        match std::io::stdin().read_line(&mut input) {
            Ok(0) => {
                eprintln!(
                    "{}",
                    "👋 Your resignation has been accepted. Please return your badge and laptop."
                        .cyan()
                );
                return Ok(());
            }
            Ok(_) => {}
            Err(e) => {
                eprintln!("{} Read error: {e}", "📁".red());
                continue;
            }
        }

        let trimmed = input.trim();
        if trimmed.is_empty() {
            continue;
        }

        match trimmed {
            "dip" => {
                eprintln!(
                    "{}",
                    "👋 Your resignation has been accepted. Please return your badge and laptop."
                        .cyan()
                );
                return Ok(());
            }
            "quit" | "exit" => {
                eprintln!("{}", "🚫 You can't quit — you're FIRED! (Just kidding. Type 'dip' to actually leave.)".red().bold());
                continue;
            }
            "help" => {
                print_repl_help();
                continue;
            }
            "raise" | "promotion" => {
                eprintln!("{}", "📋 Your request for a raise/promotion has been forwarded to /dev/null. Thank you for your patience.".yellow());
                continue;
            }
            "coffee" | "break" => {
                eprintln!("{}", "☕ Break denied. HR reminds you that coffee breaks are a privilege, not a right. Back to coding.".yellow());
                continue;
            }
            "sudo" => {
                eprintln!("{}", "🔒 Nice try. HR has logged this unauthorized escalation attempt. Your manager has been notified.".red());
                continue;
            }
            "hello" | "hi" | "hey" => {
                eprintln!("{}", "👔 Please maintain professional boundaries. This is a workplace, not a social club.".cyan());
                continue;
            }
            "42" => {
                eprintln!("{}", "📊 Correct. That IS the answer to the ultimate question of Life, the Universe, and Everything. HR approves.".green());
                continue;
            }
            _ => {}
        }

        match eval_repl_line(trimmed, &mut env) {
            Ok(val) => {
                let display = format!("{val}");
                if display != crate::lexer::token::LIT_TYPE_VOID {
                    let line = format!("{}\n", display.bright_white());
                    if !super::write_stdout_gracefully(&line)? {
                        return Ok(());
                    }
                }
            }
            Err(errs) => print_errors(&errs),
        }
    }
}

fn print_repl_help() {
    eprintln!(
        "{}",
        "╔════════════════════════════════════════════════════╗".cyan()
    );
    eprintln!(
        "{}",
        "║          📋 HR-Lang Employee Handbook              ║".cyan()
    );
    eprintln!(
        "{}",
        "╠════════════════════════════════════════════════════╣".cyan()
    );
    eprintln!(
        "║ {}  Define a variable (immutable) ║",
        "fr d-_-b x ~> 42 >_<".bright_white()
    );
    eprintln!(
        "║ {}    Define a variable (mutable)  ║",
        "jk x ~> 42 >_<   ".bright_white()
    );
    eprintln!(
        "║ {}        Print a value             ║",
        "ngl expr >_<     ".bright_white()
    );
    eprintln!(
        "║ {}       Define a function             ║",
        "cook f || ..  ".bright_white()
    );
    eprintln!(
        "║ {}       If/else                    ║",
        "vibe cond ...... ".bright_white()
    );
    eprintln!(
        "║ {}    Loop constructs             ║",
        "grind / doomscroll .. ".bright_white()
    );
    eprintln!(
        "{}",
        "╠════════════════════════════════════════════════════╣".cyan()
    );
    eprintln!("║ {} Clock out of the REPL            ║", "'dip'".yellow());
    eprintln!(
        "║ {} Show this handbook               ║",
        "'help'  ".yellow()
    );
    eprintln!(
        "{}",
        "╚════════════════════════════════════════════════════╝".cyan()
    );
}

pub(crate) fn eval_repl_line(
    line: &str,
    env: &mut interpreter::env::Env,
) -> HrResult<interpreter::value::Value> {
    let tokens = lexer::tokenize(line)?;
    let mut program = parser::parse(tokens)?;
    crate::middle::desugar_templates_and_normalize_types(&mut program.items);
    crate::middle::weave_stans_in_items(&mut program.items);
    interpreter::interpret_with_env(&program, env)
}

// ── Bench ────────────────────────────────────────────────────────

pub(super) fn cmd_bench(file: &str, iterations: usize) -> Result<(), i32> {
    if iterations == 0 {
        eprintln!(
            "{}",
            "❌ Benchmark requires --iterations >= 1 (0 iterations isn't a benchmark bestie!)"
                .red()
        );
        return Err(1);
    }

    eprintln!(
        "{}",
        "🗿 HR-Lang Performance Review™ — Let's see how fast this code cooks...".bold()
    );
    eprintln!();

    let source = read_source(file)?;

    let compile_start = Instant::now();
    let tokens = lexer::tokenize(&source).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let mut program = parser::parse(tokens).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let search_path = std::path::Path::new(file)
        .parent()
        .map(std::path::Path::to_path_buf);
    let mut resolver = crate::resolver::Resolver::new(search_path);
    resolver.resolve(&mut program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::middle::desugar_templates_and_normalize_types(&mut program.items);
    crate::types::check(&program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::consent::check_consent(&program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::borrow_checker::check_program(&program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    crate::middle::weave_stans_in_items(&mut program.items);
    let compile_time = compile_start.elapsed();

    let opt_start = Instant::now();
    crate::optimizer::optimize_for_checked_interp(&mut program);
    let opt_time = opt_start.elapsed();

    let mut iter_samples = Vec::with_capacity(iterations.min(10_000));
    let exec_start = Instant::now();
    for i in 0..iterations {
        let t_iter = Instant::now();
        if let Err(errs) = interpreter::interpret(&program) {
            print_errors(&errs);
            return Err(1);
        }
        if i < 10_000 {
            iter_samples.push(t_iter.elapsed());
        }
    }
    let exec_time = exec_start.elapsed();

    print_bench_results(
        file,
        iterations,
        compile_time,
        opt_time,
        exec_time,
        &mut iter_samples,
    );
    Ok(())
}

fn funny_speed_comparison(micros: u128) -> &'static str {
    match micros {
        0..=10 => "Faster than you mass-close Jira tickets on a Friday! ⚡",
        11..=100 => "Quicker than an intern's first 'git push --force'! 🏎️",
        101..=1_000 => "Speedier than a recruiter ghosting you after round 3! 👻",
        1_001..=10_000 => "About as fast as the office WiFi on a good day! 📶",
        10_001..=100_000 => "Slower than a stand-up that should've been an email! 📧",
        100_001..=1_000_000 => "Taking longer than HR's response to your complaint! 📋",
        _ => "This code needs therapy, a vacation, and a complete rewrite. 🚨",
    }
}

fn print_bench_results(
    file: &str,
    iterations: usize,
    compile_time: std::time::Duration,
    opt_time: std::time::Duration,
    exec_time: std::time::Duration,
    iter_samples: &mut [std::time::Duration],
) {
    let clamped_iters = iterations.max(1);
    let denom = if clamped_iters > u32::MAX as usize {
        u32::MAX
    } else {
        clamped_iters as u32
    };
    let avg_exec = exec_time / denom;
    iter_samples.sort_unstable();
    let p50_exec = if iter_samples.is_empty() {
        avg_exec
    } else {
        iter_samples[iter_samples.len() / 2]
    };
    let min_exec = match iter_samples.first().copied() {
        Some(first) => first,
        None => avg_exec,
    };
    let avg_micros = p50_exec.as_micros();
    let comparison = funny_speed_comparison(avg_micros);

    let total_ms = exec_time.as_secs_f64() * 1000.0;
    let ops_per_sec = if exec_time.as_secs_f64() > 0.0 {
        iterations as f64 / exec_time.as_secs_f64()
    } else {
        f64::INFINITY
    };

    let report = format!(
        "\n{}\n{}\n{}\n║  {}:  {:<41}║\n║  {}:  {:<41}║\n{}\n\
         ║  {}:  {:<41}║\n║  {}:  {:<41}║\n║  {}:  {:<41}║\n\
         ║  {}:  {:<41}║\n║  {}:  {:<41}║\n║  {}:  {:<41}║\n\
         {}\n║  📊 {:<52}║\n{}\n║  {:<55}║\n{}\n\n",
        "╔══════════════════════════════════════════════════════════╗".cyan(),
        "║  🗿 HR-Lang Performance Review™  — Annual Benchmark     ║"
            .cyan()
            .bold(),
        "╠══════════════════════════════════════════════════════════╣".cyan(),
        "File       ".yellow(),
        file,
        "Iterations ".yellow(),
        format!("{iterations}"),
        "╠══════════════════════════════════════════════════════════╣".cyan(),
        "Parse time ".green(),
        format!("{compile_time:.2?}"),
        "Optimize   ".green(),
        format!("{opt_time:.2?}"),
        "Total exec ".green(),
        format!("{exec_time:.2?} ({total_ms:.1}ms)"),
        "Avg/iter   ".green(),
        format!("{avg_exec:.2?}"),
        "Median p50 ".green(),
        format!("{p50_exec:.2?} (min {min_exec:.2?})"),
        "Ops/sec    ".green(),
        format!("{ops_per_sec:.0}"),
        "╠══════════════════════════════════════════════════════════╣".cyan(),
        comparison,
        "╠══════════════════════════════════════════════════════════╣".cyan(),
        match avg_micros {
            0..=50 => "⭐⭐⭐⭐⭐ OUTSTANDING — This code slaps fr fr!",
            51..=500 => "⭐⭐⭐⭐  EXCEEDS EXPECTATIONS — Faster than your ex moved on!",
            501..=5_000 => "⭐⭐⭐   MEETS EXPECTATIONS — Works on my machine.",
            5_001..=50_000 => {
                "⭐⭐    NEEDS IMPROVEMENT — Have you tried turning it off and on again?"
            }
            _ => "⭐     CRITICAL — This code is on a SLOB and its desk has been moved to the parking lot.",
        },
        "╚══════════════════════════════════════════════════════════╝".cyan(),
    );
    if let Err(code) = super::write_stdout_gracefully(&report) {
        eprintln!("warning: failed to write benchmark report to stdout (exit code {code})");
    }
}
