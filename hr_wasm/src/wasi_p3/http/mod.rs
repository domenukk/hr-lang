//! `wasi:http@0.3.0` — HTTP client and handler (server) support.
//!
//! This module provides the P3 HTTP interface for building web servers
//! and making HTTP client requests from WASI binaries running on HR-OS.
//!
//! The HTTP handler is the key interface for the HR-OS webserver use case:
//! a WASI binary exports `wasi:http/handler.handle` and the kernel routes
//! incoming TCP connections through it.

use alloc::{format, string::String, vec::Vec};

use super::{Duration, ErrorCode, WasiResult};
use crate::platform;

// ── Types from wasi:http/types@0.3.0 ───────────────────────────────────────

/// HTTP method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Delete,
    Connect,
    Options,
    Trace,
    Patch,
    Other(String),
}

impl Method {
    pub fn as_str(&self) -> &str {
        match self {
            Method::Get => "GET",
            Method::Head => "HEAD",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
            Method::Connect => "CONNECT",
            Method::Options => "OPTIONS",
            Method::Trace => "TRACE",
            Method::Patch => "PATCH",
            Method::Other(s) => s,
        }
    }
}

/// URL scheme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
    Other(String),
}

/// HTTP status code.
pub type StatusCode = u16;

/// Field name (case-insensitive header name).
pub type FieldName = String;

/// Field value (raw bytes).
pub type FieldValue = Vec<u8>;

// ── Fields resource (headers/trailers) ──────────────────────────────────────

/// HTTP header/trailer fields collection.
///
/// This is the P3 `fields` resource, used as both `headers` and `trailers`.
pub struct Fields {
    entries: Vec<(FieldName, FieldValue)>,
}

impl Fields {
    /// `constructor() -> fields`
    pub fn new() -> Self {
        Fields {
            entries: Vec::new(),
        }
    }
}

impl Default for Fields {
    fn default() -> Self {
        Self::new()
    }
}

impl Fields {
    /// `from-list(entries) -> result<fields, header-error>`
    pub fn from_list(entries: Vec<(FieldName, FieldValue)>) -> Self {
        Fields { entries }
    }

    /// `get(name) -> list<field-value>`
    pub fn get(&self, name: &str) -> Vec<FieldValue> {
        let name_lower = name.to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|(k, _)| k.to_ascii_lowercase() == name_lower)
            .map(|(_, v)| v.clone())
            .collect()
    }

    /// `has(name) -> bool`
    pub fn has(&self, name: &str) -> bool {
        let name_lower = name.to_ascii_lowercase();
        self.entries
            .iter()
            .any(|(k, _)| k.to_ascii_lowercase() == name_lower)
    }

    /// `set(name, value) -> result<_, header-error>`
    pub fn set(&mut self, name: FieldName, values: Vec<FieldValue>) {
        let name_lower = name.to_ascii_lowercase();
        self.entries
            .retain(|(k, _)| k.to_ascii_lowercase() != name_lower);
        for v in values {
            self.entries.push((name.clone(), v));
        }
    }

    /// `append(name, value) -> result<_, header-error>`
    pub fn append(&mut self, name: FieldName, value: FieldValue) {
        self.entries.push((name, value));
    }

    /// `delete(name) -> result<_, header-error>`
    pub fn delete(&mut self, name: &str) {
        let name_lower = name.to_ascii_lowercase();
        self.entries
            .retain(|(k, _)| k.to_ascii_lowercase() != name_lower);
    }

    /// `get-and-delete(name) -> list<field-value>`
    ///
    /// Returns all values associated with the given name, then removes
    /// them from the fields collection.
    pub fn get_and_delete(&mut self, name: &str) -> Vec<FieldValue> {
        let values = self.get(name);
        self.delete(name);
        values
    }

    /// `copy-all() -> list<(field-name, field-value)>`
    pub fn copy_all(&self) -> Vec<(FieldName, FieldValue)> {
        self.entries.clone()
    }

    /// `clone() -> fields`
    pub fn clone_fields(&self) -> Self {
        Fields {
            entries: self.entries.clone(),
        }
    }
}

/// Type aliases for clarity.
pub type Headers = Fields;
pub type Trailers = Fields;

// ── Request resource ────────────────────────────────────────────────────────

/// HTTP request.
pub struct Request {
    pub method: Method,
    pub path_with_query: Option<String>,
    pub scheme: Option<Scheme>,
    pub authority: Option<String>,
    pub headers: Headers,
    pub body: Vec<u8>,
}

