//! Bounds-checking tests for HR-Lang arrays.
//!
//! Verifies that array index-out-of-bounds is caught in both interpreter
//! and compiled (JIT) modes. Uses meme-y HR-Lang variable names.

use hr_lang::{
    interpreter::{env::Env, interpret, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

#[cfg(feature = "codegen")]
mod common;

// ── Helpers ─────────────────────────────────────────────────────────

/// Full pipeline with output capture.
fn run_with_output(src: &str) -> (Value, Vec<String>) {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let mut env = Env::new();
    let val = interpret_with_env(&program, &mut env).expect("interpreter failed");
    (val, env.get_output().to_vec())
}

/// Full pipeline, expecting a runtime error.
fn run_err(src: &str) -> String {
    let tokens = tokenize(src).expect("lexer failed");
    let program = parse(tokens).expect("parser failed");
    let err = interpret(&program).expect_err(&format!("Expected runtime error for: {src}"));
    format!("{}", err[0])
}

// ════════════════════════════════════════════════════════════════════
// INTERPRETER MODE — In-bounds access (should succeed)
// ════════════════════════════════════════════════════════════════════

#[test]
fn interp_vibes_array_first_element() {
    let (_, out) = run_with_output("fr d-_-b mega_rizz ~> [420, 77, 1337] >_< ngl mega_rizz@0 >_<");
    assert_eq!(out, vec!["420"]);
}

#[test]
fn interp_vibes_array_last_element() {
    let (_, out) = run_with_output("fr d-_-b mega_drip ~> [420, 77, 1337] >_< ngl mega_drip@2 >_<");
    assert_eq!(out, vec!["1337"]);
}

#[test]
fn interp_vibes_array_middle_element() {
    let (_, out) = run_with_output("fr d-_-b slay ~> [10, 20, 30, 40, 50] >_< ngl slay@2 >_<");
    assert_eq!(out, vec!["30"]);
}

#[test]
fn interp_vibes_array_single_element() {
    let (_, out) = run_with_output("fr d-_-b loner ~> [42] >_< ngl loner@0 >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn interp_vibes_array_write_and_read() {
    let src = r#"
        jk bussin ~> [1, 2, 3] >_<
        bussin@1 ~> 999 >_<
        ngl bussin@1 >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["999"]);
}

#[test]
fn interp_vibes_array_write_first_and_last() {
    let src = r#"
        jk squad ~> [0, 0, 0] >_<
        squad@0 ~> 111 >_<
        squad@2 ~> 333 >_<
        ngl squad@0 >_<
        ngl squad@2 >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["111", "333"]);
}

// ════════════════════════════════════════════════════════════════════
// INTERPRETER MODE — Out-of-bounds access (should error)
// ════════════════════════════════════════════════════════════════════

#[test]
fn interp_caught_lackin_oob_read_past_end() {
    let msg = run_err("ngl [1, 2, 3]@3 >_<");
    assert!(
        msg.to_lowercase().contains("out of bounds")
            || msg.to_lowercase().contains("index")
            || msg.to_lowercase().contains("range"),
        "Expected OOB error, got: {msg}"
    );
}

#[test]
fn interp_caught_lackin_oob_read_way_past_end() {
    run_err("ngl [1, 2, 3]@100 >_<");
}

#[test]
fn interp_caught_lackin_oob_read_negative() {
    // Negative index should also be caught
    let src = r#"
        fr d-_-b yikes ~> [10, 20, 30] >_<
        fr d-_-b sketchy ~> 0 -_- 1 >_<
        ngl yikes@sketchy >_<
    "#;
    run_err(src);
}

#[test]
fn interp_caught_lackin_oob_empty_array() {
    run_err("ngl []@0 >_<");
}

#[test]
fn interp_caught_lackin_oob_write_past_end() {
    let src = r#"
        jk no_cap ~> [1, 2] >_<
        no_cap@2 ~> 99 >_<
    "#;
    run_err(src);
}

#[test]
fn interp_caught_lackin_oob_write_negative() {
    let src = r#"
        jk sus ~> [10, 20] >_<
        fr d-_-b bad_idx ~> 0 -_- 5 >_<
        sus@bad_idx ~> 99 >_<
    "#;
    run_err(src);
}

// ════════════════════════════════════════════════════════════════════
// INTERPRETER MODE — Edge cases
// ════════════════════════════════════════════════════════════════════

#[test]
fn interp_vibes_array_push_then_access() {
    // After push, the new element should be accessible
    let src = r#"
        jk stack ~> [1, 2, 3] >_<
        yeet stack / 4 // >_<
        ngl stack@3 >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["4"]);
}

