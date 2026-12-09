//! Tests for the HRMS persistence layer.

use std::fs;

use hrms::{models::HrmsState, persistence};

fn temp_path(name: &str) -> String {
    format!("/tmp/hrms_test_{}.json", name)
}

#[test]
fn test_save_and_load_roundtrip() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            95000.0,
        )
        .unwrap();

    let path = temp_path("roundtrip");
    persistence::save_state(&state, &path).expect("Save should succeed");
    let loaded = persistence::load_state(&path).expect("Load should succeed");

    assert_eq!(loaded.employees.len(), 1);
    assert_eq!(loaded.employees[0].name, "Alice");
    assert_eq!(loaded.departments.len(), 5);

    fs::remove_file(&path).expect("cleanup temp file");
}

#[test]
fn test_load_nonexistent_file() {
    let result = persistence::load_state("/tmp/hrms_nonexistent_file_xyz.json");
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(err.contains("Failed to retrieve"));
}

#[test]
fn test_empty_state_save_load() {
    let state = HrmsState::new();
    let path = temp_path("empty_state");
    persistence::save_state(&state, &path).expect("Save should succeed");

    let loaded = persistence::load_state(&path).expect("Load should succeed");
    assert!(loaded.employees.is_empty());
    assert_eq!(loaded.departments.len(), 5);

    fs::remove_file(&path).expect("cleanup temp file");
}

#[test]
fn test_default_data_path() {
    let path = persistence::default_data_path();
    assert_eq!(path, "hrms_data.json");
}

#[test]
fn test_save_with_multiple_employees() {
    let mut state = HrmsState::new();
    for i in 0..5 {
        state
            .add_employee(
                format!("Employee_{}", i),
                "Role".to_string(),
                "Engineering".to_string(),
                50000.0 + (i as f64 * 1000.0),
            )
            .unwrap();
    }

    let path = temp_path("multi");
    persistence::save_state(&state, &path).expect("Save should succeed");
    let loaded = persistence::load_state(&path).expect("Load should succeed");

    assert_eq!(loaded.employees.len(), 5);
    assert_eq!(loaded.next_employee_id, 6);

    fs::remove_file(&path).expect("cleanup temp file");
}
