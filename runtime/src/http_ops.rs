//! HTTP operations module — `extern "C"` wrappers for HR-Lang `http::*` functions.

use std::{ffi::CStr, os::raw::c_char};

use rustc_hash::FxHashMap;

use crate::{
    from_c_str,
    handles::{self, HttpRequest, NativeObject},
    to_c_string,
};

/// `http::parse_request(raw)` — parse an HTTP request string, return handle.
///
/// Returns a handle to an `HttpRequest` object. Use accessor functions
/// (`hr_http_req_method`, etc.) to read fields.
///
/// # Safety
/// `raw` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_http_parse_request(raw: *const c_char) -> i64 {
    let raw_str = unsafe { from_c_str(raw) };

    let (head, body) = split_head_body(raw_str);
    let mut lines = head.lines();

    // Parse request line: "GET /path HTTP/1.1"
    let (method, path, version) = match lines.next() {
        Some(request_line) => parse_request_line(request_line),
        None => (String::new(), "/".to_string(), "HTTP/1.1".to_string()),
    };

    // Extract raw headers (everything in head after the first line)
    let raw_headers = if let Some(pos) = head.find('\n') {
        head[pos + 1..].to_string()
    } else {
        String::new()
    };

    let req = HttpRequest {
        method: crate::cstring_from_str(&method),
        path: crate::cstring_from_str(&path),
        version: crate::cstring_from_str(&version),
        body: crate::cstring_from_str(&body),
        raw_headers,
        headers_cache: std::sync::Mutex::new(FxHashMap::default()),
    };

    handles::register(NativeObject::HttpRequest(req))
}

/// Inclusive HTTP/1.1 status code bounds per RFC 9110.
pub const HTTP_STATUS_MIN: i64 = 100;
pub const HTTP_STATUS_MAX: i64 = 599;
const HTTP_STATUS_FALLBACK: i64 = 500;
const ASCII_CTL_UPPER: u8 = 0x20;
const ASCII_DEL: u8 = 0x7F;

/// Returns `true` iff `name` is a non-empty RFC 9110 `token` (`1*tchar`).
pub fn is_valid_http_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

/// Strips ASCII control bytes (`< 0x20` except `\t`, and `0x7F`, including `\0`, `\r`, `\n`)
/// from an HTTP header field value to prevent response splitting and header smuggling.
pub fn sanitize_http_header_value(raw: &str) -> String {
    raw.chars()
        .filter(|&c| {
            let code = c as u32;
            c == '\t' || (code >= u32::from(ASCII_CTL_UPPER) && code != u32::from(ASCII_DEL))
        })
        .collect()
}

/// `http::format_response(status, content_type, body)` — build an HTTP response string.
///
/// # Safety
/// String pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_http_format_response(
    status_code: i64,
    content_type: *const c_char,
    body: *const c_char,
) -> *mut c_char {
    let valid_status = if (HTTP_STATUS_MIN..=HTTP_STATUS_MAX).contains(&status_code) {
        status_code
    } else {
        eprintln!(
            "[HR-Runtime] hr_http_format_response: invalid status code {status_code}; using {HTTP_STATUS_FALLBACK}"
        );
        HTTP_STATUS_FALLBACK
    };
    let ct_raw = unsafe { from_c_str(content_type) };
    let ct = sanitize_http_header_value(ct_raw);
    let b = unsafe { from_c_str(body) };
    let reason = status_reason(valid_status);

    let response = format!(
        "HTTP/1.1 {valid_status} {reason}\r\nContent-Type: {ct}\r\nContent-Length: {}\r\n\r\n{b}",
        b.len()
    );
    to_c_string(&response)
}

/// `http::status_text(code)` — return the standard reason phrase.
/// Returns a borrowed pointer to static NUL-terminated `.rodata` — caller must NOT free.
#[no_mangle]
pub extern "C" fn hr_http_status_text(code: i64) -> *const c_char {
    status_reason_cstr(code).as_ptr()
}

// ── HTTP request accessor functions ─────────────────────────────

/// Get the HTTP method from a parsed request handle.
/// Returns a duplicated string — caller owns and must free.
///
/// # Safety
/// `handle` must be a valid request handle or non-matching integer.
#[no_mangle]
pub unsafe extern "C" fn hr_http_req_method(handle: i64) -> *mut c_char {
    handles::http_req_field(handle, "method")
}

/// Get the HTTP path from a parsed request handle.
/// Returns a duplicated string — caller owns and must free.
///
/// # Safety
/// `handle` must be a valid request handle or non-matching integer.
#[no_mangle]
pub unsafe extern "C" fn hr_http_req_path(handle: i64) -> *mut c_char {
    handles::http_req_field(handle, "path")
}

/// Get the HTTP body from a parsed request handle.
/// Returns a duplicated string — caller owns and must free.
///
/// # Safety
/// `handle` must be a valid request handle or non-matching integer.
#[no_mangle]
pub unsafe extern "C" fn hr_http_req_body(handle: i64) -> *mut c_char {
    handles::http_req_field(handle, "body")
}

