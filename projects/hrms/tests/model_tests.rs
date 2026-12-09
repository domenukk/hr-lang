//! Tests for the HRMS data models.

use hrms::models::*;

#[test]
fn test_hrms_state_new_has_default_departments() {
    let state = HrmsState::new();
    assert_eq!(state.departments.len(), 5);
    let dept_names: Vec<&str> = state.departments.iter().map(|d| d.name.as_str()).collect();
    assert!(dept_names.contains(&"Engineering"));
    assert!(dept_names.contains(&"HR"));
    assert!(dept_names.contains(&"Finance"));
    assert!(dept_names.contains(&"Marketing"));
    assert!(dept_names.contains(&"Operations"));
}

#[test]
fn test_hrms_state_new_empty_employees() {
    let state = HrmsState::new();
    assert!(state.employees.is_empty());
    assert_eq!(state.next_employee_id, 1);
}

#[test]
fn test_add_employee_success() {
    let mut state = HrmsState::new();
    let id = state
        .add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            95000.0,
        )
        .expect("Should add employee successfully");
    assert_eq!(id, 1);
    assert_eq!(state.employees.len(), 1);
    assert_eq!(state.employees[0].name, "Alice");
    assert_eq!(state.employees[0].status, EmployeeStatus::Active);
}

#[test]
fn test_add_employee_invalid_department() {
    let mut state = HrmsState::new();
    let result = state.add_employee(
        "Bob".to_string(),
        "Cook".to_string(),
        "Culinary".to_string(),
        50000.0,
    );
    assert!(result.is_err());
    assert!(result.unwrap_err().contains("does not exist"));
}

#[test]
fn test_add_employee_negative_salary() {
    let mut state = HrmsState::new();
    let result = state.add_employee(
        "Charlie".to_string(),
        "Intern".to_string(),
        "Engineering".to_string(),
        -1000.0,
    );
    assert!(result.is_err());
}

#[test]
fn test_add_employee_empty_name() {
    let mut state = HrmsState::new();
    let result = state.add_employee(
        "  ".to_string(),
        "Role".to_string(),
        "HR".to_string(),
        50000.0,
    );
    assert!(result.is_err());
}

#[test]
fn test_employee_status_display() {
    assert_eq!(format!("{}", EmployeeStatus::Active), "Active");
    assert_eq!(format!("{}", EmployeeStatus::Terminated), "Terminated");
    assert_eq!(format!("{}", EmployeeStatus::OnLeave), "On Leave");
}

#[test]
fn test_employee_display_format() {
    let emp = Employee {
        id: 42,
        name: "Alice".to_string(),
        role: "Engineer".to_string(),
        department: "Engineering".to_string(),
        salary: 95000.0,
        hire_date: "2024-01-15".to_string(),
        status: EmployeeStatus::Active,
    };
    let display = format!("{}", emp);
    assert!(display.contains("Alice"));
    assert!(display.contains("Engineer"));
    assert!(display.contains("Engineering"));
    assert!(display.contains("95000"));
}

#[test]
fn test_state_serialization_roundtrip() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            95000.0,
        )
        .unwrap();

    let json = serde_json::to_string(&state).unwrap();
    let restored: HrmsState = serde_json::from_str(&json).unwrap();

    assert_eq!(restored.employees.len(), 1);
    assert_eq!(restored.employees[0].name, "Alice");
    assert_eq!(restored.departments.len(), 5);
    assert_eq!(restored.next_employee_id, 2);
}

#[test]
fn test_find_employee() {
    let mut state = HrmsState::new();
    let id = state
        .add_employee(
            "Diana".to_string(),
            "Manager".to_string(),
            "HR".to_string(),
            110000.0,
        )
        .unwrap();
    assert!(state.find_employee(id).is_some());
    assert_eq!(state.find_employee(id).unwrap().name, "Diana");
    assert!(state.find_employee(9999).is_none());
}

#[test]
fn test_search_employees() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "Alice Anderson".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            90000.0,
        )
        .unwrap();
    state
        .add_employee(
            "Bob Baker".to_string(),
            "Manager".to_string(),
            "HR".to_string(),
            100000.0,
        )
        .unwrap();

    let results = state.search_employees("alice");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].name, "Alice Anderson");

    let no_results = state.search_employees("zzzzz");
    assert!(no_results.is_empty());
}

#[test]
fn test_terminate_employee() {
    let mut state = HrmsState::new();
    let id = state
        .add_employee(
            "Eve".to_string(),
            "Analyst".to_string(),
            "Finance".to_string(),
            70000.0,
        )
        .unwrap();

    let name = state.terminate_employee(id).unwrap();
    assert_eq!(name, "Eve");
    assert_eq!(
        state.find_employee(id).unwrap().status,
        EmployeeStatus::Terminated
    );

    // Terminating again should fail
    assert!(state.terminate_employee(id).is_err());
}

#[test]
fn test_total_payroll() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "A".to_string(),
            "E".to_string(),
            "Engineering".to_string(),
            50000.0,
        )
        .unwrap();
    state
        .add_employee(
            "B".to_string(),
            "E".to_string(),
            "Engineering".to_string(),
            60000.0,
        )
        .unwrap();

    assert!((state.total_payroll() - 110000.0).abs() < 0.01);

    // Terminate one, payroll should decrease
    state.terminate_employee(1).unwrap();
    assert!((state.total_payroll() - 60000.0).abs() < 0.01);
}

#[test]
fn test_department_headcount() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "A".to_string(),
            "E".to_string(),
            "Engineering".to_string(),
            50000.0,
        )
        .unwrap();
    state
        .add_employee(
            "B".to_string(),
            "E".to_string(),
            "Engineering".to_string(),
            60000.0,
        )
        .unwrap();
    state
        .add_employee("C".to_string(), "M".to_string(), "HR".to_string(), 70000.0)
        .unwrap();

    assert_eq!(state.department_headcount("Engineering"), 2);
    assert_eq!(state.department_headcount("HR"), 1);
    assert_eq!(state.department_headcount("Finance"), 0);
}

#[test]
fn test_department_report_contains_departments() {
    let state = HrmsState::new();
    let report = state.department_report();
    assert!(report.contains("Engineering"));
    assert!(report.contains("HR"));
    assert!(report.contains("Finance"));
    assert!(report.contains("Department Report"));
}

#[test]
fn test_auto_increment_ids() {
    let mut state = HrmsState::new();
    let id1 = state
        .add_employee("A".to_string(), "E".to_string(), "HR".to_string(), 50000.0)
        .unwrap();
    let id2 = state
        .add_employee("B".to_string(), "E".to_string(), "HR".to_string(), 50000.0)
        .unwrap();
    let id3 = state
        .add_employee("C".to_string(), "E".to_string(), "HR".to_string(), 50000.0)
        .unwrap();
    assert_eq!(id1, 1);
    assert_eq!(id2, 2);
    assert_eq!(id3, 3);
}
