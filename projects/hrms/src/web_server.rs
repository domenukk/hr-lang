//! 🌐 Simple HTTP web server for the HRMS.
//!
//! Uses only `std::net::TcpListener` — no external frameworks.
//! Serves HTML dashboard and JSON API endpoints.

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    time::Duration,
};

pub use libhr_common::{escape_json_string, http_response, parse_http_request as parse_request};

use crate::{
    audit,
    models::{EmployeeStatus, HrmsState},
};

/// Bounded socket read timeout to prevent stalled connections from blocking the server.
const SOCKET_READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum allowed HTTP header block size in bytes.
const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum allowed HTTP request body size in bytes (1 MiB).
pub const MAX_REQUEST_BODY_BYTES: usize = 1024 * 1024;
/// Per-iteration socket read buffer size.
const READ_CHUNK_BYTES: usize = 4096;

/// Starts the HTTP server on the specified port.
pub fn start_server(port: u16, state: HrmsState) {
    let addr = format!("0.0.0.0:{}", port);
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("❌ HR Policy Violation: Failed to bind to {}: {}", addr, e);
            return;
        }
    };
    println!("🌐 HRMS Web Server running at http://localhost:{}/", port);
    println!("   Press Ctrl+C to stop.\n");

    let shared_state = Arc::new(Mutex::new(state));

    for stream in listener.incoming() {
        match stream {
            Ok(mut stream) => {
                let state = Arc::clone(&shared_state);
                // Handle each connection inline (single-threaded for simplicity).
                if let Err(e) = handle_connection(&mut stream, &state) {
                    eprintln!("⚠️ Connection error: {}", e);
                }
            }
            Err(e) => {
                eprintln!("⚠️ Connection accept error: {}", e);
            }
        }
    }
}

/// Parses an HTTP request and dispatches to the appropriate handler.
pub fn handle_connection(
    stream: &mut std::net::TcpStream,
    state: &Arc<Mutex<HrmsState>>,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(SOCKET_READ_TIMEOUT))
        .map_err(|e| format!("Failed to set socket read timeout: {}", e))?;

    let response = match read_full_http_request(stream, MAX_REQUEST_BODY_BYTES) {
        Ok(request) => {
            let (method, path, body) = parse_request(&request);
            route_request(&method, &path, &body, state)
        }
        Err(HttpReadError::PayloadTooLarge(len)) => http_response(
            413,
            "application/json",
            &format!(
                r#"{{"error":"Request payload of {} bytes exceeds limit of {} bytes"}}"#,
                len, MAX_REQUEST_BODY_BYTES
            ),
        ),
        Err(HttpReadError::Io(msg)) => return Err(msg),
    };

    stream
        .write_all(response.as_bytes())
        .map_err(|e| format!("Failed to write response: {}", e))?;
    stream
        .flush()
        .map_err(|e| format!("Failed to flush response: {}", e))?;

    Ok(())
}

/// Structured HTTP request read errors.
#[derive(Debug)]
pub enum HttpReadError {
    /// `Content-Length` or header size exceeded configured bounds.
    PayloadTooLarge(usize),
    /// Socket I/O or malformed header framing error.
    Io(String),
}

fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
        return Some((pos, pos + 4));
    }
    buf.windows(2)
        .position(|w| w == b"\n\n")
        .map(|pos| (pos, pos + 2))
}

fn parse_content_length(header_bytes: &[u8]) -> Result<usize, HttpReadError> {
    let header_str = String::from_utf8_lossy(header_bytes);
    for line in header_str.lines().skip(1) {
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                return val
                    .trim()
                    .parse::<usize>()
                    .map_err(|e| HttpReadError::Io(format!("Invalid Content-Length: {}", e)));
            }
        }
    }
    Ok(0)
}

