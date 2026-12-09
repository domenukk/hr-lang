#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::super::*;

    #[test]
    fn test_method_serialization_covers_all_variants() {
        assert_eq!(Method::Get.as_str(), "GET");
        assert_eq!(Method::Head.as_str(), "HEAD");
        assert_eq!(Method::Post.as_str(), "POST");
        assert_eq!(Method::Put.as_str(), "PUT");
        assert_eq!(Method::Delete.as_str(), "DELETE");
        assert_eq!(Method::Connect.as_str(), "CONNECT");
        assert_eq!(Method::Options.as_str(), "OPTIONS");
        assert_eq!(Method::Trace.as_str(), "TRACE");
        assert_eq!(Method::Patch.as_str(), "PATCH");
        assert_eq!(Method::Other(String::from("YEET")).as_str(), "YEET");
    }

    #[test]
    fn test_fields_get_set_has_delete() {
        let mut fields = Fields::new();
        assert!(!fields.has("Content-Type"));

        fields.append(String::from("Content-Type"), b"text/html".to_vec());
        assert!(fields.has("content-type")); // case-insensitive
        assert_eq!(fields.get("Content-Type").len(), 1);

        fields.set(
            String::from("Content-Type"),
            vec![b"application/json".to_vec()],
        );
        let vals = fields.get("content-type");
        assert_eq!(vals.len(), 1);
        assert_eq!(vals[0], b"application/json");

        fields.delete("content-type");
        assert!(!fields.has("Content-Type"));
        assert_eq!(fields.get("Content-Type").len(), 0);
    }

    #[test]
    fn test_fields_from_list_and_copy_all() {
        let entries = vec![
            (String::from("X-Custom"), b"val1".to_vec()),
            (String::from("X-Other"), b"val2".to_vec()),
        ];
        let fields = Fields::from_list(entries.clone());
        let copied = fields.copy_all();
        assert_eq!(copied.len(), 2);
        assert_eq!(copied[0].0, "X-Custom");
        assert_eq!(copied[1].0, "X-Other");
    }

    #[test]
    fn test_request_get_construction() {
        let req = Request::get("/hello?who=world");
        assert_eq!(*req.get_method(), Method::Get);
        assert_eq!(req.get_path_with_query(), Some("/hello?who=world"));
        assert!(req.body.is_empty());
    }

    #[test]
    fn test_wasi_p3_http_send_rejects_crlf_and_nul_smuggling() {
        // 1. CRLF in authority
        let mut req_auth = Request::get("/ok");
        req_auth.set_authority(Some(String::from("127.0.0.1:8080\r\nX-Smuggle: 1")));
        assert_eq!(client::send(req_auth).err(), Some(ErrorCode::Inval));

        // 2. CRLF in path
        let mut req_path = Request::get("/ok HTTP/1.1\r\nHost: evil\r\n\r\nGET /admin");
        req_path.set_authority(Some(String::from("127.0.0.1:8080")));
        assert_eq!(client::send(req_path).err(), Some(ErrorCode::Inval));

        // 3. NUL / CRLF in custom method
        let mut req_method = Request::get("/ok");
        req_method.set_authority(Some(String::from("127.0.0.1:8080")));
        req_method.set_method(Method::Other(String::from("GET\r\n")));
        assert_eq!(client::send(req_method).err(), Some(ErrorCode::Inval));

        // 4. CRLF / NUL in header value
        let mut req_hdr = Request::get("/ok");
        req_hdr.set_authority(Some(String::from("127.0.0.1:8080")));
        req_hdr
            .headers
            .append(String::from("X-Test"), b"val\r\nInjected: yes".to_vec());
        assert_eq!(client::send(req_hdr).err(), Some(ErrorCode::Inval));
    }

    #[test]
    fn test_response_ok_has_content_length() {
        let resp = Response::ok(b"bestie".to_vec());
        assert_eq!(resp.get_status_code(), 200);
        assert!(resp.headers.has("content-length"));
        let cl = resp.headers.get("content-length");
        assert_eq!(cl[0], b"6");
    }

    #[test]
    fn test_response_not_found_and_internal_error() {
        let r404 = Response::not_found();
        assert_eq!(r404.get_status_code(), 404);
        assert_eq!(r404.consume_body(), b"Not Found");

        let r500 = Response::internal_error();
        assert_eq!(r500.get_status_code(), 500);
        assert_eq!(r500.consume_body(), b"Internal Server Error");
    }

    #[test]
    fn test_fields_clone_is_independent() {
        let mut original = Fields::new();
        original.append(String::from("X-Test"), b"original".to_vec());
        let mut cloned = original.clone_fields();
        cloned.append(String::from("X-Extra"), b"cloned-only".to_vec());
        // Original should not have the extra header
        assert!(!original.has("X-Extra"));
        assert!(cloned.has("X-Extra"));
    }

    #[test]
    fn test_fields_get_and_delete_returns_values_and_removes() {
        let mut fields = Fields::new();
        fields.append(String::from("X-Token"), b"abc".to_vec());
        fields.append(String::from("X-Token"), b"def".to_vec());
        fields.append(String::from("X-Other"), b"keep".to_vec());

        let removed = fields.get_and_delete("X-Token");
        assert_eq!(removed.len(), 2);
        assert_eq!(removed[0], b"abc");
        assert_eq!(removed[1], b"def");
        assert!(!fields.has("X-Token"));
        // X-Other should still be present
        assert!(fields.has("X-Other"));
    }

    #[test]
    fn test_fields_get_and_delete_empty_returns_empty() {
        let mut fields = Fields::new();
        let removed = fields.get_and_delete("nonexistent");
        assert!(removed.is_empty());
    }

    #[test]
    fn test_request_set_method() {
        let mut req = Request::get("/");
        assert_eq!(*req.get_method(), Method::Get);
        req.set_method(Method::Post);
        assert_eq!(*req.get_method(), Method::Post);
    }

    #[test]
    fn test_request_set_path_with_query() {
        let mut req = Request::get("/old");
        req.set_path_with_query(Some(String::from("/new?q=1")));
        assert_eq!(req.get_path_with_query(), Some("/new?q=1"));
        req.set_path_with_query(None);
        assert_eq!(req.get_path_with_query(), None);
    }

    #[test]
    fn test_request_scheme_get_and_set() {
        let mut req = Request::get("/");
        assert_eq!(req.get_scheme(), Some(&Scheme::Http));
        req.set_scheme(Some(Scheme::Https));
        assert_eq!(req.get_scheme(), Some(&Scheme::Https));
        req.set_scheme(None);
        assert!(req.get_scheme().is_none());
    }

    #[test]
    fn test_request_authority_get_and_set() {
        let mut req = Request::get("/");
        assert!(req.get_authority().is_none());
        req.set_authority(Some(String::from("example.com:443")));
        assert_eq!(req.get_authority(), Some("example.com:443"));
        req.set_authority(None);
        assert!(req.get_authority().is_none());
    }

    #[test]
    fn test_response_set_status_code() {
        let mut resp = Response::ok(Vec::new());
        assert_eq!(resp.get_status_code(), 200);
        resp.set_status_code(301);
        assert_eq!(resp.get_status_code(), 301);
    }

    #[test]
    fn test_request_options_defaults_are_none() {
        let opts = RequestOptions::new();
        assert!(opts.get_connect_timeout().is_none());
        assert!(opts.get_first_byte_timeout().is_none());
        assert!(opts.get_between_bytes_timeout().is_none());
    }

    #[test]
    fn test_request_options_set_and_get_timeouts() {
        let connect_ns: Duration = 5_000_000_000; // 5 seconds
        let first_byte_ns: Duration = 10_000_000_000; // 10 seconds
        let between_ns: Duration = 1_000_000_000; // 1 second

        let mut opts = RequestOptions::new();
        opts.set_connect_timeout(Some(connect_ns));
        opts.set_first_byte_timeout(Some(first_byte_ns));
        opts.set_between_bytes_timeout(Some(between_ns));

        assert_eq!(opts.get_connect_timeout(), Some(connect_ns));
        assert_eq!(opts.get_first_byte_timeout(), Some(first_byte_ns));
        assert_eq!(opts.get_between_bytes_timeout(), Some(between_ns));
    }

    #[test]
    fn test_request_options_clone_is_independent() {
        let mut opts = RequestOptions::new();
        let timeout_ns: Duration = 3_000_000_000;
        opts.set_connect_timeout(Some(timeout_ns));

        let mut cloned = opts.clone_options();
        cloned.set_connect_timeout(None);

        // Original should retain its value
        assert_eq!(opts.get_connect_timeout(), Some(timeout_ns));
        assert!(cloned.get_connect_timeout().is_none());
    }

    #[test]
    fn test_http_error_code_dns_variants() {
        let err = HttpErrorCode::DnsTimeout;
        let debug_str = alloc::format!("{:?}", err);
        assert!(debug_str.contains("DnsTimeout"));

        let dns_err = HttpErrorCode::DnsError {
            rcode: Some(String::from("NXDOMAIN")),
            info_code: Some(3),
        };
        let debug_str = alloc::format!("{:?}", dns_err);
        assert!(debug_str.contains("NXDOMAIN"));
        assert!(debug_str.contains("3"));
    }

    #[test]
    fn test_http_error_code_connection_variants() {
        let variants: Vec<HttpErrorCode> = alloc::vec![
            HttpErrorCode::ConnectionRefused,
            HttpErrorCode::ConnectionTerminated,
            HttpErrorCode::ConnectionTimeout,
            HttpErrorCode::ConnectionReadTimeout,
            HttpErrorCode::ConnectionWriteTimeout,
            HttpErrorCode::ConnectionLimitReached,
        ];
        for variant in &variants {
            // Each variant should produce a non-empty debug string
            let debug_str = alloc::format!("{:?}", variant);
            assert!(!debug_str.is_empty());
        }
    }

    #[test]
    fn test_http_error_code_tls_variants() {
        let tls_alert = HttpErrorCode::TlsAlertReceived {
            alert_id: Some(42),
            alert_message: Some(String::from("bad cert")),
        };
        let debug_str = alloc::format!("{:?}", tls_alert);
        assert!(debug_str.contains("42"));
        assert!(debug_str.contains("bad cert"));
    }

    #[test]
    fn test_http_error_code_request_response_variants() {
        let body_size = HttpErrorCode::HttpRequestBodySize { size: Some(1024) };
        let debug_str = alloc::format!("{:?}", body_size);
        assert!(debug_str.contains("1024"));

        let header_size = HttpErrorCode::HttpResponseHeaderSize {
            field_name: Some(String::from("X-Large")),
            field_size: Some(8192),
        };
        let debug_str = alloc::format!("{:?}", header_size);
        assert!(debug_str.contains("X-Large"));
        assert!(debug_str.contains("8192"));
    }

    #[test]
    fn test_http_error_code_internal_error_with_message() {
        let err = HttpErrorCode::InternalError {
            message: Some(String::from("something broke fr")),
        };
        let debug_str = alloc::format!("{:?}", err);
        assert!(debug_str.contains("something broke fr"));
    }

    #[test]
    fn test_http_error_code_log_debug() {
        // Verify log_debug doesn't panic (platform::debug is a no-op in tests)
        let err = HttpErrorCode::HttpResponseTimeout;
        err.log_debug();

        let err_internal = HttpErrorCode::InternalError { message: None };
        err_internal.log_debug();
    }

    #[test]
    fn test_method_other_preserves_custom_string() {
        let method = Method::Other(String::from("PURGE"));
        assert_eq!(method.as_str(), "PURGE");
        // Verify equality
        let same = Method::Other(String::from("PURGE"));
        assert_eq!(method, same);
        // Different Other values should not be equal
        let diff = Method::Other(String::from("LOCK"));
        assert_ne!(method, diff);
    }

    #[test]
    fn test_method_other_empty_string() {
        let method = Method::Other(String::from(""));
        assert_eq!(method.as_str(), "");
    }

    #[test]
    fn test_scheme_http_vs_https_vs_other() {
        let http = Scheme::Http;
        let https = Scheme::Https;
        let other = Scheme::Other(String::from("ftp"));
        assert_eq!(http, Scheme::Http);
        assert_eq!(https, Scheme::Https);
        assert_ne!(http, https);
        assert_ne!(http, other);
        // Two Other variants with same string should be equal
        let other2 = Scheme::Other(String::from("ftp"));
        assert_eq!(other, other2);
    }

    #[test]
    fn test_scheme_other_custom_protocol() {
        let ws = Scheme::Other(String::from("ws"));
        let wss = Scheme::Other(String::from("wss"));
        assert_ne!(ws, wss);
    }

    #[test]
    fn test_status_code_ranges() {
        // Informational (1xx)
        let resp_100 = Response::new(100, Vec::new());
        assert_eq!(resp_100.get_status_code(), 100);

        // Success (2xx)
        let resp_201 = Response::new(201, b"Created".to_vec());
        assert_eq!(resp_201.get_status_code(), 201);

        // Redirect (3xx)
        let resp_302 = Response::new(302, Vec::new());
        assert_eq!(resp_302.get_status_code(), 302);

        // Client error (4xx)
        let resp_403 = Response::new(403, b"Forbidden".to_vec());
        assert_eq!(resp_403.get_status_code(), 403);

        // Server error (5xx)
        let resp_503 = Response::new(503, b"Service Unavailable".to_vec());
        assert_eq!(resp_503.get_status_code(), 503);
    }

    #[test]
    fn test_fields_new_is_empty() {
        let fields = Fields::new();
        assert!(!fields.has("anything"));
        assert!(fields.get("anything").is_empty());
        assert!(fields.copy_all().is_empty());
    }

    #[test]
    fn test_response_new_sets_content_length_header() {
        let body = b"hello world".to_vec();
        let resp = Response::new(200, body);
        let cl_vals = resp.headers.get("content-length");
        assert_eq!(cl_vals.len(), 1);
        assert_eq!(cl_vals[0], b"11"); // "hello world" = 11 bytes
    }

    #[test]
    fn test_response_new_empty_body_content_length_zero() {
        let resp = Response::new(204, Vec::new());
        let cl_vals = resp.headers.get("content-length");
        assert_eq!(cl_vals.len(), 1);
        assert_eq!(cl_vals[0], b"0");
    }

    #[test]
    fn test_request_consume_body() {
        let req = Request {
            method: Method::Post,
            path_with_query: Some(String::from("/upload")),
            scheme: Some(Scheme::Http),
            authority: None,
            headers: Fields::new(),
            body: b"payload data".to_vec(),
        };
        let body = req.consume_body();
        assert_eq!(body, b"payload data");
    }

    #[test]
    fn test_request_options_clear_timeouts() {
        let mut opts = RequestOptions::new();
        opts.set_connect_timeout(Some(1000));
        opts.set_first_byte_timeout(Some(2000));
        opts.set_between_bytes_timeout(Some(3000));

        // Clear all timeouts
        opts.set_connect_timeout(None);
        opts.set_first_byte_timeout(None);
        opts.set_between_bytes_timeout(None);

        assert!(opts.get_connect_timeout().is_none());
        assert!(opts.get_first_byte_timeout().is_none());
        assert!(opts.get_between_bytes_timeout().is_none());
    }

    #[test]
    fn test_fields_append_multiple_same_name() {
        let mut fields = Fields::new();
        fields.append(String::from("Set-Cookie"), b"a=1".to_vec());
        fields.append(String::from("Set-Cookie"), b"b=2".to_vec());
        fields.append(String::from("Set-Cookie"), b"c=3".to_vec());
        let vals = fields.get("set-cookie");
        assert_eq!(vals.len(), 3);
        assert_eq!(vals[0], b"a=1");
        assert_eq!(vals[1], b"b=2");
        assert_eq!(vals[2], b"c=3");
    }

    #[test]
    fn test_fields_set_replaces_all_values() {
        let mut fields = Fields::new();
        fields.append(String::from("X-Foo"), b"old1".to_vec());
        fields.append(String::from("X-Foo"), b"old2".to_vec());
        fields.set(String::from("X-Foo"), vec![b"new".to_vec()]);
        let vals = fields.get("x-foo");
        assert_eq!(vals.len(), 1);
        assert_eq!(vals[0], b"new");
    }

    #[test]
    fn test_response_consume_body_returns_body() {
        let resp = Response::ok(b"response body".to_vec());
        let body = resp.consume_body();
        assert_eq!(body, b"response body");
    }

    #[test]
    fn test_http_error_code_remaining_variants() {
        // Test variants not covered by existing tests
        let variants: Vec<HttpErrorCode> = alloc::vec![
            HttpErrorCode::DestinationNotFound,
            HttpErrorCode::DestinationUnavailable,
            HttpErrorCode::DestinationIpProhibited,
            HttpErrorCode::DestinationIpUnroutable,
            HttpErrorCode::HttpRequestDenied,
            HttpErrorCode::HttpRequestLengthRequired,
            HttpErrorCode::HttpRequestMethodInvalid,
            HttpErrorCode::HttpRequestUriInvalid,
            HttpErrorCode::HttpRequestUriTooLong,
            HttpErrorCode::HttpResponseIncomplete,
            HttpErrorCode::HttpUpgradeFailed,
            HttpErrorCode::HttpProtocolError,
            HttpErrorCode::LoopDetected,
            HttpErrorCode::ConfigurationError,
        ];
        for variant in &variants {
            let debug_str = alloc::format!("{:?}", variant);
            assert!(!debug_str.is_empty());
        }
    }

    #[test]
    fn test_fields_full_lifecycle() {
        let mut fields = Fields::new();

        // Append multiple values
        fields.append(String::from("Accept"), b"text/html".to_vec());
        fields.append(String::from("Accept"), b"application/json".to_vec());
        assert_eq!(fields.get("accept").len(), 2);

        // Set replaces all values
        fields.set(String::from("Accept"), vec![b"*/*".to_vec()]);
        assert_eq!(fields.get("accept").len(), 1);
        assert_eq!(fields.get("accept")[0], b"*/*");

        // Clone and verify independence
        let cloned = fields.clone_fields();
        assert_eq!(cloned.get("accept").len(), 1);

        // get_and_delete
        let removed = fields.get_and_delete("accept");
        assert_eq!(removed.len(), 1);
        assert!(!fields.has("accept"));
        // Clone should be unaffected
        assert!(cloned.has("accept"));
    }

    // ── POST request with body ──────────────────────────────────────────

    #[test]
    fn test_request_post_with_body_construction() {
        let body = b"{ \"key\": \"value\" }".to_vec();
        let mut req = Request::get("/api/data");
        req.set_method(Method::Post);
        req.body = body.clone();
        assert_eq!(*req.get_method(), Method::Post);
        assert_eq!(req.body, body);
        let consumed = req.consume_body();
        assert_eq!(consumed, b"{ \"key\": \"value\" }");
    }

    #[test]
    fn test_request_put_with_large_body() {
        let body = alloc::vec![0x42; 1024];
        let req = Request {
            method: Method::Put,
            path_with_query: Some(String::from("/upload")),
            scheme: Some(Scheme::Https),
            authority: Some(String::from("api.example.com:443")),
            headers: Fields::new(),
            body: body.clone(),
        };
        assert_eq!(*req.get_method(), Method::Put);
        assert_eq!(req.body.len(), 1024);
        assert_eq!(req.get_authority(), Some("api.example.com:443"));
    }

    // ── Response with chunked transfer-encoding header ──────────────────

    #[test]
    fn test_response_with_transfer_encoding_header() {
        let mut resp = Response::new(200, b"chunked data".to_vec());
        resp.headers
            .append(String::from("Transfer-Encoding"), b"chunked".to_vec());
        assert!(resp.headers.has("transfer-encoding"));
        let te = resp.headers.get("transfer-encoding");
        assert_eq!(te.len(), 1);
        assert_eq!(te[0], b"chunked");
    }

    #[test]
    fn test_response_multiple_transfer_encoding_values() {
        let mut resp = Response::new(200, Vec::new());
        resp.headers
            .append(String::from("Transfer-Encoding"), b"chunked".to_vec());
        resp.headers
            .append(String::from("Transfer-Encoding"), b"gzip".to_vec());
        let te = resp.headers.get("transfer-encoding");
        assert_eq!(te.len(), 2);
        assert_eq!(te[0], b"chunked");
        assert_eq!(te[1], b"gzip");
    }

    // ── Fields ordering and duplicates ──────────────────────────────────

    #[test]
    fn test_fields_ordering_preserved_on_append() {
        let mut fields = Fields::new();
        fields.append(String::from("X-First"), b"1".to_vec());
        fields.append(String::from("X-Second"), b"2".to_vec());
        fields.append(String::from("X-Third"), b"3".to_vec());
        let all = fields.copy_all();
        assert_eq!(all[0].0, "X-First");
        assert_eq!(all[1].0, "X-Second");
        assert_eq!(all[2].0, "X-Third");
    }

    #[test]
    fn test_fields_duplicate_names_all_retrievable() {
        let mut fields = Fields::new();
        fields.append(String::from("Cookie"), b"a=1".to_vec());
        fields.append(String::from("Cookie"), b"b=2".to_vec());
        fields.append(String::from("Cookie"), b"c=3".to_vec());
        fields.append(String::from("Cookie"), b"d=4".to_vec());
        let cookies = fields.get("cookie");
        assert_eq!(cookies.len(), 4);
        assert_eq!(cookies[0], b"a=1");
        assert_eq!(cookies[3], b"d=4");
    }

    #[test]
    fn test_fields_set_with_multiple_values_for_same_name() {
        let mut fields = Fields::new();
        fields.set(
            String::from("Via"),
            vec![b"1.0 proxy1".to_vec(), b"1.1 proxy2".to_vec()],
        );
        let via = fields.get("via");
        assert_eq!(via.len(), 2);
        assert_eq!(via[0], b"1.0 proxy1");
        assert_eq!(via[1], b"1.1 proxy2");
    }

    #[test]
    fn test_fields_from_list_preserves_duplicates() {
        let entries = vec![
            (String::from("X-Dup"), b"val1".to_vec()),
            (String::from("X-Dup"), b"val2".to_vec()),
            (String::from("X-Other"), b"val3".to_vec()),
        ];
        let fields = Fields::from_list(entries);
        assert_eq!(fields.get("x-dup").len(), 2);
        assert_eq!(fields.get("x-other").len(), 1);
    }

    // ── Request with custom headers ─────────────────────────────────────

    #[test]
    fn test_request_with_custom_headers() {
        let mut headers = Fields::new();
        headers.append(String::from("Authorization"), b"Bearer token123".to_vec());
        headers.append(String::from("X-Request-Id"), b"req-abc-def".to_vec());
        headers.append(String::from("Accept"), b"application/json".to_vec());

        let req = Request {
            method: Method::Get,
            path_with_query: Some(String::from("/api/users")),
            scheme: Some(Scheme::Https),
            authority: Some(String::from("api.example.com")),
            headers,
            body: Vec::new(),
        };

        assert!(req.headers.has("authorization"));
        assert!(req.headers.has("x-request-id"));
        assert!(req.headers.has("accept"));
        let auth = req.headers.get("authorization");
        assert_eq!(auth[0], b"Bearer token123");
    }

    #[test]
    fn test_request_with_binary_header_value() {
        let mut headers = Fields::new();
        headers.append(String::from("X-Binary"), vec![0x00, 0xFF, 0xAB]);
        let req = Request {
            method: Method::Get,
            path_with_query: Some(String::from("/")),
            scheme: None,
            authority: None,
            headers,
            body: Vec::new(),
        };
        let vals = req.headers.get("x-binary");
        assert_eq!(vals[0], vec![0x00, 0xFF, 0xAB]);
    }

    // ── StatusCode boundary values ──────────────────────────────────────

    #[test]
    fn test_status_code_100_continue() {
        let resp = Response::new(100, Vec::new());
        assert_eq!(resp.get_status_code(), 100);
    }

    #[test]
    fn test_status_code_200_ok() {
        let resp = Response::new(200, b"OK".to_vec());
        assert_eq!(resp.get_status_code(), 200);
        assert_eq!(resp.body, b"OK");
    }

    #[test]
    fn test_status_code_301_redirect() {
        let resp = Response::new(301, Vec::new());
        assert_eq!(resp.get_status_code(), 301);
    }

    #[test]
    fn test_status_code_404_not_found() {
        let resp = Response::new(404, b"Not Found".to_vec());
        assert_eq!(resp.get_status_code(), 404);
    }

    #[test]
    fn test_status_code_500_internal_error() {
        let resp = Response::new(500, Vec::new());
        assert_eq!(resp.get_status_code(), 500);
    }

    #[test]
    fn test_status_code_599_max_server_error() {
        let resp = Response::new(599, b"custom error".to_vec());
        assert_eq!(resp.get_status_code(), 599);
    }

    #[test]
    fn test_status_code_set_boundary_transitions() {
        let mut resp = Response::new(200, Vec::new());
        resp.set_status_code(100);
        assert_eq!(resp.get_status_code(), 100);
        resp.set_status_code(599);
        assert_eq!(resp.get_status_code(), 599);
        resp.set_status_code(0);
        assert_eq!(resp.get_status_code(), 0);
    }

    // ── IncomingResponse with body data ─────────────────────────────────

    #[test]
    fn test_response_with_json_body() {
        let json = b"{\"status\":\"ok\",\"count\":42}";
        let resp = Response::ok(json.to_vec());
        assert_eq!(resp.get_status_code(), 200);
        let body = resp.consume_body();
        assert_eq!(body, json);
    }

    #[test]
    fn test_response_with_html_body_and_headers() {
        let html = b"<html><body>Hello</body></html>";
        let mut resp = Response::ok(html.to_vec());
        resp.headers.append(
            String::from("Content-Type"),
            b"text/html; charset=utf-8".to_vec(),
        );
        let ct = resp.headers.get("content-type");
        assert_eq!(ct.len(), 1);
        assert_eq!(ct[0], b"text/html; charset=utf-8");
        assert_eq!(resp.body, html);
    }

    #[test]
    fn test_response_empty_body_ok() {
        let resp = Response::ok(Vec::new());
        assert_eq!(resp.get_status_code(), 200);
        assert!(resp.body.is_empty());
        let cl = resp.headers.get("content-length");
        assert_eq!(cl[0], b"0");
    }

    #[test]
    fn test_response_large_body() {
        let large = alloc::vec![0xAA; 65536];
        let resp = Response::ok(large.clone());
        let cl = resp.headers.get("content-length");
        assert_eq!(cl[0], b"65536");
        assert_eq!(resp.consume_body().len(), 65536);
    }

    #[test]
    fn test_response_get_headers_returns_ref() {
        let resp = Response::ok(b"data".to_vec());
        let hdrs = resp.get_headers();
        assert!(hdrs.has("content-length"));
    }

    #[test]
    fn test_wasi_p3_http_send_rejects_https_cleartext_downgrade_and_metadata_ip() {
        let mut https_req = Request::get("/secret");
        https_req.set_scheme(Some(Scheme::Https));
        https_req.set_authority(Some(String::from("example.com")));
        assert_eq!(client::send(https_req).err(), Some(ErrorCode::NotSup));

        let mut custom_scheme = Request::get("/file");
        custom_scheme.set_scheme(Some(Scheme::Other(String::from("ftp"))));
        custom_scheme.set_authority(Some(String::from("example.com")));
        assert_eq!(client::send(custom_scheme).err(), Some(ErrorCode::NotSup));

        let mut zero_port = Request::get("/ok");
        zero_port.set_authority(Some(String::from("127.0.0.1:0")));
        assert_eq!(client::send(zero_port).err(), Some(ErrorCode::Inval));

        let mut metadata_req = Request::get("/latest/meta-data/");
        metadata_req.set_authority(Some(String::from("169.254.169.254:80")));
        assert_eq!(client::send(metadata_req).err(), Some(ErrorCode::Perm));
    }
}
