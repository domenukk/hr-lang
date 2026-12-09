//! Comprehensive integration & differential parity test suite for the HR-Lang GCC frontend.
//!
//! Runs unconditionally under `cargo test` without requiring LLVM (`feature = "codegen"`).

use std::path::Path;

use hr_lang::{
    gcc::{compile, compile_file_for_megadrive_gcc, ffi::LibGccJit, GccOptLevel},
    lexer::tokenize,
    parser::parse,
};

const REQUIRE_GCCJIT_ENV: &str = "HR_REQUIRE_GCCJIT";

fn gccjit_available_or_skip(test_name: &str) -> bool {
    if let Err(err) = LibGccJit::get() {
        assert!(
            std::env::var_os(REQUIRE_GCCJIT_ENV).is_none(),
            "{test_name}: {REQUIRE_GCCJIT_ENV} is set but libgccjit failed to load: {err:?}"
        );
        eprintln!("note: skipping {test_name} (libgccjit unavailable)");
        return false;
    }
    true
}

fn assert_native_object_magic(bytes: &[u8], label: &str) {
    assert!(bytes.len() >= 4, "{label} produced truncated output");
    #[cfg(target_os = "linux")]
    assert_eq!(&bytes[0..4], b"\x7fELF", "{label} must produce valid ELF");
    #[cfg(target_os = "macos")]
    assert!(
        matches!(
            &bytes[0..4],
            [0xCF, 0xFA, 0xED, 0xFE] | [0xFE, 0xED, 0xFA, 0xCF]
        ),
        "{label} must produce valid Mach-O"
    );
}

const NON_INTERACTIVE_EXAMPLES: &[&str] = &[
    "examples/99_bottles.hr",
    "examples/account_demo.hr",
    "examples/bf_interpreter.hr",
    "examples/binary_search.hr",
    "examples/calculator.hr",
    "examples/code_review.hr",
    "examples/concurrency.hr",
    "examples/consent_demo.hr",
    "examples/database.hr",
    "examples/deep_dive_example.hr",
    "examples/excuses.hr",
    "examples/factorial.hr",
    "examples/fibonacci.hr",
    "examples/file_io.hr",
    "examples/fizzbuzz.hr",
    "examples/guessing_game.hr",
    "examples/hello.hr",
    "examples/interview.hr",
    "examples/linked_list.hr",
    "examples/onboarding.hr",
    "examples/performance_review.hr",
    "examples/recent_features_demo.hr",
    "examples/regex_demo.hr",
    "examples/short_showcase.hr",
    "examples/showcase.hr",
    "examples/stanning.hr",
    "examples/slack_bot.hr",
    "examples/sorting.hr",
    "examples/standup.hr",
    "examples/template_demo.hr",
    "examples/todo_list.hr",
    "examples/vibe_matcher.hr",
];

fn normalize_timing_lines(s: &str) -> String {
    let mut out = Vec::new();
    let mut prev_was_elapsed = false;
    for line in s.lines() {
        if prev_was_elapsed && line.trim().chars().all(|c| c.is_ascii_digit()) {
            out.push("<elapsed_ms>");
        } else {
            out.push(line);
        }
        prev_was_elapsed = line.trim() == "Elapsed time (ms):";
    }
    out.join("\n")
}

#[test]
fn test_gcc_all_examples_differential_parity() {
    if !gccjit_available_or_skip("test_gcc_all_examples_differential_parity") {
        return;
    }
    let hr_bin = env!("CARGO_BIN_EXE_hr-lang");
    let tmp_dir = tempfile::tempdir().expect("tempdir failed");

    for example in NON_INTERACTIVE_EXAMPLES {
        let run_out = std::process::Command::new(hr_bin)
            .args(["run", example])
            .output()
            .expect("run interpreter");
        assert!(
            run_out.status.success(),
            "Interpreter run failed on {example}: {}",
            String::from_utf8_lossy(&run_out.stderr)
        );
        let expected_stdout = normalize_timing_lines(&String::from_utf8_lossy(&run_out.stdout));

        let stem = Path::new(example)
            .file_stem()
            .and_then(|s| s.to_str())
            .expect("example file must have valid UTF-8 stem");
        let gcc_bin = tmp_dir.path().join(format!("{stem}_gcc"));

        let b_gcc = std::process::Command::new(hr_bin)
            .args([
                "build",
                "--backend",
                "gcc",
                example,
                "-o",
                gcc_bin.to_str().expect("utf8 path"),
            ])
            .output()
            .expect("build gcc");
        assert!(
            b_gcc.status.success(),
            "GCC build failed on {example}: {}",
            String::from_utf8_lossy(&b_gcc.stderr)
        );

        let r_gcc = std::process::Command::new(&gcc_bin)
            .output()
            .expect("run gcc binary");
        assert!(
            r_gcc.status.success(),
            "GCC compiled binary exited non-zero on {example}: {}",
            String::from_utf8_lossy(&r_gcc.stderr)
        );

        let gcc_stdout = normalize_timing_lines(&String::from_utf8_lossy(&r_gcc.stdout));
        assert_eq!(
            expected_stdout, gcc_stdout,
            "GCC AOT stdout mismatch against interpreter on {example}"
        );
    }
}

