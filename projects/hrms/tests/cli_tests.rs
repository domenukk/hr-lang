//! Tests for the CLI command handlers.

use hrms::{cli_mode, models::HrmsState};

#[test]
fn test_cmd_help() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("help", &mut state);
    assert!(output.contains("help"));
    assert!(output.contains("add"));
    assert!(output.contains("list"));
    assert!(output.contains("search"));
    assert!(output.contains("payroll"));
    assert!(output.contains("report"));
}

#[test]
fn test_cmd_add_employee() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("add Alice Engineer Engineering 95000", &mut state);
    assert!(output.contains("onboarded successfully"));
    assert_eq!(state.employees.len(), 1);
    assert_eq!(state.employees[0].name, "Alice");
}

#[test]
fn test_cmd_add_employee_missing_args() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("add Alice", &mut state);
    assert!(output.contains("HR Policy Violation"));
}

#[test]
fn test_cmd_list_empty() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("list", &mut state);
    assert!(output.contains("No employees"));
}

#[test]
fn test_cmd_list_with_employees() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            95000.0,
        )
        .unwrap();
    let output = cli_mode::handle_command("list", &mut state);
    assert!(output.contains("Alice"));
    assert!(output.contains("Employee Roster"));
}

#[test]
fn test_cmd_search_found() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            95000.0,
        )
        .unwrap();
    let output = cli_mode::handle_command("search Alice", &mut state);
    assert!(output.contains("Alice"));
    assert!(output.contains("Search Results"));
}

#[test]
fn test_cmd_search_not_found() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("search ZZZ", &mut state);
    assert!(output.contains("No employees found"));
}

#[test]
fn test_cmd_department_list() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("department list", &mut state);
    assert!(output.contains("Engineering"));
    assert!(output.contains("HR"));
    assert!(output.contains("Finance"));
}

#[test]
fn test_cmd_department_add() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("department add Legal", &mut state);
    assert!(output.contains("created successfully"));
    assert_eq!(state.departments.len(), 6);
}

#[test]
fn test_cmd_delete() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            95000.0,
        )
        .unwrap();
    let output = cli_mode::handle_command("delete 1", &mut state);
    assert!(output.contains("terminated"));
}

#[test]
fn test_cmd_delete_nonexistent() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("delete 999", &mut state);
    assert!(output.contains("not found"));
}

#[test]
fn test_cmd_unknown() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("foobar", &mut state);
    assert!(output.contains("Unknown command"));
}

#[test]
fn test_cmd_quit() {
    let mut state = HrmsState::new();
    let output = cli_mode::handle_command("quit", &mut state);
    assert!(output.contains("Goodbye"));
}

#[test]
fn test_cmd_report() {
    let mut state = HrmsState::new();
    state
        .add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            95000.0,
        )
        .unwrap();
    let output = cli_mode::handle_command("report", &mut state);
    assert!(output.contains("Department Report"));
    assert!(output.contains("Engineering"));
}

#[test]
fn test_cmd_payroll_executes_hr_lang_without_fallback() {
    let mut state = HrmsState::new();
    // Salary 100,000:
    // Tax: 30000*0.10 (3000) + 40000*0.20 (8000) + 30000*0.30 (9000) = 20000.00
    // Deductions: 3000 + 100000*0.05 (5000) = 8000.00
    // Net: 100000 - 20000 - 8000 = 72000.00
    // Also include HR-Lang delimiters in the employee name to ensure zero source interpolation.
    let tricky_name = "Alice }}} >_< ngl {{injected}}";
    state
        .add_employee(
            tricky_name.to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            100_000.0,
        )
        .unwrap();
    state
        .add_employee(
            "Bob".to_string(),
            "Analyst".to_string(),
            "Finance".to_string(),
            25_000.0,
        )
        .unwrap();

    let output = cli_mode::handle_command("payroll", &mut state);
    assert!(
        !output.contains("fallback"),
        "cmd_payroll must execute payroll.hr directly without fallback, got:\n{output}"
    );
    assert!(
        !output.contains("HR Policy Violation"),
        "cmd_payroll failed:\n{output}"
    );
    assert!(output.contains(&format!(
        "{}: Gross=$100000.00, Tax=$20000.00, Net=$72000.00",
        tricky_name
    )));
    // Salary 25,000: Tax=2500.00, Deductions=3000+1250=4250.00, Net=18250.00
    assert!(output.contains("Bob: Gross=$25000.00, Tax=$2500.00, Net=$18250.00"));
    assert!(output.contains("Total Payroll: $125000.00"));
}
