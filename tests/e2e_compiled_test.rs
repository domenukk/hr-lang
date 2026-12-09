//! End-to-end tests for the compiled (codegen) HR-Nginx server.
//!
//! These tests:
//! 1. Compile server.hr to a native binary using the codegen backend
//! 2. Launch the binary as a child process
//! 3. Send real HTTP requests
//! 4. Validate responses
//! 5. Kill the server
//!
//! Requires the `codegen` feature and LLVM to be available.
//!
//! NOTE: These tests MUST run serially (they share a TCP port).
//!       Use: cargo test --test e2e_compiled_test -- --test-threads=1

#[cfg(feature = "codegen")]
mod common;

#[cfg(feature = "codegen")]
mod e2e_compiled {
    use std::{
        io::{Read, Write},
        net::TcpStream,
        path::PathBuf,
        process::{Child, Command, Stdio},
        sync::Mutex,
        time::{Duration, Instant},
    };

    /// Port used by the compiled server — must match server.hr's bind address.
    const SERVER_PORT: u16 = 18080;
    const SERVER_ADDR: &str = "127.0.0.1:18080";
    const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
    const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

    /// Global mutex to serialize tests that use the same port.
    static PORT_LOCK: Mutex<()> = Mutex::new(());

    /// Compile the server binary exactly once per test process.
    static SERVER_BINARY: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

    /// Build the server binary using `cargo run --features codegen -- build`.
    /// Uses OnceLock to ensure compilation happens only once, avoiding
    /// cargo lock conflicts when tests run in parallel.
    fn compile_server() -> PathBuf {
        SERVER_BINARY
            .get_or_init(|| {
                let project_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
                let server_src = project_root.join("projects/hr-nginx/server.hr");
                let output_binary =
                    std::env::temp_dir().join(format!("hr-server-e2e-test-{}", std::process::id()));

                let status = Command::new(super::common::hr_binary())
                    .args([
                        "build",
                        server_src.to_str().unwrap(),
                        "-o",
                        output_binary.to_str().unwrap(),
                    ])
                    .current_dir(&project_root)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .expect("Failed to run hr-lang for server compilation");

                assert!(
                    status.success(),
                    "Server compilation failed with exit code: {status}"
                );
                assert!(
                    output_binary.exists(),
                    "Compiled binary not found at {}",
                    output_binary.display()
                );
                output_binary
            })
            .clone()
    }

    /// Guard that kills the server on drop.
    struct ServerGuard {
        child: Child,
    }

