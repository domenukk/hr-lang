//! Standalone CLI binary for HR-Lang → AArch64 cross-compilation.
//!
//! This follows the same pattern as `hr-megadrive` for the M68K backend.
//!
//! Usage:
//!   hr-aarch64 <input.hr> -o <output.o>
//!   hr-aarch64 --emit-ir <input.hr> -o <output.ll>

#[cfg(not(feature = "codegen"))]
fn main() {
    eprintln!(
        "❌ hr-aarch64 requires the `codegen` feature. Build with: cargo build --features codegen"
    );
    std::process::exit(1);
}

#[cfg(feature = "codegen")]
use std::{path::Path, time::Instant};

#[cfg(feature = "codegen")]
use clap::Parser;
#[cfg(feature = "codegen")]
use colored::Colorize;

/// 🦾 HR-Lang → AArch64 (ARM64) cross-compiler.
#[cfg(feature = "codegen")]
#[derive(Parser)]
#[command(
    name = "hr-aarch64",
    version = env!("CARGO_PKG_VERSION"),
    about = "🦾 HR-Lang → AArch64 cross-compiler (ARM64/LLVM backend)"
)]
struct Cli {
    /// Source .hr file.
    file: String,

    /// Output file (default: <input>.o or <input>.ll with --emit-ir).
    #[arg(short, long)]
    output: Option<String>,

    /// Emit LLVM IR (.ll) instead of AArch64 object file.
    #[arg(long)]
    emit_ir: bool,
}

#[cfg(feature = "codegen")]
fn main() {
    let cli = Cli::parse();

    let ext = if cli.emit_ir { ".ll" } else { ".o" };
    let output_path = cli.output.unwrap_or_else(|| {
        let base = match cli.file.strip_suffix(".hr") {
            Some(stem) => stem,
            None => &cli.file,
        };
        format!("{base}{ext}")
    });

    eprintln!(
        "{}",
        "🦾 Cross-compiling for AArch64 (ARM64)... bare metal incoming".cyan()
    );

    let source = match std::fs::read_to_string(&cli.file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("💀 Failed to read {}: {e}", cli.file);
            std::process::exit(1);
        }
    };

    let tokens = match hr_lang::lexer::tokenize(&source) {
        Ok(t) => t,
        Err(errs) => {
            for e in &errs {
                eprintln!("❌ {e}");
            }
            std::process::exit(1);
        }
    };

    let program = match hr_lang::parser::parse(tokens) {
        Ok(p) => p,
        Err(errs) => {
            for e in &errs {
                eprintln!("❌ {e}");
            }
            std::process::exit(1);
        }
    };

    eprintln!(
        "{}",
        "🔥 Consent verified — everyone agreed to this. no cap 🧢".green()
    );

    let search_path = Path::new(&cli.file).parent().map(|p| p.to_path_buf());
    let start = Instant::now();

    let result = if cli.emit_ir {
        eprintln!("⚙️  Generating AArch64 LLVM IR...");
        hr_lang::codegen::m68k::emit_ir_with_search_path(
            &program,
            &output_path,
            hr_lang::codegen::m68k::TargetArch::AArch64,
            search_path,
        )
    } else {
        eprintln!("⚙️  Generating AArch64 object file via LLVM...");
        hr_lang::codegen::aarch64::compile_for_aarch64_with_search_path(
            &program,
            &output_path,
            hr_lang::codegen::OptLevel::O2,
            search_path,
        )
    };

    match result {
        Ok(()) => {
            let elapsed = start.elapsed();
            let kind = if cli.emit_ir {
                "LLVM IR"
            } else {
                "AArch64 object"
            };
            eprintln!(
                "✅ Built {kind}: ./{output_path} in {:.2}s — link with aarch64 linker script for bare-metal! 🦾",
                elapsed.as_secs_f64()
            );
        }
        Err(errs) => {
            for e in &errs {
                eprintln!("❌ {e}");
            }
            std::process::exit(1);
        }
    }
}
