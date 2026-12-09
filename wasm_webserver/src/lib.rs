//! Shared WASI Preview 1 + Preview 3 TCP, HTTP framing, and template bindings for HR-OS WASM apps.

pub const ERRNO_SUCCESS: i32 = 0;
pub const ERRNO_INVAL: i32 = 28;
pub const STDOUT_FD: i32 = 1;
pub const STDERR_FD: i32 = 2;

pub const ANY_IPV4: i32 = 0;
pub const LOOPBACK_IPV4: i32 = 0x7F00_0001;
pub const DEFAULT_WASM_SERVER_PORT: i32 = 8080;
pub const DEFAULT_HR_SERVER_PORT: i32 = 9090;
pub const DEFAULT_LISTEN_BACKLOG: i32 = 16;

pub const SHUTDOWN_CTRL_HEADER_LOWER: &[u8] = b"x-wasm-control";
pub const SHUTDOWN_CTRL_VALUE: &[u8] = b"local-shutdown";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpRoute {
    Root,
    Health,
    Template,
    Shutdown,
    BadRequest,
    MethodNotAllowed,
    Forbidden,
    NotFound,
}

#[repr(C)]
pub struct WasiCiovec {
    pub buf: *const u8,
    pub buf_len: usize,
}

#[link(wasm_import_module = "wasi_snapshot_preview1")]
extern "C" {
    #[link_name = "fd_write"]
    fn raw_fd_write(fd: i32, iovs: *const WasiCiovec, iovs_len: i32, nwritten: *mut usize) -> i32;

    #[link_name = "fd_close"]
    fn raw_fd_close(fd: i32) -> i32;

    #[link_name = "proc_exit"]
    fn raw_proc_exit(code: i32) -> !;

    #[link_name = "create-tcp-socket"]
    fn raw_create_tcp_socket(result_ptr: *mut i32) -> i32;

    #[link_name = "bind"]
    fn raw_bind(socket: i32, addr: i32, port: i32) -> i32;

    #[link_name = "listen"]
    fn raw_listen(socket: i32, backlog: i32) -> i32;

    #[link_name = "accept"]
    fn raw_accept(socket: i32, result_ptr: *mut i32) -> i32;

    #[link_name = "connect"]
    fn raw_connect(socket: i32, addr: i32, port: i32) -> i32;

    #[link_name = "send"]
    fn raw_send(socket: i32, buf_ptr: *const u8, buf_len: i32) -> i32;

    #[link_name = "recv"]
    fn raw_recv(socket: i32, buf_ptr: *mut u8, buf_len: i32, nread_ptr: *mut i32) -> i32;

    #[link_name = "tmpl-parse"]
    fn raw_tmpl_parse(src_ptr: *const u8, src_len: i32, result_ptr: *mut i32) -> i32;

    #[link_name = "tmpl-ctx-new"]
    fn raw_tmpl_ctx_new(result_ptr: *mut i32) -> i32;

    #[link_name = "tmpl-ctx-set-str"]
    fn raw_tmpl_ctx_set_str(
        ctx_handle: i32,
        key_ptr: *const u8,
        key_len: i32,
        val_ptr: *const u8,
        val_len: i32,
    ) -> i32;

    #[link_name = "tmpl-render"]
    fn raw_tmpl_render(
        tmpl_handle: i32,
        ctx_handle: i32,
        buf_ptr: *mut u8,
        buf_cap: i32,
        len_ptr: *mut i32,
    ) -> i32;

    #[link_name = "tmpl-free"]
    fn raw_tmpl_free(handle: i32) -> i32;

    #[link_name = "tmpl-ctx-free"]
    fn raw_tmpl_ctx_free(handle: i32) -> i32;
}

pub fn write_fd(fd: i32, bytes: &[u8]) {
    let iov = WasiCiovec {
        buf: bytes.as_ptr(),
        buf_len: bytes.len(),
    };
    let mut nwritten = 0usize;
    let rc = unsafe { raw_fd_write(fd, &iov, 1, &mut nwritten) };
    if rc != ERRNO_SUCCESS && fd != STDERR_FD {
        let err_iov = WasiCiovec {
            buf: b"[WASM-ERR] fd_write failed\n".as_ptr(),
            buf_len: 27,
        };
        let mut err_written = 0usize;
        let _stderr_rc = unsafe { raw_fd_write(STDERR_FD, &err_iov, 1, &mut err_written) };
    }
}

pub fn write_stdout(msg: &str) {
    write_fd(STDOUT_FD, msg.as_bytes());
}

pub fn write_stderr(msg: &str) {
    write_fd(STDERR_FD, msg.as_bytes());
}

