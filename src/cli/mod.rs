//! CLI for HR-Lang: build, run, repl, check, fmt, ast, lint, bench, init, doc, test subcommands.

mod repl_bench;
mod tools;

use std::{path::Path, time::Instant};

use clap::{Parser, Subcommand};
use colored::Colorize;
pub use tools::*;

use crate::{interpreter, lexer, linter, parser};

/// 🗿 HR-Lang Compiler — Gen-Z / Gen-Alpha × Anti-LLM Systems Programming.
#[derive(Parser)]
#[command(
    name = "hr-lang",
    version = env!("CARGO_PKG_VERSION"),
    about = "🗿 HR-Lang — Gen-Z / Gen-Alpha × Anti-LLM Systems Programming"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Selects which JIT tier `hr-lang jit` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum JitTier {
    /// Prefer fast Tier-1 `cit` + Cranelift MIR JIT, falling back to LLVM MCJIT when needed.
    Auto,
    /// Require Tier-1 `cit` + Cranelift `0.138` W^X MIR JIT (`--features cit-jit`).
    Cit,
    /// Require Tier-2 LLVM 21 `-O2` MCJIT (`--features codegen`).
    Llvm,
}

/// Available subcommands.
#[derive(Subcommand)]
pub enum Command {
    /// Build a .hr source file into a native binary or object.
    Build {
        /// Source file path.
        file: String,
        /// Output binary name (default: derived from input).
        #[arg(short, long)]
        output: Option<String>,
        /// Compiler backend (`gcc` or `llvm`).
        #[arg(long)]
        backend: Option<String>,
        /// Target architecture (`native`, `aarch64`, `m68k`, or `wasm`).
        #[arg(long)]
        target: Option<String>,
        /// Target CPU microarchitecture (e.g. `native`, `x86-64-v3`, `apple-m1`).
        #[arg(long = "target-cpu", value_name = "CPU")]
        target_cpu: Option<String>,
        /// Emit LLVM IR (.ll) instead of compiling to a native binary.
        #[arg(long = "emit-llvm")]
        emit_llvm: bool,
        /// Emit GNU assembly (.s) instead of compiling to a native binary.
        #[arg(long = "emit-asm")]
        emit_asm: bool,
        /// Emit an object file (.o) instead of linking a native binary.
        #[arg(long = "emit-obj")]
        emit_obj: bool,
        /// Compile to WebAssembly (.wasm) instead of a native binary.
        #[arg(long = "emit-wasm")]
        emit_wasm: bool,
        /// Compile via shared typed CFG MIR to 64-bit WebAssembly (.wasm: i64, f64, closures, Crashout).
        #[arg(long = "emit-wasm64")]
        emit_wasm64: bool,
        /// Emit verified & optimized textual HR-MIR (.mir) instead of a native binary.
        #[arg(long = "emit-mir")]
        emit_mir: bool,
        /// Emit DWARFv4 debug information in LLVM outputs (disabled by default for faster release builds).
        #[arg(short = 'g', long = "debug-info")]
        debug_info: bool,
    },
    /// Run a .hr source file (interpret or JIT).
    Run {
        /// Source file path.
        file: String,
        /// Enable adaptive JIT compilation of hot functions (`cit-jit` and/or `codegen`).
        #[arg(
            long,
            help = "JIT-compile hot functions for better performance (requires cit-jit or codegen feature)"
        )]
        jit: bool,
    },
    /// JIT-compile and execute a .hr source file (Tier-1 `cit` Cranelift or Tier-2 LLVM MCJIT).
    Jit {
        /// Source file path.
        file: String,
        /// JIT execution tier (`auto`, `cit`, or `llvm`).
        #[arg(long, value_enum, default_value_t = JitTier::Auto)]
        tier: JitTier,
    },
    /// Start an interactive REPL.
    Repl,
    /// Type-check and consent-check a source file without running.
    Check {
        /// Source file path.
        file: String,
    },
    /// Auto-format a .hr source file (or check formatting with `--check`).
    Fmt {
        /// Source file path.
        file: String,
        /// Verify that the file is already formatted without modifying it on disk.
        #[arg(long)]
        check: bool,
    },
    /// Dump the AST of a source file.
    Ast {
        /// Source file path.
        file: String,
    },
    /// Lint a .hr source file for style and quality issues.
    Lint {
        /// Source file path.
        file: String,
    },
    /// Benchmark a .hr source file.
    Bench {
        /// Source file path.
        file: String,
        /// Number of iterations (default: 1000).
        #[arg(short, long, default_value = "1000")]
        iterations: usize,
    },
    /// Scaffold a new HR-Lang project.
    Init {
        /// Project name (will be used as the directory name).
        name: String,
    },
    /// Generate markdown documentation from a .hr source file.
    Doc {
        /// Source file path.
        file: String,
    },
    /// Run test functions (names starting with test_ or probe_) in .hr files.
    Test {
        /// Optional source file path (defaults to finding all .hr files).
        file: Option<String>,
    },
    /// Export HR-Lang functions configured in hookups.toml as a Rust library crate.
    Export {
        /// Path to hookups.toml manifest (default: hookups.toml).
        #[arg(short, long, default_value = "hookups.toml")]
        manifest: String,
    },
    /// Start the Language Server Protocol (LSP) server on stdin/stdout.
    #[cfg(feature = "lsp")]
    Lsp,
}