impl Request {
    /// Create a new GET request.
    pub fn get(path: &str) -> Self {
        Request {
            method: Method::Get,
            path_with_query: Some(String::from(path)),
            scheme: Some(Scheme::Http),
            authority: None,
            headers: Fields::new(),
            body: Vec::new(),
        }
    }

    /// `get-method() -> method`
    pub fn get_method(&self) -> &Method {
        &self.method
    }

    /// `set-method(method: method)`
    pub fn set_method(&mut self, method: Method) {
        self.method = method;
    }

    /// `get-path-with-query() -> option<string>`
    pub fn get_path_with_query(&self) -> Option<&str> {
        self.path_with_query.as_deref()
    }

    /// `set-path-with-query(path-with-query: option<string>)`
    pub fn set_path_with_query(&mut self, path: Option<String>) {
        self.path_with_query = path;
    }

    /// `get-scheme() -> option<scheme>`
    pub fn get_scheme(&self) -> Option<&Scheme> {
        self.scheme.as_ref()
    }

    /// `set-scheme(scheme: option<scheme>)`
    pub fn set_scheme(&mut self, scheme: Option<Scheme>) {
        self.scheme = scheme;
    }

    /// `get-authority() -> option<string>`
    pub fn get_authority(&self) -> Option<&str> {
        self.authority.as_deref()
    }

    /// `set-authority(authority: option<string>)`
    pub fn set_authority(&mut self, authority: Option<String>) {
        self.authority = authority;
    }

    /// `get-headers() -> headers`
    pub fn get_headers(&self) -> &Headers {
        &self.headers
    }

    /// Consume the body as bytes.
    pub fn consume_body(self) -> Vec<u8> {
        self.body
    }
}

// ── Response resource ───────────────────────────────────────────────────────

/// HTTP response.
pub struct Response {
    pub status_code: StatusCode,
    pub headers: Headers,
    pub body: Vec<u8>,
}

impl Response {
    /// Create a new response with status and body.
    pub fn new(status: StatusCode, body: Vec<u8>) -> Self {
        let mut headers = Fields::new();
        headers.append(
            String::from("content-length"),
            format!("{}", body.len()).into_bytes(),
        );
        Response {
            status_code: status,
            headers,
            body,
        }
    }

    /// Create a 200 OK response with body.
    pub fn ok(body: Vec<u8>) -> Self {
        Self::new(200, body)
    }

    /// Create a 404 Not Found response.
    pub fn not_found() -> Self {
        Self::new(404, b"Not Found".to_vec())
    }

    /// Create a 500 Internal Server Error response.
    pub fn internal_error() -> Self {
        Self::new(500, b"Internal Server Error".to_vec())
    }

    /// `get-status-code() -> status-code`
    pub fn get_status_code(&self) -> StatusCode {
        self.status_code
    }

    /// `set-status-code(status-code: status-code)`
    pub fn set_status_code(&mut self, code: StatusCode) {
        self.status_code = code;
    }

    /// `get-headers() -> headers`
    pub fn get_headers(&self) -> &Headers {
        &self.headers
    }

    /// Consume the body as bytes.
    pub fn consume_body(self) -> Vec<u8> {
        self.body
    }
}

// ── RequestOptions resource ─────────────────────────────────────────────────

/// `resource request-options` — optional timeout configuration for HTTP requests.
///
/// All timeout durations are in nanoseconds, consistent with `wasi:clocks`.
pub struct RequestOptions {
    connect_timeout: Option<Duration>,
    first_byte_timeout: Option<Duration>,
    between_bytes_timeout: Option<Duration>,
}

