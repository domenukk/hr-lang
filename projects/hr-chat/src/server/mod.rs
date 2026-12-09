//! 🖥️ TCP/HTTP/WebSocket server for HR-Chat.
//!
//! Handles HTTP API requests and WebSocket connections for real-time chat.

pub mod http_handlers;
pub mod ws;

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

pub use http_handlers::*;
pub use ws::*;

use crate::{
    models::ChatState,
    router::{http_response, is_websocket_upgrade, parse_request, route_request},
};

/// Bounded socket read timeout for incoming HTTP requests.
pub const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Bounded socket write timeout for HTTP and WebSocket responses.
pub const HTTP_WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Bounded socket read timeout for active WebSocket sessions.
pub const WS_READ_TIMEOUT: Duration = Duration::from_secs(30);
/// Maximum concurrent client connections accepted simultaneously.
pub const MAX_CONCURRENT_CONNECTIONS: usize = 64;
/// Maximum allowed HTTP header block size in bytes.
const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum allowed HTTP `POST` body size in bytes (1 MiB).
pub const MAX_HTTP_BODY_BYTES: usize = 1024 * 1024;
/// Per-iteration socket read buffer size.
const READ_CHUNK_BYTES: usize = 4096;

static ACTIVE_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

/// RAII guard decrementing `ACTIVE_CONNECTIONS` when a connection closes.
#[derive(Debug)]
pub struct ConnectionSlotGuard {
    _private: (),
}

impl Drop for ConnectionSlotGuard {
    fn drop(&mut self) {
        ACTIVE_CONNECTIONS.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Attempts to reserve a concurrent connection slot against `limit`.
pub fn try_acquire_connection_slot_with_limit(limit: usize) -> Option<ConnectionSlotGuard> {
    let mut current = ACTIVE_CONNECTIONS.load(Ordering::Acquire);
    loop {
        if current >= limit {
            return None;
        }
        match ACTIVE_CONNECTIONS.compare_exchange_weak(
            current,
            current + 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return Some(ConnectionSlotGuard { _private: () }),
            Err(observed) => current = observed,
        }
    }
}

/// Returns the current number of active tracked client connections.
pub fn active_connection_count() -> usize {
    ACTIVE_CONNECTIONS.load(Ordering::Acquire)
}

/// Structured HTTP request read outcome.
#[derive(Debug)]
pub enum HttpReadError {
    /// Clean client disconnect before sending any bytes.
    CleanEof,
    /// `Content-Length` or header block exceeded configured cap.
    PayloadTooLarge(usize),
    /// Socket read timeout or malformed header framing.
    Io(String),
}

/// Starts the HTTP/WebSocket server on loopback (`127.0.0.1:<port>`).
pub fn start_server(port: u16, state: ChatState) {
    let addr = format!("127.0.0.1:{}", port);
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("❌ Failed to bind to {}: {}", addr, e);
            return;
        }
    };
    println!("🏢 HR-Chat Server running at http://127.0.0.1:{}/", port);
    println!("   WebSocket endpoint: ws://127.0.0.1:{}/ws", port);
    println!("   Press Ctrl+C to stop.\n");

    let shared_state = Arc::new(Mutex::new(state));

    for stream in listener.incoming() {
        match stream {
            Ok(mut stream) => {
                let Some(slot_guard) =
                    try_acquire_connection_slot_with_limit(MAX_CONCURRENT_CONNECTIONS)
                else {
                    let busy = http_response(
                        503,
                        "application/json",
                        r#"{"error":"Server at maximum concurrent connection capacity"}"#,
                    );
                    if let Err(e) = stream.write_all(busy.as_bytes()) {
                        eprintln!("⚠️ Failed to write 503 response: {}", e);
                    }
                    continue;
                };
                let state = Arc::clone(&shared_state);
                std::thread::spawn(move || {
                    let _slot = slot_guard;
                    if let Err(e) = handle_connection_with_slot(stream, &state) {
                        eprintln!("⚠️ Connection error: {}", e);
                    }
                });
            }
            Err(e) => {
                eprintln!("⚠️ Connection accept error: {}", e);
            }
        }
    }
}

