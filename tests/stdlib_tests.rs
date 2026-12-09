//! Stdlib tests for new modules: http, io extensions, log, net, thread.
//!
//! These tests exercise the stdlib functions directly via their Rust API
//! (`call_stdlib`) and indirectly via the full interpreter pipeline.

use std::{
    io::Write,
    sync::{Arc, Mutex},
};

use hr_lang::{
    interpreter::{
        env::Env,
        interpret_with_env,
        value::{FxHashMap, Value},
    },
    lexer::tokenize,
    parser::parse,
    span::Span,
    stdlib::call_stdlib,
};

/// Dummy span for direct stdlib calls.
fn dummy() -> Span {
    Span::new(1, 1, 0, 0)
}

/// Assert a Value is a Str matching the expected string.
fn assert_str(val: &Value, expected: &str) {
    match val {
        Value::Str(s) => assert_eq!(s, expected, "String mismatch"),
        other => panic!("Expected Str \"{expected}\" //, got {other:?}"),
    }
}

/// Assert a Value is an Int matching the expected value.
fn assert_int(val: &Value, expected: i64) {
    match val {
        Value::Int(n) => assert_eq!(*n, expected, "Int mismatch"),
        other => panic!("Expected Int {expected} //, got {other:?}"),
    }
}

/// Assert a Value is Bool matching the expected value.
fn assert_bool(val: &Value, expected: bool) {
    match val {
        Value::Bool(b) => assert_eq!(*b, expected, "Bool mismatch"),
        other => panic!("Expected Bool {expected} //, got {other:?}"),
    }
}

/// Assert a Value is Void.
fn assert_void(val: &Value) {
    match val {
        Value::Void => {}
        other => panic!("Expected Void, got {other:?}"),
    }
}

/// Run an HR-Lang program through the full pipeline, return captured output.
fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

// ══════════════════════════════════════════════════════════════════
// HTTP module: parse_request
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_parse_request_basic_get() {
    let raw = Value::Str("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n".into());
    let result = call_stdlib("http", "parse_request", &[raw], dummy()).unwrap();
    if let Value::HashMap(map) = result {
        let map = map.lock().unwrap();
        assert_str(map.get("method").unwrap(), "GET");
        assert_str(map.get("path").unwrap(), "/");
        assert_str(map.get("version").unwrap(), "HTTP/1.1");
    } else {
        panic!("Expected HashMap, got {result:?}");
    }
}

#[test]
fn test_http_parse_request_with_path() {
    let raw = Value::Str("GET /about.html HTTP/1.1\r\n\r\n".into());
    let result = call_stdlib("http", "parse_request", &[raw], dummy()).unwrap();
    if let Value::HashMap(map) = result {
        let map = map.lock().unwrap();
        assert_str(map.get("path").unwrap(), "/about.html");
    } else {
        panic!("Expected HashMap");
    }
}

#[test]
fn test_http_parse_request_post_with_body() {
    let raw = Value::Str("POST /api/data HTTP/1.1\r\nContent-Length: 5\r\n\r\nhello".into());
    let result = call_stdlib("http", "parse_request", &[raw], dummy()).unwrap();
    if let Value::HashMap(map) = result {
        let map = map.lock().unwrap();
        assert_str(map.get("method").unwrap(), "POST");
        assert_str(map.get("path").unwrap(), "/api/data");
        assert_str(map.get("body").unwrap(), "hello");
    } else {
        panic!("Expected HashMap");
    }
}

#[test]
fn test_http_parse_request_empty_body() {
    let raw = Value::Str("GET /health HTTP/1.1\r\n\r\n".into());
    let result = call_stdlib("http", "parse_request", &[raw], dummy()).unwrap();
    if let Value::HashMap(map) = result {
        let map = map.lock().unwrap();
        assert_str(map.get("body").unwrap(), "");
    } else {
        panic!("Expected HashMap");
    }
}

