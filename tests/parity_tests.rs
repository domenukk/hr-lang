//! Parity tests: verify that interpreted (`run`) and compiled (`build`) modes
//! produce identical output for non-interactive example programs.
//!
//! These tests require the `codegen` feature and exercise the full pipeline:
//! 1. Run the example in interpreted mode and capture stdout.
//! 2. Build the example to a native binary.
//! 3. Execute the native binary and capture stdout.
//! 4. Compare the two outputs.
//!
//! Interactive/network examples (calculator, guessing_game, database, todo_list,
//! webserver, hr_curl) are excluded from parity checks but tested for
//! build-ability.

#![cfg(feature = "codegen")]

use std::{
    path::{Path, PathBuf},
    process::Command,
};

mod common;

/// Path to the compiled hr-lang binary.
fn hr_binary() -> PathBuf {
    // Delegates to the shared, robust helper which guarantees the
    // `target/debug/hr-lang` hardlink points at the codegen build before use.
    common::hr_binary()
}

/// Project root directory (where examples/ lives).
fn project_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Run an example in interpreted mode and return stdout lines.
fn run_interpreted(example: &str) -> Vec<String> {
    let hr = hr_binary();
    let example_path = project_root().join("examples").join(example);
    let output = Command::new(&hr)
        .args(["run", example_path.to_str().unwrap()])
        .output()
        .unwrap_or_else(|e| panic!("Failed to run hr-lang: {e}"));

    let stdout = String::from_utf8_lossy(&output.stdout);
    // Strip the hr-lang banner lines (🍆, ✅)
    let filtered_lines: Vec<&str> = stdout
        .lines()
        .filter(|line| {
            !line.contains("🍆")
                && !line.contains("✅")
                && !line.contains("Compiling")
                && !line.contains("Finished")
                && !line.contains("Running")
        })
        .collect();
    let lines: Vec<String> = filtered_lines.iter().map(|s| s.to_string()).collect();
    sanitize_output(lines)
}

/// Build an example to a native binary in a unique temp directory.
/// Returns `(binary_path, temp_dir_path)` — the caller should clean up the
/// temp directory when done (or let it be cleaned by the OS).
fn build_example(example: &str) -> (PathBuf, PathBuf) {
    let hr = hr_binary();
    let example_path = project_root().join("examples").join(example);
    let name = Path::new(example).file_stem().unwrap().to_str().unwrap();

    // Create a unique temp directory per invocation to avoid parallel test races.
    // The name includes the example name (unique within one thread's loop) and
    // pid+thread_id (unique across parallel test threads).
    let unique = format!(
        "hr_test_{name}_{}_{:?}",
        std::process::id(),
        std::thread::current().id()
    );
    let tmp_dir = std::env::temp_dir().join(unique);
    // Re-create the directory fresh to avoid stale artifacts from previous runs.
    if tmp_dir.exists() {
        std::fs::remove_dir_all(&tmp_dir).expect("clean stale temp dir");
    }
    std::fs::create_dir_all(&tmp_dir)
        .unwrap_or_else(|e| panic!("Failed to create temp dir {tmp_dir:?}: {e}"));
    let binary_path = tmp_dir.join(name);

    let output = Command::new(&hr)
        .args([
            "build",
            example_path.to_str().unwrap(),
            "-o",
            binary_path.to_str().unwrap(),
        ])
        .output()
        .unwrap_or_else(|e| panic!("Failed to build {example}: {e}"));

    assert!(
        output.status.success(),
        "Build failed for {example}:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    (binary_path, tmp_dir)
}

/// Clean up a build temp directory.
fn cleanup_build(tmp_dir: &Path) {
    if tmp_dir.exists() {
        std::fs::remove_dir_all(tmp_dir).expect("cleanup build temp dir");
    }
}

/// Run a compiled binary and return stdout lines.
fn run_compiled(binary_path: &Path) -> Vec<String> {
    let output = Command::new(binary_path)
        .output()
        .unwrap_or_else(|e| panic!("Failed to run compiled binary {:?}: {e}", binary_path));

    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines = stdout.lines().map(|s| s.to_string()).collect();
    sanitize_output(lines)
}

/// Mask dynamic handle IDs to avoid parity mismatches when allocation count differs.
fn sanitize_output(lines: Vec<String>) -> Vec<String> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"<native_handle:\d+>").unwrap());

    lines
        .into_iter()
        .map(|line| re.replace_all(&line, "<native_handle:MASKED>").into_owned())
        .collect()
}

