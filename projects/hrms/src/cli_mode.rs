//! 🖥️ Interactive CLI mode for the HRMS.
//!
//! Provides a command-line interface for managing employees, running payroll,
//! and generating reports interactively.

use std::io::{self, BufRead, Write};

use hr_lang::{
    interpreter::{interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
};

use crate::{
    audit,
    hr_engine::{default_hr_files_path, HrEngine},
    models::HrmsState,
    persistence,
};

/// Runs the interactive CLI loop, reading commands from stdin.
pub fn run_cli() {
    let mut state = load_initial_state();
    let stdin = io::stdin();
    let stdout = io::stdout();

    println!("Welcome to the HR Management System! 👔");
    println!("Type 'help' for available commands.\n");

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(e) => {
                eprintln!("❌ HR Policy Violation: Failed to read input: {}", e);
                continue;
            }
        };
        let trimmed = line.trim().to_string();
        if trimmed.is_empty() {
            print_prompt(&stdout);
            continue;
        }

        let result = handle_command(&trimmed, &mut state);
        println!("{}", result);

        if trimmed == "quit" || trimmed == "exit" {
            break;
        }

        print_prompt(&stdout);
    }
}

/// Prints the HRMS prompt.
fn print_prompt(stdout: &io::Stdout) {
    let mut handle = stdout.lock();
    if let Err(err) = write!(handle, "🏢 HRMS> ") {
        eprintln!("⚠️ Failed to write CLI prompt: {}", err);
    }
    if let Err(err) = handle.flush() {
        eprintln!("⚠️ Failed to flush CLI prompt: {}", err);
    }
}

/// Loads the initial state from disk or creates a fresh state.
fn load_initial_state() -> HrmsState {
    let path = persistence::default_data_path();
    match persistence::load_state(&path) {
        Ok(state) => {
            println!("📂 Loaded existing employee records from '{}'", path);
            state
        }
        Err(err) => {
            println!(
                "📂 Starting with a fresh employee database (could not load '{}': {}).",
                path, err
            );
            HrmsState::new()
        }
    }
}

/// Handles a single CLI command and returns the response string.
///
/// Each command is implemented as a pure function of state → result so it
/// can be tested without stdin/stdout.
pub fn handle_command(input: &str, state: &mut HrmsState) -> String {
    let parts: Vec<&str> = input.split_whitespace().collect();
    if parts.is_empty() {
        return String::new();
    }

    match parts[0] {
        "help" => cmd_help(),
        "add" => cmd_add(&parts[1..], state),
        "list" => cmd_list(state),
        "search" => cmd_search(&parts[1..], state),
        "payroll" => cmd_payroll(state),
        "report" => cmd_report(state),
        "department" => cmd_department(&parts[1..], state),
        "delete" => cmd_delete(&parts[1..], state),
        "save" => cmd_save(state),
        "load" => cmd_load(state),
        "audit" => cmd_audit(state),
        "quit" | "exit" => "👋 Goodbye! Thank you for using HRMS.".to_string(),
        other => format!(
            "❌ HR Policy Violation: Unknown command '{}'. Type 'help' for available commands.",
            other
        ),
    }
}

/// Shows available commands.
fn cmd_help() -> String {
    let mut help = String::new();
    help.push_str("📖 HRMS Command Reference\n");
    help.push_str("══════════════════════════════════════\n");
    help.push_str("  help                              — Show this help message\n");
    help.push_str("  add <name> <role> <dept> <salary>  — Onboard a new employee\n");
    help.push_str("  list                              — List all employees\n");
    help.push_str("  search <query>                    — Search employees by name\n");
    help.push_str("  payroll                           — Run payroll calculation\n");
    help.push_str("  report                            — Generate department report\n");
    help.push_str("  department list                   — List all departments\n");
    help.push_str("  department add <name>             — Add a new department\n");
    help.push_str("  delete <id>                       — Terminate an employee\n");
    help.push_str("  audit                             — View audit trail\n");
    help.push_str("  save                              — Save records to disk\n");
    help.push_str("  load                              — Load records from disk\n");
    help.push_str("  quit / exit                       — Exit HRMS\n");
    help.push_str("══════════════════════════════════════");
    help
}

