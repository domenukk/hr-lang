//! Motorola 68000 (`m68k-elf`) Sega Mega Drive container cross-compilation helpers for `src/gcc/`.

use std::path::{Path, PathBuf};

use crate::{
    ast::Program,
    error::{HrError, HrResult},
    gcc::{
        compile_to_asm, compile_to_object,
        ffi::{LibGccJit, MEGA_M68K_LIBGCCJIT_PATH},
        gcc_errors, GccOptLevel, GccTargetArch,
    },
};

/// Compiles an HR-Lang [`Program`] to a Motorola 68000 (`m68k-elf`) object file (`.o`).
pub fn compile_for_megadrive_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: GccOptLevel,
    search_path: Option<PathBuf>,
) -> HrResult<()> {
    let lib = LibGccJit::get()?;
    if lib.is_m68k_target_lib() {
        return compile_to_object(
            program,
            output_path,
            opt_level,
            GccTargetArch::M68k,
            search_path,
        );
    }
    delegate_m68k_to_mega_container(program, output_path, false, search_path)
}

/// Emits Motorola 68000 (`m68k-elf`) GNU assembly (`.s`) using the GCC toolchain (`libgccjit`).
pub fn emit_asm_for_megadrive_with_search_path(
    program: &Program,
    output_path: &str,
    opt_level: GccOptLevel,
    search_path: Option<PathBuf>,
) -> HrResult<()> {
    let lib = LibGccJit::get()?;
    if lib.is_m68k_target_lib() {
        return compile_to_asm(
            program,
            output_path,
            opt_level,
            GccTargetArch::M68k,
            search_path,
        );
    }
    delegate_m68k_to_mega_container(program, output_path, true, search_path)
}

fn delegate_m68k_to_mega_container(
    program: &Program,
    output_path: &str,
    emit_asm: bool,
    search_path: Option<PathBuf>,
) -> HrResult<()> {
    let (items, _) = crate::middle::prepare_program(program, search_path.as_deref())?;
    let prepared_prog = Program { items };
    let formatted_hr = crate::formatter::Formatter::new("").format(&prepared_prog);

    let tmp_hr_path = super::standalone_runtime::allocate_private_m68k_stage_path("input", "hr")
        .ok_or_else(|| gcc_errors("Failed to create private M68K staging directory".to_string()))?;
    let tmp_out_path = super::standalone_runtime::allocate_private_m68k_stage_path(
        "output",
        if emit_asm { "s" } else { "o" },
    )
    .ok_or_else(|| gcc_errors("Failed to create private M68K staging directory".to_string()))?;
    let tmp_hr = tmp_hr_path.to_string_lossy().into_owned();
    let tmp_out = tmp_out_path.to_string_lossy().into_owned();
    std::fs::write(&tmp_hr_path, &formatted_hr)
        .map_err(|e| gcc_errors(format!("Failed to write staged HR source {tmp_hr}: {e}")))?;

    let res = run_m68k_container_compile(&tmp_hr, &tmp_out, emit_asm);
    if let Err(rm_err) = std::fs::remove_file(&tmp_hr_path) {
        if rm_err.kind() != std::io::ErrorKind::NotFound {
            eprintln!("[hr-gcc] warning: failed to remove staged '{tmp_hr}': {rm_err}");
        }
    }
    res?;

    std::fs::copy(&tmp_out_path, output_path).map_err(|e| {
        gcc_errors(format!(
            "Failed to copy M68K GCC output from {tmp_out} to {output_path}: {e}"
        ))
    })?;
    if let Err(rm_err) = std::fs::remove_file(&tmp_out_path) {
        if rm_err.kind() != std::io::ErrorKind::NotFound {
            eprintln!("[hr-gcc] warning: failed to remove staged '{tmp_out}': {rm_err}");
        }
    }
    Ok(())
}