    impl Drop for ServerGuard {
        fn drop(&mut self) {
            if let Err(err) = self.child.kill() {
                if err.kind() != std::io::ErrorKind::InvalidInput {
                    eprintln!("ServerGuard kill error: {err}");
                }
            }
            if let Err(err) = self.child.wait() {
                eprintln!("ServerGuard wait error: {err}");
            }
            // Allow port to be released
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Start the compiled server and wait until it's accepting connections
    /// AND responding to real HTTP requests.
    fn start_server(binary: &std::path::Path) -> ServerGuard {
        let project_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        let mut child_res = Err(std::io::Error::other("uninitialized"));
        for _ in 0..20 {
            match Command::new(binary)
                .current_dir(&project_root)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(c) => {
                    child_res = Ok(c);
                    break;
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::ExecutableFileBusy
                        || e.raw_os_error() == Some(26) =>
                {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => {
                    child_res = Err(e);
                    break;
                }
            }
        }
        let child = child_res.expect("Failed to start compiled server");

        let guard = ServerGuard { child };

        // Wait for server to accept connections AND respond to requests
        let start = Instant::now();
        loop {
            if start.elapsed() > STARTUP_TIMEOUT {
                panic!("Server did not start within {:?}", STARTUP_TIMEOUT);
            }

            // Try to send a real request and get a real response
            match TcpStream::connect_timeout(
                &SERVER_ADDR.parse().unwrap(),
                Duration::from_millis(500),
            ) {
                Ok(mut stream) => {
                    if let Err(err) = stream.set_read_timeout(Some(Duration::from_secs(3))) {
                        eprintln!("Health probe set_read_timeout warning: {err}");
                    }
                    let req = b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n";
                    match stream.write_all(req) {
                        Ok(()) => {
                            let mut buf = [0u8; 4096];
                            match stream.read(&mut buf) {
                                Ok(n) if n > 0 => {
                                    let resp = String::from_utf8_lossy(&buf[..n]);
                                    if resp.contains("200") {
                                        eprintln!("Server ready after {:?}", start.elapsed());
                                        break;
                                    }
                                }
                                Ok(_) => {}
                                Err(err) => eprintln!("Health probe read pending: {err}"),
                            }
                        }
                        Err(err) => eprintln!("Health probe write pending: {err}"),
                    }
                }
                Err(err) => eprintln!("Server startup probe pending: {err}"),
            }
            std::thread::sleep(Duration::from_millis(300));
        }

        guard
    }

    /// Send a raw HTTP request and return the full response as a string.
    fn http_request(method: &str, path: &str) -> String {
        let mut stream = TcpStream::connect_timeout(&SERVER_ADDR.parse().unwrap(), REQUEST_TIMEOUT)
            .expect("Failed to connect to server");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("Failed to set read timeout");

        let request = format!("{method} {path} HTTP/1.1\r\nHost: localhost:{SERVER_PORT}\r\n\r\n");
        stream
            .write_all(request.as_bytes())
            .expect("Failed to send request");

        // Read response — the server sends response and then closes
        // the connection (hr_net_ghost), so we read until EOF or timeout.
        let mut response = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => response.extend_from_slice(&buf[..n]),
                Err(ref e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.kind() == std::io::ErrorKind::TimedOut =>
                {
                    break;
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
                Err(e) => {
                    eprintln!("Read error: {e}");
                    break;
                }
            }
        }
        String::from_utf8_lossy(&response).to_string()
    }

    /// Extract the HTTP status code from a raw response.
    fn extract_status_code(response: &str) -> u16 {
        let Some(code_str) = response
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
        else {
            return 0;
        };
        match code_str.parse::<u16>() {
            Ok(code) => code,
            Err(err) => {
                eprintln!("extract_status_code: invalid status '{code_str}': {err}");
                0
            }
        }
    }

    /// Extract the response drip (content after the blank line).
    fn extract_body(response: &str) -> &str {
        match response.find("\r\n\r\n") {
            Some(pos) => &response[pos + 4..],
            None => "",
        }
    }

    // ══════════════════════════════════════════════════════════════
    //  Test: Compilation succeeds
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn test_compiled_server_builds_successfully() {
        let binary = compile_server();
        assert!(binary.exists(), "Compiled binary should exist");
        let meta = std::fs::metadata(&binary).expect("Failed to stat binary");
        assert!(meta.len() > 0, "Compiled binary should not be empty");
    }

    // ══════════════════════════════════════════════════════════════
    //  Test: Server starts and responds to health + API endpoints
    //  Combined into one test to avoid port conflicts.
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn test_compiled_server_full_e2e() {
        let _lock = PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let binary = compile_server();
        let _server = start_server(&binary);

        // Health endpoint
        let response = http_request("GET", "/health");
        let status = extract_status_code(&response);
        assert_eq!(
            status, 200,
            "Health endpoint should return 200, response: {response}"
        );

        // API status returns JSON
        let response = http_request("GET", "/api/status");
        let status = extract_status_code(&response);
        let drip = extract_body(&response);
        assert_eq!(status, 200, "API status should return 200");
        assert!(
            drip.contains("status"),
            "Body should contain status key: {drip}"
        );

        // API employees returns JSON
        let response = http_request("GET", "/api/employees");
        let status = extract_status_code(&response);
        let drip = extract_body(&response);
        assert_eq!(status, 200, "API employees should return 200");
        assert!(
            drip.contains("employees"),
            "Body should contain employees data: {drip}"
        );

        // Response headers
        let response = http_request("GET", "/api/status");
        assert!(
            response.contains("Content-Type:"),
            "Response should have Content-Type header"
        );

        // Multiple sequential requests (stability test)
        let endpoints = [
            "/api/status",
            "/health",
            "/api/employees",
            "/api/config",
            "/api/status",
            "/health",
            "/api/status",
            "/health",
            "/api/employees",
            "/api/status",
        ];
        for (i, path) in endpoints.iter().enumerate() {
            let response = http_request("GET", path);
            let status = extract_status_code(&response);
            assert_eq!(
                status, 200,
                "Request {i} to {path} should return 200, got {status}"
            );
        }

        // Throughput baseline
        // Warmup
        for _ in 0..5 {
            let warmup = http_request("GET", "/api/status");
            assert_eq!(extract_status_code(&warmup), 200);
        }
        // Measure: 20 sequential requests
        let start = Instant::now();
        let mut success_count = 0u32;
        for _ in 0..20 {
            let response = http_request("GET", "/api/status");
            if extract_status_code(&response) == 200 {
                success_count += 1;
            }
        }
        let elapsed = start.elapsed();
        let rps = success_count as f64 / elapsed.as_secs_f64();

        assert_eq!(
            success_count, 20,
            "All 20 requests should succeed (got {success_count})"
        );
        assert!(
            rps > 10.0,
            "Compiled server should exceed 10 req/s baseline, got {rps:.1}"
        );
        eprintln!("E2E throughput: {rps:.1} req/s ({success_count}/20 in {elapsed:.2?})");
    }

    // ══════════════════════════════════════════════════════════════
    //  Test: hr-curl → compiled server (full E2E)
    // ══════════════════════════════════════════════════════════════

    #[test]
    fn test_compiled_curl_to_server() {
        let _lock = PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let project_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));

        // Create a temporary hr_curl that targets port 18080
        let curl_src = std::env::temp_dir().join("hr_curl_e2e.hr");
        std::fs::write(
            &curl_src,
            r#"
og $_$ DEFAULT_HOST ~> {{localhost}} >_<
og d-_-b DEFAULT_PORT ~> 18080 >_<

cook build_request |$_$ host, $_$ path| ~> $_$ {uwu}
    jk request_line ~> {{GET }} o_o path o_o {{ HTTP/1.1\r\n}} >_<
    jk host_header ~> {{Host: }} o_o host o_o {{\r\n}} >_<
    jk headers ~> {{User-Agent: hr-curl/1.0\r\n}} >_<
    jk end ~> {{\r\n}} >_<
    cooked request_line o_o host_header o_o headers o_o end >_<
{owo}

cook do_request |d-_-b stream, $_$ host, $_$ path| {uwu}
    jk request ~> build_request host / path // >_<
    jk send_result ~> net's rant stream / request // >_<
    vibe_check send_result {uwu}
        |> nice(_) => {uwu}
            jk response_result ~> net's binge stream // >_<
            vibe_check response_result {uwu}
                |> nice(response) => ngl response >_< xD
                |> dang(err) => ngl fmt's format {{ERROR: {}}} / err // >_< xD
            {owo}
        {owo} xD
        |> dang(err) => ngl fmt's format {{SEND_ERROR: {}}} / err // >_< xD
    {owo}
    net's ghost stream // >_<
{owo}

cook main || {uwu}
    jk port_str ~> DEFAULT_PORT ~~~> $_$ >_<
    jk addr ~> DEFAULT_HOST o_o {{:}} o_o port_str >_<
    jk connect_result ~> net's slide_into addr // >_<
    vibe_check connect_result {uwu}
        |> nice(stream_handle) => do_request stream_handle / DEFAULT_HOST / {{/health}} // >_< xD
        |> dang(err) => ngl fmt's format {{CONNECT_ERROR: {}}} / err // >_< xD
    {owo}
{owo}

main // >_<
"#,
        )
        .expect("Failed to write temp hr_curl source");

        // Compile hr_curl
        let curl_binary = std::env::temp_dir().join("hr-curl-e2e-test");
        let status = Command::new(super::common::hr_binary())
            .args([
                "build",
                curl_src.to_str().unwrap(),
                "-o",
                curl_binary.to_str().unwrap(),
            ])
            .current_dir(&project_root)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("Failed to compile hr_curl");
        assert!(status.success(), "hr_curl compilation failed");

        // Start the compiled server
        let server_binary = compile_server();
        let _server = start_server(&server_binary);

        // Run hr_curl against the compiled server
        let output = Command::new(&curl_binary)
            .current_dir(&project_root)
            .output()
            .expect("Failed to run hr_curl");

        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        eprintln!("hr_curl stdout: {stdout}");
        if !stderr.is_empty() {
            eprintln!("hr_curl stderr: {stderr}");
        }

        // Verify the output contains a valid HTTP response
        assert!(
            stdout.contains("HTTP/1.1 200"),
            "hr_curl should receive HTTP 200 from server. Got: {stdout}"
        );
        assert!(
            stdout.contains("healthy"),
            "hr_curl should receive health response body. Got: {stdout}"
        );

        // Cleanup
        for p in [&curl_src, &curl_binary] {
            if p.exists() {
                std::fs::remove_file(p).expect("cleanup curl temp file");
            }
        }
    }
}