#[test]
fn test_gcc_webserver_and_hr_curl_aot_compilation() {
    if !gccjit_available_or_skip("test_gcc_webserver_and_hr_curl_aot_compilation") {
        return;
    }
    let tmp_dir = tempfile::tempdir().expect("tempdir failed");

    for example in ["examples/webserver.hr", "examples/hr_curl.hr"] {
        let source = std::fs::read_to_string(example).expect("read example");
        let tokens = tokenize(&source).expect("tokenize example");
        let program = parse(tokens).expect("parse example");

        let stem = Path::new(example).file_stem().unwrap().to_str().unwrap();
        let bin_path = tmp_dir.path().join(format!("{stem}_gcc"));
        compile(&program, bin_path.to_str().unwrap(), GccOptLevel::O2)
            .unwrap_or_else(|e| panic!("GCC AOT compile failed on {example}: {e:?}"));

        let bytes = std::fs::read(&bin_path).expect("read compiled binary");
        assert_native_object_magic(&bytes, example);
    }
}

#[test]
fn test_hr_gcc_cli_flags_and_modes() {
    let hr_gcc_bin = env!("CARGO_BIN_EXE_hr-gcc");
    let tmp_dir = tempfile::tempdir().expect("tempdir failed");

    // 1. --help and --version
    let help_out = std::process::Command::new(hr_gcc_bin)
        .arg("--help")
        .output()
        .expect("run hr-gcc --help");
    assert!(help_out.status.success());
    assert!(String::from_utf8_lossy(&help_out.stdout).contains("HR-Lang GCC Frontend"));

    let ver_out = std::process::Command::new(hr_gcc_bin)
        .arg("--version")
        .output()
        .expect("run hr-gcc --version");
    assert!(ver_out.status.success());
    assert!(String::from_utf8_lossy(&ver_out.stdout).contains("hr-gcc 0.1.0"));

    // Invalid option must fail loudly with non-zero exit code even without libgccjit.
    let bad_out = std::process::Command::new(hr_gcc_bin)
        .arg("--nonexistent-flag")
        .output()
        .expect("run hr-gcc --nonexistent-flag");
    assert!(!bad_out.status.success());

    if !gccjit_available_or_skip("test_hr_gcc_cli_flags_and_modes") {
        return;
    }

    // 2. Write a self-contained .hr file and test --jit, --emit-obj, --emit-asm, --emit-gimple
    let hr_file = tmp_dir.path().join("cli_test.hr");
    let src = "\
        cook triple |d-_-b x| ~> d-_-b {uwu}\n\
            cooked x *_* 3 >_<\n\
        {owo}\n\
        cook main || ~> d-_-b {uwu}\n\
            jk d-_-b v ~> triple 14 // >_<\n\
            cooked 0 >_<\n\
        {owo}\n\
    ";
    std::fs::write(&hr_file, src).expect("write cli_test.hr");

    let jit_out = std::process::Command::new(hr_gcc_bin)
        .args(["--jit", hr_file.to_str().unwrap()])
        .output()
        .expect("run hr-gcc --jit");
    assert!(
        jit_out.status.success(),
        "hr-gcc --jit failed: {}",
        String::from_utf8_lossy(&jit_out.stderr)
    );

    let obj_path = tmp_dir.path().join("cli_test.o");
    let obj_out = std::process::Command::new(hr_gcc_bin)
        .args([
            "--target",
            "native",
            "--emit-obj",
            "-O2",
            hr_file.to_str().unwrap(),
            "-o",
            obj_path.to_str().unwrap(),
        ])
        .output()
        .expect("run hr-gcc --emit-obj");
    assert!(obj_out.status.success());
    assert_native_object_magic(&std::fs::read(&obj_path).unwrap(), "cli_test.o");

    let asm_path = tmp_dir.path().join("cli_test.s");
    let asm_out = std::process::Command::new(hr_gcc_bin)
        .args([
            "--target",
            "native",
            "--emit-asm",
            hr_file.to_str().unwrap(),
            "-o",
            asm_path.to_str().unwrap(),
        ])
        .output()
        .expect("run hr-gcc --emit-asm");
    assert!(asm_out.status.success());
    assert!(std::fs::read_to_string(&asm_path)
        .unwrap()
        .contains("triple"));

    let gimple_path = tmp_dir.path().join("cli_test.gimple");
    let gimple_out = std::process::Command::new(hr_gcc_bin)
        .args([
            "--target",
            "native",
            "--emit-gimple",
            hr_file.to_str().unwrap(),
            "-o",
            gimple_path.to_str().unwrap(),
        ])
        .output()
        .expect("run hr-gcc --emit-gimple");
    assert!(gimple_out.status.success());
    assert!(std::fs::read_to_string(&gimple_path)
        .unwrap()
        .contains("triple"));

    // 3. Invalid option must fail loudly with non-zero exit code
    let bad_out = std::process::Command::new(hr_gcc_bin)
        .arg("--nonexistent-flag")
        .output()
        .expect("run hr-gcc --nonexistent-flag");
    assert!(!bad_out.status.success());
}