/// Get a header value from a parsed request handle.
/// Returns a duplicated string — caller owns and must free.
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_http_req_header(handle: i64, key: *const c_char) -> *mut c_char {
    let k = unsafe { from_c_str(key) };
    handles::http_req_header(handle, k)
}

/// Free a parsed HTTP request handle.
#[no_mangle]
pub extern "C" fn hr_http_req_free(handle: i64) {
    handles::remove(handle);
}

// ── Internal helpers ────────────────────────────────────────────

fn split_head_body(raw: &str) -> (&str, String) {
    if let Some(pos) = raw.find("\r\n\r\n") {
        (&raw[..pos], raw[pos + 4..].to_string())
    } else if let Some(pos) = raw.find("\n\n") {
        (&raw[..pos], raw[pos + 2..].to_string())
    } else {
        (raw, String::new())
    }
}

fn parse_request_line(line: &str) -> (String, String, String) {
    let parts: Vec<&str> = line.splitn(3, ' ').collect();
    let method = parts.first().map_or("", |&s| s).to_string();
    let path = parts.get(1).map_or("/", |&s| s).to_string();
    let version = parts.get(2).map_or("HTTP/1.1", |&s| s).to_string();
    (method, path, version)
}

fn status_reason_pair(code: i64) -> (&'static str, &'static CStr) {
    match code {
        200 => ("OK", c"OK"),
        201 => ("Created", c"Created"),
        204 => ("No Content", c"No Content"),
        301 => ("Moved Permanently", c"Moved Permanently"),
        302 => ("Found", c"Found"),
        304 => ("Not Modified", c"Not Modified"),
        400 => ("Bad Request", c"Bad Request"),
        401 => ("Unauthorized", c"Unauthorized"),
        403 => ("Forbidden", c"Forbidden"),
        404 => ("Not Found", c"Not Found"),
        405 => ("Method Not Allowed", c"Method Not Allowed"),
        500 => ("Internal Server Error", c"Internal Server Error"),
        502 => ("Bad Gateway", c"Bad Gateway"),
        503 => ("Service Unavailable", c"Service Unavailable"),
        _ => ("Unknown", c"Unknown"),
    }
}

fn status_reason_cstr(code: i64) -> &'static CStr {
    status_reason_pair(code).1
}

fn status_reason(code: i64) -> &'static str {
    status_reason_pair(code).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> std::ffi::CString {
        std::ffi::CString::new(s).unwrap()
    }

    #[test]
    fn test_parse_request() {
        let raw = c("GET /index.html HTTP/1.1\r\nHost: example.com\r\n\r\nbody content");
        let handle = unsafe { hr_http_parse_request(raw.as_ptr()) };
        assert!(handle > 0);

        let method = unsafe { hr_http_req_method(handle) };
        assert_eq!(unsafe { from_c_str(method) }, "GET");

        let path = unsafe { hr_http_req_path(handle) };
        assert_eq!(unsafe { from_c_str(path) }, "/index.html");

        let body = unsafe { hr_http_req_body(handle) };
        assert_eq!(unsafe { from_c_str(body) }, "body content");

        let host_key = c("host");
        let host = unsafe { hr_http_req_header(handle, host_key.as_ptr()) };
        assert_eq!(unsafe { from_c_str(host) }, "example.com");

        hr_http_req_free(handle);
    }

    #[test]
    fn test_format_response() {
        let ct = c("text/html");
        let body = c("<h1>Hi</h1>");
        let result = unsafe { hr_http_format_response(200, ct.as_ptr(), body.as_ptr()) };
        let s = unsafe { from_c_str(result) };
        assert!(s.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(s.contains("Content-Type: text/html"));
        assert!(s.ends_with("<h1>Hi</h1>"));
        unsafe { crate::hr_str_free(result) };
    }

    #[test]
    fn test_status_text() {
        let result = hr_http_status_text(200);
        assert_eq!(unsafe { from_c_str(result) }, "OK");

        let result = hr_http_status_text(404);
        assert_eq!(unsafe { from_c_str(result) }, "Not Found");
    }

    #[test]
    fn test_http_sanitization_and_status_bounds() {
        assert!(is_valid_http_header_name("X-Custom-Header_1"));
        assert!(!is_valid_http_header_name(""));
        assert!(!is_valid_http_header_name("Bad Header"));
        assert!(!is_valid_http_header_name("X-Bad:Val"));
        assert!(!is_valid_http_header_name("X-Bad\r\n"));

        assert_eq!(
            sanitize_http_header_value("text/plain\t\x00\x07\r\n\x7FX: y"),
            "text/plain\tX: y"
        );

        let ct = c("text/plain\r\nX-Injected: pwn");
        let body = c("ok");
        let resp_ptr = unsafe { hr_http_format_response(999, ct.as_ptr(), body.as_ptr()) };
        let resp = unsafe { from_c_str(resp_ptr) };
        assert!(resp.starts_with("HTTP/1.1 500 Internal Server Error\r\n"));
        assert!(!resp.contains("\r\nX-Injected:"));
        unsafe { crate::hr_str_free(resp_ptr) };
    }
}
