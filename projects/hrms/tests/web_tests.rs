//! Tests for the web server components.

use std::sync::{Arc, Mutex};

use hrms::{models::HrmsState, web_server};

#[test]
fn test_parse_request_get() {
    let raw = "GET /api/employees HTTP/1.1\r\nHost: localhost\r\n\r\n";
    let (method, path, body) = web_server::parse_request(raw);
    assert_eq!(method, "GET");
    assert_eq!(path, "/api/employees");
    assert!(body.is_empty());
}

#[test]
fn test_parse_request_post_with_body() {
    let raw = "POST /api/employees HTTP/1.1\r\nContent-Type: application/json\r\n\r\n{\"name\":\"Alice\"}";
    let (method, path, body) = web_server::parse_request(raw);
    assert_eq!(method, "POST");
    assert_eq!(path, "/api/employees");
    assert!(body.contains("Alice"));
}

#[test]
fn test_route_request_dashboard() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    let response = web_server::route_request("GET", "/", "", &state);
    assert!(response.contains("200 OK"));
    assert!(response.contains("text/html"));
    assert!(response.contains("HRMS Dashboard"));
}

#[test]
fn test_route_request_employees_json() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    let response = web_server::route_request("GET", "/api/employees", "", &state);
    assert!(response.contains("200 OK"));
    assert!(response.contains("application/json"));
}

#[test]
fn test_route_request_departments_json() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    let response = web_server::route_request("GET", "/api/departments", "", &state);
    assert!(response.contains("200 OK"));
    assert!(response.contains("application/json"));
    assert!(response.contains("Engineering"));
}

#[test]
fn test_route_request_404() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    let response = web_server::route_request("GET", "/nonexistent", "", &state);
    assert!(response.contains("404"));
}

#[test]
fn test_route_request_post_employee() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    let body = r#"{"name":"Bob","role":"Engineer","department":"Engineering","salary":80000.0}"#;
    let response = web_server::route_request("POST", "/api/employees", body, &state);
    assert!(response.contains("201 Created"));
    assert!(response.contains("onboarded"));

    // Verify employee was added and audit log recorded the mutation
    let s = state.lock().unwrap();
    assert_eq!(s.employees.len(), 1);
    assert_eq!(s.employees[0].name, "Bob");
    assert_eq!(s.audit_log.len(), 1);
    assert_eq!(s.audit_log[0].actor, "WEB");
    assert_eq!(s.audit_log[0].action, "ADD_EMPLOYEE");
    assert!(s.audit_log[0].details.contains("Bob"));
}

#[test]
fn test_route_request_post_invalid_json() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    let response = web_server::route_request("POST", "/api/employees", "not json", &state);
    assert!(response.contains("400"));
}

#[test]
fn test_http_response_format() {
    let response = web_server::http_response(200, "text/plain", "hello");
    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(response.contains("Content-Type: text/plain"));
    assert!(response.contains("Content-Length: 5"));
    assert!(response.ends_with("hello"));
}

#[test]
fn test_route_request_payroll() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    {
        let mut s = state.lock().unwrap();
        s.add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            90000.0,
        )
        .unwrap();
    }
    let response = web_server::route_request("GET", "/api/payroll", "", &state);
    assert!(response.contains("200 OK"));
    assert!(response.contains("total_payroll"));
    assert!(response.contains("90000"));
}

#[test]
fn test_dashboard_shows_employee_count() {
    let state = Arc::new(Mutex::new(HrmsState::new()));
    {
        let mut s = state.lock().unwrap();
        s.add_employee(
            "Alice".to_string(),
            "Engineer".to_string(),
            "Engineering".to_string(),
            90000.0,
        )
        .unwrap();
        s.add_employee(
            "Bob".to_string(),
            "Manager".to_string(),
            "HR".to_string(),
            100000.0,
        )
        .unwrap();
    }
    let response = web_server::route_request("GET", "/", "", &state);
    assert!(response.contains("2")); // employee count
}

#[test]
fn test_handle_connection_reads_fragmented_body_up_to_content_length_and_audits() {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        thread,
        time::Duration,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(Mutex::new(HrmsState::new()));
    let server_state = Arc::clone(&state);

    let server_handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        web_server::handle_connection(&mut stream, &server_state).unwrap();
    });

    // Build a JSON body larger than a single 8192-byte read with whitespace padding
    let padded_body = format!(
        "{{\"name\":\"FragmentedHire\",\"role\":\"Engineer\",\"department\":\"Engineering\",\"salary\":91000.0{}}}",
        " ".repeat(10_000)
    );
    let headers = format!(
        "POST /api/employees HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        padded_body.len()
    );

    let mut client = TcpStream::connect(addr).unwrap();
    client.set_nodelay(true).unwrap();
    // Send headers first, then fragmented body chunks to exercise Content-Length loop
    client.write_all(headers.as_bytes()).unwrap();
    client.flush().unwrap();
    thread::sleep(Duration::from_millis(10));
    for part in padded_body.as_bytes().chunks(1500) {
        client.write_all(part).unwrap();
        client.flush().unwrap();
    }

    let mut resp = String::new();
    client.read_to_string(&mut resp).unwrap();
    server_handle.join().unwrap();

    assert!(resp.contains("201 Created"), "unexpected response: {resp}");
    let s = state.lock().unwrap();
    assert_eq!(s.employees.len(), 1);
    assert_eq!(s.employees[0].name, "FragmentedHire");
    assert_eq!(s.audit_log.len(), 1);
    assert_eq!(s.audit_log[0].action, "ADD_EMPLOYEE");
}