/// Runs `hr-megadrive` / `hr-gcc` against `m68k-elf` `libgccjit.so` to compile `input_hr_path`.
pub fn compile_file_for_megadrive_gcc(
    input_hr_path: &str,
    output_path: &str,
    opt_level: GccOptLevel,
    emit_asm: bool,
) -> HrResult<()> {
    let lib = LibGccJit::get()?;
    if lib.is_m68k_target_lib() {
        let raw_source = std::fs::read_to_string(input_hr_path)
            .map_err(|e| gcc_errors(format!("Failed to read {input_hr_path}: {e}")))?;
        let base_dir = Path::new(input_hr_path).parent();
        let source = crate::resolver::expand_includes_and_builtins(&raw_source, base_dir)
            .map_err(gcc_errors)?;
        let tokens = crate::lexer::tokenize(&source)?;
        let program = crate::parser::parse(tokens)?;
        let search_path = base_dir.map(|p| p.to_path_buf());
        return if emit_asm {
            compile_to_asm(
                &program,
                output_path,
                opt_level,
                GccTargetArch::M68k,
                search_path,
            )
        } else {
            compile_to_object(
                &program,
                output_path,
                opt_level,
                GccTargetArch::M68k,
                search_path,
            )
        };
    }

    let abs_in = match std::fs::canonicalize(input_hr_path) {
        Ok(path) => path,
        Err(err) => {
            eprintln!("[hr-gcc] warning: could not canonicalize '{input_hr_path}': {err}");
            PathBuf::from(input_hr_path)
        }
    }
    .to_string_lossy()
    .into_owned();
    let tmp_out_path = super::standalone_runtime::allocate_private_m68k_stage_path(
        "out",
        if emit_asm { "s" } else { "o" },
    )
    .ok_or_else(|| gcc_errors("Failed to create private M68K staging directory".to_string()))?;
    let tmp_out = tmp_out_path.to_string_lossy().into_owned();
    run_m68k_container_compile(&abs_in, &tmp_out, emit_asm)?;
    std::fs::copy(&tmp_out_path, output_path).map_err(|e| {
        gcc_errors(format!(
            "Failed to copy M68K GCC output from {tmp_out} to {output_path}: {e}"
        ))
    })?;
    if let Err(rm_err) = std::fs::remove_file(&tmp_out_path) {
        if rm_err.kind() != std::io::ErrorKind::NotFound {
            eprintln!("[hr-gcc] warning: failed to remove staged '{tmp_out}': {rm_err}");
        }
    }
    Ok(())
}

fn find_hr_gcc_executable(abs_input_hr: &str) -> Result<String, Vec<HrError>> {
    match std::env::var("HR_MEGA_GCC_BIN") {
        Ok(env_bin) if Path::new(&env_bin).exists() => return Ok(env_bin),
        Ok(_) | Err(std::env::VarError::NotPresent) => {}
        Err(std::env::VarError::NotUnicode(raw)) => {
            eprintln!("[hr-gcc] warning: HR_MEGA_GCC_BIN is not valid UTF-8: {raw:?}");
        }
    }
    if let Some(cached) = super::standalone_runtime::trusted_mega_cached_hr_gcc_bin() {
        return Ok(cached);
    }
    let mut search_roots: Vec<PathBuf> = Vec::new();
    if let Some(parent) = Path::new(abs_input_hr).parent() {
        search_roots.push(parent.to_path_buf());
    }
    match std::env::current_dir() {
        Ok(cwd) => search_roots.push(cwd),
        Err(err) => eprintln!("[hr-gcc] warning: failed to get current_dir: {err}"),
    }
    for root in &search_roots {
        let mut cur = Some(root.as_path());
        while let Some(dir) = cur {
            for rel in ["hr-gcc", "hr-addon/hr-gcc"] {
                let cand = dir.join(rel);
                if cand.is_file() {
                    return Ok(cand.to_string_lossy().into_owned());
                }
            }
            cur = dir.parent();
        }
    }
    match std::env::current_exe() {
        Ok(exe) => {
            let is_known_exe = exe
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == "hr-gcc" || n == "hr-megadrive" || n == "hr-lang");
            if is_known_exe {
                return Ok(exe.to_string_lossy().into_owned());
            }
            if let Some(dir) = exe.parent() {
                for cand in ["hr-gcc", "hr-megadrive", "hr-lang"] {
                    let p = dir.join(cand);
                    if p.exists() {
                        return Ok(p.to_string_lossy().into_owned());
                    }
                    if let Some(parent) = dir.parent() {
                        let p2 = parent.join(cand);
                        if p2.exists() {
                            return Ok(p2.to_string_lossy().into_owned());
                        }
                    }
                }
            }
        }
        Err(err) => eprintln!("[hr-gcc] warning: failed to query current_exe: {err}"),
    }
    let manifest_dir = match std::env::var("CARGO_MANIFEST_DIR") {
        Ok(dir) => dir,
        Err(std::env::VarError::NotPresent) => ".".to_string(),
        Err(std::env::VarError::NotUnicode(raw)) => {
            eprintln!("[hr-gcc] warning: CARGO_MANIFEST_DIR is not valid UTF-8: {raw:?}");
            ".".to_string()
        }
    };
    for profile in ["release", "debug"] {
        for bin in ["hr-gcc", "hr-megadrive", "hr-lang"] {
            let cand = format!("{manifest_dir}/target/{profile}/{bin}");
            if Path::new(&cand).exists() {
                return Ok(cand);
            }
        }
    }
    Err(gcc_errors(
        "Could not locate hr-gcc or hr-megadrive executable for mega container delegation"
            .to_string(),
    ))
}