/// Adds a new employee: `add <name> <role> <department> <salary>`
fn cmd_add(args: &[&str], state: &mut HrmsState) -> String {
    if args.len() < 4 {
        return "❌ HR Policy Violation: Usage: add <name> <role> <department> <salary>"
            .to_string();
    }
    let name = args[0].to_string();
    let role = args[1].to_string();
    let department = args[2].to_string();
    let salary: f64 = match args[3].parse() {
        Ok(s) => s,
        Err(err) => {
            return format!(
                "❌ HR Policy Violation: '{}' is not a valid salary amount ({})",
                args[3], err
            )
        }
    };

    match state.add_employee(name.clone(), role, department, salary) {
        Ok(id) => {
            audit::log_action(
                state,
                "CLI",
                "ADD_EMPLOYEE",
                &format!("Added employee '{}' with ID {}", name, id),
            );
            format!("✅ New hire onboarded successfully! Employee ID: {}", id)
        }
        Err(e) => e,
    }
}

/// Lists all employees.
fn cmd_list(state: &HrmsState) -> String {
    if state.employees.is_empty() {
        return "📋 No employees in the system yet. Use 'add' to onboard someone!".to_string();
    }
    let mut output = String::new();
    output.push_str("📋 Employee Roster\n");
    output.push_str("══════════════════════════════════════\n");
    for emp in &state.employees {
        output.push_str(&format!("  {}\n", emp));
    }
    output.push_str("══════════════════════════════════════\n");
    output.push_str(&format!("Total: {} employee(s)", state.employees.len()));
    output
}

/// Searches employees by name.
fn cmd_search(args: &[&str], state: &HrmsState) -> String {
    if args.is_empty() {
        return "❌ HR Policy Violation: Usage: search <query>".to_string();
    }
    let query = args.join(" ");
    let results = state.search_employees(&query);
    if results.is_empty() {
        return format!("🔍 No employees found matching '{}'", query);
    }
    let mut output = format!("🔍 Search Results for '{}'\n", query);
    output.push_str("══════════════════════════════════════\n");
    for emp in &results {
        output.push_str(&format!("  {}\n", emp));
    }
    output.push_str(&format!("Found: {} employee(s)", results.len()));
    output
}

/// Canonical HR-Lang driver evaluating `calculate_tax` and `calculate_net_pay`
/// from `payroll.hr` using the bound `emp_salary` variable.
const PAYROLL_EVAL_SNIPPET: &str = "\
jk emp_tax ~> calculate_tax emp_salary // >_<
jk emp_net ~> calculate_net_pay emp_salary // >_<
";

/// Runs payroll calculations via the HR-lang `payroll.hr` module.
fn cmd_payroll(state: &HrmsState) -> String {
    let active_employees: Vec<&crate::models::Employee> = state
        .employees
        .iter()
        .filter(|e| e.status == crate::models::EmployeeStatus::Active)
        .collect();

    if active_employees.is_empty() {
        return "📋 No active employees to process payroll for.".to_string();
    }

    let engine = HrEngine::new(default_hr_files_path());
    let mut env = match engine.load_module_env("payroll.hr", state) {
        Ok(loaded_env) => loaded_env,
        Err(e) => {
            eprintln!("❌ Payroll module load failed: {}", e);
            return format!("❌ HR Policy Violation: {}", e);
        }
    };

    let eval_tokens = match tokenize(PAYROLL_EVAL_SNIPPET) {
        Ok(tokens) => tokens,
        Err(errors) => {
            let detail = errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ");
            eprintln!("❌ Payroll snippet lex error: {}", detail);
            return format!("❌ HR Policy Violation: Payroll lexer error: {}", detail);
        }
    };
    let eval_program = match parse(eval_tokens) {
        Ok(prog) => prog,
        Err(errors) => {
            let detail = errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ");
            eprintln!("❌ Payroll snippet parse error: {}", detail);
            return format!("❌ HR Policy Violation: Payroll parser error: {}", detail);
        }
    };

    let mut report = String::new();
    report.push_str("💰 Payroll Report\n");
    report.push_str("══════════════════════════════════════\n");

    for emp in &active_employees {
        env.define("emp_salary", Value::Float(emp.salary), true, false);
        if let Err(errors) = interpret_with_env(&eval_program, &mut env) {
            let detail = errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ");
            eprintln!(
                "❌ Payroll HR-Lang execution failed for '{}': {}",
                emp.name, detail
            );
            return format!(
                "❌ HR Policy Violation: Payroll execution failed for '{}': {}",
                emp.name, detail
            );
        }

        let tax = match env.get("emp_tax") {
            Some(Value::Float(val)) => *val,
            other => {
                eprintln!(
                    "❌ Unexpected emp_tax value for '{}': {:?}",
                    emp.name, other
                );
                return format!(
                    "❌ HR Policy Violation: Invalid tax result from payroll.hr for '{}'",
                    emp.name
                );
            }
        };
        let net = match env.get("emp_net") {
            Some(Value::Float(val)) => *val,
            other => {
                eprintln!(
                    "❌ Unexpected emp_net value for '{}': {:?}",
                    emp.name, other
                );
                return format!(
                    "❌ HR Policy Violation: Invalid net pay result from payroll.hr for '{}'",
                    emp.name
                );
            }
        };

        report.push_str(&format!(
            "  {}: Gross=${:.2}, Tax=${:.2}, Net=${:.2}\n",
            emp.name, emp.salary, tax, net
        ));
    }

    report.push_str("══════════════════════════════════════\n");
    report.push_str(&format!("Total Payroll: ${:.2}", state.total_payroll()));
    report
}