#[test]
fn interp_vibes_array_loop_bounds() {
    // Access every element via loop — all should be in-bounds
    let src = r#"
        fr d-_-b gang ~> [10, 20, 30, 40, 50] >_<
        jk total ~> 0 >_<
        grind i <-- 0..#gang {uwu}
            total ~> total +_+ gang@i >_<
        {owo}
        ngl total >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["150"]);
}

#[test]
fn interp_caught_lackin_oob_loop_one_past() {
    // Intentionally access one-past-end in a loop
    let src = r#"
        fr d-_-b oof ~> [1, 2, 3] >_<
        grind i <-- 0..4 {uwu}
            ngl oof@i >_<
        {owo}
    "#;
    run_err(src);
}

// ════════════════════════════════════════════════════════════════════
// INTERPRETER MODE — String arrays
// ════════════════════════════════════════════════════════════════════

#[test]
fn interp_vibes_string_array_access() {
    let src = r#"
        fr d-_-b memes ~> [{{based}}, {{cringe}}, {{mid}}] >_<
        ngl memes@0 >_<
        ngl memes@2 >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["based", "mid"]);
}

#[test]
fn interp_caught_lackin_string_array_oob() {
    let src = r#"
        fr d-_-b cope_arr ~> [{{a}}, {{b}}] >_<
        ngl cope_arr@2 >_<
    "#;
    run_err(src);
}

// ════════════════════════════════════════════════════════════════════
// INTERPRETER MODE — Computed index OOB
// ════════════════════════════════════════════════════════════════════

#[test]
fn interp_caught_lackin_computed_oob() {
    let src = r#"
        fr d-_-b data ~> [1, 2, 3, 4, 5] >_<
        fr d-_-b offset ~> #data >_<
        ngl data@offset >_<
    "#;
    run_err(src);
}

#[test]
fn interp_vibes_computed_last_valid() {
    let src = r#"
        fr d-_-b data ~> [1, 2, 3, 4, 5] >_<
        fr d-_-b last_idx ~> #data -_- 1 >_<
        ngl data@last_idx >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["5"]);
}

// ════════════════════════════════════════════════════════════════════
// INTERPRETER MODE — Function returning OOB
// ════════════════════════════════════════════════════════════════════

#[test]
fn interp_caught_lackin_oob_inside_function() {
    let src = r#"
        cook get_yeet |d-_-b arr, d-_-b idx| ~> d-_-b {uwu}
            cooked arr@idx >_<
        {owo}
        fr d-_-b bruh ~> [10, 20] >_<
        ngl get_yeet bruh / 5 // >_<
    "#;
    run_err(src);
}

#[test]
fn interp_vibes_function_valid_access() {
    let src = r#"
        cook get_valid |d-_-b arr, d-_-b idx| ~> d-_-b {uwu}
            cooked arr@idx >_<
        {owo}
        fr d-_-b chad ~> [100, 200, 300] >_<
        ngl get_valid chad / 1 // >_<
    "#;
    let (_, out) = run_with_output(src);
    assert_eq!(out, vec!["200"]);
}

// ════════════════════════════════════════════════════════════════════
// COMPILED MODE — JIT parity + OOB abort tests
// These run via subprocess and require the codegen feature.
// ════════════════════════════════════════════════════════════════════

#[cfg(feature = "codegen")]
mod compiled_bounds {
    use std::{path::PathBuf, process::Command};