/// Runs the CLI with parsed arguments.
pub fn run_cli(cli: Cli) -> Result<(), i32> {
    match cli.command {
        Command::Build {
            file,
            output,
            backend,
            target,
            target_cpu,
            emit_llvm,
            emit_asm,
            emit_obj,
            emit_wasm,
            emit_wasm64,
            emit_mir,
            debug_info,
        } => cmd_build(
            &file,
            output.as_deref(),
            BuildOptions {
                backend: backend.as_deref(),
                target: target.as_deref(),
                target_cpu: target_cpu.as_deref(),
                emit_llvm,
                emit_asm,
                emit_obj,
                emit_wasm,
                emit_wasm64,
                emit_mir,
                debug_info,
            },
        ),
        Command::Run { file, jit } => cmd_run(&file, jit),
        Command::Jit { file, tier } => cmd_jit(&file, tier),
        Command::Repl => repl_bench::cmd_repl(),
        Command::Check { file } => cmd_check(&file),
        Command::Fmt { file, check } => cmd_fmt(&file, check),
        Command::Ast { file } => cmd_ast(&file),
        Command::Lint { file } => cmd_lint(&file),
        Command::Bench { file, iterations } => repl_bench::cmd_bench(&file, iterations),
        Command::Init { name } => cmd_init(&name),
        Command::Doc { file } => cmd_doc(&file),
        Command::Test { file } => cmd_test(file.as_deref()),
        Command::Export { manifest } => cmd_export(&manifest),
        #[cfg(feature = "lsp")]
        Command::Lsp => cmd_lsp(),
    }
}

// ── LSP ──────────────────────────────────────────────────────────

#[cfg(feature = "lsp")]
fn cmd_lsp() -> Result<(), i32> {
    eprintln!(
        "{}",
        "🧠 LSP server going live... your editor's about to get an upgrade fr fr 💅"
            .cyan()
            .bold()
    );
    let rt = tokio::runtime::Runtime::new().map_err(|e| {
        eprintln!("💀 Failed to start async runtime: {e}");
        1
    })?;
    rt.block_on(crate::lsp::run_server());
    Ok(())
}

// ── Build ────────────────────────────────────────────────────────

struct BuildOptions<'a> {
    backend: Option<&'a str>,
    target: Option<&'a str>,
    target_cpu: Option<&'a str>,
    emit_llvm: bool,
    emit_asm: bool,
    emit_obj: bool,
    emit_wasm: bool,
    emit_wasm64: bool,
    emit_mir: bool,
    debug_info: bool,
}

fn validate_target_cpu(raw: Option<&str>) -> Result<Option<&str>, i32> {
    let Some(cpu) = raw else { return Ok(None) };
    let valid = !cpu.is_empty()
        && !cpu.starts_with('-')
        && cpu
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'+'));
    if !valid {
        eprintln!(
            "❌ Invalid --target-cpu '{cpu}'. Expected a CPU name such as 'native' or 'x86-64-v3'."
        );
        return Err(1);
    }
    Ok(Some(cpu))
}