#[test]
fn test_http_parse_request_headers_parsed() {
    let raw = Value::Str("GET / HTTP/1.1\r\nHost: example.com\r\nAccept: text/html\r\n\r\n".into());
    let result = call_stdlib("http", "parse_request", &[raw], dummy()).unwrap();
    if let Value::HashMap(map) = result {
        let map = map.lock().unwrap();
        if let Some(Value::HashMap(headers)) = map.get("headers") {
            let headers = headers.lock().unwrap();
            assert_str(headers.get("host").unwrap(), "example.com");
            assert_str(headers.get("accept").unwrap(), "text/html");
        } else {
            panic!("Expected headers HashMap");
        }
    } else {
        panic!("Expected HashMap");
    }
}

#[test]
fn test_http_parse_request_minimal_no_headers() {
    let raw = Value::Str("GET / HTTP/1.1".into());
    let result = call_stdlib("http", "parse_request", &[raw], dummy()).unwrap();
    if let Value::HashMap(map) = result {
        let map = map.lock().unwrap();
        assert_str(map.get("method").unwrap(), "GET");
    } else {
        panic!("Expected HashMap");
    }
}

// ══════════════════════════════════════════════════════════════════
// HTTP module: format_response (string content-type convenience form)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_format_response_string_content_type() {
    let args = vec![
        Value::Int(200),
        Value::Str("text/html".into()),
        Value::Str("hello".into()),
    ];
    let result = call_stdlib("http", "format_response", &args, dummy()).unwrap();
    if let Value::Str(resp) = result {
        assert!(
            resp.starts_with("HTTP/1.1 200 OK\r\n"),
            "Bad status line: {resp}"
        );
        assert!(
            resp.contains("Content-Type: text/html\r\n"),
            "Missing Content-Type"
        );
        assert!(
            resp.contains("Content-Length: 5\r\n"),
            "Missing Content-Length"
        );
        assert!(resp.ends_with("\r\n\r\nhello"), "Bad body: {resp}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_format_response_404() {
    let args = vec![
        Value::Int(404),
        Value::Str("text/plain".into()),
        Value::Str("Not Found".into()),
    ];
    let result = call_stdlib("http", "format_response", &args, dummy()).unwrap();
    if let Value::Str(resp) = result {
        assert!(resp.starts_with("HTTP/1.1 404 Not Found\r\n"));
        assert!(resp.contains("Content-Length: 9\r\n"));
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_http_format_response_empty_body() {
    let args = vec![
        Value::Int(204),
        Value::Str("text/plain".into()),
        Value::Str(String::new()),
    ];
    let result = call_stdlib("http", "format_response", &args, dummy()).unwrap();
    if let Value::Str(resp) = result {
        assert!(resp.contains("Content-Length: 0\r\n"));
    } else {
        panic!("Expected Str");
    }
}

// ══════════════════════════════════════════════════════════════════
// HTTP module: format_response (hashmap headers form)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_format_response_hashmap_headers() {
    let mut headers = FxHashMap::default();
    headers.insert("Content-Type".into(), Value::Str("application/json".into()));
    headers.insert("X-Custom".into(), Value::Str("test".into()));
    let args = vec![
        Value::Int(200),
        Value::HashMap(Arc::new(Mutex::new(headers))),
        Value::Str("{\"ok\":true}".into()),
    ];
    let result = call_stdlib("http", "format_response", &args, dummy()).unwrap();
    if let Value::Str(resp) = result {
        assert!(resp.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(resp.contains("Content-Type: application/json\r\n"));
        assert!(resp.contains("X-Custom: test\r\n"));
        assert!(resp.ends_with("\r\n\r\n{\"ok\":true}"));
    } else {
        panic!("Expected Str");
    }
}

// ══════════════════════════════════════════════════════════════════
// HTTP module: format_response (bad 2nd arg)
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_format_response_bad_second_arg() {
    let args = vec![
        Value::Int(200),
        Value::Int(42), // wrong type
        Value::Str("body".into()),
    ];
    let result = call_stdlib("http", "format_response", &args, dummy());
    assert!(result.is_err(), "Should error on Int as 2nd arg");
}

// ══════════════════════════════════════════════════════════════════
// HTTP module: status_text
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_status_text_200() {
    let result = call_stdlib("http", "status_text", &[Value::Int(200)], dummy()).unwrap();
    assert_str(&result, "OK");
}

#[test]
fn test_http_status_text_404() {
    let result = call_stdlib("http", "status_text", &[Value::Int(404)], dummy()).unwrap();
    assert_str(&result, "Not Found");
}

#[test]
fn test_http_status_text_500() {
    let result = call_stdlib("http", "status_text", &[Value::Int(500)], dummy()).unwrap();
    assert_str(&result, "Internal Server Error");
}

#[test]
fn test_http_status_text_unknown_code() {
    let result = call_stdlib("http", "status_text", &[Value::Int(999)], dummy()).unwrap();
    assert_str(&result, "Unknown");
}

#[test]
fn test_http_status_text_405() {
    let result = call_stdlib("http", "status_text", &[Value::Int(405)], dummy()).unwrap();
    assert_str(&result, "Method Not Allowed");
}

// ══════════════════════════════════════════════════════════════════
// HTTP module: unknown function
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_unknown_function() {
    let result = call_stdlib("http", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// IO module: mime_type
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_mime_type_html() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("page.html".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "text/html");
}

#[test]
fn test_io_mime_type_htm() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("page.htm".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "text/html");
}

#[test]
fn test_io_mime_type_css() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("style.css".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "text/css");
}

#[test]
fn test_io_mime_type_js() {
    let result = call_stdlib("fax", "mime_type", &[Value::Str("app.js".into())], dummy()).unwrap();
    assert_str(&result, "application/javascript");
}

#[test]
fn test_io_mime_type_json() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("data.json".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "application/json");
}

#[test]
fn test_io_mime_type_png() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("image.png".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "image/png");
}

