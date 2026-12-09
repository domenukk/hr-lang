//! Web server module tests for HR-Nginx.
//!
//! Each test writes a small HR-Lang snippet that exercises web-server-related
//! logic (http parsing, routing, mime, config, response, rate limiting),
//! runs it through the full interpreter pipeline, and asserts on output.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env},
    lexer::tokenize,
    parser::parse,
};

/// Run HR-Lang source, return captured output lines.
fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

// ══════════════════════════════════════════════════════════════════
// HTTP Parser: request-line parsing
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_parse_method_from_request_line() {
    let src = r#"
        jk line ~> {{GET /index.html HTTP/1.1}} >_<
        jk parts ~> str's split line / {{ }} // >_<
        ngl parts@0 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["GET"]);
}

#[test]
fn test_http_parse_path_from_request_line() {
    let src = r#"
        jk line ~> {{POST /api/data HTTP/1.1}} >_<
        jk parts ~> str's split line / {{ }} // >_<
        ngl parts@1 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["/api/data"]);
}

#[test]
fn test_http_parse_version_from_request_line() {
    let src = r#"
        jk line ~> {{GET / HTTP/1.1}} >_<
        jk parts ~> str's split line / {{ }} // >_<
        ngl parts@2 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["HTTP/1.1"]);
}

#[test]
fn test_http_parse_method_case_normalize() {
    let src = r#"
        jk line ~> {{get / HTTP/1.1}} >_<
        jk parts ~> str's split line / {{ }} // >_<
        ngl str's to_upper parts@0 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["GET"]);
}

#[test]
fn test_http_parse_all_methods() {
    let src = r#"
        jk methods ~> [{{GET}}, {{POST}}, {{PUT}}, {{DELETE}}, {{HEAD}}, {{OPTIONS}}, {{PATCH}}] >_<
        ngl #methods >_<
        ngl methods@0 >_<
        ngl methods@3 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["7", "GET", "DELETE"]);
}

#[test]
fn test_http_is_valid_method() {
    let src = concat!(
        r#"
        cook is_valid |$_$ m| ~> d-_-b {uwu}
            vibe m "#,
        "=_=",
        r#" {{GET}} {uwu} cooked love >_< {owo}
            vibe m "#,
        "=_=",
        r#" {{POST}} {uwu} cooked love >_< {owo}
            vibe m "#,
        "=_=",
        r#" {{PUT}} {uwu} cooked love >_< {owo}
            vibe m "#,
        "=_=",
        r#" {{DELETE}} {uwu} cooked love >_< {owo}
            vibe m "#,
        "=_=",
        r#" {{HEAD}} {uwu} cooked love >_< {owo}
            cooked nah >_<
        {owo}
        ngl is_valid {{GET}} // >_<
        ngl is_valid {{POST}} // >_<
        ngl is_valid {{INVALID}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "nah"]);
}

#[test]
fn test_http_query_contains_param() {
    let src = r#"
        jk query ~> {{q=hello&page=2&lang=en}} >_<
        ngl str's contains query / {{q=hello}} // >_<
        ngl str's contains query / {{page=2}} // >_<
        ngl str's contains query / {{missing=x}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "nah"]);
}

#[test]
fn test_http_split_query_params() {
    let src = r#"
        jk query ~> {{a=1&b=2&c=3}} >_<
        jk pairs ~> str's split query / {{&}} // >_<
        ngl #pairs >_<
        ngl pairs@0 >_<
        ngl pairs@2 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["3", "a=1", "c=3"]);
}

// ══════════════════════════════════════════════════════════════════
// HTTP Parser: header parsing
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_http_header_key_value_split() {
    let src = r#"
        jk header ~> {{Content-Type: text/html}} >_<
        jk parts ~> str's split header / {{: }} // >_<
        ngl parts@0 >_<
        ngl parts@1 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Content-Type", "text/html"]);
}

#[test]
fn test_http_header_key_lowercase() {
    let src = r#"
        jk key ~> {{Content-Type}} >_<
        ngl str's to_lower key // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["content-type"]);
}

