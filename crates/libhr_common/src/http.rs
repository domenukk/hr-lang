//! HTTP Constants, Status Reason Phrases & Header-Injection-Safe Response Builders.

use alloc::{format, string::String};

/// HTTP `200 OK` status code.
pub const HTTP_OK: u16 = 200;
/// HTTP `201 Created` status code.
pub const HTTP_CREATED: u16 = 201;
/// HTTP `202 Accepted` status code.
pub const HTTP_ACCEPTED: u16 = 202;
/// HTTP `204 No Content` status code.
pub const HTTP_NO_CONTENT: u16 = 204;
/// HTTP `400 Bad Request` status code.
pub const HTTP_BAD_REQUEST: u16 = 400;
/// HTTP `401 Unauthorized` status code.
pub const HTTP_UNAUTHORIZED: u16 = 401;
/// HTTP `403 Forbidden` status code.
pub const HTTP_FORBIDDEN: u16 = 403;
/// HTTP `404 Not Found` status code.
pub const HTTP_NOT_FOUND: u16 = 404;
/// HTTP `405 Method Not Allowed` status code.
pub const HTTP_METHOD_NOT_ALLOWED: u16 = 405;
/// HTTP `500 Internal Server Error` status code.
pub const HTTP_INTERNAL_SERVER_ERROR: u16 = 500;
/// HTTP `501 Not Implemented` status code.
pub const HTTP_NOT_IMPLEMENTED: u16 = 501;
/// HTTP `502 Bad Gateway` status code.
pub const HTTP_BAD_GATEWAY: u16 = 502;
/// HTTP `503 Service Unavailable` status code.
pub const HTTP_SERVICE_UNAVAILABLE: u16 = 503;

/// Returns the standard RFC 9110 reason phrase for an HTTP status code (or `"Unknown"`).
#[inline]
pub const fn status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

/// Error returned when an HTTP header value contains forbidden control characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpHeaderError {
    /// The `Content-Type` header string was empty.
    EmptyContentType,
    /// A header value contained `\r`, `\n`, `\0`, or another disallowed control byte.
    InvalidControlChar,
}

/// Returns `true` iff `value` is non-empty and free of `\r`, `\n`, `\0`, and CTL bytes.
#[inline]
pub fn is_valid_http_header_value(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if (b < 0x20 && b != b'\t') || b == 0x7F {
            return false;
        }
        i += 1;
    }
    true
}

/// Validated HTTP/1.1 response constructor rejecting `\r`, `\n`, `\0`, and control chars
/// in `content_type` to prevent HTTP response splitting / header injection.
pub fn try_http_response(
    status: u16,
    content_type: &str,
    body: &str,
) -> Result<String, HttpHeaderError> {
    if content_type.is_empty() {
        return Err(HttpHeaderError::EmptyContentType);
    }
    if !is_valid_http_header_value(content_type) {
        return Err(HttpHeaderError::InvalidControlChar);
    }
    let status_text = status_reason(status);
    Ok(format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status,
        status_text,
        content_type,
        body.len(),
        body
    ))
}

const FALLBACK_REJECTED_BODY: &str = "Invalid response header";

/// Constructs an HTTP/1.1 response string, rejecting `\r`, `\n`, `\0`, or any control char
/// in `content_type` (emitting a safe `400 Bad Request` response instead of injecting headers).
pub fn http_response(status: u16, content_type: &str, body: &str) -> String {
    match try_http_response(status, content_type, body) {
        Ok(resp) => resp,
        Err(HttpHeaderError::EmptyContentType | HttpHeaderError::InvalidControlChar) => format!(
            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            FALLBACK_REJECTED_BODY.len(),
            FALLBACK_REJECTED_BODY
        ),
    }
}
