//! 📋 Data models for the HR Management System.
//!
//! All core data structures used across the HRMS application.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Status of an employee in the organization.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum EmployeeStatus {
    /// Currently employed and working.
    Active,
    /// Employment has ended.
    Terminated,
    /// Temporarily away from work.
    OnLeave,
}

impl fmt::Display for EmployeeStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EmployeeStatus::Active => write!(f, "Active"),
            EmployeeStatus::Terminated => write!(f, "Terminated"),
            EmployeeStatus::OnLeave => write!(f, "On Leave"),
        }
    }
}

/// Represents an employee in the organization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Employee {
    /// Unique identifier for the employee.
    pub id: u64,
    /// Full name of the employee.
    pub name: String,
    /// Job role / title.
    pub role: String,
    /// Department the employee belongs to.
    pub department: String,
    /// Annual salary.
    pub salary: f64,
    /// Date of hire (ISO 8601 format string).
    pub hire_date: String,
    /// Current employment status.
    pub status: EmployeeStatus,
}

impl fmt::Display for Employee {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "👤 [{}] {} — {} in {} | 💰 ${:.2} | 📅 {} | {}",
            self.id,
            self.name,
            self.role,
            self.department,
            self.salary,
            self.hire_date,
            self.status
        )
    }
}

/// Represents a department in the organization.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Department {
    /// Department name.
    pub name: String,
    /// Brief description of the department's function.
    pub description: String,
}

impl fmt::Display for Department {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "🏛️  {} — {}", self.name, self.description)
    }
}

/// A single entry in the audit log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    /// When the action occurred (ISO 8601 timestamp string).
    pub timestamp: String,
    /// Who performed the action.
    pub actor: String,
    /// What action was performed.
    pub action: String,
    /// Additional details about the action.
    pub details: String,
}

impl fmt::Display for AuditEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "📝 [{}] {} — {} ({})",
            self.timestamp, self.actor, self.action, self.details
        )
    }
}

/// The complete state of the HRMS application.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HrmsState {
    /// All employees in the system.
    pub employees: Vec<Employee>,
    /// All departments in the organization.
    pub departments: Vec<Department>,
    /// Chronological audit log of all actions.
    pub audit_log: Vec<AuditEntry>,
    /// Auto-incrementing ID for the next employee.
    pub next_employee_id: u64,
}

impl Default for HrmsState {
    fn default() -> Self {
        Self::new()
    }
}

impl HrmsState {
    /// Creates a new HRMS state with default departments.
    pub fn new() -> Self {
        Self {
            employees: Vec::new(),
            departments: vec![
                Department {
                    name: "Engineering".to_string(),
                    description: "Software development and infrastructure".to_string(),
                },
                Department {
                    name: "HR".to_string(),
                    description: "Human resources and talent management".to_string(),
                },
                Department {
                    name: "Finance".to_string(),
                    description: "Financial planning and accounting".to_string(),
                },
                Department {
                    name: "Marketing".to_string(),
                    description: "Brand strategy and communications".to_string(),
                },
                Department {
                    name: "Operations".to_string(),
                    description: "Business operations and logistics".to_string(),
                },
            ],
            audit_log: Vec::new(),
            next_employee_id: 1,
        }
    }

    /// Adds an employee to the system and returns the assigned ID.
    pub fn add_employee(
        &mut self,
        name: String,
        role: String,
        department: String,
        salary: f64,
    ) -> Result<u64, String> {
        if name.trim().is_empty() {
            return Err("❌ HR Policy Violation: Employee name cannot be empty".to_string());
        }
        if !salary.is_finite() {
            return Err("❌ HR Policy Violation: Salary must be a finite number".to_string());
        }
        if salary < 0.0 {
            return Err("❌ HR Policy Violation: Salary cannot be negative".to_string());
        }
        if !self.departments.iter().any(|d| d.name == department) {
            return Err(format!(
                "❌ HR Policy Violation: Department '{}' does not exist",
                department
            ));
        }
        let id = self.next_employee_id;
        self.next_employee_id += 1;
        let now = format_timestamp();
        self.employees.push(Employee {
            id,
            name,
            role,
            department,
            salary,
            hire_date: now,
            status: EmployeeStatus::Active,
        });
        Ok(id)
    }

