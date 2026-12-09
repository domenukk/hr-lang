//! The `http` stdlib module – HTTP request parsing and response formatting.

use std::sync::{Arc, Mutex};

use crate::{
    error::HrResult,
    interpreter::value::{FxHashMap as HashMap, Value},
    span::Span,
};

pub fn call_http(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "parse_request" => http_parse_request(args, span),
        "format_response" => http_format_response(args, span),
        "status_text" => http_status_text(args, span),
        _ => Err(vec![http_err(
            format!("💥 Unknown http function '{func}'. 🌍"),
            span,
        )]),
    }
}

/// `http::parse_request(raw_string)` – parse an HTTP/1.x request into a HashMap.
///
/// Returns a HashMap with keys: `method`, `path`, `version`, `headers` (as
/// newline-delimited string), and `body`.
fn http_parse_request(args: &[Value], span: Span) -> HrResult<Value> {
    let raw = require_str(args, 0, span)?;
    let (head, body) = split_head_body(&raw);
    let mut lines = head.lines();

    // Request-line: "GET /path HTTP/1.1"
    const EMPTY_REQUEST_LINE: &str = "";
    let request_line = match lines.next() {
        Some(line) => line,
        None => EMPTY_REQUEST_LINE,
    };
    let (method, path, version) = parse_request_line(request_line);

    // Headers
    let headers = build_headers_map(lines);

    let mut map: HashMap<String, Value> = HashMap::default();
    map.insert("method".into(), Value::Str(method));
    map.insert("path".into(), Value::Str(path));
    map.insert("version".into(), Value::Str(version));
    map.insert(
        "headers".into(),
        Value::HashMap(Arc::new(Mutex::new(headers))),
    );
    map.insert("body".into(), Value::Str(body));

    Ok(Value::HashMap(Arc::new(Mutex::new(map))))
}

/// `http::format_response(status_code, content_type_or_headers, body)` – build
/// an HTTP response string.
///
/// The second argument may be either:
///   - a `$_$` string, treated as a `Content-Type` (convenience form), or
///   - a hashmap of headers (full form).
fn http_format_response(args: &[Value], span: Span) -> HrResult<Value> {
    let status_code = require_int(args, 0, span)?;
    if !(hr_runtime::http_ops::HTTP_STATUS_MIN..=hr_runtime::http_ops::HTTP_STATUS_MAX)
        .contains(&status_code)
    {
        return Err(vec![http_err(
            format!(
                "💥 Invalid HTTP status code {status_code}: must be in {}..={}. 🌍",
                hr_runtime::http_ops::HTTP_STATUS_MIN,
                hr_runtime::http_ops::HTTP_STATUS_MAX
            ),
            span,
        )]);
    }
    let body = require_str(args, 2, span)?;

    let reason = status_reason(status_code);
    let mut response = format!("HTTP/1.1 {status_code} {reason}\r\n");

    match args.get(1) {
        Some(Value::Str(content_type)) => {
            let safe_ct = hr_runtime::http_ops::sanitize_http_header_value(content_type);
            response.push_str(&format!("Content-Type: {safe_ct}\r\n"));
            response.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        Some(Value::HashMap(headers)) => {
            let guard = headers.lock().map_err(|err| {
                vec![http_err(
                    format!("💥 HTTP headers map mutex poisoned: {err}. 🌍"),
                    span,
                )]
            })?;
            for (k, v) in guard.iter() {
                if !hr_runtime::http_ops::is_valid_http_header_name(k) {
                    return Err(vec![http_err(
                        format!(
                            "💥 Invalid HTTP header name '{k}': must be a non-empty RFC 9110 token. 🌍"
                        ),
                        span,
                    )]);
                }
                if k.eq_ignore_ascii_case("content-length")
                    || k.eq_ignore_ascii_case("transfer-encoding")
                {
                    continue;
                }
                let safe_v = hr_runtime::http_ops::sanitize_http_header_value(&v.to_string());
                response.push_str(&format!("{k}: {safe_v}\r\n"));
            }
            drop(guard);
            // Always emit authoritative Content-Length matching the actual body byte length.
            response.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        _ => {
            return Err(vec![http_err(
                "💥 Expected $_$ content-type or headers map at position 1. 🌍",
                span,
            )])
        }
    }
    response.push_str("\r\n");
    response.push_str(&body);
    Ok(Value::Str(response))
}

/// `http::status_text(code)` – return the standard reason phrase for a status code.
fn http_status_text(args: &[Value], span: Span) -> HrResult<Value> {
    let code = require_int(args, 0, span)?;
    Ok(Value::Str(status_reason(code).to_string()))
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
    let mut parts = line.splitn(3, ' ');
    let method = parts.next().map_or_else(String::new, str::to_string);
    let path = parts
        .next()
        .map_or_else(|| String::from("/"), str::to_string);
    let version = parts
        .next()
        .map_or_else(|| String::from("HTTP/1.1"), str::to_string);
    (method, path, version)
}

fn build_headers_map<'a>(lines: impl Iterator<Item = &'a str>) -> HashMap<String, Value> {
    let mut headers = HashMap::default();
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(
                key.trim().to_lowercase(),
                Value::Str(value.trim().to_string()),
            );
        }
    }
    headers
}

fn status_reason(code: i64) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

// Shared helpers
use super::helpers::{require_int, require_str, stdlib_err as http_err};

#[cfg(test)]
mod tests {
    use super::*;

    fn test_span() -> Span {
        Span::new(0, 0, 0, 0)
    }

    #[test]
    fn test_http_format_response_rejects_invalid_status_and_header_names() {
        for bad_status in [99, 0, -1, 600] {
            let res = call_http(
                "format_response",
                &[
                    Value::Int(bad_status),
                    Value::Str("text/plain".into()),
                    Value::Str("hi".into()),
                ],
                test_span(),
            );
            assert!(res.is_err(), "status {bad_status} must be rejected");
        }

        let mut bad_headers = HashMap::default();
        bad_headers.insert("Bad Header".to_string(), Value::Str("1".into()));
        let res = call_http(
            "format_response",
            &[
                Value::Int(200),
                Value::HashMap(Arc::new(Mutex::new(bad_headers))),
                Value::Str("ok".into()),
            ],
            test_span(),
        );
        assert!(res.is_err(), "non-tchar header name must be rejected");
    }

    #[test]
    fn test_http_format_response_ignores_caller_cl_te_and_strips_ctls() {
        let mut headers = HashMap::default();
        headers.insert("Content-Length".to_string(), Value::Str("99999".into()));
        headers.insert(
            "Transfer-Encoding".to_string(),
            Value::Str("chunked".into()),
        );
        headers.insert(
            "X-Test".to_string(),
            Value::Str("ok\t\x00\x01\r\nX-Injected: 1\x7F".into()),
        );
        let res = call_http(
            "format_response",
            &[
                Value::Int(200),
                Value::HashMap(Arc::new(Mutex::new(headers))),
                Value::Str("hello".into()),
            ],
            test_span(),
        )
        .expect("valid headers");
        let Value::Str(resp) = res else {
            unreachable!("expected Str");
        };
        assert!(resp.contains("Content-Length: 5\r\n"));
        assert!(!resp.contains("Content-Length: 99999"));
        assert!(!resp.contains("Transfer-Encoding"));
        assert!(resp.contains("X-Test: ok\tX-Injected: 1\r\n"));
    }
}