impl RequestOptions {
    /// `constructor() -> request-options`
    pub fn new() -> Self {
        RequestOptions {
            connect_timeout: None,
            first_byte_timeout: None,
            between_bytes_timeout: None,
        }
    }
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl RequestOptions {
    /// `get-connect-timeout() -> option<duration>`
    pub fn get_connect_timeout(&self) -> Option<Duration> {
        self.connect_timeout
    }

    /// `set-connect-timeout(duration: option<duration>)`
    pub fn set_connect_timeout(&mut self, duration: Option<Duration>) {
        self.connect_timeout = duration;
    }

    /// `get-first-byte-timeout() -> option<duration>`
    pub fn get_first_byte_timeout(&self) -> Option<Duration> {
        self.first_byte_timeout
    }

    /// `set-first-byte-timeout(duration: option<duration>)`
    pub fn set_first_byte_timeout(&mut self, duration: Option<Duration>) {
        self.first_byte_timeout = duration;
    }

    /// `get-between-bytes-timeout() -> option<duration>`
    pub fn get_between_bytes_timeout(&self) -> Option<Duration> {
        self.between_bytes_timeout
    }

    /// `set-between-bytes-timeout(duration: option<duration>)`
    pub fn set_between_bytes_timeout(&mut self, duration: Option<Duration>) {
        self.between_bytes_timeout = duration;
    }

    /// `clone() -> request-options`
    pub fn clone_options(&self) -> Self {
        RequestOptions {
            connect_timeout: self.connect_timeout,
            first_byte_timeout: self.first_byte_timeout,
            between_bytes_timeout: self.between_bytes_timeout,
        }
    }
}

// ── HTTP-specific error codes ───────────────────────────────────────────────

/// HTTP-specific error codes from `wasi:http/types@0.3.0`.
///
/// This is separate from the WASI `ErrorCode` in `mod.rs` which maps to
/// POSIX errno values. `HttpErrorCode` covers HTTP/TLS/DNS-level failures.
#[derive(Debug, Clone)]
pub enum HttpErrorCode {
    DnsTimeout,
    DnsError {
        rcode: Option<String>,
        info_code: Option<u16>,
    },
    DestinationNotFound,
    DestinationUnavailable,
    DestinationIpProhibited,
    DestinationIpUnroutable,
    ConnectionRefused,
    ConnectionTerminated,
    ConnectionTimeout,
    ConnectionReadTimeout,
    ConnectionWriteTimeout,
    ConnectionLimitReached,
    TlsProtocolError,
    TlsCertificateError,
    TlsAlertReceived {
        alert_id: Option<u8>,
        alert_message: Option<String>,
    },
    HttpRequestDenied,
    HttpRequestLengthRequired,
    HttpRequestBodySize {
        size: Option<u64>,
    },
    HttpRequestMethodInvalid,
    HttpRequestUriInvalid,
    HttpRequestUriTooLong,
    HttpRequestHeaderSectionSize {
        size: Option<u32>,
    },
    HttpRequestHeaderSize {
        field_name: Option<String>,
        field_size: Option<u32>,
    },
    HttpRequestTrailerSectionSize {
        size: Option<u32>,
    },
    HttpRequestTrailerSize {
        field_name: Option<String>,
        field_size: Option<u32>,
    },
    HttpResponseIncomplete,
    HttpResponseHeaderSectionSize {
        size: Option<u32>,
    },
    HttpResponseHeaderSize {
        field_name: Option<String>,
        field_size: Option<u32>,
    },
    HttpResponseBodySize {
        size: Option<u64>,
    },
    HttpResponseTrailerSectionSize {
        size: Option<u32>,
    },
    HttpResponseTrailerSize {
        field_name: Option<String>,
        field_size: Option<u32>,
    },
    HttpResponseTransferCoding {
        coding: Option<String>,
    },
    HttpResponseContentCoding {
        coding: Option<String>,
    },
    HttpResponseTimeout,
    HttpUpgradeFailed,
    HttpProtocolError,
    LoopDetected,
    ConfigurationError,
    InternalError {
        message: Option<String>,
    },
}

impl HttpErrorCode {
    /// Log this error to the platform debug output.
    pub fn log_debug(&self) {
        let msg = alloc::format!("HttpErrorCode: {:?}", self);
        platform::debug(msg.as_bytes());
    }
}

// ── Handler interface ───────────────────────────────────────────────────────

/// `wasi:http/handler@0.3.0`
///
/// The handler trait defines how a WASI HTTP server processes requests.
/// A wasm binary exports this as `wasi:http/handler.handle`.
pub trait Handler {
    /// `async func handle(request) -> result<response, error-code>`
    ///
    /// In HR-OS, this is called synchronously for each incoming request.
    fn handle(&self, request: Request) -> WasiResult<Response>;
}

// ── Client interface ────────────────────────────────────────────────────────

/// `wasi:http/client@0.3.0`
pub mod client {
    use super::*;
    use crate::wasi_p3::sockets::{
        ip_name_lookup, IpAddress, IpAddressFamily, IpSocketAddress, TcpSocket,
    };

