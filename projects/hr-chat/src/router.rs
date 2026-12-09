//! 🛣️ HTTP request router for HR-Chat.
//!
//! Routes incoming HTTP requests to the appropriate handler:
//! static files, API endpoints, and WebSocket upgrades.

use std::sync::{Arc, Mutex};

use crate::{
    models::ChatState,
    server::{
        handle_api_create_room, handle_api_join_room, handle_api_leave_room, handle_api_login,
        handle_api_messages, handle_api_profile, handle_api_react, handle_api_register,
        handle_api_rooms, handle_api_send_message, handle_api_send_private, handle_api_status,
        handle_api_users,
    },
};

/// Parses an HTTP request into (method, path, headers, body).
pub fn parse_request(raw: &str) -> (String, String, Vec<(String, String)>, String) {
    let lines: Vec<&str> = raw.lines().collect();
    if lines.is_empty() {
        return (String::new(), String::new(), Vec::new(), String::new());
    }

    let first_line_parts: Vec<&str> = lines[0].split_whitespace().collect();
    let method = match first_line_parts.first() {
        Some(&m) => m.to_string(),
        None => String::new(),
    };
    let path = match first_line_parts.get(1) {
        Some(&p) => p.to_string(),
        None => String::from("/"),
    };

    // Parse headers
    let mut headers = Vec::new();
    for line in &lines[1..] {
        if line.is_empty() {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            headers.push((key.trim().to_lowercase(), value.trim().to_string()));
        }
    }

    // Find body (after blank line)
    let body = if let Some(pos) = raw.find("\r\n\r\n") {
        raw[pos + 4..].to_string()
    } else if let Some(pos) = raw.find("\n\n") {
        raw[pos + 2..].to_string()
    } else {
        String::new()
    };

    (method, path, headers, body)
}

/// Checks whether a request is a WebSocket upgrade.
pub fn is_websocket_upgrade(headers: &[(String, String)]) -> bool {
    let has_upgrade = headers
        .iter()
        .any(|(k, v)| k == "upgrade" && v.to_lowercase().contains("websocket"));
    let has_connection = headers
        .iter()
        .any(|(k, v)| k == "connection" && v.to_lowercase().contains("upgrade"));
    has_upgrade && has_connection
}

/// Extracts the Sec-WebSocket-Key from headers.
pub fn get_websocket_key(headers: &[(String, String)]) -> Option<String> {
    headers
        .iter()
        .find(|(k, _)| k == "sec-websocket-key")
        .map(|(_, v)| v.clone())
}

/// Extracts the Authorization header value.
pub fn get_auth_header(headers: &[(String, String)]) -> Option<String> {
    headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .map(|(_, v)| v.clone())
}

/// Routes a request to the appropriate handler.
pub fn route_request(
    method: &str,
    path: &str,
    body: &str,
    headers: &[(String, String)],
    state: &Arc<Mutex<ChatState>>,
) -> String {
    match (method, path) {
        ("GET", "/") => handle_static_index(),
        ("GET", "/api/rooms") => handle_api_rooms(state),
        ("GET", p) if p.starts_with("/api/messages/") => {
            let room_name = &p["/api/messages/".len()..];
            handle_api_messages(state, headers, room_name)
        }
        ("GET", "/api/users") => handle_api_users(headers, state),
        ("POST", "/api/register") => handle_api_register(body, headers, state),
        ("POST", "/api/login") => handle_api_login(body, state),
        ("POST", "/api/send") => handle_api_send_message(body, headers, state),
        ("POST", "/api/join") => handle_api_join_room(body, headers, state),
        ("POST", "/api/leave") => handle_api_leave_room(body, headers, state),
        ("POST", "/api/create-room") => handle_api_create_room(body, headers, state),
        ("POST", "/api/send-private") => handle_api_send_private(body, headers, state),
        ("POST", "/api/react") => handle_api_react(body, headers, state),
        ("POST", "/api/status") => handle_api_status(body, headers, state),
        ("GET", "/api/profile") => handle_api_profile(headers, state),
        _ => http_response(
            404,
            "text/plain",
            "404 Not Found — This office doesn't exist! 🏚️",
        ),
    }
}

/// Serves the static index.html web client.
fn handle_static_index() -> String {
    let html = include_str!("../static/index.html");
    http_response(200, "text/html", html)
}

/// Constructs an HTTP response string.
pub fn http_response(status: u16, content_type: &str, body: &str) -> String {
    let status_text = match status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Unknown",
    };
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n{}",
        status,
        status_text,
        content_type,
        body.len(),
        body
    )
}

pub use libhr_common::escape_json_string;
