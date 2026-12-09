//! 🔗 HR-Lang interpreter integration for the HRMS.
//!
//! Bridges the Rust HRMS application with the HR-lang scripting engine,
//! allowing business logic to be written in HR-lang and executed from Rust.

use std::path::{Path, PathBuf};

use hr_lang::{
    interpreter::{
        env::Env,
        interpret_with_env, load_module_into_env,
        value::{FxHashMap, Value},
    },
    lexer::tokenize,
    parser::parse,
    stdlib::rust_bridge,
};

use crate::models::HrmsState;

/// Resolves the `hr_files` directory regardless of the process working directory.
pub fn default_hr_files_path() -> PathBuf {
    let workspace_rel = PathBuf::from("projects/hrms/src/hr_files");
    if workspace_rel.is_dir() {
        return workspace_rel;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/hr_files")
}

/// The HR-lang interpreter engine, holding a reference to the current HRMS state.
pub struct HrEngine {
    /// Base directory for HR-lang module resolution.
    pub hr_files_path: PathBuf,
}

impl HrEngine {
    /// Creates a new engine pointing at the given directory of .hr files.
    pub fn new(hr_files_path: PathBuf) -> Self {
        Self { hr_files_path }
    }

    /// Runs inline HR-lang source code with the current HRMS state injected.
    pub fn run_hr_code(&self, source: &str, state: &HrmsState) -> Result<Vec<String>, String> {
        register_bridge_functions(state);
        run_hr_program(source, &self.hr_files_path)
    }

    /// Loads an `.hr` module file from `hr_files_path` into a fresh `Env`
    /// with HRMS bridge functions registered.
    pub fn load_module_env(&self, module_filename: &str, state: &HrmsState) -> Result<Env, String> {
        register_bridge_functions(state);
        let module_file = self.hr_files_path.join(module_filename);
        let source = std::fs::read_to_string(&module_file).map_err(|e| {
            format!(
                "📋 Failed to read HR-lang module '{}': {}",
                module_file.display(),
                e
            )
        })?;
        let tokens = tokenize(&source).map_err(|errors| {
            format!(
                "📋 HR-lang lexer error in '{}': {}",
                module_filename,
                errors
                    .iter()
                    .map(|e| format!("{e}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        })?;
        let program = parse(tokens).map_err(|errors| {
            format!(
                "📋 HR-lang parser error in '{}': {}",
                module_filename,
                errors
                    .iter()
                    .map(|e| format!("{e}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        })?;

        let mut env = Env::new();
        env.set_module_search_path(self.hr_files_path.clone());
        load_module_into_env(&program, &mut env).map_err(|errors| {
            format!(
                "📋 HR-lang module load error in '{}': {}",
                module_filename,
                errors
                    .iter()
                    .map(|e| format!("{e}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            )
        })?;
        Ok(env)
    }
}

/// Runs an HR-lang source string and captures output lines.
pub fn run_hr_program(source: &str, module_path: &Path) -> Result<Vec<String>, String> {
    let tokens = tokenize(source).map_err(|errors| {
        format!(
            "📋 HR-lang lexer error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;

    let program = parse(tokens).map_err(|errors| {
        format!(
            "📋 HR-lang parser error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;

    let mut env = Env::new();
    env.set_module_search_path(module_path.to_path_buf());

    interpret_with_env(&program, &mut env).map_err(|errors| {
        format!(
            "📋 HR-lang runtime error: {}",
            errors
                .iter()
                .map(|e| format!("{e}"))
                .collect::<Vec<_>>()
                .join("; ")
        )
    })?;

    Ok(env.get_output().to_vec())
}

/// Registers all HRMS bridge functions so HR-lang scripts can query state.
///
/// The state snapshot is captured at registration time — re-registering
/// updates the functions with the latest data.
pub fn register_bridge_functions(state: &HrmsState) {
    // Clone the data we need into the closures.
    let employee_count = state
        .employees
        .iter()
        .filter(|e| e.status == crate::models::EmployeeStatus::Active)
        .count() as i64;

    let total_payroll = state.total_payroll();

    // Build a snapshot of employees for the get_employee bridge
    let employees_snapshot: Vec<(u64, String, String, String, f64, String)> = state
        .employees
        .iter()
        .map(|e| {
            (
                e.id,
                e.name.clone(),
                e.role.clone(),
                e.department.clone(),
                e.salary,
                format!("{}", e.status),
            )
        })
        .collect();

    // Snapshot department headcounts
    let dept_headcounts: Vec<(String, i64)> = state
        .departments
        .iter()
        .map(|d| (d.name.clone(), state.department_headcount(&d.name) as i64))
        .collect();

    rust_bridge::register("hrms_employee_count", move |_args: Vec<Value>| {
        Ok(Value::Int(employee_count))
    });

    rust_bridge::register("hrms_total_payroll", move |_args: Vec<Value>| {
        Ok(Value::Float(total_payroll))
    });

    let emp_snap = employees_snapshot.clone();
    rust_bridge::register("hrms_get_employee", move |args: Vec<Value>| {
        let id = match args.first() {
            Some(Value::Int(n)) => *n as u64,
            _ => return Err("📋 hrms_get_employee requires an integer ID".to_string()),
        };
        let emp = emp_snap.iter().find(|e| e.0 == id);
        match emp {
            Some((eid, name, role, dept, salary, status)) => {
                let mut fields = FxHashMap::default();
                fields.insert("id".to_string(), Value::Int(*eid as i64));
                fields.insert("name".to_string(), Value::Str(name.clone()));
                fields.insert("role".to_string(), Value::Str(role.clone()));
                fields.insert("department".to_string(), Value::Str(dept.clone()));
                fields.insert("salary".to_string(), Value::Float(*salary));
                fields.insert("status".to_string(), Value::Str(status.clone()));
                Ok(Value::Struct {
                    name: "Employee".to_string(),
                    fields,
                })
            }
            None => Err(format!("📋 Employee with ID {} not found", id)),
        }
    });

    rust_bridge::register("hrms_department_headcount", move |args: Vec<Value>| {
        let dept_name = match args.first() {
            Some(Value::Str(s)) => s.clone(),
            _ => {
                return Err(
                    "📋 hrms_department_headcount requires a department name string".to_string(),
                )
            }
        };
        let count = match dept_headcounts.iter().find(|(name, _)| *name == dept_name) {
            Some((_, c)) => *c,
            None => 0,
        };
        Ok(Value::Int(count))
    });

    // Also register the employee list for payroll scripts
    let emp_snap2 = employees_snapshot;
    rust_bridge::register("hrms_list_employees", move |_args: Vec<Value>| {
        let arr: Vec<Value> = emp_snap2
            .iter()
            .map(|(id, name, role, dept, salary, status)| {
                let mut fields = FxHashMap::default();
                fields.insert("id".to_string(), Value::Int(*id as i64));
                fields.insert("name".to_string(), Value::Str(name.clone()));
                fields.insert("role".to_string(), Value::Str(role.clone()));
                fields.insert("department".to_string(), Value::Str(dept.clone()));
                fields.insert("salary".to_string(), Value::Float(*salary));
                fields.insert("status".to_string(), Value::Str(status.clone()));
                Value::Struct {
                    name: "Employee".to_string(),
                    fields,
                }
            })
            .collect();
        Ok(Value::Array(std::sync::Arc::new(std::sync::Mutex::new(
            arr,
        ))))
    });
}

/// Convenience: run HR code from a string without file path context.
pub fn run_hr_code_simple(source: &str, state: &HrmsState) -> Result<Vec<String>, String> {
    register_bridge_functions(state);
    let default_path = default_hr_files_path();
    run_hr_program(source, &default_path)
}