    /// Default HTTP port.
    const HTTP_PORT: u16 = 80;
    /// Maximum HTTP response buffer size (64 KiB).
    const MAX_RESPONSE_SIZE: usize = 64 * 1024;

    /// Extract host and port from the request authority.
    /// Authority format: `host[:port]`
    fn parse_authority(authority: &str) -> (&str, u16) {
        if let Some(colon_pos) = authority.rfind(':') {
            let host = &authority[..colon_pos];
            let port_str = &authority[colon_pos + 1..];
            let port = match parse_u16(port_str) {
                Some(p) => p,
                None => HTTP_PORT,
            };
            (host, port)
        } else {
            (authority, HTTP_PORT)
        }
    }

    /// Parse a u16 from a decimal ASCII string (no_std friendly).
    fn parse_u16(s: &str) -> Option<u16> {
        let mut result: u16 = 0;
        for b in s.bytes() {
            if !b.is_ascii_digit() {
                return None;
            }
            result = result.checked_mul(10)?.checked_add((b - b'0') as u16)?;
        }
        Some(result)
    }

    /// Parse a u16 from a decimal ASCII byte slice (for status codes).
    fn parse_status_code(bytes: &[u8]) -> Option<u16> {
        let mut result: u16 = 0;
        for &b in bytes {
            if !b.is_ascii_digit() {
                return None;
            }
            result = result.checked_mul(10)?.checked_add((b - b'0') as u16)?;
        }
        Some(result)
    }

    /// Resolve a hostname to an IPv4 socket address.
    fn resolve_host(host: &str, port: u16) -> WasiResult<IpSocketAddress> {
        // Try parsing as a dotted-quad IPv4 address first
        if let Some(addr) = parse_ipv4(host) {
            return Ok(IpSocketAddress::ipv4(addr.0, addr.1, addr.2, addr.3, port));
        }
        // Fall back to DNS resolution
        let addresses = ip_name_lookup::resolve_addresses(host)?;
        match addresses.first() {
            Some(IpAddress::Ipv4(a)) => Ok(IpSocketAddress::ipv4(a.0, a.1, a.2, a.3, port)),
            _ => Err(ErrorCode::NoEnt),
        }
    }

    /// Try to parse a dotted-quad IPv4 address (e.g. "192.168.1.1").
    fn parse_ipv4(s: &str) -> Option<(u8, u8, u8, u8)> {
        let mut parts = [0u8; 4];
        let mut part_idx = 0;
        let mut current: u16 = 0;
        let mut has_digit = false;

        for b in s.bytes() {
            if b == b'.' {
                if !has_digit || part_idx >= 3 || current > 255 {
                    return None;
                }
                parts[part_idx] = current as u8;
                part_idx += 1;
                current = 0;
                has_digit = false;
            } else if b.is_ascii_digit() {
                current = current * 10 + (b - b'0') as u16;
                has_digit = true;
            } else {
                return None;
            }
        }
        if !has_digit || part_idx != 3 || current > 255 {
            return None;
        }
        parts[3] = current as u8;
        Some((parts[0], parts[1], parts[2], parts[3]))
    }

    /// Reject `\r`, `\n`, and `\0` across HTTP tokens, paths, authorities, and headers.
    #[inline]
    fn contains_crlf_or_nul(bytes: &[u8]) -> bool {
        bytes.iter().any(|&b| b == b'\r' || b == b'\n' || b == 0)
    }

    #[inline]
    fn is_valid_http_token(s: &str) -> bool {
        !s.is_empty()
            && !contains_crlf_or_nul(s.as_bytes())
            && s.bytes().all(|b| b > b' ' && b != b':' && b != 0x7F)
    }

    #[inline]
    fn is_valid_request_target(path: &str) -> bool {
        !path.is_empty()
            && !contains_crlf_or_nul(path.as_bytes())
            && path.bytes().all(|b| b > b' ' && b != 0x7F)
    }

    #[inline]
    fn is_valid_authority_or_host(s: &str) -> bool {
        !s.is_empty()
            && !contains_crlf_or_nul(s.as_bytes())
            && s.bytes().all(|b| b > b' ' && b != 0x7F)
    }

    #[inline]
    fn is_valid_header_value(bytes: &[u8]) -> bool {
        !bytes.iter().any(|&b| (b < b' ' && b != b'\t') || b == 0x7F)
    }

