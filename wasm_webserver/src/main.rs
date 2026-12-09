//! WASI HTTP/1.1 Web Server running natively inside HR-OS via Cranelift JIT (`hr_wasm`).

use wasm_webserver::{
    build_http_response_in_slice, close_fd_logged, exit_process, log_errno, parse_http_route,
    render_os_template, tcp_accept, tcp_bind, tcp_create, tcp_listen, tcp_recv_buf, tcp_send_all,
    write_stdout, HttpRoute, DEFAULT_LISTEN_BACKLOG, DEFAULT_WASM_SERVER_PORT, LOOPBACK_IPV4,
};

const REQUEST_BUF_CAP: usize = 1024;
const RESPONSE_BUF_CAP: usize = 1024;
const TEMPLATE_BUF_CAP: usize = 512;
const MAX_CONSECUTIVE_ACCEPT_ERRORS: u32 = 64;

const ROOT_BODY: &[u8] = b"Hello HR-OS!\n";
const HEALTH_BODY: &[u8] = b"{\"status\":\"ok\",\"runtime\":\"hr_wasm\"}\n";
const SHUTDOWN_BODY: &[u8] = b"Shutting down WASM server\n";
const BAD_REQUEST_BODY: &[u8] = b"400 Bad Request\n";
const METHOD_NOT_ALLOWED_BODY: &[u8] = b"405 Method Not Allowed\n";
const FORBIDDEN_BODY: &[u8] = b"403 Forbidden\n";
const NOT_FOUND_BODY: &[u8] = b"404 Not Found\n";

const STATUS_TEMPLATE_SRC: &str = r#"---
params:
  - service = str
  - transport = str
---
Service={{ service }} Transport={{ transport }}
"#;

fn dispatch_route(
    route: HttpRoute,
    tmpl_buf: &mut [u8; TEMPLATE_BUF_CAP],
    resp_buf: &mut [u8; RESPONSE_BUF_CAP],
) -> usize {
    match route {
        HttpRoute::Root => {
            build_http_response_in_slice(b"200 OK", b"text/plain", ROOT_BODY, resp_buf)
        }
        HttpRoute::Health => {
            build_http_response_in_slice(b"200 OK", b"application/json", HEALTH_BODY, resp_buf)
        }
        HttpRoute::Template => {
            let vars = [("service", "wasm_webserver"), ("transport", "loopback_tcp")];
            match render_os_template(STATUS_TEMPLATE_SRC, &vars, tmpl_buf) {
                Ok(tlen) => build_http_response_in_slice(
                    b"200 OK",
                    b"text/markdown",
                    &tmpl_buf[..tlen],
                    resp_buf,
                ),
                Err(rc) => {
                    log_errno("template_render", rc);
                    build_http_response_in_slice(
                        b"500 Internal Server Error",
                        b"text/plain",
                        b"Template render error\n",
                        resp_buf,
                    )
                }
            }
        }
        HttpRoute::Shutdown => {
            build_http_response_in_slice(b"200 OK", b"text/plain", SHUTDOWN_BODY, resp_buf)
        }
        HttpRoute::BadRequest => build_http_response_in_slice(
            b"400 Bad Request",
            b"text/plain",
            BAD_REQUEST_BODY,
            resp_buf,
        ),
        HttpRoute::MethodNotAllowed => build_http_response_in_slice(
            b"405 Method Not Allowed",
            b"text/plain",
            METHOD_NOT_ALLOWED_BODY,
            resp_buf,
        ),
        HttpRoute::Forbidden => {
            build_http_response_in_slice(b"403 Forbidden", b"text/plain", FORBIDDEN_BODY, resp_buf)
        }
        HttpRoute::NotFound => {
            build_http_response_in_slice(b"404 Not Found", b"text/plain", NOT_FOUND_BODY, resp_buf)
        }
    }
}

fn main() {
    write_stdout("WASM Web Server Starting...\n");

    let server_sock = match tcp_create() {
        Ok(fd) => fd,
        Err(rc) => {
            log_errno("server_tcp_create", rc);
            exit_process(1);
        }
    };

    if let Err(rc) = tcp_bind(server_sock, LOOPBACK_IPV4, DEFAULT_WASM_SERVER_PORT) {
        log_errno("server_tcp_bind", rc);
        close_fd_logged(server_sock);
        exit_process(2);
    }

    if let Err(rc) = tcp_listen(server_sock, DEFAULT_LISTEN_BACKLOG) {
        log_errno("server_tcp_listen", rc);
        close_fd_logged(server_sock);
        exit_process(3);
    }

    write_stdout("Listening on 127.0.0.1:8080 (port 8080)...\n");

    let mut consecutive_accept_errors = 0u32;
    loop {
        let client_sock = match tcp_accept(server_sock) {
            Ok(fd) => {
                consecutive_accept_errors = 0;
                fd
            }
            Err(rc) => {
                consecutive_accept_errors += 1;
                log_errno("transient_accept", rc);
                if consecutive_accept_errors >= MAX_CONSECUTIVE_ACCEPT_ERRORS {
                    close_fd_logged(server_sock);
                    exit_process(4);
                }
                continue;
            }
        };

        let mut req_buf = [0u8; REQUEST_BUF_CAP];
        let nread = match tcp_recv_buf(client_sock, &mut req_buf) {
            Ok(n) => n,
            Err(rc) => {
                log_errno("server_tcp_recv", rc);
                close_fd_logged(client_sock);
                continue;
            }
        };

        if nread == 0 {
            close_fd_logged(client_sock);
            continue;
        }

        let route = parse_http_route(&req_buf[..nread]);
        let mut resp_buf = [0u8; RESPONSE_BUF_CAP];
        let mut tmpl_buf = [0u8; TEMPLATE_BUF_CAP];
        let resp_len = dispatch_route(route, &mut tmpl_buf, &mut resp_buf);

        if let Err(rc) = tcp_send_all(client_sock, &resp_buf[..resp_len]) {
            log_errno("response_send", rc);
        }
        close_fd_logged(client_sock);

        if route == HttpRoute::Shutdown {
            write_stdout("WASM Web Server Shutdown Cleanly.\n");
            close_fd_logged(server_sock);
            exit_process(0);
        }
    }
}
