//! Standalone GCC Frontend CLI (`hr-gcc`) for HR-Lang.
//!
//! Compiles `.hr` programs through the shared HR-Lang frontend/middle-end
//! and GCC's `libgccjit` backend without requiring LLVM (`inkwell`).
//!
//! Usage:
//!   hr-gcc <input.hr> -o <output.o>                 (M68K or native object)
//!   hr-gcc --target m68k <input.hr> -o <output.o>   (Motorola 68000 ELF object)
//!   hr-gcc --target m68k --emit-asm <input.hr> -o <output.s>
//!   hr-gcc --jit <input.hr>                         (In-memory GCC JIT run)

use std::{path::Path, time::Instant};

use colored::Colorize;
use hr_lang::gcc::{GccOptLevel, GccTargetArch};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const HELP_TEXT: &str = "\
hr-gcc 0.1.0
HR-Lang GCC Frontend (libgccjit native & Motorola 68000 cross-compiler)

USAGE:
    hr-gcc [OPTIONS] <FILE>

ARGS:
    <FILE>    Source .hr file

OPTIONS:
    -o, --output <PATH>        Output file path
        --target <ARCH>        Target architecture (`native` or `m68k`) [default: m68k]
    -O, --opt-level <0..3>     Optimization level (0..=3) [default: 2]
        --emit-asm             Emit GNU assembly (.s) instead of an object file
        --emit-obj             Emit an ELF object file (.o)
        --emit-gimple          Dump GCC GIMPLE IR to the output file
        --link-bin             Link into a standalone native executable (when --target native)
        --jit                  Compile and execute in-memory using GCC JIT
    -h, --help                 Print help information
    -V, --version              Print version information";

#[derive(Debug, Clone)]
struct Cli {
    file: String,
    output: Option<String>,
    target: GccTargetArch,
    opt_level: u8,
    emit_asm: bool,
    emit_obj: bool,
    emit_gimple: bool,
    link_bin: bool,
    jit: bool,
}

fn parse_target_arch(raw: &str) -> Result<GccTargetArch, String> {
    match raw.to_ascii_lowercase().as_str() {
        "m68k" | "m68000" | "megadrive" => Ok(GccTargetArch::M68k),
        "native" | "host" | "x86_64" | "aarch64" => Ok(GccTargetArch::Native),
        other => Err(format!(
            "Invalid --target '{other}' (expected 'native' or 'm68k')"
        )),
    }
}

fn parse_cli_args() -> Result<Cli, String> {
    let mut args = std::env::args().skip(1);
    let mut file: Option<String> = None;
    let mut output: Option<String> = None;
    let mut target = GccTargetArch::M68k;
    let mut opt_level: u8 = 2;
    let mut emit_asm = false;
    let mut emit_obj = false;
    let mut emit_gimple = false;
    let mut link_bin = false;
    let mut jit = false;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP_TEXT}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("hr-gcc {VERSION}");
                std::process::exit(0);
            }
            "-o" | "--output" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Missing value for -o / --output".to_string())?;
                output = Some(val);
            }
            "--target" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Missing value for --target".to_string())?;
                target = parse_target_arch(&val)?;
            }
            "-O" | "--opt-level" => {
                let val = args
                    .next()
                    .ok_or_else(|| "Missing value for -O / --opt-level".to_string())?;
                opt_level = val.parse::<u8>().map_err(|err| {
                    format!("Invalid optimization level '{val}' (expected 0..=3): {err}")
                })?;
            }
            "-O0" => opt_level = 0,
            "-O1" => opt_level = 1,
            "-O2" => opt_level = 2,
            "-O3" => opt_level = 3,
            "--emit-asm" => emit_asm = true,
            "--emit-obj" => emit_obj = true,
            "--emit-gimple" => emit_gimple = true,
            "--link-bin" => link_bin = true,
            "--jit" => jit = true,
            _ if arg.starts_with("--output=") => {
                output = Some(arg["--output=".len()..].to_string());
            }
            _ if arg.starts_with("--target=") => {
                target = parse_target_arch(&arg["--target=".len()..])?;
            }
            _ if arg.starts_with("--opt-level=") => {
                let val = &arg["--opt-level=".len()..];
                opt_level = val.parse::<u8>().map_err(|err| {
                    format!("Invalid optimization level '{val}' (expected 0..=3): {err}")
                })?;
            }
            _ if arg.starts_with('-') => {
                return Err(format!("Unknown option '{arg}'. Pass --help for usage."));
            }
            _ => {
                if file.is_some() {
                    return Err(format!("Unexpected positional argument '{arg}'"));
                }
                file = Some(arg);
            }
        }
    }

    let file = file.ok_or_else(|| "Missing input <FILE>. Pass --help for usage.".to_string())?;
    Ok(Cli {
        file,
        output,
        target,
        opt_level,
        emit_asm,
        emit_obj,
        emit_gimple,
        link_bin,
        jit,
    })
}

