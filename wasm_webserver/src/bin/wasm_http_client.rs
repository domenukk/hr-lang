//! WASI HTTP/1.1 Client compiled to `wasm32-wasip1` for querying local HR-OS native servers over loopback TCP.

use wasm_webserver::{
    close_fd_logged, contains_subslice, exit_process, log_errno, tcp_connect, tcp_create,
    tcp_recv_buf, tcp_send_all, write_fd, write_stderr, write_stdout, DEFAULT_HR_SERVER_PORT,
    LOOPBACK_IPV4, STDOUT_FD,
};

const HTTP_REQUEST_BYTES: &[u8] =
    b"GET /hr-native HTTP/1.1\r\nHost: 127.0.0.1:9090\r\nConnection: close\r\n\r\n";
const EXPECTED_HTTP_OK: &[u8] = b"HTTP/1.1 200 OK";
const RESPONSE_CAP: usize = 1024;

fn main() {
    write_stdout("WASM HTTP Client Connecting to 127.0.0.1:9090...\n");

    let sock = match tcp_create() {
        Ok(fd) => fd,
        Err(rc) => {
            log_errno("client_tcp_create", rc);
            exit_process(1);
        }
    };

    if let Err(rc) = tcp_connect(sock, LOOPBACK_IPV4, DEFAULT_HR_SERVER_PORT) {
        log_errno("client_tcp_connect", rc);
        close_fd_logged(sock);
        exit_process(2);
    }

    if let Err(rc) = tcp_send_all(sock, HTTP_REQUEST_BYTES) {
        log_errno("client_tcp_send", rc);
        close_fd_logged(sock);
        exit_process(3);
    }

    let mut resp_buf = [0u8; RESPONSE_CAP];
    let nread = match tcp_recv_buf(sock, &mut resp_buf) {
        Ok(n) => n,
        Err(rc) => {
            log_errno("client_tcp_recv", rc);
            close_fd_logged(sock);
            exit_process(4);
        }
    };

    close_fd_logged(sock);

    if nread == 0 {
        write_stderr("[WASM-CLI] received empty response from HR server\n");
        exit_process(5);
    }

    write_stdout("WASM HTTP Client Received:\n");
    write_fd(STDOUT_FD, &resp_buf[..nread]);
    write_stdout("\n");

    if contains_subslice(&resp_buf[..nread], EXPECTED_HTTP_OK) {
        exit_process(0);
    } else {
        write_stderr("[WASM-CLI] missing HTTP/1.1 200 OK status line\n");
        exit_process(6);
    }
}