/// Writes `content` to `writer` without panicking on `io::ErrorKind::BrokenPipe`.
pub fn write_stream_gracefully(
    writer: &mut impl std::io::Write,
    content: &str,
) -> Result<bool, i32> {
    match writer.write_all(content.as_bytes()) {
        Ok(()) => match writer.flush() {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(false),
            Err(e) => {
                eprintln!("📁 Output write error: {e}");
                Err(1)
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => {
            eprintln!("📁 Output write error: {e}");
            Err(1)
        }
    }
}

/// Writes `content` to stdout without panicking on `BrokenPipe`.
pub fn write_stdout_gracefully(content: &str) -> Result<bool, i32> {
    let stdout = std::io::stdout();
    let mut handle = stdout.lock();
    write_stream_gracefully(&mut handle, content)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectedBackend {
    Gcc,
    Llvm,
    Wasm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelectedTarget {
    Native,
    Aarch64,
    M68k,
    Wasm,
    Wasm64,
}

fn parse_backend_option(raw: Option<&str>) -> Result<Option<SelectedBackend>, i32> {
    let Some(b) = raw else { return Ok(None) };
    if b.eq_ignore_ascii_case("gcc") {
        Ok(Some(SelectedBackend::Gcc))
    } else if b.eq_ignore_ascii_case("llvm") {
        Ok(Some(SelectedBackend::Llvm))
    } else if b.eq_ignore_ascii_case("wasm") || b.eq_ignore_ascii_case("wasm32") {
        Ok(Some(SelectedBackend::Wasm))
    } else {
        eprintln!("❌ Unknown --backend '{b}'. Supported backends: gcc, llvm, wasm, wasm32.");
        Err(1)
    }
}

fn parse_target_option(raw: Option<&str>) -> Result<Option<SelectedTarget>, i32> {
    let Some(t) = raw else { return Ok(None) };
    if t.eq_ignore_ascii_case("native") {
        Ok(Some(SelectedTarget::Native))
    } else if t.eq_ignore_ascii_case("aarch64") || t.eq_ignore_ascii_case("arm64") {
        Ok(Some(SelectedTarget::Aarch64))
    } else if t.eq_ignore_ascii_case("m68k") {
        Ok(Some(SelectedTarget::M68k))
    } else if t.eq_ignore_ascii_case("wasm64") {
        Ok(Some(SelectedTarget::Wasm64))
    } else if t.eq_ignore_ascii_case("wasm") || t.eq_ignore_ascii_case("wasm32") {
        Ok(Some(SelectedTarget::Wasm))
    } else {
        eprintln!(
            "❌ Unknown --target '{t}'. Supported targets: native, aarch64, m68k, wasm, wasm32, wasm64."
        );
        Err(1)
    }
}

fn cmd_build(file: &str, output: Option<&str>, opts: BuildOptions<'_>) -> Result<(), i32> {
    let parsed_backend = parse_backend_option(opts.backend)?;
    let parsed_target = parse_target_option(opts.target)?;
    let validated_cpu = validate_target_cpu(opts.target_cpu)?;
    if parsed_backend == Some(SelectedBackend::Llvm) && !cfg!(feature = "codegen") {
        eprintln!("❌ --backend llvm requires building hr-lang with `--features codegen`.");
        return Err(1);
    }
    if parsed_backend == Some(SelectedBackend::Llvm) && parsed_target == Some(SelectedTarget::M68k)
    {
        eprintln!("❌ --target m68k is only supported with `--backend gcc`.");
        return Err(1);
    }

    let use_wasm64 = opts.emit_wasm64 || parsed_target == Some(SelectedTarget::Wasm64);
    let use_wasm = opts.emit_wasm
        || parsed_backend == Some(SelectedBackend::Wasm)
        || parsed_target == Some(SelectedTarget::Wasm);

    let output_path = output.map(String::from).unwrap_or_else(|| {
        let stem = match file.strip_suffix(".hr") {
            Some(s) => s,
            None => file,
        };
        stem.to_string()
    });

    if output.is_none() {
        let effective_output = if use_wasm && !output_path.ends_with(".wasm") {
            format!("{output_path}.wasm")
        } else {
            output_path.clone()
        };
        let overwrites_input = Path::new(&effective_output) == Path::new(file)
            || match (
                std::fs::canonicalize(file),
                std::fs::canonicalize(&effective_output),
            ) {
                (Ok(in_canon), Ok(out_canon)) => in_canon == out_canon,
                _ => false,
            };
        if overwrites_input {
            eprintln!(
                "❌ Refusing to overwrite input source file '{file}': derived default output path '{effective_output}' resolves to the input file. Pass `-o <output>` or use a `.hr` source extension."
            );
            return Err(1);
        }
    }

    eprintln!(
        "{}",
        "🗿 Compiling... locking in on your source code...".cyan()
    );
    let source = read_source(file)?;
    let program = if opts.emit_mir || use_wasm64 || use_wasm {
        compile_pipeline_for_mir(&source, file)?
    } else {
        compile_pipeline(&source, file)?
    };

    eprintln!(
        "{}",
        "🔥 Consent verified — everyone agreed to this. no cap 🧢".green()
    );

    let use_gcc = match parsed_backend {
        Some(SelectedBackend::Gcc) => true,
        Some(SelectedBackend::Llvm | SelectedBackend::Wasm) => false,
        None => {
            !cfg!(feature = "codegen")
                || (opts.emit_asm && parsed_target != Some(SelectedTarget::Aarch64))
                || parsed_target == Some(SelectedTarget::M68k)
        }
    };

    if opts.emit_mir {
        cmd_emit_mir(&output_path, &program)
    } else if use_wasm64 {
        cmd_emit_wasm64(&output_path, &program)
    } else if use_wasm {
        cmd_emit_wasm(&output_path, &program)
    } else if opts.emit_llvm {
        cmd_emit_llvm(file, &output_path, program, parsed_target, opts.debug_info)
    } else if opts.emit_asm && !use_gcc {
        cmd_emit_asm_llvm(file, &output_path, program, parsed_target, opts.debug_info)
    } else if parsed_target == Some(SelectedTarget::Aarch64) && !use_gcc {
        cmd_emit_obj(file, &output_path, program, parsed_target, opts.debug_info)
    } else if use_gcc {
        cmd_build_gcc(
            file,
            &output_path,
            program,
            parsed_target,
            validated_cpu,
            opts.emit_asm,
            opts.emit_obj,
        )
    } else if opts.emit_obj {
        cmd_emit_obj(file, &output_path, program, parsed_target, opts.debug_info)
    } else {
        cmd_build_backend(file, &output_path, program, validated_cpu, opts.debug_info)
    }
}

fn format_built_path(output_path: &str) -> String {
    if Path::new(output_path).is_absolute()
        || output_path.starts_with("./")
        || output_path.starts_with("../")
    {
        output_path.to_string()
    } else {
        format!("./{output_path}")
    }
}

fn cmd_build_gcc(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target: Option<SelectedTarget>,
    target_cpu: Option<&str>,
    emit_asm: bool,
    emit_obj: bool,
) -> Result<(), i32> {
    let is_m68k = match target {
        None | Some(SelectedTarget::Native) => false,
        Some(SelectedTarget::M68k) => true,
        Some(SelectedTarget::Aarch64) => {
            eprintln!(
                "❌ `--backend gcc` only targets the native host (or `m68k` via `hr-megadrive`); `--target aarch64` is unsupported with `--backend gcc`. Use `--backend llvm --target aarch64` (requires `--features codegen`)."
            );
            return Err(1);
        }
        Some(SelectedTarget::Wasm | SelectedTarget::Wasm64) => {
            eprintln!(
                "❌ `--backend gcc` only targets the native host (or `m68k` via `hr-megadrive`); `--target wasm` is unsupported with `--backend gcc`. Use `--backend wasm` or `--emit-wasm`."
            );
            return Err(1);
        }
    };
    let start = Instant::now();
    let search_path = Path::new(file).parent().map(|p| p.to_path_buf());
    let prep = crate::middle::PrepareOptions::PRE_OPTIMIZED;

    let res = if is_m68k {
        crate::gcc::compile_file_for_megadrive_gcc(
            file,
            output_path,
            crate::gcc::GccOptLevel::O2,
            emit_asm,
        )
    } else if emit_asm {
        crate::gcc::compile_to_asm_owned_with_options(
            program,
            output_path,
            crate::gcc::GccOptLevel::O2,
            crate::gcc::GccTargetArch::Native,
            search_path,
            prep,
        )
    } else if emit_obj {
        crate::gcc::compile_to_object_owned_with_options(
            program,
            output_path,
            crate::gcc::GccOptLevel::O2,
            crate::gcc::GccTargetArch::Native,
            search_path,
            prep,
        )
    } else {
        crate::gcc::compile_owned_with_options(
            program,
            output_path,
            crate::gcc::GccOptLevel::O3,
            search_path,
            target_cpu,
            prep,
        )
    };

    res.map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    eprintln!(
        "✅ Built (GCC): {} in {:.2}s — locked in! 🙌",
        format_built_path(output_path),
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(feature = "codegen")]
fn cmd_build_backend(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target_cpu: Option<&str>,
    debug_info: bool,
) -> Result<(), i32> {
    let start = Instant::now();
    let search_path = Path::new(file).parent().map(Path::to_path_buf);

    eprintln!("⚙️  Generating LLVM IR... locking in...");
    eprintln!("🔨 Linking native binary...");
    crate::codegen::compile_owned_with_options(
        program,
        output_path,
        crate::codegen::OptLevel::O3,
        search_path,
        target_cpu,
        debug_info,
        crate::middle::PrepareOptions::PRE_OPTIMIZED,
    )
    .map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let elapsed = start.elapsed();
    eprintln!(
        "✅ Built: {} in {:.2}s — locked in! 🙌",
        format_built_path(output_path),
        elapsed.as_secs_f64()
    );
    Ok(())
}

#[cfg(feature = "codegen")]
fn cmd_emit_asm_llvm(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target: Option<SelectedTarget>,
    debug_info: bool,
) -> Result<(), i32> {
    eprintln!("⚙️  Generating Assembly (.s) via LLVM...");
    let start = Instant::now();
    let search_path = Path::new(file).parent().map(Path::to_path_buf);
    let prep = crate::middle::PrepareOptions::PRE_OPTIMIZED;
    let res = if target == Some(SelectedTarget::Aarch64) {
        crate::codegen::aarch64::compile_to_aarch64_asm_owned_with_options(
            program,
            output_path,
            crate::codegen::OptLevel::O3,
            search_path,
            debug_info,
            prep,
        )
    } else {
        crate::codegen::compile_to_asm_owned_with_options(
            program,
            output_path,
            crate::codegen::OptLevel::O3,
            search_path,
            debug_info,
            prep,
        )
    };
    res.map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    eprintln!(
        "✅ Emitted Assembly (LLVM): {} in {:.2}s 🙌",
        output_path,
        start.elapsed().as_secs_f64()
    );
    Ok(())
}

#[cfg(not(feature = "codegen"))]
fn cmd_emit_asm_llvm(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target: Option<SelectedTarget>,
    _debug_info: bool,
) -> Result<(), i32> {
    cmd_build_gcc(file, output_path, program, target, None, true, false)
}

#[cfg(not(feature = "codegen"))]
fn cmd_build_backend(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target_cpu: Option<&str>,
    _debug_info: bool,
) -> Result<(), i32> {
    cmd_build_gcc(file, output_path, program, None, target_cpu, false, false)
}

#[cfg(feature = "codegen")]
fn cmd_emit_llvm(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target: Option<SelectedTarget>,
    debug_info: bool,
) -> Result<(), i32> {
    eprintln!("⚙️  Generating LLVM IR...");
    let start = Instant::now();
    let search_path = Path::new(file).parent().map(Path::to_path_buf);
    let prep = crate::middle::PrepareOptions::PRE_OPTIMIZED;
    let res = if target == Some(SelectedTarget::Aarch64) {
        crate::codegen::aarch64::compile_to_aarch64_llvm_ir_owned_with_options(
            program,
            output_path,
            crate::codegen::OptLevel::O3,
            search_path,
            debug_info,
            prep,
        )
    } else {
        crate::codegen::compile_to_llvm_ir_owned_with_options(
            program,
            output_path,
            crate::codegen::OptLevel::O3,
            search_path,
            debug_info,
            prep,
        )
    };
    res.map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let elapsed = start.elapsed();
    eprintln!(
        "✅ Emitted LLVM IR: {} in {:.2}s 🙌",
        output_path,
        elapsed.as_secs_f64()
    );
    Ok(())
}

#[cfg(not(feature = "codegen"))]
fn cmd_emit_llvm(
    _file: &str,
    _output_path: &str,
    _program: crate::ast::Program,
    _target: Option<SelectedTarget>,
    _debug_info: bool,
) -> Result<(), i32> {
    eprintln!("⚠️  --emit-llvm requires the codegen feature (build with --features codegen).");
    Err(1)
}

#[cfg(feature = "codegen")]
fn cmd_emit_obj(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target: Option<SelectedTarget>,
    debug_info: bool,
) -> Result<(), i32> {
    eprintln!("⚙️  Generating Object File (.o)...");
    let start = Instant::now();
    let search_path = Path::new(file).parent().map(Path::to_path_buf);
    let prep = crate::middle::PrepareOptions::PRE_OPTIMIZED;
    let res = if target == Some(SelectedTarget::Aarch64) {
        crate::codegen::aarch64::compile_for_aarch64_owned_with_options(
            program,
            output_path,
            crate::codegen::OptLevel::O3,
            search_path,
            debug_info,
            prep,
        )
    } else {
        crate::codegen::compile_to_object_owned_with_options(
            program,
            output_path,
            crate::codegen::OptLevel::O3,
            search_path,
            debug_info,
            prep,
        )
    };
    res.map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let elapsed = start.elapsed();
    eprintln!(
        "✅ Emitted Object File: {} in {:.2}s 🙌",
        output_path,
        elapsed.as_secs_f64()
    );
    Ok(())
}

#[cfg(not(feature = "codegen"))]
fn cmd_emit_obj(
    file: &str,
    output_path: &str,
    program: crate::ast::Program,
    target: Option<SelectedTarget>,
    _debug_info: bool,
) -> Result<(), i32> {
    cmd_build_gcc(file, output_path, program, target, None, false, true)
}

fn cmd_emit_mir(output_path: &str, program: &crate::ast::Program) -> Result<(), i32> {
    let mir_path = if output_path.ends_with(".mir") {
        output_path.to_string()
    } else {
        format!("{output_path}.mir")
    };
    let mir = crate::mir::lower_optimize_and_verify(program, crate::mir::MirOverflowMode::Wrapping)
        .map_err(|errs| {
            for e in errs {
                eprintln!("💀 {e}");
            }
            1
        })?;
    let text = crate::mir::display::format_mir_program(&mir);
    std::fs::write(&mir_path, &text).map_err(|err| {
        eprintln!("💀 Failed to write {mir_path}: {err}");
        1
    })?;
    eprintln!(
        "✅ Emitted verified HR-MIR: {mir_path} ({} functions, {} bytes)",
        mir.functions.len(),
        text.len()
    );
    Ok(())
}

fn cmd_emit_wasm64(output_path: &str, program: &crate::ast::Program) -> Result<(), i32> {
    let wasm_path = if output_path.ends_with(".wasm") {
        output_path.to_string()
    } else {
        format!("{output_path}.wasm")
    };
    let bytes = crate::mir::wasm64::compile_program_to_wasm(
        program,
        crate::mir::wasm64::WasmAbiMode::StandardI64,
    )
    .map_err(|err| {
        eprintln!("💀 WASM64 MIR codegen failed: {err}");
        1
    })?;
    std::fs::write(&wasm_path, &bytes).map_err(|err| {
        eprintln!("💀 Failed to write {wasm_path}: {err}");
        1
    })?;
    eprintln!(
        "✅ Emitted 64-bit MIR WASM: {wasm_path} ({} bytes)",
        bytes.len()
    );
    Ok(())
}

fn cmd_emit_wasm(output_path: &str, program: &crate::ast::Program) -> Result<(), i32> {
    let start = Instant::now();
    let wasm_path = if output_path.ends_with(".wasm") {
        output_path.to_string()
    } else {
        format!("{output_path}.wasm")
    };

    eprintln!(
        "⚙️  Generating WebAssembly (.wasm) bytecode via unified HR-Lang MIR WASM backend..."
    );
    let bytes = crate::mir::wasm64::compile_program_to_wasm(
        program,
        crate::mir::wasm64::WasmAbiMode::CompatI32,
    )
    .map_err(|err| {
        eprintln!("💀 WASM MIR codegen failed: {err}");
        1
    })?;
    std::fs::write(&wasm_path, &bytes).map_err(|err| {
        eprintln!("💀 Failed to write {wasm_path}: {err}");
        1
    })?;

    let elapsed = start.elapsed();
    eprintln!(
        "✅ Emitted WASM: {} ({} bytes) in {:.3}s 🙌",
        wasm_path,
        bytes.len(),
        elapsed.as_secs_f64()
    );
    Ok(())
}

// ── Run & JIT ────────────────────────────────────────────────────

fn cmd_run(file: &str, jit: bool) -> Result<(), i32> {
    eprintln!("🗿 Running {file}... hold on to your types...");
    let start = Instant::now();
    let source = read_source(file)?;
    let program = if jit {
        compile_pipeline(&source, file)?
    } else {
        compile_pipeline_for_interp(&source, file)?
    };

    #[cfg(any(feature = "codegen", feature = "cit-jit"))]
    {
        if jit {
            return cmd_run_with_jit(file, &program, start);
        }
    }
    #[cfg(not(any(feature = "codegen", feature = "cit-jit")))]
    {
        if jit {
            eprintln!("❌ `--jit` requires building hr-lang with `--features cit-jit` or `--features codegen`.");
            return Err(1);
        }
    }

    interpreter::interpret(&program).map_err(|errs| {
        print_errors(&errs);
        1
    })?;

    let elapsed = start.elapsed();
    eprintln!(
        "{}",
        format!(
            "✅ Finished in {:.2}s — locked in and cooked! 🔥",
            elapsed.as_secs_f64()
        )
        .green()
    );
    Ok(())
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
fn cmd_run_with_jit(_file: &str, program: &crate::ast::Program, start: Instant) -> Result<(), i32> {
    use crate::jit::JitCache;

    eprintln!("🔥 Adaptive JIT enabled — hot functions will be compiled to native code!");

    let mut jit_cache = JitCache::new();
    interpreter::interpret_with_jit(program, &mut jit_cache).map_err(|errs| {
        print_errors(&errs);
        1
    })?;

    let elapsed = start.elapsed();
    eprintln!(
        "{}",
        format!(
            "✅ Finished in {:.2}s — locked in and cooked! 🔥",
            elapsed.as_secs_f64()
        )
        .green()
    );
    Ok(())
}

fn cmd_jit(file: &str, tier: JitTier) -> Result<(), i32> {
    let start = Instant::now();
    let source = read_source(file)?;
    let program = compile_pipeline(&source, file)?;

    if matches!(tier, JitTier::Auto | JitTier::Cit) {
        #[cfg(feature = "cit-jit")]
        {
            match crate::jit::cit_backend::jit_run_program(&program) {
                Ok(run_res) => {
                    run_res.map_err(|errs| {
                        print_errors(&errs);
                        1
                    })?;
                    let elapsed = start.elapsed();
                    eprintln!(
                        "{}",
                        format!(
                            "✅ Finished (CIT Tier-1 Cranelift W^X) in {:.3}s — locked in! 🔥",
                            elapsed.as_secs_f64()
                        )
                        .green()
                    );
                    return Ok(());
                }
                Err(reason) if tier == JitTier::Cit => {
                    eprintln!("❌ CIT Tier-1 JIT failed: {reason}");
                    return Err(1);
                }
                Err(reason) => {
                    if std::env::var_os("HR_JIT_TRACE").is_some() {
                        eprintln!("ℹ️  CIT Tier-1 fallback to LLVM: {reason}");
                    }
                }
            }
        }
        #[cfg(not(feature = "cit-jit"))]
        if tier == JitTier::Cit {
            eprintln!("❌ `--tier cit` requires building hr-lang with `--features cit-jit`.");
            return Err(1);
        }
    }

    #[cfg(feature = "codegen")]
    {
        eprintln!(
            "{}",
            "🔥 Native LLVM JIT — lowering to IR and executing in-memory...".cyan()
        );
        let search_path = Path::new(file)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf);
        let res = crate::codegen::jit_run_owned_with_options(
            program,
            search_path,
            crate::middle::PrepareOptions::PRE_OPTIMIZED,
        );
        res.map_err(|errs| {
            print_errors(&errs);
            1
        })?;
        let elapsed = start.elapsed();
        eprintln!(
            "{}",
            format!(
                "✅ Finished in {:.2}s — locked in and cooked! 🔥",
                elapsed.as_secs_f64()
            )
            .green()
        );
        Ok(())
    }
    #[cfg(not(feature = "codegen"))]
    {
        eprintln!(
            "❌ `jit` requires building hr-lang with `--features cit-jit` or `--features codegen` (parsed {} item(s) in {:.3}s).",
            program.items.len(),
            start.elapsed().as_secs_f64()
        );
        Err(1)
    }
}

// ── Check, Fmt, Export, AST, Lint ────────────────────────────────

fn cmd_check(file: &str) -> Result<(), i32> {
    eprintln!("🔍 Checking {file}... making sure everyone consents... 👀");
    let source = read_source(file)?;
    let _program = compile_pipeline_check_only(&source, file)?;
    eprintln!(
        "{}",
        "✅ All clear — everyone's consenting, all types are compatible, and nobody filed a complaint! slay 💅".green()
    );
    Ok(())
}

/// Formats `file` in-place (or checks formatting without writing when `check` is `true`).
///
/// Fails loudly with `Err(1)` without modifying `file` if `file` contains any lex or parse error.
pub fn cmd_fmt(file: &str, check: bool) -> Result<(), i32> {
    let source = std::fs::read_to_string(file).map_err(|e| {
        eprintln!("📁 Could not read '{file}': {e}");
        1
    })?;
    let tokens = lexer::tokenize(&source).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let program = parser::parse(tokens).map_err(|errs| {
        print_errors(&errs);
        1
    })?;

    let formatted = crate::formatter::Formatter::new(&source).format(&program);
    if check {
        if formatted != source {
            eprintln!("❌ '{file}' would be reformatted (run `hr-lang fmt {file}`).");
            return Err(1);
        }
        eprintln!("✅ '{file}' is already formatted.");
        return Ok(());
    }

    if formatted != source {
        std::fs::write(file, &formatted).map_err(|e| {
            eprintln!("📁 Failed to write '{file}': {e}");
            1
        })?;
    }
    eprintln!("✨ Reformatted — looking tight! 👔 Your code just got a glow-up.");
    Ok(())
}

fn cmd_export(manifest: &str) -> Result<(), i32> {
    match crate::hookups::generate_export(manifest) {
        Ok(out_dir) => {
            eprintln!(
                "{}",
                format!("📦 Exported HR-Lang crate to '{out_dir}' — ready for Rust interop! 💅")
                    .green()
                    .bold()
            );
            Ok(())
        }
        Err(err) => {
            eprintln!("{}", err.red());
            Err(1)
        }
    }
}

fn cmd_ast(file: &str) -> Result<(), i32> {
    let source = read_source(file)?;
    let tokens = lexer::tokenize(&source).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let program = parser::parse(tokens).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let rendered = format!("{program:#?}\n");
    write_stdout_gracefully(&rendered)?;
    Ok(())
}

fn cmd_lint(file: &str) -> Result<(), i32> {
    eprintln!("🔍 HR Department reviewing {file}... this better not be a skill issue 👀");
    let source = read_source(file)?;
    let tokens = lexer::tokenize(&source).map_err(|errs| {
        print_errors(&errs);
        1
    })?;
    let program = parser::parse(tokens).map_err(|errs| {
        print_errors(&errs);
        1
    })?;

    let search_path = Path::new(file).parent();
    let diagnostics = linter::lint_with_search_path(&program, search_path);

    if diagnostics.is_empty() {
        eprintln!(
            "{}",
            "✅ No issues found — clean as a whistle! Peak aura, no cap. 🌟".green()
        );
        return Ok(());
    }

    let mut warning_count = 0usize;
    let mut error_count = 0usize;

    for diag in &diagnostics {
        let colored_label = match diag.severity {
            linter::LintSeverity::Warning => {
                warning_count += 1;
                "warning".yellow().bold()
            }
            linter::LintSeverity::Error => {
                error_count += 1;
                "error".red().bold()
            }
        };

        let location = format!("{}:{}:{}", file, diag.span.line, diag.span.col);
        let line = format!(
            "{}: [{}] {}\n",
            colored_label,
            location.cyan(),
            diag.message
        );
        if !write_stdout_gracefully(&line)? {
            break;
        }
    }

    eprintln!();
    eprintln!(
        "📊 HR Review Summary: {} warning(s), {} error(s)",
        warning_count, error_count
    );

    if error_count > 0 {
        Err(1)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_fmt_check_and_syntax_error_preservation() {
        let parsed = Cli::try_parse_from(["hr-lang", "fmt", "--check", "example.hr"])
            .expect("parse fmt --check <file>");
        assert!(matches!(
            parsed.command,
            Command::Fmt {
                ref file,
                check: true
            } if file == "example.hr"
        ));

        let dir = tempfile::tempdir().expect("tempdir");
        let valid_path = dir.path().join("unformatted.hr");
        let unformatted = "cook   demo || ~> d-_-b {uwu}\n  cooked 7 >_<\n{owo}\n";
        std::fs::write(&valid_path, unformatted).expect("write unformatted");
        let valid_str = valid_path.to_str().expect("utf8 path");

        // `--check` exits 1 and does NOT modify the file.
        assert_eq!(cmd_fmt(valid_str, true), Err(1));
        assert_eq!(
            std::fs::read_to_string(&valid_path).expect("read"),
            unformatted
        );

        // Normal `fmt` reformats in-place, after which `--check` exits 0.
        assert_eq!(cmd_fmt(valid_str, false), Ok(()));
        assert_eq!(cmd_fmt(valid_str, true), Ok(()));

        // Syntax error exits 1 without overwriting the file!
        let broken_path = dir.path().join("broken.hr");
        let broken_src = "cook broken |d-_-b x {uwu} cooked x\n";
        std::fs::write(&broken_path, broken_src).expect("write broken");
        let broken_str = broken_path.to_str().expect("utf8 path");

        assert_eq!(cmd_fmt(broken_str, false), Err(1));
        assert_eq!(cmd_fmt(broken_str, true), Err(1));
        assert_eq!(
            std::fs::read_to_string(&broken_path).expect("read broken"),
            broken_src
        );
    }
}