#[test]
fn test_http_headers_in_map() {
    let src = r#"
        jk headers ~> {|
            {{host}}: {{localhost:8080}},
            {{content-type}}: {{text/html}},
            {{accept}}: {{*/*}}
        |} >_<
        jk h ~> headers' get {{host}} // >_<
        vibe_check h {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
        jk ct ~> headers' get {{content-type}} // >_<
        vibe_check ct {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["localhost:8080", "text/html"]);
}

#[test]
fn test_http_header_missing_key() {
    let src = r#"
        jk headers ~> {| {{host}}: {{example.com}} |} >_<
        jk r ~> headers' get {{authorization}} // >_<
        vibe_check r {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{no auth}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["no auth"]);
}

// ══════════════════════════════════════════════════════════════════
// HTTP stdlib
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_stdlib_http_status_text_200() {
    let src = r#"ngl http's status_text 200 // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["OK"]);
}

#[test]
fn test_stdlib_http_status_text_404() {
    let src = r#"ngl http's status_text 404 // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Not Found"]);
}

#[test]
fn test_stdlib_http_status_text_500() {
    let src = r#"ngl http's status_text 500 // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Internal Server Error"]);
}

#[test]
fn test_stdlib_http_status_text_301() {
    let src = r#"ngl http's status_text 301 // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Moved Permanently"]);
}

#[test]
fn test_stdlib_http_status_text_unknown_code() {
    let src = r#"ngl http's status_text 999 // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["Unknown"]);
}

#[test]
fn test_stdlib_http_format_response_basic() {
    let src = r#"
        jk resp ~> http's format_response 200 / {{text/html}} / {{<h1>Hi</h1>}} // >_<
        ngl str's contains resp / {{HTTP/1.1 200 OK}} // >_<
        ngl str's contains resp / {{Content-Type: text/html}} // >_<
        ngl str's contains resp / {{<h1>Hi</h1>}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "love"]);
}

#[test]
fn test_stdlib_http_parse_request_method() {
    let src = r#"
        jk raw ~> {{GET /test HTTP/1.1\r\nHost: example.com\r\n\r\n}} >_<
        jk parsed ~> http's parse_request raw // >_<
        jk m ~> parsed's get {{method}} // >_<
        vibe_check m {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["GET"]);
}

#[test]
fn test_stdlib_http_parse_request_path() {
    let src = r#"
        jk raw ~> {{GET /test HTTP/1.1\r\nHost: example.com\r\n\r\n}} >_<
        jk parsed ~> http's parse_request raw // >_<
        jk p ~> parsed's get {{path}} // >_<
        vibe_check p {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["/test"]);
}

// ══════════════════════════════════════════════════════════════════
// Router: route key & matching
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_router_make_route_key() {
    let src = r#"
        cook make_key |$_$ method, $_$ path| ~> $_$ {uwu}
            cooked method o_o {{:}} o_o path >_<
        {owo}
        ngl make_key {{GET}} / {{/}} // >_<
        ngl make_key {{POST}} / {{/api/data}} // >_<
        ngl make_key {{DELETE}} / {{/cache}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["GET:/", "POST:/api/data", "DELETE:/cache"]);
}

#[test]
fn test_router_exact_match_found() {
    let src = r#"
        jk routes ~> {|
            {{GET:/}}: {{index}},
            {{GET:/health}}: {{health}},
            {{POST:/api}}: {{api_post}}
        |} >_<
        jk key ~> {{GET}} o_o {{:}} o_o {{/}} >_<
        jk r ~> routes' get key // >_<
        vibe_check r {uwu}
            |> bet(h) => ngl h >_< xD
            |> nope => ngl {{not_found}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["index"]);
}

#[test]
fn test_router_exact_match_not_found() {
    let src = r#"
        jk routes ~> {|
            {{GET:/}}: {{index}}
        |} >_<
        jk key ~> {{GET}} o_o {{:}} o_o {{/missing}} >_<
        jk r ~> routes' get key // >_<
        vibe_check r {uwu}
            |> bet(h) => ngl h >_< xD
            |> nope => ngl {{not_found}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["not_found"]);
}

#[test]
fn test_router_method_dispatch() {
    let src = r#"
        jk routes ~> {|
            {{GET:/data}}: {{get_handler}},
            {{POST:/data}}: {{post_handler}}
        |} >_<
        jk r1 ~> routes' get {{GET:/data}} // >_<
        vibe_check r1 {uwu}
            |> bet(h) => ngl h >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
        jk r2 ~> routes' get {{POST:/data}} // >_<
        vibe_check r2 {uwu}
            |> bet(h) => ngl h >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
        jk r3 ~> routes' get {{DELETE:/data}} // >_<
        vibe_check r3 {uwu}
            |> bet(h) => ngl h >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["get_handler", "post_handler", "miss"]);
}

#[test]
fn test_router_normalize_path_double_slash() {
    let src = r#"
        jk path ~> {{//double//slashes//}} >_<
        jk cleaned ~> str's replace path / {{//}} / {{/}} // >_<
        ngl cleaned >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["/double/slashes/"]);
}

#[test]
fn test_router_path_traversal_detection() {
    let src = r#"
        jk p1 ~> {{/../etc/passwd}} >_<
        jk p2 ~> {{/valid/path}} >_<
        jk p3 ~> {{/../../root}} >_<
        ngl str's contains p1 / {{..}} // >_<
        ngl str's contains p2 / {{..}} // >_<
        ngl str's contains p3 / {{..}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah", "love"]);
}

#[test]
fn test_router_is_api_route() {
    let src = concat!(
        r#"
        cook is_api |$_$ path| ~> d-_-b {uwu}
            vibe str's contains path / {{/api}} // {uwu}
                jk parts ~> str's split path / {{/api}} // >_<
                jk pre_str ~> parts@0 >_<
                vibe str's len pre_str // "#,
        "=_=",
        r#" 0 {uwu} cooked love >_< {owo}
            {owo}
            cooked nah >_<
        {owo}
        ngl is_api {{/api/users}} // >_<
        ngl is_api {{/about}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// MIME Types
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_mime_registry_lookup() {
    let src = r#"
        jk registry ~> {|
            {{html}}: {{text/html}},
            {{css}}: {{text/css}},
            {{js}}: {{application/javascript}},
            {{json}}: {{application/json}},
            {{png}}: {{image/png}}
        |} >_<
        jk r ~> registry's get {{html}} // >_<
        vibe_check r {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["text/html"]);
}

#[test]
fn test_mime_registry_css() {
    let src = r#"
        jk registry ~> {| {{css}}: {{text/css}} |} >_<
        jk r ~> registry's get {{css}} // >_<
        vibe_check r {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["text/css"]);
}

#[test]
fn test_mime_registry_unknown_fallback() {
    let src = r#"
        jk registry ~> {| {{html}}: {{text/html}} |} >_<
        jk r ~> registry's get {{xyz}} // >_<
        vibe_check r {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{application/octet-stream}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["application/octet-stream"]);
}

#[test]
fn test_mime_is_text_type() {
    let src = concat!(
        r#"
        cook is_text |$_$ ct| ~> d-_-b {uwu}
            vibe str's contains ct / {{text/}} // {uwu} cooked love >_< {owo}
            vibe ct "#,
        "=_=",
        r#" {{application/json}} {uwu} cooked love >_< {owo}
            vibe ct "#,
        "=_=",
        r#" {{application/javascript}} {uwu} cooked love >_< {owo}
            cooked nah >_<
        {owo}
        ngl is_text {{text/html}} // >_<
        ngl is_text {{text/css}} // >_<
        ngl is_text {{application/json}} // >_<
        ngl is_text {{image/png}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "love", "nah"]);
}

#[test]
fn test_mime_stdlib_pdf() {
    let src = r#"ngl fax' mime_type {{doc.pdf}} // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["application/pdf"]);
}

#[test]
fn test_mime_stdlib_html() {
    let src = r#"ngl fax' mime_type {{page.html}} // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["text/html"]);
}

#[test]
fn test_mime_stdlib_css() {
    let src = r#"ngl fax' mime_type {{style.css}} // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["text/css"]);
}

#[test]
fn test_mime_stdlib_json() {
    let src = r#"ngl fax' mime_type {{data.json}} // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["application/json"]);
}

#[test]
fn test_mime_stdlib_unknown() {
    let src = r#"ngl fax' mime_type {{Makefile}} // >_<"#;
    let out = run_ok(src);
    assert_eq!(out, vec!["application/octet-stream"]);
}

// ══════════════════════════════════════════════════════════════════
// Config parsing
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_config_key_value_split() {
    let src = r#"
        jk line ~> {{port = 9090}} >_<
        jk parts ~> str's split line / {{ = }} // >_<
        ngl parts@0 >_<
        ngl parts@1 >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["port", "9090"]);
}

#[test]
fn test_config_get_with_default() {
    let src = r#"
        jk cfg ~> {| {{host}}: {{localhost}}, {{port}}: {{8080}} |} >_<
        jk h ~> cfg's get {{host}} // >_<
        vibe_check h {uwu}
            |> bet(val) => ngl val >_< xD
            |> nope => ngl {{0.0.0.0}} >_< xD
        {owo}
        jk m ~> cfg's get {{missing}} // >_<
        vibe_check m {uwu}
            |> bet(val) => ngl val >_< xD
            |> nope => ngl {{default_value}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["localhost", "default_value"]);
}

#[test]
fn test_config_empty_line_detection() {
    let src = r#"
        jk line ~> {{   }} >_<
        jk trimmed ~> str's trim line // >_<
        ngl str's len trimmed // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_config_port_validation() {
    let src = r#"
        cook is_valid_port |d-_-b port| ~> d-_-b {uwu}
            vibe port <3 1 {uwu} cooked nah >_< {owo}
            vibe port </3 65535 {uwu} cooked nah >_< {owo}
            cooked love >_<
        {owo}
        ngl is_valid_port 8080 // >_<
        ngl is_valid_port 0 // >_<
        ngl is_valid_port 70000 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah", "nah"]);
}

// ══════════════════════════════════════════════════════════════════
// Response builder
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_response_status_text_200() {
    let src = concat!(
        r#"
        cook status_text |d-_-b code| ~> $_$ {uwu}
            vibe code "#,
        "=_=",
        r#" 200 {uwu} cooked {{OK}} >_< {owo}
            vibe code "#,
        "=_=",
        r#" 404 {uwu} cooked {{Not Found}} >_< {owo}
            vibe code "#,
        "=_=",
        r#" 500 {uwu} cooked {{Internal Server Error}} >_< {owo}
            cooked {{Unknown}} >_<
        {owo}
        ngl status_text 200 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["OK"]);
}

#[test]
fn test_response_status_text_404() {
    let src = concat!(
        r#"
        cook status_text |d-_-b code| ~> $_$ {uwu}
            vibe code "#,
        "=_=",
        r#" 200 {uwu} cooked {{OK}} >_< {owo}
            vibe code "#,
        "=_=",
        r#" 404 {uwu} cooked {{Not Found}} >_< {owo}
            cooked {{Unknown}} >_<
        {owo}
        ngl status_text 404 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["Not Found"]);
}

#[test]
fn test_response_status_text_unknown() {
    let src = concat!(
        r#"
        cook status_text |d-_-b code| ~> $_$ {uwu}
            vibe code "#,
        "=_=",
        r#" 200 {uwu} cooked {{OK}} >_< {owo}
            vibe code "#,
        "=_=",
        r#" 404 {uwu} cooked {{Not Found}} >_< {owo}
            cooked {{Unknown}} >_<
        {owo}
        ngl status_text 999 // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["Unknown"]);
}

#[test]
fn test_response_build_headers() {
    let src = r#"
        jk content ~> {{Hello, HR!}} >_<
        jk clen ~> str's len content // >_<
        jk response ~> {{HTTP/1.1 200 OK\r\n}}
            o_o {{Content-Type: text/html\r\n}}
            o_o {{Content-Length: }} o_o clen ~~~> $_$ o_o {{\r\n}}
            o_o {{\r\n}}
            o_o content >_<
        ngl str's contains response / {{Content-Type: text/html}} // >_<
        ngl str's contains response / {{Content-Length: 10}} // >_<
        ngl str's contains response / {{Hello, HR!}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "love"]);
}

#[test]
fn test_response_chunked_header() {
    let src = r#"
        jk resp ~> {{HTTP/1.1 200 OK\r\n}}
            o_o {{Transfer-Encoding: chunked\r\n}}
            o_o {{\r\n}} >_<
        ngl str's contains resp / {{Transfer-Encoding: chunked}} // >_<
        ngl str's contains resp / {{Content-Length}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "nah"]);
}

#[test]
fn test_response_rate_limit_headers() {
    let src = r#"
        cook rate_headers |d-_-b limit, d-_-b remaining| ~> $_$ {uwu}
            jk h ~> {{X-RateLimit-Limit: }}
                o_o limit ~~~> $_$
                o_o {{\r\n}}
                o_o {{X-RateLimit-Remaining: }}
                o_o remaining ~~~> $_$
                o_o {{\r\n}} >_<
            cooked h >_<
        {owo}
        jk h ~> rate_headers 100 / 95 // >_<
        ngl str's contains h / {{X-RateLimit-Limit: 100}} // >_<
        ngl str's contains h / {{X-RateLimit-Remaining: 95}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love"]);
}

// ══════════════════════════════════════════════════════════════════
// Rate Limiter
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_rate_limiter_create() {
    let src = r#"
        jk limiter ~> {|
            {{max_requests}}: {{100}},
            {{window_seconds}}: {{60}}
        |} >_<
        jk max ~> limiter's get {{max_requests}} // >_<
        vibe_check max {uwu}
            |> bet(v) => ngl v >_< xD
            |> nope => ngl {{miss}} >_< xD
        {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["100"]);
}

#[test]
fn test_rate_limiter_remaining_positive() {
    let src = r#"
        jk max ~> 100 >_<
        jk current ~> 25 >_<
        jk remaining ~> max -_- current >_<
        vibe remaining <3 0 {uwu} ngl 0 >_< {owo}
        mid {uwu} ngl remaining >_< {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["75"]);
}

#[test]
fn test_rate_limiter_over_limit() {
    let src = r#"
        jk max ~> 10 >_<
        jk current ~> 15 >_<
        jk remaining ~> max -_- current >_<
        vibe remaining <3 0 {uwu} ngl 0 >_< {owo}
        mid {uwu} ngl remaining >_< {owo}
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["0"]);
}

#[test]
fn test_rate_limiter_ip_key_format() {
    let src = r#"
        jk ip ~> {{192.168.1.1}} >_<
        jk key ~> ip o_o {{:count}} >_<
        ngl key >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["192.168.1.1:count"]);
}

// ══════════════════════════════════════════════════════════════════
// Static Files: path safety
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_static_path_safe_normal() {
    let src = r#"
        cook is_safe |$_$ p| ~> d-_-b {uwu}
            vibe str's contains p / {{..}} // {uwu} cooked nah >_< {owo}
            cooked love >_<
        {owo}
        ngl is_safe {{/index.html}} // >_<
        ngl is_safe {{/css/style.css}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love"]);
}

#[test]
fn test_static_path_traversal_blocked() {
    let src = r#"
        cook is_safe |$_$ p| ~> d-_-b {uwu}
            vibe str's contains p / {{..}} // {uwu} cooked nah >_< {owo}
            cooked love >_<
        {owo}
        ngl is_safe {{/../etc/passwd}} // >_<
        ngl is_safe {{/../../root}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["nah", "nah"]);
}

#[test]
fn test_static_resolve_root_to_index() {
    let src = concat!(
        r#"
        cook resolve |$_$ root, $_$ path| ~> $_$ {uwu}
            vibe path "#,
        "=_=",
        r#" {{/}} {uwu}
                cooked root o_o {{/index.html}} >_<
            {owo}
            cooked root o_o path >_<
        {owo}
        ngl resolve {{/var/www}} / {{/}} // >_<
        ngl resolve {{/var/www}} / {{/about.html}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["/var/www/index.html", "/var/www/about.html"]);
}

// ══════════════════════════════════════════════════════════════════
// Logger: format functions
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_logger_parse_log_level() {
    let src = concat!(
        r#"
        og d-_-b LOG_DEBUG ~> 0 >_<
        og d-_-b LOG_INFO ~> 1 >_<
        og d-_-b LOG_WARN ~> 2 >_<
        og d-_-b LOG_ERROR ~> 3 >_<

        cook parse_level |$_$ s| ~> d-_-b {uwu}
            jk lower ~> str's to_lower s // >_<
            vibe lower "#,
        "=_=",
        r#" {{debug}} {uwu} cooked LOG_DEBUG >_< {owo}
            vibe lower "#,
        "=_=",
        r#" {{info}} {uwu} cooked LOG_INFO >_< {owo}
            vibe lower "#,
        "=_=",
        r#" {{warn}} {uwu} cooked LOG_WARN >_< {owo}
            vibe lower "#,
        "=_=",
        r#" {{error}} {uwu} cooked LOG_ERROR >_< {owo}
            cooked LOG_INFO >_<
        {owo}
        ngl parse_level {{debug}} // >_<
        ngl parse_level {{INFO}} // >_<
        ngl parse_level {{WARN}} // >_<
        ngl parse_level {{error}} // >_<
        ngl parse_level {{unknown}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "1", "2", "3", "1"]);
}

#[test]
fn test_logger_clf_entry_format() {
    let src = r#"
        jk entry ~> {{192.168.1.1}}
            o_o {{ - - [}}
            o_o {{2024-01-01T00:00:00Z}}
            o_o {{] "}}
            o_o {{GET}}
            o_o {{ }}
            o_o {{/index.html}}
            o_o {{ HTTP/1.1" }}
            o_o {{200}}
            o_o {{ }}
            o_o {{1024}} >_<
        ngl str's contains entry / {{192.168.1.1}} // >_<
        ngl str's contains entry / {{GET /index.html}} // >_<
        ngl str's contains entry / {{200}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love", "love"]);
}

#[test]
fn test_logger_level_color_selection() {
    let src = r#"
        cook color_for_status |d-_-b status| ~> $_$ {uwu}
            vibe status <3 300 {uwu} cooked {{green}} >_< {owo}
            vibe status <3 400 {uwu} cooked {{yellow}} >_< {owo}
            vibe status <3 500 {uwu} cooked {{orange}} >_< {owo}
            cooked {{red}} >_<
        {owo}
        ngl color_for_status 200 // >_<
        ngl color_for_status 301 // >_<
        ngl color_for_status 404 // >_<
        ngl color_for_status 500 // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["green", "yellow", "orange", "red"]);
}

// ══════════════════════════════════════════════════════════════════
// Error Handler
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_error_handler_build_simple_error() {
    let src = r#"
        cook simple_error |d-_-b code, $_$ msg| ~> $_$ {uwu}
            jk html ~> {{<!DOCTYPE html>_<html>_<body>}}
                o_o {{<h1>Error }} o_o code ~~~> $_$ o_o {{</h1>}}
                o_o {{<p>}} o_o msg o_o {{</p>}}
                o_o {{</body>_</html>}} >_<
            cooked html >_<
        {owo}
        jk e ~> simple_error 404 / {{Not Found}} // >_<
        ngl str's contains e / {{Error 404}} // >_<
        ngl str's contains e / {{Not Found}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love"]);
}

#[test]
fn test_error_handler_500_error() {
    let src = r#"
        cook simple_error |d-_-b code, $_$ msg| ~> $_$ {uwu}
            jk html ~> {{<h1>}} o_o code ~~~> $_$ o_o {{</h1>_<p>}} o_o msg o_o {{</p>}} >_<
            cooked html >_<
        {owo}
        jk e ~> simple_error 500 / {{Internal failure}} // >_<
        ngl str's contains e / {{500}} // >_<
        ngl str's contains e / {{Internal failure}} // >_<
    "#;
    let out = run_ok(src);
    assert_eq!(out, vec!["love", "love"]);
}

// ══════════════════════════════════════════════════════════════════
// REST Security & Route Isolation Tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_router_query_string_pollution_isolation() {
    let src = concat!(
        r#"
        cook match_route |$_$ req, $_$ verb, $_$ target| ~> d-_-b {uwu}
            jk parts ~> str's split req / {{ }} // >_<
            vibe #parts <3 2 {uwu} cooked 0 >_< {owo}
            vibe parts@0 "#,
        "!_=",
        r#" verb {uwu} cooked 0 >_< {owo}
            jk uri ~> parts@1 >_<
            jk q_parts ~> str's split uri / {{?}} // >_<
            jk clean_path ~> q_parts@0 >_<
            vibe clean_path "#,
        "=_=",
        r#" target {uwu} cooked 1 >_< {owo}
            cooked 0 >_<
        {owo}
        ngl match_route {{GET /index.html?param=/api/v1/exec HTTP/1.1}} / {{POST}} / {{/api/v1/exec}} // >_<
        ngl match_route {{POST /api/v1/exec HTTP/1.1}} / {{POST}} / {{/api/v1/exec}} // >_<
        ngl match_route {{GET /api/v1/sysinfo?filter=all HTTP/1.1}} / {{GET}} / {{/api/v1/sysinfo}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["0", "1", "1"]);
}

#[test]
fn test_router_method_mismatch_rejection() {
    let src = concat!(
        r#"
        cook check_access |$_$ req| ~> $_$ {uwu}
            jk parts ~> str's split req / {{ }} // >_<
            jk verb ~> parts@0 >_<
            jk path ~> parts@1 >_<
            vibe path "#,
        "=_=",
        r#" {{/api/v1/exec}} {uwu}
                vibe verb "#,
        "!_=",
        r#" {{POST}} {uwu}
                    cooked {{405 Method Not Allowed}} >_<
                {owo}
                cooked {{200 OK}} >_<
            {owo}
            cooked {{200 Static}} >_<
        {owo}
        ngl check_access {{GET /api/v1/exec HTTP/1.1}} // >_<
        ngl check_access {{POST /api/v1/exec HTTP/1.1}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["405 Method Not Allowed", "200 OK"]);
}

#[test]
fn test_router_path_traversal_blocking() {
    let src = concat!(
        r#"
        cook is_traversal |$_$ path| ~> d-_-b {uwu}
            fr d-_-b dd ~> str's contains path / {{..}} // >_<
            vibe dd "#,
        "=_=",
        r#" love {uwu} cooked 1 >_< {owo}
            fr d-_-b ed ~> str's contains path / {{%2e%2e}} // >_<
            vibe ed "#,
        "=_=",
        r#" love {uwu} cooked 1 >_< {owo}
            fr d-_-b edu ~> str's contains path / {{%2E%2E}} // >_<
            vibe edu "#,
        "=_=",
        r#" love {uwu} cooked 1 >_< {owo}
            fr d-_-b bs ~> str's contains path / {{\\}} // >_<
            vibe bs "#,
        "=_=",
        r#" love {uwu} cooked 1 >_< {owo}
            cooked 0 >_<
        {owo}
        ngl is_traversal {{/public/../etc/passwd}} // >_<
        ngl is_traversal {{/public/%2e%2e/etc/passwd}} // >_<
        ngl is_traversal {{/public/%2E%2E/etc/passwd}} // >_<
        ngl is_traversal {{/public\..\etc\passwd}} // >_<
        ngl is_traversal {{/public/index.html}} // >_<
    "#
    );
    let out = run_ok(src);
    assert_eq!(out, vec!["1", "1", "1", "1", "0"]);
}