/// Type-check an example (should always pass).
fn check_example(example: &str) {
    let hr = hr_binary();
    let example_path = project_root().join("examples").join(example);
    let output = Command::new(&hr)
        .args(["check", example_path.to_str().unwrap()])
        .output()
        .unwrap_or_else(|e| panic!("Failed to check {example}: {e}"));

    assert!(
        output.status.success(),
        "Type-check failed for {example}:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

// ── Type-check tests ────────────────────────────────────────────
// Note: webserver.hr is excluded because it uses legacy double-quoted strings
// with embedded CSS/HTML/JSON containing literal { and } characters, which
// cannot be trivially migrated to brace-string syntax.

#[test]
fn check_all_examples() {
    let examples = [
        "99_bottles.hr",
        "bf_interpreter.hr",
        "binary_search.hr",
        "calculator.hr",
        "code_review.hr",
        "consent_demo.hr",
        "database.hr",
        "factorial.hr",
        "fibonacci.hr",
        "file_io.hr",
        "fizzbuzz.hr",
        "guessing_game.hr",
        "hello.hr",
        "hr_curl.hr",
        "linked_list.hr",
        "regex_demo.hr",
        "sorting.hr",
        "todo_list.hr",
    ];

    for example in &examples {
        check_example(example);
    }
}

// ── Build tests ────────────────────────────────────────────────
// Note: webserver.hr excluded — see check_all_examples comment.

#[test]
fn build_all_examples() {
    let examples = [
        "99_bottles.hr",
        "bf_interpreter.hr",
        "binary_search.hr",
        "calculator.hr",
        "code_review.hr",
        "consent_demo.hr",
        "database.hr",
        "factorial.hr",
        "fibonacci.hr",
        "file_io.hr",
        "fizzbuzz.hr",
        "guessing_game.hr",
        "hello.hr",
        "hr_curl.hr",
        "linked_list.hr",
        "regex_demo.hr",
        "sorting.hr",
        "todo_list.hr",
    ];

    for example in &examples {
        let (_binary_path, tmp_dir) = build_example(example);
        cleanup_build(&tmp_dir);
    }
}

// ── Parity tests (non-interactive examples) ────────────────────
// Each test verifies that `run` and compiled output are identical.

#[test]
fn parity_hello() {
    let example = "hello.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_factorial() {
    let example = "factorial.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_fibonacci() {
    let example = "fibonacci.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_fizzbuzz() {
    let example = "fizzbuzz.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_99_bottles() {
    let example = "99_bottles.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_code_review() {
    let example = "code_review.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_linked_list() {
    let example = "linked_list.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_file_io() {
    let example = "file_io.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_binary_search() {
    let example = "binary_search.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_sorting() {
    let example = "sorting.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_consent_demo() {
    let example = "consent_demo.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_bf_interpreter() {
    let example = "bf_interpreter.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}

#[test]
fn parity_regex_demo() {
    let example = "regex_demo.hr";
    let interpreted = run_interpreted(example);
    let (binary_path, tmp_dir) = build_example(example);
    let compiled = run_compiled(&binary_path);
    cleanup_build(&tmp_dir);

    assert_eq!(
        interpreted, compiled,
        "Parity mismatch for {example}:\n  interpreted: {interpreted:?}\n  compiled:    {compiled:?}"
    );
}
