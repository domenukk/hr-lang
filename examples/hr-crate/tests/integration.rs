//! Integration tests for the HR-Lang crate example.
//!
//! These tests verify that the build.rs pipeline works end-to-end:
//! `.hr` files are discovered, validated, and the generated bindings
//! produce correct output when invoked.

use hr_crate_example::hr_run_greetings;

#[test]
fn test_hr_integration_full_pipeline() {
    let output = hr_run_greetings().expect("🗿 Full pipeline failed — HR is broken!");

    // Verify we get exactly 2 output lines from the greetings program:
    // 1. The welcome message from greet("Cargo")
    // 2. The bonus calculation from calculate_bonus(5) = 500
    assert_eq!(
        output.len(),
        2,
        "🗿 Expected 2 output lines, got {}: {output:?}",
        output.len()
    );
}

#[test]
fn test_hr_integration_greeting_content() {
    let output = hr_run_greetings().expect("🗿 Pipeline failed");

    assert_eq!(
        output[0], "Welcome aboard, Cargo! HR has been notified. 💼",
        "🗿 Greeting message mismatch"
    );
}

#[test]
fn test_hr_integration_bonus_content() {
    let output = hr_run_greetings().expect("🗿 Pipeline failed");

    assert_eq!(output[1], "500", "🗿 Bonus calculation mismatch");
}

#[test]
fn test_hr_integration_output_is_deterministic() {
    let output1 = hr_run_greetings().expect("🗿 First run failed");
    let output2 = hr_run_greetings().expect("🗿 Second run failed");

    assert_eq!(
        output1, output2,
        "🗿 HR program is not deterministic — that's a policy violation!"
    );
}