    /// Build the HTTP/1.1 request bytes after enforcing CRLF/CTL hygiene and rejecting CL.TE /
    /// TE.CL request-smuggling header combinations (`Transfer-Encoding` with `Content-Length`/body).
    fn build_request(request: &Request, host: &str) -> WasiResult<Vec<u8>> {
        let method = request.method.as_str();
        let path = match &request.path_with_query {
            Some(p) => p.as_str(),
            None => "/",
        };
        if !is_valid_http_token(method)
            || !is_valid_request_target(path)
            || !is_valid_authority_or_host(host)
        {
            return Err(ErrorCode::Inval);
        }

        let all_headers = request.headers.copy_all();
        let has_content_length = !request.body.is_empty()
            || all_headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-length"));
        let mut saw_transfer_encoding = false;
        for (name, value) in &all_headers {
            if !is_valid_http_token(name) || !is_valid_header_value(value) {
                return Err(ErrorCode::Inval);
            }
            if name.eq_ignore_ascii_case("transfer-encoding") {
                if has_content_length || saw_transfer_encoding {
                    return Err(ErrorCode::Inval);
                }
                saw_transfer_encoding = true;
            }
        }

        let mut req = Vec::new();
        req.extend_from_slice(method.as_bytes());
        req.push(b' ');
        req.extend_from_slice(path.as_bytes());
        req.extend_from_slice(b" HTTP/1.1\r\n");

        req.extend_from_slice(b"Host: ");
        req.extend_from_slice(host.as_bytes());
        req.extend_from_slice(b"\r\n");

        if !request.body.is_empty() {
            req.extend_from_slice(b"Content-Length: ");
            req.extend_from_slice(format!("{}", request.body.len()).as_bytes());
            req.extend_from_slice(b"\r\n");
        }

        for (name, value) in all_headers {
            let name_lower = name.to_ascii_lowercase();
            // Always strip framing-sensitive headers (`host`, `content-length`, `transfer-encoding`,
            // `connection`) because `build_request` emits canonical `Content-Length` + `Connection: close`.
            if matches!(
                name_lower.as_str(),
                "host" | "content-length" | "transfer-encoding" | "connection"
            ) {
                continue;
            }
            req.extend_from_slice(name.as_bytes());
            req.extend_from_slice(b": ");
            req.extend_from_slice(&value);
            req.extend_from_slice(b"\r\n");
        }

        // Connection: close to simplify response reading
        req.extend_from_slice(b"Connection: close\r\n");
        req.extend_from_slice(b"\r\n");

        // Body
        if !request.body.is_empty() {
            req.extend_from_slice(&request.body);
        }

        Ok(req)
    }

    /// Find the end of HTTP headers (\r\n\r\n) in a buffer.
    fn find_header_end(buf: &[u8]) -> Option<usize> {
        for i in 0..buf.len().saturating_sub(3) {
            if buf[i] == b'\r' && buf[i + 1] == b'\n' && buf[i + 2] == b'\r' && buf[i + 3] == b'\n'
            {
                return Some(i + 4);
            }
        }
        None
    }

    /// Parse the HTTP response from raw bytes.
    fn parse_response(data: &[u8]) -> WasiResult<Response> {
        let header_end = find_header_end(data).ok_or(ErrorCode::Io)?;
        let header_section = &data[..header_end];
        let body = data[header_end..].to_vec();

        // Parse status line: "HTTP/1.x SSS reason\r\n"
        let mut line_end = 0;
        for i in 0..header_section.len().saturating_sub(1) {
            if header_section[i] == b'\r' && header_section[i + 1] == b'\n' {
                line_end = i;
                break;
            }
        }
        let status_line = &header_section[..line_end];

        // Find the status code (after first space, 3 digits)
        let first_space = status_line
            .iter()
            .position(|&b| b == b' ')
            .ok_or(ErrorCode::Io)?;
        let code_start = first_space + 1;
        if code_start + 3 > status_line.len() {
            return Err(ErrorCode::Io);
        }
        let status_code =
            parse_status_code(&status_line[code_start..code_start + 3]).ok_or(ErrorCode::Io)?;

        // Parse headers
        let mut headers = Fields::new();
        let mut pos = line_end + 2; // skip first \r\n
        while pos < header_end - 2 {
            // Find end of this header line
            let mut hdr_end = pos;
            for i in pos..header_section.len().saturating_sub(1) {
                if header_section[i] == b'\r' && header_section[i + 1] == b'\n' {
                    hdr_end = i;
                    break;
                }
            }
            let line = &header_section[pos..hdr_end];
            if let Some(colon) = line.iter().position(|&b| b == b':') {
                let name = match core::str::from_utf8(&line[..colon]) {
                    Ok(valid_name) => valid_name,
                    Err(err) => {
                        let msg =
                            alloc::format!("[P3-HTTP] non-UTF8 response header name: {err}\n");
                        platform::debug(msg.as_bytes());
                        ""
                    }
                };
                let value_start = if colon + 1 < line.len() && line[colon + 1] == b' ' {
                    colon + 2
                } else {
                    colon + 1
                };
                headers.append(String::from(name), line[value_start..].to_vec());
            }
            pos = hdr_end + 2;
        }

        Ok(Response {
            status_code,
            headers,
            body,
        })
    }