fn parse_opt_level(level: u8) -> GccOptLevel {
    match level {
        0 => GccOptLevel::O0,
        1 => GccOptLevel::O1,
        2 => GccOptLevel::O2,
        _ => GccOptLevel::O3,
    }
}

fn main() {
    let cli = match parse_cli_args() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("❌ {e}");
            std::process::exit(2);
        }
    };
    let opt = parse_opt_level(cli.opt_level);
    let target = cli.target;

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

    let search_path = base_dir.map(|p| p.to_path_buf());
    {
        let mut checked_prog = program.clone();
        let mut resolver = hr_lang::resolver::Resolver::new(search_path.clone());
        if let Err(errs) = resolver.resolve(&mut checked_prog) {
            for e in &errs {
                eprintln!("❌ {e}");
            }
            std::process::exit(1);
        }
        for check_res in [
            hr_lang::types::check(&checked_prog),
            hr_lang::consent::check_consent(&checked_prog),
            hr_lang::borrow_checker::check_program(&checked_prog),
        ] {
            if let Err(errs) = check_res {
                for e in &errs {
                    eprintln!("❌ {e}");
                }
                std::process::exit(1);
            }
        }
    }
    let start = Instant::now();

    if cli.jit {
        match hr_lang::gcc::jit_run(&program, search_path) {
            Ok(code) => {
                eprintln!(
                    "✅ GCC JIT finished in {:.2}s (exit={code})",
                    start.elapsed().as_secs_f64()
                );
                return;
            }
            Err(errs) => {
                for e in &errs {
                    eprintln!("❌ {e}");
                }
                std::process::exit(1);
            }
        }
    }

    let default_ext = if cli.emit_gimple {
        ".gimple"
    } else if cli.emit_asm {
        ".s"
    } else if cli.link_bin {
        ""
    } else {
        ".o"
    };

    let output_path = cli.output.unwrap_or_else(|| {
        let base = match cli.file.strip_suffix(".hr") {
            Some(stem) => stem,
            None => &cli.file,
        };
        format!("{base}{default_ext}")
    });

    eprintln!(
        "{}",
        format!(
            "⚙️  HR-Lang GCC Frontend compiling '{}' (target={:?}, opt={:?})...",
            cli.file, target, opt
        )
        .cyan()
    );

    let result = if cli.emit_gimple {
        hr_lang::gcc::dump_gimple_to_file(&program, &output_path, opt, target, search_path)
    } else if target == GccTargetArch::M68k {
        hr_lang::gcc::compile_file_for_megadrive_gcc(&cli.file, &output_path, opt, cli.emit_asm)
    } else if cli.emit_asm {
        hr_lang::gcc::compile_to_asm(&program, &output_path, opt, target, search_path)
    } else if cli.link_bin && !cli.emit_obj {
        hr_lang::gcc::compile(&program, &output_path, opt)
    } else {
        hr_lang::gcc::compile_to_object(&program, &output_path, opt, target, search_path)
    };

    match result {
        Ok(()) => {
            eprintln!(
                "✅ GCC Frontend built: {} in {:.2}s",
                output_path.green(),
                start.elapsed().as_secs_f64()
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