/// Generates a department report.
fn cmd_report(state: &HrmsState) -> String {
    state.department_report()
}

/// Handles department sub-commands.
fn cmd_department(args: &[&str], state: &mut HrmsState) -> String {
    if args.is_empty() {
        return "❌ HR Policy Violation: Usage: department list | department add <name>"
            .to_string();
    }
    match args[0] {
        "list" => {
            let mut output = String::new();
            output.push_str("🏛️  Departments\n");
            output.push_str("══════════════════════════════════════\n");
            for dept in &state.departments {
                output.push_str(&format!("  {}\n", dept));
            }
            output.push_str(&format!("Total: {} department(s)", state.departments.len()));
            output
        }
        "add" => {
            if args.len() < 2 {
                return "❌ HR Policy Violation: Usage: department add <name>".to_string();
            }
            let name = args[1..].join(" ");
            if state.departments.iter().any(|d| d.name == name) {
                return format!(
                    "❌ HR Policy Violation: Department '{}' already exists",
                    name
                );
            }
            state.departments.push(crate::models::Department {
                name: name.clone(),
                description: "New department".to_string(),
            });
            audit::log_action(
                state,
                "CLI",
                "ADD_DEPARTMENT",
                &format!("Added department '{}'", name),
            );
            format!("✅ Department '{}' created successfully!", name)
        }
        other => format!(
            "❌ HR Policy Violation: Unknown department command '{}'. Use 'list' or 'add'.",
            other
        ),
    }
}

/// Terminates an employee by ID.
fn cmd_delete(args: &[&str], state: &mut HrmsState) -> String {
    if args.is_empty() {
        return "❌ HR Policy Violation: Usage: delete <employee_id>".to_string();
    }
    let id: u64 = match args[0].parse() {
        Ok(id) => id,
        Err(err) => {
            return format!(
                "❌ HR Policy Violation: '{}' is not a valid employee ID ({})",
                args[0], err
            )
        }
    };
    match state.terminate_employee(id) {
        Ok(name) => {
            audit::log_action(
                state,
                "CLI",
                "TERMINATE_EMPLOYEE",
                &format!("Terminated employee '{}' (ID: {})", name, id),
            );
            format!("🔴 Employee '{}' (ID: {}) has been terminated.", name, id)
        }
        Err(e) => e,
    }
}

/// Saves state to disk.
fn cmd_save(state: &HrmsState) -> String {
    let path = persistence::default_data_path();
    match persistence::save_state(state, &path) {
        Ok(()) => {
            format!("💾 Employee records saved to '{}'", path)
        }
        Err(e) => e,
    }
}

/// Loads state from disk.
fn cmd_load(state: &mut HrmsState) -> String {
    let path = persistence::default_data_path();
    match persistence::load_state(&path) {
        Ok(loaded) => {
            *state = loaded;
            format!("📂 Employee records loaded from '{}'", path)
        }
        Err(e) => e,
    }
}

/// Shows the audit trail.
fn cmd_audit(state: &HrmsState) -> String {
    audit::format_audit_report(state)
}