    /// Validate that the request uses cleartext `http` since `client::send` attaches a raw TCP socket.
    ///
    /// Rejects `Scheme::Https` and unknown schemes with [`ErrorCode::NotSup`] rather than silently
    /// downgrading HTTPS requests to cleartext over port 80.
    fn validate_cleartext_scheme(scheme: Option<&Scheme>) -> WasiResult<()> {
        match scheme {
            None | Some(Scheme::Http) => Ok(()),
            Some(Scheme::Https) => {
                platform::debug(b"[P3-HTTP] refusing cleartext downgrade for https scheme\n");
                Err(ErrorCode::NotSup)
            }
            Some(Scheme::Other(_)) => {
                platform::debug(b"[P3-HTTP] unsupported URI scheme\n");
                Err(ErrorCode::NotSup)
            }
        }
    }

    /// `async func send(request) -> result<response, error-code>`
    ///
    /// Sends an HTTP/1.1 request over TCP and returns the parsed response.
    /// Rejects `Scheme::Https` and custom schemes because no TLS transport is attached here.
    pub fn send(request: Request) -> WasiResult<Response> {
        validate_cleartext_scheme(request.scheme.as_ref())?;
        let authority = request.authority.as_deref().ok_or(ErrorCode::Inval)?;
        if !is_valid_authority_or_host(authority) {
            return Err(ErrorCode::Inval);
        }
        let (host, port) = parse_authority(authority);
        if port == 0 {
            return Err(ErrorCode::Inval);
        }
        let request_bytes = build_request(&request, host)?;
        let net_policy = crate::wasi::active_net_policy();
        if let Some(lit) = parse_ipv4(host) {
            let lit_u32 = u32::from_be_bytes([lit.0, lit.1, lit.2, lit.3]);
            if let Err(errno) = crate::wasi::validate_tcp_connect_addr(net_policy, lit_u32) {
                let msg =
                    alloc::format!("[P3-HTTP] host IP rejected by net policy (errno={errno})\n");
                platform::debug(msg.as_bytes());
                return Err(ErrorCode::Perm);
            }
        } else if !net_policy.allows_any_network() {
            return Err(ErrorCode::Perm);
        }
        let remote_addr = resolve_host(host, port)?;
        match remote_addr {
            IpSocketAddress::Ipv4(v4) => {
                let ip_u32 =
                    u32::from_be_bytes([v4.address.0, v4.address.1, v4.address.2, v4.address.3]);
                if let Err(errno) = crate::wasi::validate_tcp_connect_addr(net_policy, ip_u32) {
                    let msg = alloc::format!(
                        "[P3-HTTP] resolved IP rejected by net policy (errno={errno})\n"
                    );
                    platform::debug(msg.as_bytes());
                    return Err(ErrorCode::Perm);
                }
            }
            IpSocketAddress::Ipv6(_) => return Err(ErrorCode::Perm),
        }

        let mut sock = TcpSocket::create(IpAddressFamily::Ipv4)?;
        sock.connect(remote_addr)?;

        let send_future = sock.send(&request_bytes);
        send_future.get().ok_or(ErrorCode::Io)??;

        // Read the full response via the socket's receive stream
        let (stream, _future) = sock.receive();
        let fd = stream.fd.ok_or(ErrorCode::Io)?;

        let mut response_buf = Vec::new();
        let mut recv_buf = [0u8; 4096];
        loop {
            let n = crate::platform::tcp_recv(fd, &mut recv_buf);
            if n <= 0 {
                break;
            }
            response_buf.extend_from_slice(&recv_buf[..n as usize]);
            if response_buf.len() >= MAX_RESPONSE_SIZE {
                break;
            }
        }

        if response_buf.is_empty() {
            return Err(ErrorCode::Io);
        }

        parse_response(&response_buf)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn test_parse_authority_with_port() {
            let (host, port) = parse_authority("example.com:8080");
            assert_eq!(host, "example.com");
            assert_eq!(port, 8080);
        }

        #[test]
        fn test_parse_authority_default_port() {
            let (host, port) = parse_authority("example.com");
            assert_eq!(host, "example.com");
            assert_eq!(port, HTTP_PORT);
        }

        #[test]
        fn test_parse_u16_valid_numbers() {
            assert_eq!(parse_u16("0"), Some(0));
            assert_eq!(parse_u16("80"), Some(80));
            assert_eq!(parse_u16("8080"), Some(8080));
            assert_eq!(parse_u16("65535"), Some(65535));
        }

        #[test]
        fn test_parse_u16_rejects_non_digits() {
            assert_eq!(parse_u16("abc"), None);
            assert_eq!(parse_u16("12x"), None);
            // Overflow past u16::MAX
            assert_eq!(parse_u16("65536"), None);
        }

        #[test]
        fn test_parse_ipv4_valid_addresses() {
            assert_eq!(parse_ipv4("1.2.3.4"), Some((1, 2, 3, 4)));
            assert_eq!(parse_ipv4("0.0.0.0"), Some((0, 0, 0, 0)));
            assert_eq!(parse_ipv4("255.255.255.255"), Some((255, 255, 255, 255)));
            assert_eq!(parse_ipv4("192.168.1.1"), Some((192, 168, 1, 1)));
        }

        #[test]
        fn test_parse_ipv4_rejects_invalid() {
            assert_eq!(parse_ipv4("256.1.1.1"), None);
            assert_eq!(parse_ipv4("1.2.3"), None);
            assert_eq!(parse_ipv4("not.an.ip.addr"), None);
            assert_eq!(parse_ipv4(""), None);
            assert_eq!(parse_ipv4("1.2.3.4.5"), None);
        }

        #[test]
        fn test_parse_status_code_valid() {
            assert_eq!(parse_status_code(b"200"), Some(200));
            assert_eq!(parse_status_code(b"404"), Some(404));
            assert_eq!(parse_status_code(b"500"), Some(500));
            assert_eq!(parse_status_code(b"301"), Some(301));
        }

        #[test]
        fn test_parse_status_code_rejects_garbage() {
            assert_eq!(parse_status_code(b"abc"), None);
            assert_eq!(parse_status_code(b"2x0"), None);
        }

        #[test]
        fn test_find_header_end_present() {
            let data = b"HTTP/1.1 200 OK\r\nHost: x\r\n\r\nbody";
            let pos = find_header_end(data);
            assert!(pos.is_some());
            let end = pos.unwrap();
            assert_eq!(&data[end..], b"body");
        }

        #[test]
        fn test_find_header_end_missing() {
            let data = b"incomplete header no double crlf";
            assert_eq!(find_header_end(data), None);
        }

        #[test]
        fn test_build_request_get() {
            let req = Request::get("/index.html");
            let bytes = build_request(&req, "example.com").unwrap();
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.starts_with("GET /index.html HTTP/1.1\r\n"));
            assert!(text.contains("Host: example.com\r\n"));
            assert!(text.contains("Connection: close\r\n"));
            assert!(text.ends_with("\r\n"));
        }