fn find_hr_gcc_source_manifest(abs_input_hr: &str) -> Option<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    match std::env::var("CARGO_MANIFEST_DIR") {
        Ok(manifest_dir) => roots.push(PathBuf::from(manifest_dir)),
        Err(std::env::VarError::NotPresent) => {}
        Err(std::env::VarError::NotUnicode(raw)) => {
            eprintln!("[hr-gcc] warning: CARGO_MANIFEST_DIR is not valid UTF-8: {raw:?}");
        }
    }
    if let Some(parent) = Path::new(abs_input_hr).parent() {
        roots.push(parent.to_path_buf());
    }
    match std::env::current_dir() {
        Ok(cwd) => roots.push(cwd),
        Err(err) => eprintln!("[hr-gcc] warning: failed to get current_dir: {err}"),
    }
    for root in &roots {
        let mut cur = Some(root.as_path());
        while let Some(dir) = cur {
            for rel in [
                "crates/hr-gcc/Cargo.toml",
                "hr-gcc-src/Cargo.toml",
                "hr-addon/hr-gcc-src/Cargo.toml",
                "Cargo.toml",
            ] {
                let cand = dir.join(rel);
                if cand.is_file() {
                    match std::fs::read_to_string(&cand) {
                        Ok(txt) if txt.contains("default-run = \"hr-gcc\"") => {
                            let resolved = match std::fs::canonicalize(&cand) {
                                Ok(p) => p,
                                Err(err) => {
                                    eprintln!(
                                        "[hr-gcc] warning: failed to canonicalize '{}': {err}",
                                        cand.display()
                                    );
                                    cand
                                }
                            };
                            return Some(resolved);
                        }
                        Ok(_other_manifest) => {}
                        Err(err) => {
                            eprintln!(
                                "[hr-gcc] warning: failed to read '{}': {err}",
                                cand.display()
                            );
                        }
                    }
                }
            }
            cur = dir.parent();
        }
    }
    None
}

fn build_hr_gcc_in_mega_container(engine: &str, manifest_path: &Path) -> HrResult<String> {
    if let Some(cached) = super::standalone_runtime::trusted_mega_cached_hr_gcc_bin() {
        return Ok(cached);
    }
    let cache_dir =
        super::standalone_runtime::user_private_cache_subdir("mega-gcc").ok_or_else(|| {
            gcc_errors("Failed to prepare private mega-gcc cache directory".to_string())
        })?;
    let cache_dir_str = cache_dir.to_string_lossy().into_owned();
    let src_root = manifest_path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .unwrap_or_else(|| manifest_path.parent().unwrap_or_else(|| Path::new("/")));
    let src_root_str = src_root.to_string_lossy().into_owned();
    let manifest_str = manifest_path.to_string_lossy().into_owned();

    let script = format!(
        "CARGO_BIN=$(find /root/.rustup/toolchains -name cargo 2>/dev/null | head -n 1); \
         if [ -n \"$CARGO_BIN\" ]; then export PATH=\"$(dirname \"$CARGO_BIN\"):$PATH\"; fi; \
         cargo build --release --offline --manifest-path '{manifest_str}' --target-dir '{cache_dir_str}'"
    );
    let output = std::process::Command::new(engine)
        .args([
            "run",
            "--rm",
            "-v",
            &format!("{src_root_str}:{src_root_str}"),
            "-v",
            &format!("{cache_dir_str}:{cache_dir_str}"),
            "mega",
            "sh",
            "-c",
            &script,
        ])
        .output()
        .map_err(|e| gcc_errors(format!("Failed to build hr-gcc inside mega container: {e}")))?;

    let built_bin = super::standalone_runtime::trusted_mega_cached_hr_gcc_bin();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(gcc_errors(format!(
            "In-container hr-gcc build failed:\n{stdout}\n{stderr}"
        )));
    }
    built_bin.ok_or_else(|| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        gcc_errors(format!(
            "In-container hr-gcc build succeeded but cached binary missing:\n{stdout}\n{stderr}"
        ))
    })
}