pub fn log_errno(context: &str, errno: i32) {
    write_stderr("[WASM-ERR] ");
    write_stderr(context);
    write_stderr(" errno=");
    let mut num_buf = [0u8; 16];
    let formatted = format_i32(errno, &mut num_buf);
    write_fd(STDERR_FD, formatted);
    write_stderr("\n");
}

pub fn close_fd(fd: i32) -> Result<(), i32> {
    let rc = unsafe { raw_fd_close(fd) };
    if rc == ERRNO_SUCCESS {
        Ok(())
    } else {
        log_errno("fd_close", rc);
        Err(rc)
    }
}

pub fn close_fd_logged(fd: i32) {
    if let Err(rc) = close_fd(fd) {
        log_errno("close_fd_logged", rc);
    }
}

pub fn exit_process(code: i32) -> ! {
    unsafe { raw_proc_exit(code) }
}

pub fn tcp_create() -> Result<i32, i32> {
    let mut fd = -1i32;
    let rc = unsafe { raw_create_tcp_socket(&mut fd) };
    if rc == ERRNO_SUCCESS && fd >= 0 {
        Ok(fd)
    } else {
        log_errno("create-tcp-socket", rc);
        Err(rc)
    }
}

pub fn tcp_bind(socket: i32, addr: i32, port: i32) -> Result<(), i32> {
    let rc = unsafe { raw_bind(socket, addr, port) };
    if rc == ERRNO_SUCCESS {
        Ok(())
    } else {
        log_errno("bind", rc);
        Err(rc)
    }
}

pub fn tcp_listen(socket: i32, backlog: i32) -> Result<(), i32> {
    let rc = unsafe { raw_listen(socket, backlog) };
    if rc == ERRNO_SUCCESS {
        Ok(())
    } else {
        log_errno("listen", rc);
        Err(rc)
    }
}

pub fn tcp_accept(socket: i32) -> Result<i32, i32> {
    let mut client_fd = -1i32;
    let rc = unsafe { raw_accept(socket, &mut client_fd) };
    if rc == ERRNO_SUCCESS && client_fd >= 0 {
        Ok(client_fd)
    } else {
        log_errno("accept", rc);
        Err(rc)
    }
}

pub fn tcp_connect(socket: i32, addr: i32, port: i32) -> Result<(), i32> {
    let rc = unsafe { raw_connect(socket, addr, port) };
    if rc == ERRNO_SUCCESS {
        Ok(())
    } else {
        log_errno("connect", rc);
        Err(rc)
    }
}

pub fn tcp_send_all(socket: i32, data: &[u8]) -> Result<usize, i32> {
    let mut offset = 0usize;
    while offset < data.len() {
        let remaining = &data[offset..];
        let sent = unsafe { raw_send(socket, remaining.as_ptr(), remaining.len() as i32) };
        if sent <= 0 {
            log_errno("send", sent);
            return Err(sent);
        }
        offset += sent as usize;
    }
    Ok(offset)
}

pub fn tcp_recv_buf(socket: i32, buf: &mut [u8]) -> Result<usize, i32> {
    let mut nread = 0i32;
    let rc = unsafe { raw_recv(socket, buf.as_mut_ptr(), buf.len() as i32, &mut nread) };
    if rc == ERRNO_SUCCESS && nread >= 0 {
        Ok(nread as usize)
    } else {
        log_errno("recv", rc);
        Err(rc)
    }
}

fn free_tmpl_handles(ctx_handle: Option<i32>, tmpl_handle: i32) {
    if let Some(ch) = ctx_handle {
        let rc = unsafe { raw_tmpl_ctx_free(ch) };
        if rc != ERRNO_SUCCESS {
            log_errno("tmpl-ctx-free", rc);
        }
    }
    let trc = unsafe { raw_tmpl_free(tmpl_handle) };
    if trc != ERRNO_SUCCESS {
        log_errno("tmpl-free", trc);
    }
}

