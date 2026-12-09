//! Standalone CLI binary for HR-Lang → Sega Mega Drive (M68000) cross-compilation.
//!
//! Supports both the GCC (`libgccjit` / `m68k-elf-gcc`) and LLVM (`inkwell`) backends:
//!   hr-megadrive <input.hr> -o <output.o>
//!   hr-megadrive --backend gcc <input.hr> -o <output.o>
//!   hr-megadrive --backend gcc --emit-asm <input.hr> -o <output.s>
//!   hr-megadrive --backend llvm --emit-ir <input.hr> -o <output.ll>

use std::{path::Path, time::Instant};

use clap::{Parser, ValueEnum};
use colored::Colorize;

/// Compiler backend selection for Mega Drive M68000 codegen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum BackendArg {
    /// GCC (`libgccjit` / `m68k-elf`) backend.
    Gcc,
    /// LLVM (`inkwell` / `m68k-unknown-none-elf`) backend.
    Llvm,
}

impl Default for BackendArg {
    fn default() -> Self {
        match std::env::var("HR_MEGADRIVE_BACKEND") {
            Ok(env_val) => {
                if env_val.eq_ignore_ascii_case("gcc") {
                    return BackendArg::Gcc;
                }
                if env_val.eq_ignore_ascii_case("llvm") {
                    return BackendArg::Llvm;
                }
                eprintln!(
                    "warning: ignoring unrecognized HR_MEGADRIVE_BACKEND='{env_val}' (expected 'gcc' or 'llvm')"
                );
            }
            Err(std::env::VarError::NotPresent) => {}
            Err(std::env::VarError::NotUnicode(raw)) => {
                eprintln!("warning: HR_MEGADRIVE_BACKEND is not valid UTF-8: {raw:?}");
            }
        }
        #[cfg(feature = "codegen")]
        {
            BackendArg::Gcc
        }
        #[cfg(not(feature = "codegen"))]
        {
            BackendArg::Gcc
        }
    }
}

/// 🎮 HR-Lang → Sega Mega Drive (M68K) cross-compiler (GCC & LLVM backends).
#[derive(Parser)]
#[command(
    name = "hr-megadrive",
    version = env!("CARGO_PKG_VERSION"),
    about = "🎮 HR-Lang → Sega Mega Drive cross-compiler (GCC libgccjit & LLVM M68K backends)"
)]
struct Cli {
    /// Source .hr file.
    file: String,

    /// Output file (default: <input>.o, <input>.s with --emit-asm, or <input>.ll with --emit-ir).
    #[arg(short, long)]
    output: Option<String>,

    /// Compiler backend (`gcc` or `llvm`).
    #[arg(long, value_enum)]
    backend: Option<BackendArg>,

    /// Emit LLVM IR (.ll) or GCC GIMPLE instead of M68K object file.
    #[arg(long)]
    emit_ir: bool,

    /// Emit Motorola 68000 GNU assembly (.s) instead of M68K object file.
    #[arg(long)]
    emit_asm: bool,
}

impl BackendArg {
    fn resolve(explicit: Option<Self>) -> Self {
        if let Some(b) = explicit {
            return b;
        }
        Self::default()
    }
}

fn main() {
    let cli = Cli::parse();
    let backend = BackendArg::resolve(cli.backend);

    let ext = if cli.emit_ir {
        ".ll"
    } else if cli.emit_asm {
        ".s"
    } else {
        ".o"
    };
    let output_path = cli.output.unwrap_or_else(|| {
        let base = match cli.file.strip_suffix(".hr") {
            Some(stem) => stem,
            None => &cli.file,
        };
        format!("{base}{ext}")
    });

    eprintln!(
        "{}",
        format!(
            "🎮 Cross-compiling for Sega Mega Drive (M68K, backend={backend:?})... this is gonna be retro af"
        )
        .cyan()
    );

    let raw_source = match std::fs::read_to_string(&cli.file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("💀 Failed to read {}: {e}", cli.file);
            std::process::exit(1);
        }
    };

    let base_dir = Path::new(&cli.file).parent();
    let source = match hr_lang::resolver::expand_includes_and_builtins(&raw_source, base_dir) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ {e}");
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

    let search_path = base_dir.map(|p| p.to_path_buf());
    let start = Instant::now();

    let result = match backend {
        BackendArg::Gcc => {
            if cli.emit_ir {
                eprintln!("⚙️  Generating M68K GCC GIMPLE dump...");
                hr_lang::gcc::dump_gimple_to_file(
                    &program,
                    &output_path,
                    hr_lang::gcc::GccOptLevel::O2,
                    hr_lang::gcc::GccTargetArch::M68k,
                    search_path,
                )
            } else {
                let kind_label = if cli.emit_asm {
                    "assembly"
                } else {
                    "object file"
                };
                eprintln!("⚙️  Generating M68K {kind_label} via GCC (libgccjit)...");
                hr_lang::gcc::compile_file_for_megadrive_gcc(
                    &cli.file,
                    &output_path,
                    hr_lang::gcc::GccOptLevel::O2,
                    cli.emit_asm,
                )
            }
        }
        BackendArg::Llvm => compile_with_llvm(&program, &output_path, cli.emit_ir, search_path),
    };

    match result {
        Ok(()) => {
            let elapsed = start.elapsed();
            let kind = if cli.emit_ir {
                "IR"
            } else if cli.emit_asm {
                "M68K assembly"
            } else {
                "M68K object"
            };
            eprintln!(
                "✅ Built {kind} ({backend:?}): ./{output_path} in {:.2}s — link with m68k-elf-gcc / m68k-elf-ld to make a ROM! 🎮",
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

#[cfg(feature = "codegen")]
fn compile_with_llvm(
    program: &hr_lang::ast::Program,
    output_path: &str,
    emit_ir: bool,
    search_path: Option<std::path::PathBuf>,
) -> hr_lang::error::HrResult<()> {
    if emit_ir {
        eprintln!("⚙️  Generating M68K LLVM IR...");
        hr_lang::codegen::m68k::emit_ir_with_search_path(
            program,
            output_path,
            hr_lang::codegen::m68k::TargetArch::M68k,
            search_path,
        )
    } else {
        eprintln!("⚙️  Generating M68K object file via LLVM...");
        hr_lang::codegen::m68k::compile_for_megadrive_with_search_path(
            program,
            output_path,
            hr_lang::codegen::OptLevel::O2,
            search_path,
        )
    }
}

#[cfg(not(feature = "codegen"))]
fn compile_with_llvm(
    _program: &hr_lang::ast::Program,
    _output_path: &str,
    _emit_ir: bool,
    _search_path: Option<std::path::PathBuf>,
) -> hr_lang::error::HrResult<()> {
    Err(vec![hr_lang::error::HrError::new(
        hr_lang::error::ErrorKind::Io,
        "LLVM backend requested (--backend llvm), but hr-megadrive was built without `--features codegen`. Use `--backend gcc` instead.",
        None,
    )])
}
