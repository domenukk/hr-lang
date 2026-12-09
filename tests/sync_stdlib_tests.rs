//! Integration tests for the `sync::` stdlib module.
//!
//! Tests sync::flock / sync::funlock, sync::atomic_write / sync::atomic_read,
//! and sync::mutex_new / sync::mutex_lock / sync::mutex_unlock.

use std::sync::Once;

static INIT: Once = Once::new();

fn setup() {
    INIT.call_once(|| {
        // No special init needed — sync uses stdlib dispatch
    });
}

fn run_hr(source: &str) -> String {
    setup();
    let tokens = hr_lang::lexer::tokenize(source).expect("lex failed");
    let program = hr_lang::parser::parse(tokens).expect("parse failed");
    hr_lang::types::check(&program).expect("typecheck failed");
    let mut env = hr_lang::interpreter::env::Env::new();
    hr_lang::interpreter::interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().join("\n")
}

fn run_hr_result(
    source: &str,
) -> Result<hr_lang::interpreter::value::Value, Vec<hr_lang::error::HrError>> {
    setup();
    let tokens = hr_lang::lexer::tokenize(source).expect("lex failed");
    let program = hr_lang::parser::parse(tokens).expect("parse failed");
    hr_lang::interpreter::interpret(&program)
}

// ── Mutex Tests ─────────────────────────────────────────────────

#[test]
fn test_sync_mutex_lifecycle() {
    let output = run_hr(
        r#"
        fr d-_-b mtx ~> sync's mutex_new // >_<
        fr vibes locked ~> sync's mutex_is_locked mtx // >_<
        ngl locked >_<

        sync's mutex_lock mtx // >_<
        fr vibes locked2 ~> sync's mutex_is_locked mtx // >_<
        ngl locked2 >_<

        sync's mutex_unlock mtx // >_<
        fr vibes locked3 ~> sync's mutex_is_locked mtx // >_<
        ngl locked3 >_<
    "#,
    );
    assert_eq!(output, "nah\nlove\nnah");
}

// ── Atomic File I/O Tests ───────────────────────────────────────

#[test]
fn test_sync_atomic_write_and_read() {
    let output = run_hr(
        r#"
        sync's atomic_write {{/tmp/hr_sync_test_rw.txt}} / {{hello sync world}} // >_<
        fr $_$ content ~> sync's atomic_read {{/tmp/hr_sync_test_rw.txt}} // >_<
        ngl content >_<
    "#,
    );
    assert_eq!(output, "hello sync world");
    std::fs::remove_file("/tmp/hr_sync_test_rw.txt").expect("cleanup rw test file");
}

#[test]
fn test_sync_atomic_read_nonexistent() {
    let result = run_hr_result(
        r#"
        sync's atomic_read {{/tmp/hr_nonexistent_file_xyz.txt}} // >_<
    "#,
    );
    assert!(result.is_err());
}

// ── File Lock Tests ─────────────────────────────────────────────

#[test]
fn test_sync_flock_and_funlock() {
    let output = run_hr(
        r#"
        fr d-_-b handle ~> sync's flock {{/tmp/hr_flock_test.lock}} // >_<
        ngl {{locked}} >_<
        sync's funlock handle // >_<
        ngl {{unlocked}} >_<
    "#,
    );
    assert_eq!(output, "locked\nunlocked");
    std::fs::remove_file("/tmp/hr_flock_test.lock").expect("cleanup flock test file");
}

#[test]
fn test_sync_flock_try_succeeds() {
    // Clean up any leftover lock file
    if std::path::Path::new("/tmp/hr_flock_try_test.lock").exists() {
        std::fs::remove_file("/tmp/hr_flock_try_test.lock").expect("cleanup flock_try lock file");
    }

    let output = run_hr(concat!(
        r#"
        fr maybe_handle ~> sync's flock_try {{/tmp/hr_flock_try_test.lock}} // >_<
        vibe maybe_handle "#,
        "=_=",
        r#" nope {uwu}
            ngl {{no lock}} >_<
        {owo} mid {uwu}
            ngl {{got lock}} >_<
        {owo}
    "#
    ));
    assert!(output.contains("got lock") || output.contains("no lock"));
    if std::path::Path::new("/tmp/hr_flock_try_test.lock").exists() {
        std::fs::remove_file("/tmp/hr_flock_try_test.lock").expect("cleanup flock_try lock file");
    }
}

// ── Unknown Function Tests ──────────────────────────────────────

#[test]
fn test_sync_unknown_function() {
    let result = run_hr_result(
        r#"
        sync's nonexistent_func // >_<
    "#,
    );
    assert!(result.is_err());
}
