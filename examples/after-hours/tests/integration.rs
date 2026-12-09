//! Integration tests for the after-hours example.
//!
//! Tests all three HR-Lang modules (performance, synergy, drinks)
//! to verify that the build.rs codegen pipeline produces correct native code.

extern crate hr_runtime;

#[test]
fn test_rate_employee_low_years() {
    // 0 years → rating should be 1 (entry level)
    assert_eq!(after_hours::performance::rate_employee_safe(0), 1);
}

#[test]
fn test_rate_employee_mid_years() {
    // 3 years → rating = 3 + 2 = 5
    assert_eq!(after_hours::performance::rate_employee_safe(3), 5);
}

#[test]
fn test_rate_employee_senior() {
    // 10 years → capped at 10
    assert_eq!(after_hours::performance::rate_employee_safe(10), 10);
}

#[test]
fn test_calculate_raise_zero_rating() {
    assert_eq!(after_hours::performance::calculate_raise_safe(0), 0);
}

#[test]
fn test_calculate_raise_positive() {
    // rating 5 → 5 * 3 = 15%
    assert_eq!(after_hours::performance::calculate_raise_safe(5), 15);
}

#[test]
fn test_compatibility_deterministic() {
    // Same inputs should always produce same output
    let score1 = after_hours::synergy::compatibility_score_safe(42, 69);
    let score2 = after_hours::synergy::compatibility_score_safe(42, 69);
    assert_eq!(score1, score2);
}

#[test]
fn test_compatibility_range() {
    // Score should be in 0-100
    let score = after_hours::synergy::compatibility_score_safe(1, 2);
    assert!((0..=100).contains(&score));
}

#[test]
fn test_date_night_zero_budget() {
    assert_eq!(after_hours::synergy::date_night_plan_safe(0), 0);
}

#[test]
fn test_date_night_positive_budget() {
    // budget 100 → 100/10 + 5 = 15
    assert_eq!(after_hours::synergy::date_night_plan_safe(100), 15);
}

#[test]
fn test_drinks_needed_zero_team() {
    assert_eq!(after_hours::drinks::drinks_needed_safe(0), 0);
}

#[test]
fn test_drinks_needed_positive() {
    // team of 5 → 5*2 + 1 = 11
    assert_eq!(after_hours::drinks::drinks_needed_safe(5), 11);
}

#[test]
fn test_bar_tab_zero_drinks() {
    assert_eq!(after_hours::drinks::bar_tab_safe(0), 0);
}

#[test]
fn test_bar_tab_positive() {
    // 10 drinks → base = 10*12 = 120, tip = 120/5 = 24, total = 144
    assert_eq!(after_hours::drinks::bar_tab_safe(10), 144);
}