fn invoke_mega_container_exe(
    engine: &str,
    exe_path: &str,
    abs_input_hr: &str,
    tmp_output: &str,
    emit_asm: bool,
) -> std::io::Result<std::process::Output> {
    const DEFAULT_GCC_EXE_NAME: &str = "hr-gcc";
    let exe_name = match Path::new(exe_path).file_name().and_then(|s| s.to_str()) {
        Some(name) => name,
        None => DEFAULT_GCC_EXE_NAME,
    };

    let mut cmd_args = vec![
        "run".to_string(),
        "--rm".to_string(),
        "-e".to_string(),
        format!("HR_GCCJIT_PATH={MEGA_M68K_LIBGCCJIT_PATH}"),
        "-e".to_string(),
        "LD_LIBRARY_PATH=/usr/local/lib".to_string(),
    ];

    let mut mounted_dirs: Vec<String> = Vec::new();
    match std::env::var("HOME") {
        Ok(home_dir) if !home_dir.is_empty() && Path::new(&home_dir).exists() => {
            cmd_args.push("-v".to_string());
            cmd_args.push(format!("{home_dir}:{home_dir}"));
            mounted_dirs.push(home_dir);
        }
        Ok(_) | Err(std::env::VarError::NotPresent) => {}
        Err(std::env::VarError::NotUnicode(raw)) => {
            eprintln!("[hr-gcc] warning: HOME is not valid UTF-8: {raw:?}");
        }
    }
    for extra_path in [abs_input_hr, exe_path, tmp_output] {
        if let Some(parent) = Path::new(extra_path).parent() {
            let parent_str = parent.to_string_lossy().into_owned();
            if !parent_str.is_empty()
                && !mounted_dirs
                    .iter()
                    .any(|m| parent_str == *m || parent_str.starts_with(&format!("{m}/")))
            {
                cmd_args.push("-v".to_string());
                cmd_args.push(format!("{parent_str}:{parent_str}"));
                mounted_dirs.push(parent_str);
            }
        }
    }

    cmd_args.push("mega".to_string());
    cmd_args.push(exe_path.to_string());

    if exe_name == "hr-lang" {
        cmd_args.push("build".to_string());
        cmd_args.push("--backend".to_string());
        cmd_args.push("gcc".to_string());
        cmd_args.push("--target".to_string());
        cmd_args.push("m68k".to_string());
        if emit_asm {
            cmd_args.push("--emit-asm".to_string());
        } else {
            cmd_args.push("--emit-obj".to_string());
        }
        cmd_args.push(abs_input_hr.to_string());
        cmd_args.push("-o".to_string());
        cmd_args.push(tmp_output.to_string());
    } else {
        if exe_name == "hr-megadrive" {
            cmd_args.push("--backend".to_string());
            cmd_args.push("gcc".to_string());
        } else {
            cmd_args.push("--target".to_string());
            cmd_args.push("m68k".to_string());
        }
        if emit_asm {
            cmd_args.push("--emit-asm".to_string());
        }
        cmd_args.push(abs_input_hr.to_string());
        cmd_args.push("-o".to_string());
        cmd_args.push(tmp_output.to_string());
    }

    std::process::Command::new(engine).args(&cmd_args).output()
}

fn run_m68k_container_compile(
    abs_input_hr: &str,
    tmp_output: &str,
    emit_asm: bool,
) -> HrResult<()> {
    let engine = if std::process::Command::new("podman")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        "podman"
    } else {
        "docker"
    };

    match find_hr_gcc_executable(abs_input_hr) {
        Ok(exe_path) => {
            let output =
                invoke_mega_container_exe(engine, &exe_path, abs_input_hr, tmp_output, emit_asm)
                    .map_err(|e| {
                        gcc_errors(format!("Failed to invoke {engine} mega container: {e}"))
                    })?;
            if output.status.success() {
                return Ok(());
            }
            let stderr = String::from_utf8_lossy(&output.stderr);
            if !stderr.contains("GLIBC_") && !stderr.contains("Exec format error") {
                let stdout = String::from_utf8_lossy(&output.stdout);
                return Err(gcc_errors(format!(
                    "GCC M68K container compilation failed:\n{stdout}\n{stderr}"
                )));
            }
        }
        Err(locate_errs) => {
            eprintln!(
                "[hr-gcc] info: prebuilt hr-gcc not found ({locate_errs:?}); trying source build"
            );
        }
    }

    if let Some(manifest) = find_hr_gcc_source_manifest(abs_input_hr) {
        let built_bin = build_hr_gcc_in_mega_container(engine, &manifest)?;
        let output =
            invoke_mega_container_exe(engine, &built_bin, abs_input_hr, tmp_output, emit_asm)
                .map_err(|e| {
                    gcc_errors(format!("Failed to invoke {engine} mega container: {e}"))
                })?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(gcc_errors(format!(
            "GCC M68K container compilation failed:\n{stdout}\n{stderr}"
        )));
    }

    Err(gcc_errors(
        "Could not locate or build a container-compatible hr-gcc binary for mega M68K compilation"
            .to_string(),
    ))
}