    /// Path to the compiled hr-lang binary.
    fn hr_binary() -> PathBuf {
        // Delegates to the shared, robust helper which guarantees the
        // `target/debug/hr-lang` hardlink points at the codegen build.
        super::common::hr_binary()
    }

    fn project_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    /// Run an .hr file in interpreted mode, return (stdout_lines, success).
    fn run_interpreted(hr_file: &str) -> (Vec<String>, bool) {
        let hr = hr_binary();
        let path = project_root().join("tests/scratch_hr").join(hr_file);
        let output = Command::new(&hr)
            .args(["run", path.to_str().unwrap()])
            .output()
            .unwrap_or_else(|e| panic!("Failed to run interpreted {hr_file}: {e}"));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let lines: Vec<String> = stdout
            .lines()
            .filter(|l| !l.contains('🍆') && !l.contains('✅'))
            .map(|s| s.to_string())
            .collect();
        (lines, output.status.success())
    }

    /// Run an .hr file with --jit, return (stdout_lines, success, stderr).
    fn run_jit(hr_file: &str) -> (Vec<String>, bool, String) {
        let hr = hr_binary();
        let path = project_root().join("tests/scratch_hr").join(hr_file);
        let output = Command::new(&hr)
            .args(["run", "--jit", path.to_str().unwrap()])
            .output()
            .unwrap_or_else(|e| panic!("Failed to run JIT {hr_file}: {e}"));
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let lines: Vec<String> = stdout
            .lines()
            .filter(|l| !l.contains('🍆') && !l.contains('✅') && !l.contains('🔥'))
            .map(|s| s.to_string())
            .collect();
        (lines, output.status.success(), stderr)
    }

    // ── Valid access parity: interpreted == JIT ──

    #[test]
    fn compiled_vibes_valid_bounds_parity() {
        let (interp_out, interp_ok) = run_interpreted("bounds_check_valid.hr");
        assert!(interp_ok, "Interpreted mode failed for valid bounds test");

        let (jit_out, jit_ok, _) = run_jit("bounds_check_valid.hr");
        assert!(jit_ok, "JIT mode failed for valid bounds test");

        // JIT output should match interpreted output
        assert_eq!(
            interp_out, jit_out,
            "Parity mismatch (interpreted vs JIT) for valid bounds:\n  interpreted: {interp_out:?}\n  jit: {jit_out:?}"
        );
    }

    #[test]
    fn compiled_vibes_valid_bounds_expected_output() {
        let (out, ok) = run_interpreted("bounds_check_valid.hr");
        assert!(ok, "Valid bounds test should succeed");
        // Verify key expected values are in output
        assert!(
            out.iter().any(|i: &String| i == "420"),
            "Expected 420 in output"
        );
        assert!(
            out.iter().any(|i: &String| i == "77"),
            "Expected 77 in output"
        );
        assert!(
            out.iter().any(|i: &String| i == "1337"),
            "Expected 1337 in output"
        );
        assert!(
            out.iter().any(|i: &String| i == "111"),
            "Expected 111 (write)"
        );
        assert!(
            out.iter().any(|i: &String| i == "222"),
            "Expected 222 (write)"
        );
        assert!(
            out.iter().any(|i: &String| i == "333"),
            "Expected 333 (write)"
        );
        assert!(
            out.iter().any(|i: &String| i == "50"),
            "Expected 50 (last element)"
        );
        assert!(
            out.iter().any(|i: &String| i == "150"),
            "Expected 150 (loop sum)"
        );
        assert!(
            out.iter().any(|i: &String| i == "based"),
            "Expected 'based' (string arr)"
        );
        assert!(
            out.iter().any(|i: &String| i == "mid"),
            "Expected 'mid' (string arr)"
        );
        assert!(
            out.iter().any(|i: &String| i == "4"),
            "Expected 4 (pushed element)"
        );
    }

    // ── OOB read: should fail in both modes ──

    #[test]
    fn compiled_caught_lackin_oob_read_interp() {
        let (_, ok) = run_interpreted("bounds_check_oob_read.hr");
        assert!(!ok, "OOB read should fail in interpreted mode");
    }

