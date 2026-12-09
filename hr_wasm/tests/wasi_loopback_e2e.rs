//! End-to-end integration tests for HR-OS in-kernel WASI (`hr_wasm`) and
//! compiled HR-Lang native applications (`hr-codegen-cl`) communicating
//! bidirectionally over loopback TCP with zero external Cranelift preprocessing.

mod loopback_harness;

use std::{fs, thread};

use hr_codegen_cl::{hr_jit_compile, hr_jit_exec};
use loopback_harness::{
    active_loopback_pairs_on_port, console_offset, console_text_since, execute_raw_wasm_module,
    hr_platform_fd_close, hr_platform_tcp_connect, hr_platform_tcp_recv, hr_platform_tcp_send,
    hr_platform_tcp_socket_create, hr_tcp_accept, hr_tcp_close, hr_tcp_listen, hr_tcp_recv,
    hr_tcp_send, register_global_hr_jit_symbols, resolve_wasm_binary_path,
    wait_until_port_listening, CompiledHrApp, MmapRegion, CONCURRENT_STRESS_PORT,
    ERRNO_ECONNREFUSED, HR_CODE_REGION_BYTES, HR_SERVER_PORT, SOCKET_FD_BASE, UNBOUND_TEST_PORT,
    WASM_CLIENT_BIN_NAME, WASM_CODE_REGION_BYTES, WASM_MEM_REGION_BYTES, WASM_RUNTIME_LOCK,
    WASM_SERVER_BIN_NAME, WASM_SERVER_PORT,
};