#[test]
#[ignore = "requires MEGADRIVE_GAME_ADDON_PATH pointing to external game_addon.hr"]
fn test_gcc_megadrive_game_addon_optional() {
    let addon_env =
        std::env::var("MEGADRIVE_GAME_ADDON_PATH").expect("MEGADRIVE_GAME_ADDON_PATH not set");
    let unified_addon = std::path::PathBuf::from(addon_env);
    assert!(
        unified_addon.exists(),
        "MEGADRIVE_GAME_ADDON_PATH does not exist: {}",
        unified_addon.display()
    );

    let tmp_dir = tempfile::tempdir().expect("tempdir");
    let obj_path = tmp_dir.path().join("game_addon.o");
    let asm_path = tmp_dir.path().join("game_addon.S");

    compile_file_for_megadrive_gcc(
        unified_addon.to_str().unwrap(),
        obj_path.to_str().unwrap(),
        GccOptLevel::O2,
        false,
    )
    .expect("compile unified game_addon.hr to .o failed");

    compile_file_for_megadrive_gcc(
        unified_addon.to_str().unwrap(),
        asm_path.to_str().unwrap(),
        GccOptLevel::O2,
        true,
    )
    .expect("compile unified game_addon.hr to .S failed");

    let asm_text = std::fs::read_to_string(&asm_path).expect("read game_addon.S");
    for required_sym in [
        "hr_aurora_tick",
        "hr_evaluate_performance",
        "hr_spaceship_tick",
        "hr_spaceship_check",
        "hr_volcano_tick",
        "hr_cfg_step",
        "__hr_stan_active_AuroraPhaseGuard",
        "__hr_stan_active_HROvertimePenalty",
        "__hr_stan_active_VmStageSupervisor",
        "__hr_stan_active_HRRetentionPolicy",
    ] {
        assert!(
            asm_text.contains(required_sym),
            "Unified game_addon.S missing required symbol '{required_sym}'"
        );
    }

    let nm_out = std::process::Command::new("nm")
        .args(["-u", obj_path.to_str().unwrap()])
        .output()
        .expect("run nm -u on game_addon.o");
    assert!(nm_out.status.success());
    let undef_syms = String::from_utf8_lossy(&nm_out.stdout);
    for line in undef_syms.lines() {
        let Some(sym) = line.split_whitespace().last() else {
            continue;
        };
        assert!(
            sym.starts_with("__") || sym.is_empty(),
            "game_addon.o must have zero undefined HR-Lang or bridge symbols (only libgcc __* allowed), found: {sym}"
        );
    }
}
