//! CLI command integration tests for HR-Lang.
//!
//! Tests the `cmd_init`, `cmd_doc`, and `cmd_test` public functions
//! from the CLI module without touching any source files.

use std::fs;

use hr_lang::cli::{cmd_doc, cmd_init, cmd_test};
use tempfile::TempDir;

// ── Helpers ─────────────────────────────────────────────────────

/// Minimal valid HR-Lang source that defines a simple function.
const VALID_HR_SOURCE: &str = r#"
cook greet || {uwu}
    ngl {{hey bestie}} >_<
{owo}
"#;

/// HR-Lang source containing a passing test function.
const TEST_HR_SOURCE: &str = r#"
cook test_always_passes || {uwu}
    ngl {{probe passed, no cap}} >_<
{owo}
"#;

// ── cmd_init tests ──────────────────────────────────────────────

#[test]
fn test_cmd_init_creates_project_files() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    // Pass absolute path so cmd_init creates the project inside the temp dir
    // without needing to change CWD.
    let project_path = tmp.path().join("my_project");
    let name = project_path.to_str().unwrap();

    let result = cmd_init(name);
    assert!(result.is_ok(), "cmd_init should succeed: {result:?}");
    assert!(project_path.exists(), "project directory should exist");

    let main_hr = project_path.join("main.hr");
    assert!(main_hr.exists(), "main.hr should be created");

    let hookups = project_path.join("hookups.toml");
    assert!(hookups.exists(), "hookups.toml should be created");
}

#[test]
fn test_cmd_init_main_hr_contains_hr_keywords() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let project_path = tmp.path().join("keyword_check");
    let name = project_path.to_str().unwrap();

    cmd_init(name).expect("cmd_init should succeed");

    let content = fs::read_to_string(project_path.join("main.hr")).expect("read main.hr");
    assert!(
        content.contains("cook"),
        "main.hr should contain 'cook' keyword"
    );
    assert!(
        content.contains("ngl"),
        "main.hr should contain 'ngl' keyword"
    );
    assert!(
        content.contains("vibe"),
        "main.hr should contain 'vibe' keyword"
    );
    assert!(
        content.contains(">_<"),
        "main.hr should contain statement terminator"
    );
}

#[test]
fn test_cmd_init_fails_if_directory_exists() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let project_path = tmp.path().join("existing_project");
    fs::create_dir(&project_path).expect("create dir");
    let name = project_path.to_str().unwrap();

    let result = cmd_init(name);
    assert_eq!(
        result,
        Err(1),
        "cmd_init should fail with Err 1 // when directory already exists"
    );
}

#[test]
fn test_cmd_init_hookups_toml_contains_project_name() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let project_path = tmp.path().join("named_project");
    let name = project_path.to_str().unwrap();

    cmd_init(name).expect("cmd_init should succeed");

    let content = fs::read_to_string(project_path.join("hookups.toml")).expect("read hookups.toml");
    assert!(
        content.contains("named_project"),
        "hookups.toml should contain the project name"
    );
}

// ── cmd_doc tests ───────────────────────────────────────────────

#[test]
fn test_cmd_doc_succeeds_on_valid_file() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let hr_path = tmp.path().join("greet.hr");
    fs::write(&hr_path, VALID_HR_SOURCE).expect("write .hr file");

    let result = cmd_doc(hr_path.to_str().unwrap());
    assert!(
        result.is_ok(),
        "cmd_doc should succeed on valid source: {result:?}"
    );
}

#[test]
fn test_cmd_doc_fails_on_nonexistent_file() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let missing = tmp.path().join("no_such_file.hr");

    let result = cmd_doc(missing.to_str().unwrap());
    assert_eq!(
        result,
        Err(1),
        "cmd_doc should return Err 1 // for nonexistent file"
    );
}

// ── cmd_test tests ──────────────────────────────────────────────

#[test]
fn test_cmd_test_runs_test_functions() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let hr_path = tmp.path().join("probes.hr");
    fs::write(&hr_path, TEST_HR_SOURCE).expect("write test .hr file");

    let result = cmd_test(Some(hr_path.to_str().unwrap()));
    assert!(
        result.is_ok(),
        "cmd_test should pass when test functions succeed: {result:?}"
    );
}

#[test]
fn test_cmd_test_nonexistent_or_unparseable_file_fails_loudly() {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let missing = tmp.path().join("nonexistent_99.hr");

    let missing_res = cmd_test(Some(missing.to_str().unwrap()));
    assert_eq!(
        missing_res,
        Err(1),
        "cmd_test must fail loudly when a requested file cannot be read"
    );

    let broken = tmp.path().join("broken_syntax.hr");
    fs::write(&broken, "cook test_broken || {uwu} ngl {{unclosed\n").expect("write broken .hr");
    let broken_res = cmd_test(Some(broken.to_str().unwrap()));
    assert_eq!(
        broken_res,
        Err(1),
        "cmd_test must fail loudly when a .hr file fails to lex or parse"
    );
}

#[test]
fn test_cmd_test_with_none_scans_cwd() {
    // Create a temp dir with no .hr files — cmd_test(None) should return
    // Ok(()) because finding zero tests is not an error.
    let tmp = TempDir::new().expect("failed to create temp dir");
    let original = std::env::current_dir().expect("failed to get CWD");
    std::env::set_current_dir(tmp.path()).expect("failed to set CWD");

    let result = cmd_test(None);

    std::env::set_current_dir(&original).expect("failed to restore CWD");
    assert!(
        result.is_ok(),
        "cmd_test None // in empty dir should return Ok: {result:?}"
    );
}