pub fn render_os_template(
    template_src: &str,
    vars: &[(&str, &str)],
    out: &mut [u8],
) -> Result<usize, i32> {
    let Ok(buf_cap) = i32::try_from(out.len()) else {
        return Err(ERRNO_INVAL);
    };
    let mut tmpl_handle = -1i32;
    let parse_rc = unsafe {
        raw_tmpl_parse(
            template_src.as_ptr(),
            template_src.len() as i32,
            &mut tmpl_handle,
        )
    };
    if parse_rc != ERRNO_SUCCESS || tmpl_handle < 0 {
        log_errno("tmpl-parse", parse_rc);
        return Err(parse_rc);
    }

    let mut ctx_handle = -1i32;
    let ctx_rc = unsafe { raw_tmpl_ctx_new(&mut ctx_handle) };
    if ctx_rc != ERRNO_SUCCESS || ctx_handle < 0 {
        free_tmpl_handles(None, tmpl_handle);
        log_errno("tmpl-ctx-new", ctx_rc);
        return Err(ctx_rc);
    }

    for &(key, val) in vars {
        let set_rc = unsafe {
            raw_tmpl_ctx_set_str(
                ctx_handle,
                key.as_ptr(),
                key.len() as i32,
                val.as_ptr(),
                val.len() as i32,
            )
        };
        if set_rc != ERRNO_SUCCESS {
            free_tmpl_handles(Some(ctx_handle), tmpl_handle);
            log_errno("tmpl-ctx-set-str", set_rc);
            return Err(set_rc);
        }
    }

    let mut rendered_len = 0i32;
    let render_rc = unsafe {
        raw_tmpl_render(
            tmpl_handle,
            ctx_handle,
            out.as_mut_ptr(),
            buf_cap,
            &mut rendered_len,
        )
    };
    free_tmpl_handles(Some(ctx_handle), tmpl_handle);

    if render_rc == ERRNO_SUCCESS && rendered_len >= 0 && (rendered_len as usize) <= out.len() {
        Ok(rendered_len as usize)
    } else {
        log_errno("tmpl-render", render_rc);
        Err(render_rc)
    }
}

fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = s.split_first() {
        if first == b' ' || first == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    while let Some((&last, rest)) = s.split_last() {
        if last == b' ' || last == b'\t' || last == b'\r' {
            s = rest;
        } else {
            break;
        }
    }
    s
}

fn has_header_ci(request: &[u8], name_lower: &[u8], expected_val: &[u8]) -> bool {
    let mut pos = 0usize;
    // Skip request line
    while pos < request.len() && request[pos] != b'\n' {
        pos += 1;
    }
    if pos < request.len() {
        pos += 1;
    }
    while pos < request.len() {
        let line_start = pos;
        while pos < request.len() && request[pos] != b'\n' {
            pos += 1;
        }
        let line = trim_ascii(&request[line_start..pos]);
        if pos < request.len() {
            pos += 1;
        }
        if line.is_empty() {
            break;
        }
        if let Some(colon) = line.iter().position(|&b| b == b':') {
            let key = trim_ascii(&line[..colon]);
            let val = trim_ascii(&line[colon + 1..]);
            if key.eq_ignore_ascii_case(name_lower) && val == expected_val {
                return true;
            }
        }
    }
    false
}

/// Parse an HTTP/1.x request line, rejecting malformed lines lacking valid method/path/version
/// spaces with [`HttpRoute::BadRequest`] and requiring `POST` + control header on `/shutdown`.
pub fn parse_http_route(request: &[u8]) -> HttpRoute {
    let line_end = match request.iter().position(|&b| b == b'\r' || b == b'\n') {
        Some(pos) => pos,
        None => request.len(),
    };
    let req_line = &request[..line_end];

    let Some(first_sp) = req_line.iter().position(|&b| b == b' ') else {
        return HttpRoute::BadRequest;
    };
    let method = &req_line[..first_sp];
    if method.is_empty() || !method.iter().all(|b| b.is_ascii_uppercase()) {
        return HttpRoute::BadRequest;
    }

    let after_method = &req_line[first_sp + 1..];
    let Some(second_sp) = after_method.iter().position(|&b| b == b' ') else {
        return HttpRoute::BadRequest;
    };
    let raw_target = &after_method[..second_sp];
    let version = &after_method[second_sp + 1..];
    if raw_target.is_empty()
        || raw_target[0] != b'/'
        || raw_target.contains(&0)
        || !version.starts_with(b"HTTP/1.")
        || version.len() != 8
        || !version[7].is_ascii_digit()
    {
        return HttpRoute::BadRequest;
    }

    let path = match raw_target.iter().position(|&b| b == b'?') {
        Some(q) => &raw_target[..q],
        None => raw_target,
    };

    match path {
        b"/" | b"/index.html" => HttpRoute::Root,
        b"/health" => HttpRoute::Health,
        b"/template" => HttpRoute::Template,
        b"/shutdown" => {
            if method != b"POST" {
                HttpRoute::MethodNotAllowed
            } else if has_header_ci(request, SHUTDOWN_CTRL_HEADER_LOWER, SHUTDOWN_CTRL_VALUE) {
                HttpRoute::Shutdown
            } else {
                HttpRoute::Forbidden
            }
        }
        _ => HttpRoute::NotFound,
    }
}

fn append_bytes(dst: &mut [u8], cursor: &mut usize, src: &[u8]) {
    let available = dst.len().saturating_sub(*cursor);
    let count = available.min(src.len());
    dst[*cursor..*cursor + count].copy_from_slice(&src[..count]);
    *cursor += count;
}