/// Direction A: Compiled Rust-to-WASM HTTP server (`wasm_webserver.wasm`)
/// JIT-compiled in-process via `hr_wasm` on port 8080, queried over loopback
/// TCP by a compiled HR-Lang native client (`hr-codegen-cl`) across `/`,
/// `/health`, `/template` (`md-tmpl`), `/unknown` (`404`), and `/shutdown`.
#[test]
fn test_wasm_webserver_queried_by_compiled_hr_native_app() {
    let _wasm_guard = WASM_RUNTIME_LOCK
        .lock()
        .unwrap_or_else(|e| panic!("WASM_RUNTIME_LOCK poisoned: {e}"));
    let log_start = console_offset();

    let wasm_server_bytes = fs::read(resolve_wasm_binary_path(WASM_SERVER_BIN_NAME))
        .unwrap_or_else(|e| panic!("failed to read {WASM_SERVER_BIN_NAME}: {e}"));

    let hr_client_src = r#"
jailbreak {{rust}} {uwu}
    cook hr_tcp_connect |d-_-b port| ~> d-_-b >_<
    cook hr_tcp_send |d-_-b fd, $_$ buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_recv |d-_-b fd, d-_-b buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_close |d-_-b fd| ~> d-_-b >_<
    cook hr_print_str |d-_-b s| >_<
    cook hr_malloc |d-_-b size| ~> d-_-b >_<
    cook hr_free |d-_-b ptr| >_<
{owo}

cook fetch_route |d-_-b port, $_$ req| ~> d-_-b {uwu}
    jk d-_-b fd ~> hr_tcp_connect port // >_<
    vibe fd <3 0 {uwu}
        cooked fd >_<
    {owo}
    jk d-_-b req_len ~> #req >_<
    hr_tcp_send fd / req / req_len // >_<
    jk d-_-b buf ~> hr_malloc 1024 // >_<
    jk d-_-b n ~> hr_tcp_recv fd / buf / 1023 // >_<
    vibe n </3 0 {uwu}
        hr_print_str buf // >_<
    {owo}
    hr_free buf // >_<
    hr_tcp_close fd // >_<
    cooked n >_<
{owo}

cook main || ~> d-_-b {uwu}
    jk d-_-b n1 ~> fetch_route 8080 / {{GET / HTTP/1.1\r\nHost: localhost:8080\r\n\r\n}} // >_<
    jk d-_-b n2 ~> fetch_route 8080 / {{GET /health HTTP/1.1\r\nHost: localhost:8080\r\n\r\n}} // >_<
    jk d-_-b n3 ~> fetch_route 8080 / {{GET /template HTTP/1.1\r\nHost: localhost:8080\r\n\r\n}} // >_<
    jk d-_-b n4 ~> fetch_route 8080 / {{GET /unknown HTTP/1.1\r\nHost: localhost:8080\r\n\r\n}} // >_<
    jk d-_-b n_bad ~> fetch_route 8080 / {{MALFORMED_LINE\r\n\r\n}} // >_<
    jk d-_-b n_get_sd ~> fetch_route 8080 / {{GET /shutdown HTTP/1.1\r\nHost: localhost:8080\r\n\r\n}} // >_<
    jk d-_-b n5 ~> fetch_route 8080 / {{POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nX-Wasm-Control: local-shutdown\r\nContent-Length: 0\r\n\r\n}} // >_<
    vibe n1 <=3 0 ||> n2 <=3 0 ||> n3 <=3 0 ||> n4 <=3 0 ||> n_bad <=3 0 ||> n_get_sd <=3 0 ||> n5 <=3 0 {uwu}
        cooked (0 -_- 1) >_<
    {owo}
    cooked n1 +_+ n2 +_+ n3 +_+ n4 +_+ n5 >_<
{owo}
"#;
    let hr_client = CompiledHrApp::compile(hr_client_src);

    let server_handle = thread::spawn(move || execute_raw_wasm_module(&wasm_server_bytes));
    wait_until_port_listening(WASM_SERVER_PORT);

    let total_bytes = hr_client.run();
    assert!(
        total_bytes > 0,
        "compiled HR-Lang client failed to receive HTTP responses: total_bytes={total_bytes}"
    );

    let server_exit = server_handle
        .join()
        .unwrap_or_else(|e| panic!("WASM server thread panicked: {e:?}"));
    assert_eq!(
        server_exit, 0,
        "wasm_webserver.wasm should exit cleanly with 0"
    );

    let output = console_text_since(log_start);
    assert!(
        output.contains("WASM Web Server Starting..."),
        "missing startup banner: {output}"
    );
    assert!(
        output.contains("Listening on 127.0.0.1:8080 (port 8080)..."),
        "missing listen banner: {output}"
    );
    assert!(
        output.contains("HTTP/1.1 400 Bad Request"),
        "missing 400 status on malformed request line: {output}"
    );
    assert!(
        output.contains("HTTP/1.1 405 Method Not Allowed"),
        "missing 405 status on unauthenticated GET /shutdown: {output}"
    );
    assert!(
        output.contains("HTTP/1.1 200 OK"),
        "missing 200 OK status: {output}"
    );
    assert!(
        output.contains("Hello HR-OS!"),
        "missing / root body: {output}"
    );
    assert!(
        output.contains("{\"status\":\"ok\",\"runtime\":\"hr_wasm\"}"),
        "missing /health JSON body: {output}"
    );
    assert!(
        output.contains("Service=wasm_webserver Transport=loopback_tcp"),
        "missing md-tmpl rendered /template body: {output}"
    );
    assert!(
        output.contains("HTTP/1.1 404 Not Found"),
        "missing 404 status: {output}"
    );
    assert!(
        output.contains("Shutting down WASM server"),
        "missing /shutdown body: {output}"
    );
    assert!(
        output.contains("WASM Web Server Shutdown Cleanly."),
        "missing clean shutdown log: {output}"
    );
}