/// Reads a complete HTTP/1.1 request (headers plus full `Content-Length` body)
/// from `reader`, enforcing `MAX_HEADER_BYTES` and `max_body_bytes`.
pub fn read_full_http_request<R: Read>(
    reader: &mut R,
    max_body_bytes: usize,
) -> Result<String, HttpReadError> {
    let mut buf = Vec::with_capacity(READ_CHUNK_BYTES);
    let mut chunk = [0u8; READ_CHUNK_BYTES];
    let header_end_info = loop {
        if let Some(info) = find_header_end(&buf) {
            break info;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(HttpReadError::PayloadTooLarge(buf.len()));
        }
        let n = reader
            .read(&mut chunk)
            .map_err(|e| HttpReadError::Io(format!("Failed to read request headers: {}", e)))?;
        if n == 0 {
            if buf.is_empty() {
                return Err(HttpReadError::Io("Empty HTTP request".to_string()));
            }
            return Ok(String::from_utf8_lossy(&buf).into_owned());
        }
        buf.extend_from_slice(&chunk[..n]);
    };

    let (header_end, body_offset) = header_end_info;
    let content_length = parse_content_length(&buf[..header_end])?;
    if content_length > max_body_bytes {
        return Err(HttpReadError::PayloadTooLarge(content_length));
    }

    let expected_total = body_offset
        .checked_add(content_length)
        .ok_or(HttpReadError::PayloadTooLarge(content_length))?;

    while buf.len() < expected_total {
        let remaining = expected_total - buf.len();
        let to_read = remaining.min(READ_CHUNK_BYTES);
        let n = reader
            .read(&mut chunk[..to_read])
            .map_err(|e| HttpReadError::Io(format!("Failed to read request body: {}", e)))?;
        if n == 0 {
            return Err(HttpReadError::Io(format!(
                "Truncated HTTP body: expected {} bytes, got {}",
                content_length,
                buf.len().saturating_sub(body_offset)
            )));
        }
        buf.extend_from_slice(&chunk[..n]);
    }

    buf.truncate(expected_total);
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// Routes a request to the appropriate handler.
pub fn route_request(
    method: &str,
    path: &str,
    body: &str,
    state: &Arc<Mutex<HrmsState>>,
) -> String {
    match (method, path) {
        ("GET", "/") => handle_dashboard(state),
        ("GET", "/api/employees") => handle_get_employees(state),
        ("POST", "/api/employees") => handle_post_employee(body, state),
        ("GET", "/api/departments") => handle_get_departments(state),
        ("GET", "/api/payroll") => handle_get_payroll(state),
        _ => http_response(
            404,
            "text/plain",
            "404 Not Found — This office doesn't exist! 🏚️",
        ),
    }
}

/// Serves the HTML dashboard.
fn handle_dashboard(state: &Arc<Mutex<HrmsState>>) -> String {
    let state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return http_response(500, "text/plain", "Internal server error");
        }
    };

    let employee_count = state
        .employees
        .iter()
        .filter(|e| e.status == EmployeeStatus::Active)
        .count();
    let dept_count = state.departments.len();
    let total_payroll = state.total_payroll();

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>🏢 HRMS Dashboard</title>
    <style>
        body {{ font-family: system-ui, sans-serif; margin: 0; padding: 20px; background: #f5f7fa; }}
        .header {{ background: linear-gradient(135deg, #667eea 0%, #764ba2 100%); color: white; padding: 30px; border-radius: 10px; margin-bottom: 30px; }}
        .header h1 {{ margin: 0; font-size: 2em; }}
        .header p {{ margin: 5px 0 0; opacity: 0.9; }}
        .cards {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(250px, 1fr)); gap: 20px; margin-bottom: 30px; }}
        .card {{ background: white; padding: 25px; border-radius: 10px; box-shadow: 0 2px 10px rgba(0,0,0,0.1); }}
        .card h2 {{ margin: 0 0 10px; color: #333; font-size: 1.1em; }}
        .card .value {{ font-size: 2.5em; font-weight: bold; color: #667eea; }}
        .links {{ background: white; padding: 25px; border-radius: 10px; box-shadow: 0 2px 10px rgba(0,0,0,0.1); }}
        .links h2 {{ margin: 0 0 15px; color: #333; }}
        .links a {{ display: inline-block; margin: 5px 10px 5px 0; padding: 8px 16px; background: #667eea; color: white; text-decoration: none; border-radius: 5px; }}
        .links a:hover {{ background: #764ba2; }}
    </style>
</head>
<body>
    <div class="header">
        <h1>🏢 HRMS Dashboard</h1>
        <p>HR Management System — Powered by HR-Lang</p>
    </div>
    <div class="cards">
        <div class="card">
            <h2>👥 Active Employees</h2>
            <div class="value">{}</div>
        </div>
        <div class="card">
            <h2>🏛️ Departments</h2>
            <div class="value">{}</div>
        </div>
        <div class="card">
            <h2>💰 Total Payroll</h2>
            <div class="value">${:.2}</div>
        </div>
    </div>
    <div class="links">
        <h2>📡 API Endpoints</h2>
        <a href="/api/employees">GET /api/employees</a>
        <a href="/api/departments">GET /api/departments</a>
        <a href="/api/payroll">GET /api/payroll</a>
    </div>
</body>
</html>"#,
        employee_count, dept_count, total_payroll
    );

    http_response(200, "text/html", &html)
}

/// Returns all employees as JSON.
fn handle_get_employees(state: &Arc<Mutex<HrmsState>>) -> String {
    let state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return http_response(
                500,
                "application/json",
                r#"{"error":"Internal server error"}"#,
            );
        }
    };
    let json = match serde_json::to_string_pretty(&state.employees) {
        Ok(j) => j,
        Err(e) => {
            return http_response(
                500,
                "application/json",
                &format!(
                    r#"{{"error":"Serialization error: {}"}}"#,
                    escape_json_string(&e.to_string())
                ),
            )
        }
    };
    http_response(200, "application/json", &json)
}

/// Creates a new employee from JSON body.
fn handle_post_employee(body: &str, state: &Arc<Mutex<HrmsState>>) -> String {
    #[derive(serde::Deserialize)]
    struct NewEmployee {
        name: String,
        role: String,
        department: String,
        salary: f64,
    }

    let new_emp: NewEmployee = match serde_json::from_str(body) {
        Ok(e) => e,
        Err(e) => {
            return http_response(
                400,
                "application/json",
                &format!(
                    r#"{{"error":"Invalid JSON: {}"}}"#,
                    escape_json_string(&e.to_string())
                ),
            )
        }
    };

    let mut state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return http_response(
                500,
                "application/json",
                r#"{"error":"Internal server error"}"#,
            );
        }
    };

    let emp_name = new_emp.name.clone();
    match state.add_employee(
        new_emp.name,
        new_emp.role,
        new_emp.department,
        new_emp.salary,
    ) {
        Ok(id) => {
            audit::log_action(
                &mut state,
                "WEB",
                "ADD_EMPLOYEE",
                &format!("Added employee '{}' with ID {}", emp_name, id),
            );
            http_response(
                201,
                "application/json",
                &format!(
                    r#"{{"id":{},"message":"✅ New hire onboarded successfully!"}}"#,
                    id
                ),
            )
        }
        Err(e) => http_response(
            400,
            "application/json",
            &format!(r#"{{"error":"{}"}}"#, escape_json_string(&e)),
        ),
    }
}

/// Returns all departments as JSON.
fn handle_get_departments(state: &Arc<Mutex<HrmsState>>) -> String {
    let state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return http_response(
                500,
                "application/json",
                r#"{"error":"Internal server error"}"#,
            );
        }
    };
    let json = match serde_json::to_string_pretty(&state.departments) {
        Ok(j) => j,
        Err(e) => {
            return http_response(
                500,
                "application/json",
                &format!(
                    r#"{{"error":"Serialization error: {}"}}"#,
                    escape_json_string(&e.to_string())
                ),
            )
        }
    };
    http_response(200, "application/json", &json)
}

#[derive(serde::Serialize)]
struct PayrollEmployeeSummary<'a> {
    id: u64,
    name: &'a str,
    salary: f64,
    department: &'a str,
}

#[derive(serde::Serialize)]
struct PayrollReportResponse<'a> {
    total_payroll: f64,
    active_employees: usize,
    employees: Vec<PayrollEmployeeSummary<'a>>,
}

/// Returns payroll report as JSON.
fn handle_get_payroll(state: &Arc<Mutex<HrmsState>>) -> String {
    let state = match state.lock() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("❌ State lock error: {}", e);
            return http_response(
                500,
                "application/json",
                r#"{"error":"Internal server error"}"#,
            );
        }
    };

    let active: Vec<PayrollEmployeeSummary<'_>> = state
        .employees
        .iter()
        .filter(|e| e.status == EmployeeStatus::Active)
        .map(|e| PayrollEmployeeSummary {
            id: e.id,
            name: &e.name,
            salary: e.salary,
            department: &e.department,
        })
        .collect();

    let total = state.total_payroll();
    let count = active.len();

    let response = PayrollReportResponse {
        total_payroll: total,
        active_employees: count,
        employees: active,
    };

    let json = match serde_json::to_string_pretty(&response) {
        Ok(j) => j,
        Err(e) => {
            return http_response(
                500,
                "application/json",
                &format!(
                    r#"{{"error":"Serialization error: {}"}}"#,
                    escape_json_string(&e.to_string())
                ),
            )
        }
    };
    http_response(200, "application/json", &json)
}