    #[test]
    fn compiled_caught_lackin_oob_read_jit() {
        let (_, ok, stderr) = run_jit("bounds_check_oob_read.hr");
        assert!(!ok, "OOB read should fail in JIT mode");
        // Verify the error message mentions out of bounds
        let combined = stderr.to_lowercase();
        assert!(
            combined.contains("out of bounds")
                || combined.contains("index")
                || combined.contains("bounds"),
            "OOB error should mention bounds in stderr: {stderr}"
        );
    }

    // ── OOB write: should fail in both modes ──

    #[test]
    fn compiled_caught_lackin_oob_write_interp() {
        let (_, ok) = run_interpreted("bounds_check_oob_write.hr");
        assert!(!ok, "OOB write should fail in interpreted mode");
    }

    #[test]
    fn compiled_caught_lackin_oob_write_jit() {
        let (_, ok, stderr) = run_jit("bounds_check_oob_write.hr");
        assert!(!ok, "OOB write should fail in JIT mode");
        let combined = stderr.to_lowercase();
        assert!(
            combined.contains("out of bounds")
                || combined.contains("index")
                || combined.contains("bounds"),
            "OOB write error should mention bounds in stderr: {stderr}"
        );
    }

    // ── Build mode (AOT): test valid bounds output ──

    #[test]
    fn compiled_vibes_build_valid_bounds() {
        let hr = hr_binary();
        let path = project_root().join("tests/scratch_hr/bounds_check_valid.hr");
        let tmp_dir = std::env::temp_dir().join(format!("hr_bounds_build_{}", std::process::id()));
        if tmp_dir.exists() {
            std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
        }
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let binary_path = tmp_dir.join("bounds_test");

        let build_output = Command::new(&hr)
            .args([
                "build",
                path.to_str().unwrap(),
                "-o",
                binary_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();

        if !build_output.status.success() {
            let stderr = String::from_utf8_lossy(&build_output.stderr);
            if tmp_dir.exists() {
                std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
            }
            panic!("AOT build failed for valid bounds test: {stderr}");
        }

        // If build succeeded, run the binary and verify output
        let run_output = Command::new(&binary_path).output().unwrap();
        assert!(
            run_output.status.success(),
            "Built binary should succeed for valid bounds"
        );
        let stdout = String::from_utf8_lossy(&run_output.stdout);
        assert!(
            stdout.contains("420") && stdout.contains("150"),
            "Built binary should produce expected output"
        );

        if tmp_dir.exists() {
            std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
        }
    }

    // ── Build mode (AOT): OOB should abort ──

    #[test]
    fn compiled_caught_lackin_build_oob_read() {
        let hr = hr_binary();
        let path = project_root().join("tests/scratch_hr/bounds_check_oob_read.hr");
        let tmp_dir =
            std::env::temp_dir().join(format!("hr_bounds_oob_build_{}", std::process::id()));
        if tmp_dir.exists() {
            std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
        }
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let binary_path = tmp_dir.join("bounds_oob_test");

        let build_output = Command::new(&hr)
            .args([
                "build",
                path.to_str().unwrap(),
                "-o",
                binary_path.to_str().unwrap(),
            ])
            .output()
            .unwrap();

        if !build_output.status.success() {
            let stderr = String::from_utf8_lossy(&build_output.stderr);
            if tmp_dir.exists() {
                std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
            }
            panic!("AOT build failed for OOB read test: {stderr}");
        }

        // Built binary should abort/crash on OOB access
        let run_output = Command::new(&binary_path).output().unwrap();
        assert!(
            !run_output.status.success(),
            "Built binary should abort on OOB access"
        );
        let stderr = String::from_utf8_lossy(&run_output.stderr).to_lowercase();
        assert!(
            stderr.contains("out of bounds")
                || stderr.contains("index")
                || stderr.contains("panicked"),
            "OOB abort should mention bounds: {stderr}"
        );

        if tmp_dir.exists() {
            std::fs::remove_dir_all(&tmp_dir).expect("cleanup temp dir");
        }
    }
}