/// Direction B ("and vice versa"): Compiled HR-Lang native HTTP server listening
/// on port 9090 queried over loopback TCP by compiled Rust-to-WASM client
/// (`wasm_http_client.wasm`).
#[test]
fn test_compiled_hr_native_server_queried_by_wasm_http_client() {
    let _wasm_guard = WASM_RUNTIME_LOCK
        .lock()
        .unwrap_or_else(|e| panic!("WASM_RUNTIME_LOCK poisoned: {e}"));
    let log_start = console_offset();

    let wasm_client_bytes = fs::read(resolve_wasm_binary_path(WASM_CLIENT_BIN_NAME))
        .unwrap_or_else(|e| panic!("failed to read {WASM_CLIENT_BIN_NAME}: {e}"));

    let hr_server_src = r#"
jailbreak {{rust}} {uwu}
    cook hr_tcp_listen |d-_-b port| ~> d-_-b >_<
    cook hr_tcp_accept |d-_-b fd| ~> d-_-b >_<
    cook hr_tcp_send |d-_-b fd, $_$ buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_recv |d-_-b fd, d-_-b buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_close |d-_-b fd| ~> d-_-b >_<
    cook hr_print_str |d-_-b s| >_<
    cook hr_malloc |d-_-b size| ~> d-_-b >_<
    cook hr_free |d-_-b ptr| >_<
{owo}

cook main || ~> d-_-b {uwu}
    jk d-_-b listener ~> hr_tcp_listen 9090 // >_<
    vibe listener <3 0 {uwu}
        cooked listener >_<
    {owo}
    jk d-_-b client ~> hr_tcp_accept listener // >_<
    vibe client <3 0 {uwu}
        hr_tcp_close listener // >_<
        cooked client >_<
    {owo}
    jk d-_-b req_buf ~> hr_malloc 1024 // >_<
    jk d-_-b nread ~> hr_tcp_recv client / req_buf / 1023 // >_<
    vibe nread </3 0 {uwu}
        hr_print_str req_buf // >_<
        jk $_$ resp ~> {{HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 26\r\nConnection: close\r\n\r\nHello from Native HR App!\n}} >_<
        jk d-_-b resp_len ~> #resp >_<
        hr_tcp_send client / resp / resp_len // >_<
    {owo}
    hr_free req_buf // >_<
    hr_tcp_close client // >_<
    hr_tcp_close listener // >_<
    cooked nread >_<
{owo}
"#;
    let hr_server = CompiledHrApp::compile(hr_server_src);

    let server_handle = thread::spawn(move || hr_server.run());
    wait_until_port_listening(HR_SERVER_PORT);

    let client_exit = execute_raw_wasm_module(&wasm_client_bytes);
    assert_eq!(
        client_exit, 0,
        "wasm_http_client.wasm failed to receive HTTP/1.1 200 OK from native HR server"
    );

    let req_bytes_read = server_handle
        .join()
        .unwrap_or_else(|e| panic!("native HR server thread panicked: {e:?}"));
    assert!(
        req_bytes_read > 0,
        "native HR server should have read HTTP request bytes, got {req_bytes_read}"
    );

    let output = console_text_since(log_start);
    assert!(
        output.contains("GET /hr-native HTTP/1.1"),
        "HR server missed GET line: {output}"
    );
    assert!(
        output.contains("WASM HTTP Client Connecting to 127.0.0.1:9090..."),
        "missing WASM client banner: {output}"
    );
    assert!(
        output.contains("Hello from Native HR App!"),
        "WASM client did not print response body from native HR server: {output}"
    );
}