    /// Finds an employee by their ID.
    pub fn find_employee(&self, id: u64) -> Option<&Employee> {
        self.employees.iter().find(|e| e.id == id)
    }

    /// Searches employees by name (case-insensitive substring match).
    pub fn search_employees(&self, query: &str) -> Vec<&Employee> {
        let query_lower = query.to_lowercase();
        self.employees
            .iter()
            .filter(|e| e.name.to_lowercase().contains(&query_lower))
            .collect()
    }

    /// Terminates an employee by setting their status.
    pub fn terminate_employee(&mut self, id: u64) -> Result<String, String> {
        let emp = self
            .employees
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or_else(|| format!("❌ HR Policy Violation: Employee with ID {} not found", id))?;
        if emp.status == EmployeeStatus::Terminated {
            return Err(format!(
                "❌ HR Policy Violation: Employee {} is already terminated",
                emp.name
            ));
        }
        let name = emp.name.clone();
        emp.status = EmployeeStatus::Terminated;
        Ok(name)
    }

    /// Returns the total payroll cost for active employees.
    pub fn total_payroll(&self) -> f64 {
        self.employees
            .iter()
            .filter(|e| e.status == EmployeeStatus::Active)
            .map(|e| e.salary)
            .sum()
    }

    /// Counts the active employees in a given department.
    pub fn department_headcount(&self, dept: &str) -> usize {
        self.employees
            .iter()
            .filter(|e| e.department == dept && e.status == EmployeeStatus::Active)
            .count()
    }

    /// Generates a department-based report as formatted text.
    pub fn department_report(&self) -> String {
        let mut report = String::new();
        report.push_str("📊 Department Report\n");
        report.push_str("══════════════════════════════════════\n");
        for dept in &self.departments {
            let headcount = self.department_headcount(&dept.name);
            let dept_payroll: f64 = self
                .employees
                .iter()
                .filter(|e| e.department == dept.name && e.status == EmployeeStatus::Active)
                .map(|e| e.salary)
                .sum();
            report.push_str(&format!(
                "🏛️  {} — {} employees, total payroll: ${:.2}\n",
                dept.name, headcount, dept_payroll
            ));
        }
        report.push_str("══════════════════════════════════════\n");
        report.push_str(&format!(
            "Total Active Employees: {}\n",
            self.employees
                .iter()
                .filter(|e| e.status == EmployeeStatus::Active)
                .count()
        ));
        report.push_str(&format!("Total Payroll: ${:.2}\n", self.total_payroll()));
        report
    }
}

/// Formats the current time as an ISO 8601-like timestamp string.
pub fn format_timestamp() -> String {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(dur) => {
            let secs = dur.as_secs();
            // Simple UTC timestamp: YYYY-MM-DD HH:MM:SS
            let days = secs / 86400;
            let time_secs = secs % 86400;
            let hours = time_secs / 3600;
            let minutes = (time_secs % 3600) / 60;
            let seconds = time_secs % 60;

            // Approximate date from days since epoch (1970-01-01)
            let (year, month, day) = days_to_date(days);
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
                year, month, day, hours, minutes, seconds
            )
        }
        Err(err) => {
            eprintln!(
                "⚠️ System clock predates UNIX_EPOCH ({}); using epoch fallback",
                err
            );
            "1970-01-01 00:00:00 UTC".to_string()
        }
    }
}

/// Converts days since Unix epoch to (year, month, day).
fn days_to_date(days_since_epoch: u64) -> (u64, u64, u64) {
    // Civil calendar algorithm
    let z = days_since_epoch + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}