#[test]
fn test_io_mime_type_unknown_ext() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("file.xyz".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "application/octet-stream");
}

#[test]
fn test_io_mime_type_svg() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("logo.svg".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "image/svg+xml");
}

#[test]
fn test_io_mime_type_txt() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("readme.txt".into())],
        dummy(),
    )
    .unwrap();
    assert_str(&result, "text/plain");
}

// ══════════════════════════════════════════════════════════════════
// IO module: file_size
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_file_size() {
    let path = "/tmp/hr_lang_stdlib_test_file_size.txt";
    let content = "hello, world!";
    std::fs::write(path, content).expect("write temp file");
    let result = call_stdlib("fax", "file_size", &[Value::Str(path.into())], dummy()).unwrap();
    assert_int(&result, content.len() as i64);
    std::fs::remove_file(path).expect("cleanup temp file");
}

#[test]
fn test_io_file_size_nonexistent() {
    let result = call_stdlib(
        "fax",
        "file_size",
        &[Value::Str("/tmp/hr_lang_nonexistent_file_12345.txt".into())],
        dummy(),
    );
    assert!(result.is_err(), "Should error on nonexistent file");
}

// ══════════════════════════════════════════════════════════════════
// IO module: file_exists
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_file_exists_true() {
    let path = format!("/tmp/hr_lang_stdlib_test_exists_{}.txt", std::process::id());
    std::fs::write(&path, "x").expect("write temp file");
    let result = call_stdlib("fax", "file_exists", &[Value::Str(path.clone())], dummy()).unwrap();
    assert_bool(&result, true);
    std::fs::remove_file(&path).expect("cleanup temp file");
}

#[test]
fn test_io_file_exists_false() {
    let result = call_stdlib(
        "fax",
        "file_exists",
        &[Value::Str("/tmp/hr_lang_does_not_exist_67890.txt".into())],
        dummy(),
    )
    .unwrap();
    assert_bool(&result, false);
}

// ══════════════════════════════════════════════════════════════════
// Log module: basic calls return Void
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_log_info_returns_void() {
    let result = call_stdlib("log", "info", &[Value::Str("test message".into())], dummy()).unwrap();
    assert_void(&result);
}