/// Direction C: Native HR-Lang orchestrator app loads and executes raw `.wasm`
/// bytecode directly via `hr_wasm_run` FFI (matching `gui_term.hr`), while
/// another HR-Lang app compiled via C-ABI `hr_jit_compile` + `hr_jit_exec`
/// serves HTTP on loopback port 9090.
#[test]
fn test_hr_native_app_invokes_hr_wasm_run_over_loopback() {
    let _wasm_guard = WASM_RUNTIME_LOCK
        .lock()
        .unwrap_or_else(|e| panic!("WASM_RUNTIME_LOCK poisoned: {e}"));
    register_global_hr_jit_symbols();

    let wasm_client_bytes = fs::read(resolve_wasm_binary_path(WASM_CLIENT_BIN_NAME))
        .unwrap_or_else(|e| panic!("failed to read {WASM_CLIENT_BIN_NAME}: {e}"));

    let hr_c_abi_server_src = r#"
jailbreak {{rust}} {uwu}
    cook hr_tcp_listen |d-_-b port| ~> d-_-b >_<
    cook hr_tcp_accept |d-_-b fd| ~> d-_-b >_<
    cook hr_tcp_send |d-_-b fd, $_$ buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_recv |d-_-b fd, d-_-b buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_close |d-_-b fd| ~> d-_-b >_<
    cook hr_malloc |d-_-b size| ~> d-_-b >_<
    cook hr_free |d-_-b ptr| >_<
{owo}

cook main || ~> d-_-b {uwu}
    jk d-_-b listener ~> hr_tcp_listen 9090 // >_<
    jk d-_-b client ~> hr_tcp_accept listener // >_<
    jk d-_-b req_buf ~> hr_malloc 512 // >_<
    jk d-_-b n ~> hr_tcp_recv client / req_buf / 511 // >_<
    jk $_$ resp ~> {{HTTP/1.1 200 OK\r\nContent-Length: 19\r\n\r\nHR Kernel JIT Host\n}} >_<
    jk d-_-b resp_len ~> #resp >_<
    hr_tcp_send client / resp / resp_len // >_<
    hr_free req_buf // >_<
    hr_tcp_close client // >_<
    hr_tcp_close listener // >_<
    cooked n >_<
{owo}
"#;
    let server_code_region = MmapRegion::new_rw(HR_CODE_REGION_BYTES);
    let written = unsafe {
        hr_jit_compile(
            hr_c_abi_server_src.as_ptr() as i64,
            hr_c_abi_server_src.len() as i64,
            server_code_region.addr() as i64,
            server_code_region.len() as i64,
        )
    };
    assert!(written > 0, "hr_jit_compile failed with rc={written}");
    server_code_region.make_rx();

    let wasm_code_region = MmapRegion::new_rwx(WASM_CODE_REGION_BYTES);
    let wasm_mem_region = MmapRegion::new_rw(WASM_MEM_REGION_BYTES);

    let hr_launcher_src = format!(
        r#"
jailbreak {{{{rust}}}} {{uwu}}
    cook hr_wasm_run |d-_-b wasm_addr, d-_-b wasm_len, d-_-b code_addr, d-_-b code_len, d-_-b mem_addr, d-_-b mem_len| ~> d-_-b >_<
{{owo}}

cook main || ~> d-_-b {{uwu}}
    jk d-_-b rc ~> hr_wasm_run {wasm_addr} / {wasm_len} / {code_addr} / {code_len} / {mem_addr} / {mem_len} // >_<
    cooked rc >_<
{{owo}}
"#,
        wasm_addr = wasm_client_bytes.as_ptr() as i64,
        wasm_len = wasm_client_bytes.len() as i64,
        code_addr = wasm_code_region.addr() as i64,
        code_len = wasm_code_region.len() as i64,
        mem_addr = wasm_mem_region.addr() as i64,
        mem_len = wasm_mem_region.len() as i64,
    );
    let hr_launcher = CompiledHrApp::compile(&hr_launcher_src);

    let server_addr = server_code_region.addr() as i64;
    let server_handle = thread::spawn(move || unsafe { hr_jit_exec(server_addr) });
    wait_until_port_listening(HR_SERVER_PORT);

    let wasm_rc = hr_launcher.run();
    assert_eq!(
        wasm_rc, 0,
        "HR-Lang hr_wasm_run invocation returned non-zero: {wasm_rc}"
    );

    let server_nread = server_handle
        .join()
        .unwrap_or_else(|e| panic!("hr_jit_exec server thread panicked: {e:?}"));
    assert!(
        server_nread > 0,
        "hr_jit_exec server read {server_nread} bytes"
    );
}