/// Handles a single TCP connection — HTTP or WebSocket upgrade — enforcing the concurrent cap.
pub fn handle_connection(
    mut stream: TcpStream,
    state: &Arc<Mutex<ChatState>>,
) -> Result<(), String> {
    let Some(_slot_guard) = try_acquire_connection_slot_with_limit(MAX_CONCURRENT_CONNECTIONS)
    else {
        let busy = http_response(
            503,
            "application/json",
            r#"{"error":"Server at maximum concurrent connection capacity"}"#,
        );
        stream
            .write_all(busy.as_bytes())
            .map_err(|e| format!("Failed to write 503 response: {}", e))?;
        stream
            .flush()
            .map_err(|e| format!("Failed to flush 503 response: {}", e))?;
        return Ok(());
    };
    handle_connection_with_slot(stream, state)
}

fn handle_connection_with_slot(
    mut stream: TcpStream,
    state: &Arc<Mutex<ChatState>>,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(HTTP_READ_TIMEOUT))
        .map_err(|e| format!("Failed to set socket read timeout: {}", e))?;
    stream
        .set_write_timeout(Some(HTTP_WRITE_TIMEOUT))
        .map_err(|e| format!("Failed to set socket write timeout: {}", e))?;

    let (request, leftover_bytes) =
        match read_http_request_with_leftover(&mut stream, MAX_HTTP_BODY_BYTES) {
            Ok(pair) => pair,
            Err(HttpReadError::CleanEof) => return Ok(()),
            Err(HttpReadError::PayloadTooLarge(len)) => {
                let response = http_response(
                    413,
                    "application/json",
                    &format!(
                        r#"{{"error":"Payload of {} bytes exceeds limit of {} bytes"}}"#,
                        len, MAX_HTTP_BODY_BYTES
                    ),
                );
                stream
                    .write_all(response.as_bytes())
                    .map_err(|e| format!("Failed to write 413 response: {}", e))?;
                stream
                    .flush()
                    .map_err(|e| format!("Failed to flush 413 response: {}", e))?;
                return Ok(());
            }
            Err(HttpReadError::Io(msg)) => return Err(msg),
        };

    let (method, path, headers, body) = parse_request(&request);

    if method == "GET" && path == "/ws" && is_websocket_upgrade(&headers) {
        if let Err(e) = stream.set_read_timeout(Some(WS_READ_TIMEOUT)) {
            eprintln!("⚠️ Failed to set WebSocket read timeout: {}", e);
        }
        return ws::handle_websocket_upgrade(stream, leftover_bytes, &headers, state);
    }

    let response = route_request(&method, &path, &body, &headers, state);
    stream
        .write_all(response.as_bytes())
        .map_err(|e| format!("Failed to write response: {}", e))?;
    stream
        .flush()
        .map_err(|e| format!("Failed to flush response: {}", e))?;

    Ok(())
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

/// Reads an HTTP request up to `Content-Length` and returns `(request_text, pipelined_leftover_bytes)`.
pub fn read_http_request_with_leftover<R: Read>(
    reader: &mut R,
    max_body_bytes: usize,
) -> Result<(String, Vec<u8>), HttpReadError> {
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
                return Err(HttpReadError::CleanEof);
            }
            return Ok((String::from_utf8_lossy(&buf).into_owned(), Vec::new()));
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

    let leftover = buf.split_off(expected_total);
    Ok((String::from_utf8_lossy(&buf).into_owned(), leftover))
}

/// Reads an HTTP request up to `Content-Length` with bounded header and body sizes.
pub fn read_full_http_request<R: Read>(
    reader: &mut R,
    max_body_bytes: usize,
) -> Result<String, HttpReadError> {
    let (req, _) = read_http_request_with_leftover(reader, max_body_bytes)?;
    Ok(req)
}

#[inline]
fn decode_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decodes URL path segments by accumulating raw bytes into `Vec<u8>`
/// before UTF-8 decoding so multi-byte sequences remain intact.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (
                    decode_hex_nibble(bytes[i + 1]),
                    decode_hex_nibble(bytes[i + 2]),
                ) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