#[test]
fn test_log_warn_returns_void() {
    let result = call_stdlib("log", "warn", &[Value::Str("warning".into())], dummy()).unwrap();
    assert_void(&result);
}

#[test]
fn test_log_error_returns_void() {
    let result = call_stdlib("log", "error", &[Value::Str("error!".into())], dummy()).unwrap();
    assert_void(&result);
}

#[test]
fn test_log_debug_returns_void() {
    let result = call_stdlib("log", "debug", &[Value::Str("debug msg".into())], dummy()).unwrap();
    assert_void(&result);
}

#[test]
fn test_log_set_level_valid() {
    let result = call_stdlib("log", "set_level", &[Value::Str("debug".into())], dummy()).unwrap();
    assert_void(&result);
    // Reset to default.
    call_stdlib("log", "set_level", &[Value::Str("info".into())], dummy()).unwrap();
}

#[test]
fn test_log_set_level_invalid() {
    let result = call_stdlib("log", "set_level", &[Value::Str("verbose".into())], dummy());
    assert!(result.is_err(), "Should reject unknown log level");
}

#[test]
fn test_log_unknown_function() {
    let result = call_stdlib("log", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Net module: open_up with ephemeral port
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_net_open_up_ephemeral() {
    let result = call_stdlib(
        "net",
        "open_up",
        &[Value::Str("127.0.0.1:0".into())],
        dummy(),
    )
    .unwrap();
    match result {
        Value::Result(Ok(handle)) => {
            assert!(
                matches!(*handle, Value::NativeHandle(_)),
                "Expected NativeHandle"
            );
            if let Value::NativeHandle(id) = *handle {
                call_stdlib("net", "ghost", &[Value::NativeHandle(id)], dummy()).unwrap();
            }
        }
        other => panic!("Expected nice(handle), got {other:?}"),
    }
}

#[test]
fn test_net_open_up_bad_address() {
    let result = call_stdlib(
        "net",
        "open_up",
        &[Value::Str("not-a-valid-address:99999".into())],
        dummy(),
    )
    .unwrap();
    let Value::Result(Err(err_val)) = result else {
        panic!("Expected dang, got {result:?}");
    };
    assert!(!format!("{err_val:?}").is_empty());
}

// ══════════════════════════════════════════════════════════════════
// Net module: full TCP lifecycle
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_net_tcp_lifecycle() {
    // 1. Bind listener on ephemeral port.
    let listener_result = call_stdlib(
        "net",
        "open_up",
        &[Value::Str("127.0.0.1:0".into())],
        dummy(),
    )
    .unwrap();
    let listener_id = match listener_result {
        Value::Result(Ok(h)) => match *h {
            Value::NativeHandle(id) => id,
            _ => panic!("Expected NativeHandle"),
        },
        other => panic!("Expected nice, got {other:?}"),
    };

    // Get the actual bound port.
    let listener_obj =
        hr_lang::stdlib::handles::get(listener_id).expect("listener not in registry");
    let local_addr = match listener_obj.as_ref() {
        hr_lang::stdlib::handles::NativeObject::TcpListener(l) => {
            l.local_addr().expect("local_addr failed")
        }
        _ => panic!("Expected TcpListener"),
    };
    let port = local_addr.port();

    // 2. Connect a client in a background thread.
    let client_handle = std::thread::spawn(move || {
        let mut stream =
            std::net::TcpStream::connect(format!("127.0.0.1:{port}")).expect("client connect");
        stream
            .write_all(b"hello from client")
            .expect("client write");
        stream.flush().expect("client flush");
        use std::io::Read;
        let mut buf = [0u8; 256];
        let n = stream.read(&mut buf).expect("client read failed");
        String::from_utf8_lossy(&buf[..n]).to_string()
    });

    // 3. Accept the connection.
    let accept_result = call_stdlib(
        "net",
        "let_in",
        &[Value::NativeHandle(listener_id)],
        dummy(),
    )
    .unwrap();
    let stream_id = match accept_result {
        Value::Result(Ok(tuple)) => match *tuple {
            Value::Tuple(ref elems) => match elems[0] {
                Value::NativeHandle(id) => id,
                _ => panic!("Expected NativeHandle in tuple"),
            },
            _ => panic!("Expected Tuple"),
        },
        other => panic!("Expected nice, got {other:?}"),
    };

    // 4. Read from client.
    let read_result =
        call_stdlib("net", "binge", &[Value::NativeHandle(stream_id)], dummy()).unwrap();
    match read_result {
        Value::Result(Ok(data)) => {
            if let Value::Str(s) = *data {
                assert_eq!(s, "hello from client");
            } else {
                panic!("Expected Str in read result");
            }
        }
        other => panic!("Expected nice, got {other:?}"),
    }

    // 5. Write response.
    let write_result = call_stdlib(
        "net",
        "rant",
        &[Value::NativeHandle(stream_id), Value::Str("pong".into())],
        dummy(),
    )
    .unwrap();
    assert!(matches!(write_result, Value::Result(Ok(_))));

    // 6. Ghost both.
    call_stdlib("net", "ghost", &[Value::NativeHandle(stream_id)], dummy()).unwrap();
    call_stdlib("net", "ghost", &[Value::NativeHandle(listener_id)], dummy()).unwrap();

    // 7. Verify client received the response.
    let client_response = client_handle.join().expect("client thread panicked");
    assert_eq!(client_response, "pong");
}

// ══════════════════════════════════════════════════════════════════
// Net module: ghost unknown handle
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_net_ghost_unknown_handle() {
    let result = call_stdlib("net", "ghost", &[Value::NativeHandle(999_999)], dummy()).unwrap();
    assert_void(&result);
}

// ══════════════════════════════════════════════════════════════════
// Thread module: sleep
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_thread_sleep_returns_void() {
    let start = std::time::Instant::now();
    let result = call_stdlib("thread", "sleep", &[Value::Int(10)], dummy()).unwrap();
    let elapsed = start.elapsed();
    assert_void(&result);
    assert!(elapsed.as_millis() >= 9, "Sleep should wait at least ~10ms");
}

#[test]
fn test_thread_sleep_bad_arg() {
    let result = call_stdlib(
        "thread",
        "sleep",
        &[Value::Str("not a number".into())],
        dummy(),
    );
    assert!(result.is_err(), "Should reject non-int arg");
}

#[test]
fn test_thread_unknown_function() {
    let result = call_stdlib("thread", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Unknown module
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_unknown_module() {
    let result = call_stdlib("foobar", "anything", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Integration: http::format_response via HR-Lang source
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_http_format_response_string() {
    let src = r#"
        jk resp ~> http's format_response 200 / {{text/plain}} / {{hi}} // >_<
        ngl str's contains resp / {{Content-Type: text/plain}} // >_<
        ngl str's contains resp / {{Content-Length: 2}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love"]);
}

#[test]
fn test_integration_http_status_text() {
    let src = r#"
        ngl http's status_text 200 // >_<
        ngl http's status_text 404 // >_<
        ngl http's status_text 500 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["OK", "Not Found", "Internal Server Error"]);
}

#[test]
fn test_integration_io_mime_type() {
    let src = r#"
        ngl fax' mime_type {{test.html}} // >_<
        ngl fax' mime_type {{test.css}} // >_<
        ngl fax' mime_type {{test.json}} // >_<
        ngl fax' mime_type {{test.unknown}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(
        out,
        vec![
            "text/html",
            "text/css",
            "application/json",
            "application/octet-stream"
        ]
    );
}

#[test]
fn test_integration_http_parse_request() {
    // Build the raw request in Rust so we get proper \r\n,
    // then test the parsed output via the direct API.
    let raw = Value::Str("GET /test HTTP/1.1\r\n\r\n".into());
    let result = call_stdlib("http", "parse_request", &[raw], dummy()).unwrap();
    if let Value::HashMap(map) = result {
        let map = map.lock().unwrap();
        assert_str(map.get("method").unwrap(), "GET");
        assert_str(map.get("path").unwrap(), "/test");
    } else {
        panic!("Expected HashMap");
    }
}