/// Verifies `ECONNREFUSED (-111)` on unbound ports and proves loopback pair +
/// socket slot recycling across 12 sequential connections (`> MAX_LOOPBACK_PAIRS = 8`).
#[test]
fn test_loopback_slot_recycling_and_econnrefused() {
    let _wasm_guard = WASM_RUNTIME_LOCK
        .lock()
        .unwrap_or_else(|e| panic!("WASM_RUNTIME_LOCK poisoned: {e}"));

    let refused_hr = CompiledHrApp::compile(
        r#"
jailbreak {{rust}} {uwu}
    cook hr_tcp_connect |d-_-b port| ~> d-_-b >_<
{owo}
cook main || ~> d-_-b {uwu}
    cooked hr_tcp_connect 9999 // >_<
{owo}
"#,
    );
    assert_eq!(refused_hr.run(), ERRNO_ECONNREFUSED);

    let raw_fd = hr_platform_tcp_socket_create();
    assert!(raw_fd >= SOCKET_FD_BASE);
    assert_eq!(
        hr_platform_tcp_connect(raw_fd as i32, 0x7F00_0001, UNBOUND_TEST_PORT),
        ERRNO_ECONNREFUSED
    );
    assert_eq!(hr_platform_fd_close(raw_fd as i32), 0);

    let wasm_server_bytes = fs::read(resolve_wasm_binary_path(WASM_SERVER_BIN_NAME))
        .unwrap_or_else(|e| panic!("failed to read {WASM_SERVER_BIN_NAME}: {e}"));

    let burst_client_src = r#"
jailbreak {{rust}} {uwu}
    cook hr_tcp_connect |d-_-b port| ~> d-_-b >_<
    cook hr_tcp_send |d-_-b fd, $_$ buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_recv |d-_-b fd, d-_-b buf, d-_-b len| ~> d-_-b >_<
    cook hr_tcp_close |d-_-b fd| ~> d-_-b >_<
    cook hr_malloc |d-_-b size| ~> d-_-b >_<
    cook hr_free |d-_-b ptr| >_<
{owo}

cook call_once |$_$ req| ~> d-_-b {uwu}
    jk d-_-b fd ~> hr_tcp_connect 8080 // >_<
    vibe fd <3 0 {uwu}
        cooked fd >_<
    {owo}
    jk d-_-b len ~> #req >_<
    hr_tcp_send fd / req / len // >_<
    jk d-_-b buf ~> hr_malloc 512 // >_<
    jk d-_-b n ~> hr_tcp_recv fd / buf / 511 // >_<
    hr_free buf // >_<
    hr_tcp_close fd // >_<
    cooked n >_<
{owo}

cook main || ~> d-_-b {uwu}
    jk d-_-b i ~> 0 >_<
    jk d-_-b ok_count ~> 0 >_<
    doomscroll i <3 12 {uwu}
        jk d-_-b n ~> call_once {{GET /health HTTP/1.1\r\nHost: localhost:8080\r\n\r\n}} // >_<
        vibe n <=3 0 {uwu}
            cooked (0 -_- 100) -_- i >_<
        {owo}
        ok_count ~> ok_count +_+ 1 >_<
        i ~> i +_+ 1 >_<
    {owo}
    jk d-_-b fin ~> call_once {{POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nX-Wasm-Control: local-shutdown\r\nContent-Length: 0\r\n\r\n}} // >_<
    vibe fin <=3 0 {uwu}
        cooked (0 -_- 999) >_<
    {owo}
    cooked ok_count >_<
{owo}
"#;
    let burst_client = CompiledHrApp::compile(burst_client_src);

    let server_handle = thread::spawn(move || execute_raw_wasm_module(&wasm_server_bytes));
    wait_until_port_listening(WASM_SERVER_PORT);

    let completed = burst_client.run();
    assert_eq!(
        completed, 12,
        "all 12 loopback HTTP exchanges must succeed without ENFILE"
    );

    let exit_code = server_handle
        .join()
        .unwrap_or_else(|e| panic!("WASM server thread panicked: {e:?}"));
    assert_eq!(exit_code, 0);

    let leaked_pairs = active_loopback_pairs_on_port(WASM_SERVER_PORT);
    assert_eq!(
        leaked_pairs, 0,
        "all loopback pairs on port 8080 must be reclaimed"
    );
}

/// Runs concurrently alongside the WASM scenarios under `--test-threads=2` on
/// dedicated port 7070 to stress multi-threaded `KernelNetBus` synchronization.
#[test]
fn test_concurrent_loopback_socket_table_stress() {
    let listener = hr_tcp_listen(i64::from(CONCURRENT_STRESS_PORT));
    assert!(listener >= SOCKET_FD_BASE);

    let server = thread::spawn(move || {
        for expected_idx in 0..4u8 {
            let conn = hr_tcp_accept(listener);
            assert!(conn >= SOCKET_FD_BASE, "accept failed: {conn}");
            let mut req = [0u8; 32];
            let n = unsafe { hr_tcp_recv(conn, req.as_mut_ptr() as i64, req.len() as i64) };
            assert_eq!(n, 4);
            assert_eq!(&req[..4], &[b'P', b'I', b'N', expected_idx]);
            let reply = [b'P', b'O', b'N', expected_idx];
            let sent = unsafe { hr_tcp_send(conn, reply.as_ptr() as i64, reply.len() as i64) };
            assert_eq!(sent, 4);
            assert_eq!(hr_tcp_close(conn), 0);
        }
        assert_eq!(hr_tcp_close(listener), 0);
    });

    for idx in 0..4u8 {
        let client = hr_platform_tcp_socket_create();
        assert!(client >= SOCKET_FD_BASE);
        assert_eq!(
            hr_platform_tcp_connect(client as i32, 0x7F00_0001, CONCURRENT_STRESS_PORT),
            0
        );
        let ping = [b'P', b'I', b'N', idx];
        let sent = unsafe { hr_platform_tcp_send(client as i32, ping.as_ptr(), ping.len()) };
        assert_eq!(sent, 4);
        let mut pong = [0u8; 32];
        let n = unsafe { hr_platform_tcp_recv(client as i32, pong.as_mut_ptr(), pong.len()) };
        assert_eq!(n, 4);
        assert_eq!(&pong[..4], &[b'P', b'O', b'N', idx]);
        assert_eq!(hr_platform_fd_close(client as i32), 0);
    }

    server
        .join()
        .unwrap_or_else(|e| panic!("concurrent stress server panicked: {e:?}"));
}