        #[test]
        fn test_build_request_post_with_body() {
            let req = Request {
                method: Method::Post,
                path_with_query: Some(String::from("/api")),
                scheme: Some(Scheme::Http),
                authority: None,
                headers: Fields::new(),
                body: b"hello".to_vec(),
            };
            let bytes = build_request(&req, "api.test").unwrap();
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.starts_with("POST /api HTTP/1.1\r\n"));
            assert!(text.contains("Content-Length: 5\r\n"));
            assert!(text.ends_with("hello"));
        }

        #[test]
        fn test_parse_response_200_ok() {
            let raw = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nHello!";
            let resp = parse_response(raw).unwrap();
            assert_eq!(resp.status_code, 200);
            assert_eq!(resp.body, b"Hello!");
            let ct = resp.headers.get("content-type");
            assert_eq!(ct.len(), 1);
            assert_eq!(ct[0], b"text/plain");
        }

        #[test]
        fn test_parse_response_404() {
            let raw = b"HTTP/1.1 404 Not Found\r\n\r\n";
            let resp = parse_response(raw).unwrap();
            assert_eq!(resp.status_code, 404);
            assert!(resp.body.is_empty());
        }

        #[test]
        fn test_build_request_with_custom_method() {
            let req = Request {
                method: Method::Other(String::from("PURGE")),
                path_with_query: Some(String::from("/cache/clear")),
                scheme: Some(Scheme::Http),
                authority: None,
                headers: Fields::new(),
                body: Vec::new(),
            };
            let bytes = build_request(&req, "cdn.example.com").unwrap();
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.starts_with("PURGE /cache/clear HTTP/1.1\r\n"));
            assert!(text.contains("Host: cdn.example.com\r\n"));
        }

        #[test]
        fn test_build_request_no_path_defaults_to_slash() {
            let req = Request {
                method: Method::Get,
                path_with_query: None,
                scheme: Some(Scheme::Http),
                authority: None,
                headers: Fields::new(),
                body: Vec::new(),
            };
            let bytes = build_request(&req, "example.com").unwrap();
            let text = String::from_utf8(bytes).unwrap();
            assert!(text.starts_with("GET / HTTP/1.1\r\n"));
        }

        #[test]
        fn test_build_request_skips_host_and_content_length_from_custom_headers() {
            let mut headers = Fields::new();
            headers.append(String::from("Host"), b"should-be-skipped".to_vec());
            headers.append(String::from("Content-Length"), b"99".to_vec());
            headers.append(String::from("X-Custom"), b"keep-me".to_vec());
            let req = Request {
                method: Method::Post,
                path_with_query: Some(String::from("/")),
                scheme: Some(Scheme::Http),
                authority: None,
                headers,
                body: b"hi".to_vec(),
            };
            let bytes = build_request(&req, "real-host.com").unwrap();
            let text = String::from_utf8(bytes).unwrap();
            // Should use the real host, not the custom header
            assert!(text.contains("Host: real-host.com\r\n"));
            // Content-Length should reflect actual body
            assert!(text.contains("Content-Length: 2\r\n"));
            // Custom header should be preserved
            assert!(text.contains("X-Custom: keep-me\r\n"));
        }

        #[test]
        fn test_parse_response_with_multiple_headers() {
            let raw = b"HTTP/1.1 200 OK\r\nX-A: val1\r\nX-B: val2\r\nX-A: val3\r\n\r\nbody";
            let resp = parse_response(raw).unwrap();
            assert_eq!(resp.status_code, 200);
            // X-A should have 2 values
            let xa = resp.headers.get("x-a");
            assert_eq!(xa.len(), 2);
            assert_eq!(xa[0], b"val1");
            assert_eq!(xa[1], b"val3");
            assert_eq!(resp.body, b"body");
        }

        #[test]
        fn test_parse_response_301_redirect() {
            let raw = b"HTTP/1.1 301 Moved Permanently\r\nLocation: /new\r\n\r\n";
            let resp = parse_response(raw).unwrap();
            assert_eq!(resp.status_code, 301);
            let loc = resp.headers.get("location");
            assert_eq!(loc.len(), 1);
            assert_eq!(loc[0], b"/new");
        }

        #[test]
        fn test_parse_response_incomplete_fails() {
            // No \r\n\r\n separator
            let raw = b"HTTP/1.1 200 OK\r\nHost: x\r\n";
            let result = parse_response(raw);
            assert!(result.is_err());
        }

        #[test]
        fn test_parse_u16_edge_cases() {
            // Zero
            assert_eq!(parse_u16("0"), Some(0));
            // u16::MAX
            assert_eq!(parse_u16("65535"), Some(65535));
            // Overflow
            assert_eq!(parse_u16("65536"), None);
            // Large overflow
            assert_eq!(parse_u16("100000"), None);
            // Empty string
            assert_eq!(parse_u16(""), Some(0)); // no digits processed, result stays 0
        }

        #[test]
        fn test_parse_authority_invalid_port() {
            let (host, port) = parse_authority("example.com:notaport");
            assert_eq!(host, "example.com");
            assert_eq!(port, HTTP_PORT); // falls back to default
        }
    }
}

// ── HTTP types unit tests ───────────────────────────────────────────────────

#[cfg(test)]
mod http_tests;