/// Format an HTTP/1.1 response into `out`, setting `Content-Length` to the exact
/// number of body bytes actually written into `out` (even if truncated by `out.len()`).
pub fn build_http_response_in_slice(
    status_line: &[u8],
    content_type: &[u8],
    body: &[u8],
    out: &mut [u8],
) -> usize {
    let fixed_header_overhead = b"HTTP/1.1 ".len()
        + status_line.len()
        + b"\r\nContent-Type: ".len()
        + content_type.len()
        + b"\r\nContent-Length: ".len()
        + b"\r\nConnection: close\r\n\r\n".len();

    let mut len_buf = [0u8; 20];
    let initial_digits = format_usize(body.len(), &mut len_buf).len();
    if fixed_header_overhead + 1 > out.len() {
        return 0;
    }

    let mut actual_body_len = body.len().min(
        out.len()
            .saturating_sub(fixed_header_overhead + initial_digits),
    );
    // Recompute digit width for `actual_body_len` so header + digits + body never exceeds `out.len()`.
    let final_digits_len = format_usize(actual_body_len, &mut len_buf).len();
    actual_body_len = body.len().min(
        out.len()
            .saturating_sub(fixed_header_overhead + final_digits_len),
    );
    let len_digits = format_usize(actual_body_len, &mut len_buf);

    let mut cursor = 0usize;
    append_bytes(out, &mut cursor, b"HTTP/1.1 ");
    append_bytes(out, &mut cursor, status_line);
    append_bytes(out, &mut cursor, b"\r\nContent-Type: ");
    append_bytes(out, &mut cursor, content_type);
    append_bytes(out, &mut cursor, b"\r\nContent-Length: ");
    append_bytes(out, &mut cursor, len_digits);
    append_bytes(out, &mut cursor, b"\r\nConnection: close\r\n\r\n");
    append_bytes(out, &mut cursor, &body[..actual_body_len]);
    cursor
}

pub fn format_usize(mut val: usize, buf: &mut [u8; 20]) -> &[u8] {
    if val == 0 {
        buf[19] = b'0';
        return &buf[19..20];
    }
    let mut pos = buf.len();
    while val > 0 {
        pos -= 1;
        buf[pos] = b'0' + (val % 10) as u8;
        val /= 10;
    }
    &buf[pos..]
}

pub fn format_i32(val: i32, buf: &mut [u8; 16]) -> &[u8] {
    if val == 0 {
        buf[15] = b'0';
        return &buf[15..16];
    }
    let negative = val < 0;
    let mut abs = if negative {
        (val as i64).unsigned_abs() as u32
    } else {
        val as u32
    };
    let mut pos = buf.len();
    while abs > 0 {
        pos -= 1;
        buf[pos] = b'0' + (abs % 10) as u8;
        abs /= 10;
    }
    if negative {
        pos -= 1;
        buf[pos] = b'-';
    }
    &buf[pos..]
}

pub fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.len() < needle.len() {
        return false;
    }
    let mut i = 0usize;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wasm_webserver_request_validation_and_shutdown_guard() {
        assert_eq!(parse_http_route(b"GARBAGE\r\n\r\n"), HttpRoute::BadRequest);
        assert_eq!(parse_http_route(b"GET\r\n\r\n"), HttpRoute::BadRequest);
        assert_eq!(
            parse_http_route(b"GET noslash HTTP/1.1\r\n\r\n"),
            HttpRoute::BadRequest
        );
        assert_eq!(
            parse_http_route(b"GET / HTTP/2.0\r\n\r\n"),
            HttpRoute::BadRequest
        );
        assert_eq!(
            parse_http_route(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
            HttpRoute::Root
        );
        assert_eq!(
            parse_http_route(b"GET /shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
            HttpRoute::MethodNotAllowed
        );
        assert_eq!(
            parse_http_route(b"POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"),
            HttpRoute::Forbidden
        );
        assert_eq!(
            parse_http_route(
                b"POST /shutdown HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Wasm-Control: local-shutdown\r\n\r\n"
            ),
            HttpRoute::Shutdown
        );
    }

    #[test]
    fn test_wasm_webserver_content_length_matches_truncated_slice() {
        let mut small_out = [0u8; 110];
        let large_body = [b'X'; 200];
        let written =
            build_http_response_in_slice(b"200 OK", b"text/plain", &large_body, &mut small_out);
        let text = core::str::from_utf8(&small_out[..written]).unwrap();
        let (hdrs, body) = text.split_once("\r\n\r\n").unwrap();
        let cl_line = hdrs
            .lines()
            .find(|l| l.starts_with("Content-Length: "))
            .unwrap();
        let declared_len: usize = cl_line["Content-Length: ".len()..].parse().unwrap();
        assert_eq!(declared_len, body.len());
    }
}
