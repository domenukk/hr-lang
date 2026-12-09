//! WASI Preview 3 (P3), template engine host functions, and host function dispatch table.

use alloc::vec::Vec;

use wasmparser::ValType::{I32, I64};

use super::{
    ctx, host_func_in_module, validate_tcp_bind_addr, validate_tcp_connect_addr, validate_tcp_port,
    wasi_args_get, wasi_args_sizes_get, wasi_clock_res_get, wasi_clock_time_get, wasi_environ_get,
    wasi_environ_sizes_get, wasi_fd_close, wasi_fd_datasync, wasi_fd_fdstat_get,
    wasi_fd_filestat_get, wasi_fd_prestat_dir_name, wasi_fd_prestat_get, wasi_fd_read,
    wasi_fd_readdir, wasi_fd_seek, wasi_fd_sync, wasi_fd_tell, wasi_fd_write,
    wasi_path_create_directory, wasi_path_open, wasi_path_remove_directory, wasi_path_unlink_file,
    wasi_poll_oneoff, wasi_proc_exit, wasi_random_get, wasi_sched_yield, WasiFdKind, WasiFdRights,
    ERRNO_BADF, ERRNO_FAULT, ERRNO_INVAL, ERRNO_NOBUFS, ERRNO_SUCCESS,
};
use crate::{
    platform,
    translate::{HostFunc, ImportModule},
};

// ── WASI Preview 3 (P3) host function implementations ───────────────────────

/// P3 monotonic-clock: now(result_ptr: i32) -> i32
pub(super) extern "C" fn wasi_p3_clock_now(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 8) > c.memory_size {
        return ERRNO_FAULT;
    }
    let timestamp = crate::wasi_p3::clocks::monotonic::now();
    c.write_u64(result_ptr as u32, timestamp);
    ERRNO_SUCCESS
}

/// P3 monotonic-clock: resolution(result_ptr: i32) -> i32
pub(super) extern "C" fn wasi_p3_clock_resolution(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 8) > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u64(result_ptr as u32, 1);
    ERRNO_SUCCESS
}

/// P3 random: get-random-u64(result_ptr: i32) -> i32
pub(super) extern "C" fn wasi_p3_get_random_u64(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 8) > c.memory_size {
        return ERRNO_FAULT;
    }
    let val = crate::wasi_p3::random::random::get_random_u64();
    c.write_u64(result_ptr as u32, val);
    ERRNO_SUCCESS
}

/// P3 random: get-random-bytes(buf_ptr: i32, buf_len: i32) -> i32
pub(super) extern "C" fn wasi_p3_get_random_bytes(buf_ptr: i32, buf_len: i32) -> i32 {
    let c = ctx();
    if buf_ptr < 0 || buf_len < 0 || (buf_ptr as u64 + buf_len as u64) > c.memory_size {
        return ERRNO_FAULT;
    }
    let ptr = c.mem_ptr_mut(buf_ptr as u32, buf_len as u64);
    let buf = unsafe { core::slice::from_raw_parts_mut(ptr, buf_len as usize) };
    crate::wasi_p3::random::fill_csprng_bytes(buf);
    ERRNO_SUCCESS
}

// ── WASI P3: CLI host functions ─────────────────────────────────────────────

pub(super) extern "C" fn wasi_p3_get_stdin(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u32(result_ptr as u32, 0);
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_p3_get_stdout(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u32(result_ptr as u32, 1);
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_p3_get_stderr(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u32(result_ptr as u32, 2);
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_p3_get_environment(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u32(result_ptr as u32, 0);
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_p3_get_arguments(argc_ptr: i32, argv_buf_size_ptr: i32) -> i32 {
    wasi_args_sizes_get(argc_ptr, argv_buf_size_ptr)
}

pub(super) extern "C" fn wasi_p3_exit(rval: i32) -> ! {
    wasi_proc_exit(rval)
}

// ── WASI P3: Filesystem host functions ──────────────────────────────────────

pub(super) extern "C" fn wasi_p3_open_at(
    fd: i32,
    dirflags: i32,
    path_ptr: i32,
    path_len: i32,
    oflags: i32,
    fs_rights_base: i64,
    fs_rights_inheriting: i64,
    fdflags: i32,
    opened_fd_ptr: i32,
) -> i32 {
    wasi_path_open(
        fd,
        dirflags,
        path_ptr,
        path_len,
        oflags,
        fs_rights_base,
        fs_rights_inheriting,
        fdflags,
        opened_fd_ptr,
    )
}

pub(super) extern "C" fn wasi_p3_stat(fd: i32, filestat_ptr: i32) -> i32 {
    wasi_fd_filestat_get(fd, filestat_ptr)
}

pub(super) extern "C" fn wasi_p3_read_directory(fd: i32) -> i32 {
    match ctx().lookup_fd(fd, WasiFdRights::NONE) {
        Ok(entry) if entry.kind == WasiFdKind::PreopenDir => ERRNO_SUCCESS,
        _ => ERRNO_BADF,
    }
}

pub(super) extern "C" fn wasi_p3_get_directories(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 9) > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u32(result_ptr as u32, 3);
    c.write_u32(result_ptr as u32 + 4, 1);
    unsafe {
        *c.mem_ptr_mut(result_ptr as u32 + 8, 1) = b'/';
    }
    ERRNO_SUCCESS
}

// ── WASI P3: HTTP & TCP socket host functions ───────────────────────────────

pub(super) extern "C" fn wasi_p3_http_handle(_request_ptr: i32) -> i32 {
    if !ctx().net_policy.allows_any_network() {
        return super::ERRNO_NOTCAPABLE;
    }
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_p3_tcp_create(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    if !c.net_policy.allows_any_network() {
        return super::ERRNO_NOTCAPABLE;
    }
    let raw_fd = platform::tcp_socket_create();
    if raw_fd < 0 {
        return ERRNO_BADF;
    }
    let Ok(host_fd) = i32::try_from(raw_fd) else {
        platform::debug(b"[WASI-P3] tcp_socket_create returned out-of-range host fd\n");
        return ERRNO_BADF;
    };
    match c.register_host_fd(
        host_fd,
        WasiFdKind::TcpSocket,
        WasiFdRights::TCP_SOCKET_DEFAULT,
        true,
    ) {
        Ok(guest_fd) => {
            c.write_u32(result_ptr as u32, guest_fd as u32);
            ERRNO_SUCCESS
        }
        Err(errno) => {
            let rc = platform::fd_close(host_fd);
            if rc < 0 {
                platform::debug(b"[WASI-P3] failed to close socket after FD table exhaustion\n");
            }
            errno
        }
    }
}

pub(super) extern "C" fn wasi_p3_tcp_bind(socket: i32, addr: i32, port: i32) -> i32 {
    let c = ctx();
    let valid_port = match validate_tcp_port(port) {
        Ok(p) => p,
        Err(errno) => return errno,
    };
    let host_fd = match c.lookup_tcp_socket(socket, WasiFdRights::SOCK_BIND) {
        Ok(fd) => fd,
        Err(errno) => return errno,
    };
    let effective_addr = match validate_tcp_bind_addr(c.net_policy, addr as u32) {
        Ok(a) => a,
        Err(errno) => return errno,
    };
    let result = platform::tcp_bind(host_fd, effective_addr, valid_port);
    if result < 0 {
        ERRNO_BADF
    } else {
        ERRNO_SUCCESS
    }
}

pub(super) extern "C" fn wasi_p3_tcp_listen(socket: i32, backlog: i32) -> i32 {
    if backlog < 0 {
        return ERRNO_INVAL;
    }
    let c = ctx();
    let host_fd = match c.lookup_tcp_socket(socket, WasiFdRights::SOCK_LISTEN) {
        Ok(fd) => fd,
        Err(errno) => return errno,
    };
    let result = platform::tcp_listen(host_fd, backlog);
    if result < 0 {
        ERRNO_BADF
    } else {
        ERRNO_SUCCESS
    }
}

pub(super) extern "C" fn wasi_p3_tcp_accept(socket: i32, result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    let listener_host_fd = match c.lookup_tcp_socket(socket, WasiFdRights::SOCK_ACCEPT) {
        Ok(fd) => fd,
        Err(errno) => return errno,
    };
    let accepted = platform::tcp_accept(listener_host_fd);
    if accepted < 0 {
        return ERRNO_BADF;
    }
    let Ok(client_host_fd) = i32::try_from(accepted) else {
        platform::debug(b"[WASI-P3] tcp_accept returned out-of-range host fd\n");
        return ERRNO_BADF;
    };
    match c.register_host_fd(
        client_host_fd,
        WasiFdKind::TcpSocket,
        WasiFdRights::TCP_STREAM_DEFAULT,
        true,
    ) {
        Ok(guest_fd) => {
            c.write_u32(result_ptr as u32, guest_fd as u32);
            ERRNO_SUCCESS
        }
        Err(errno) => {
            let rc = platform::fd_close(client_host_fd);
            if rc < 0 {
                platform::debug(b"[WASI-P3] failed to close accepted socket on table exhaustion\n");
            }
            errno
        }
    }
}

pub(super) extern "C" fn wasi_p3_tcp_connect(socket: i32, addr: i32, port: i32) -> i32 {
    let c = ctx();
    let valid_port = match validate_tcp_port(port) {
        Ok(p) => p,
        Err(errno) => return errno,
    };
    let host_fd = match c.lookup_tcp_socket(socket, WasiFdRights::SOCK_CONNECT) {
        Ok(fd) => fd,
        Err(errno) => return errno,
    };
    if let Err(errno) = validate_tcp_connect_addr(c.net_policy, addr as u32) {
        return errno;
    }
    let result = platform::tcp_connect(host_fd, addr as u32, valid_port);
    if result < 0 {
        ERRNO_BADF
    } else {
        ERRNO_SUCCESS
    }
}

pub(super) extern "C" fn wasi_p3_tcp_send(socket: i32, buf_ptr: i32, buf_len: i32) -> i32 {
    let c = ctx();
    if buf_ptr < 0 || buf_len < 0 {
        return -ERRNO_FAULT;
    }
    let Some(buf_end) = (buf_ptr as u32 as u64).checked_add(buf_len as u32 as u64) else {
        return -ERRNO_FAULT;
    };
    if buf_end > c.memory_size {
        return -ERRNO_FAULT;
    }
    let host_fd = match c.lookup_tcp_socket(socket, WasiFdRights::SOCK_SEND) {
        Ok(fd) => fd,
        Err(errno) => return -errno,
    };
    let capped_len = (buf_len as u32).min(super::MAX_WASI_SINGLE_IO_BYTES);
    let data = unsafe {
        core::slice::from_raw_parts(
            c.mem_ptr(buf_ptr as u32, capped_len as u64),
            capped_len as usize,
        )
    };
    platform::tcp_send(host_fd, data) as i32
}

pub(super) extern "C" fn wasi_p3_tcp_recv(
    socket: i32,
    buf_ptr: i32,
    buf_len: i32,
    nread_ptr: i32,
) -> i32 {
    let c = ctx();
    if buf_ptr < 0 || buf_len < 0 || nread_ptr < 0 {
        return ERRNO_FAULT;
    }
    let Some(buf_end) = (buf_ptr as u32 as u64).checked_add(buf_len as u32 as u64) else {
        return ERRNO_FAULT;
    };
    let Some(nread_end) = (nread_ptr as u32 as u64).checked_add(4) else {
        return ERRNO_FAULT;
    };
    if buf_end > c.memory_size || nread_end > c.memory_size {
        return ERRNO_FAULT;
    }
    let host_fd = match c.lookup_tcp_socket(socket, WasiFdRights::SOCK_RECV) {
        Ok(fd) => fd,
        Err(errno) => return errno,
    };
    let capped_len = (buf_len as u32).min(super::MAX_WASI_SINGLE_IO_BYTES);
    let buf = unsafe {
        core::slice::from_raw_parts_mut(
            c.mem_ptr_mut(buf_ptr as u32, capped_len as u64),
            capped_len as usize,
        )
    };
    let result = platform::tcp_recv(host_fd, buf);
    if result < 0 {
        c.write_u32(nread_ptr as u32, 0);
        return ERRNO_BADF;
    }
    let got = (result as u64).min(capped_len as u64) as u32;
    c.write_u32(nread_ptr as u32, got);
    ERRNO_SUCCESS
}

// ── Template engine host functions ──────────────────────────────────────────

pub(super) extern "C" fn wasi_tmpl_parse(src_ptr: i32, src_len: i32, result_ptr: i32) -> i32 {
    let c = ctx();
    if src_ptr < 0
        || src_len < 0
        || (src_ptr as u64 + src_len as u64) > c.memory_size
        || result_ptr < 0
        || (result_ptr as u64 + 4) > c.memory_size
    {
        return ERRNO_FAULT;
    }
    let src_bytes = unsafe {
        core::slice::from_raw_parts(c.mem_ptr(src_ptr as u32, src_len as u64), src_len as usize)
    };
    let source = match core::str::from_utf8(src_bytes) {
        Ok(s) => s,
        Err(err) => {
            let msg = alloc::format!("[tmpl] invalid UTF-8 source: {err}\n");
            platform::debug(msg.as_bytes());
            return -1;
        }
    };
    let handle = crate::wasi_p3::tmpl::template_parse(source);
    c.write_u32(result_ptr as u32, handle as u32);
    if handle >= 0 {
        ERRNO_SUCCESS
    } else {
        -1
    }
}

pub(super) extern "C" fn wasi_tmpl_ctx_new(result_ptr: i32) -> i32 {
    let c = ctx();
    if result_ptr < 0 || (result_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    let handle = crate::wasi_p3::tmpl::context_new();
    c.write_u32(result_ptr as u32, handle as u32);
    if handle >= 0 {
        ERRNO_SUCCESS
    } else {
        -1
    }
}

pub(super) extern "C" fn wasi_tmpl_ctx_set_str(
    ctx_handle: i32,
    key_ptr: i32,
    key_len: i32,
    val_ptr: i32,
    val_len: i32,
) -> i32 {
    let c = ctx();
    if key_ptr < 0
        || key_len < 0
        || (key_ptr as u64 + key_len as u64) > c.memory_size
        || val_ptr < 0
        || val_len < 0
        || (val_ptr as u64 + val_len as u64) > c.memory_size
    {
        return ERRNO_FAULT;
    }
    let key_bytes = unsafe {
        core::slice::from_raw_parts(c.mem_ptr(key_ptr as u32, key_len as u64), key_len as usize)
    };
    let val_bytes = unsafe {
        core::slice::from_raw_parts(c.mem_ptr(val_ptr as u32, val_len as u64), val_len as usize)
    };
    let key = match core::str::from_utf8(key_bytes) {
        Ok(s) => s,
        Err(err) => {
            let msg = alloc::format!("[tmpl] invalid UTF-8 key: {err}\n");
            platform::debug(msg.as_bytes());
            return -1;
        }
    };
    let val = match core::str::from_utf8(val_bytes) {
        Ok(s) => s,
        Err(err) => {
            let msg = alloc::format!("[tmpl] invalid UTF-8 value: {err}\n");
            platform::debug(msg.as_bytes());
            return -1;
        }
    };
    crate::wasi_p3::tmpl::context_set_str(ctx_handle, key, val)
}

pub(super) extern "C" fn wasi_tmpl_render(
    tmpl_handle: i32,
    ctx_handle: i32,
    buf_ptr: i32,
    buf_cap: i32,
    len_ptr: i32,
) -> i32 {
    let c = ctx();
    if buf_cap < 0 {
        return ERRNO_INVAL;
    }
    if buf_ptr < 0 || len_ptr < 0 {
        return ERRNO_FAULT;
    }
    let Some(buf_end) = (buf_ptr as u32 as u64).checked_add(buf_cap as u32 as u64) else {
        return ERRNO_FAULT;
    };
    let Some(len_end) = (len_ptr as u32 as u64).checked_add(4) else {
        return ERRNO_FAULT;
    };
    if buf_end > c.memory_size || len_end > c.memory_size {
        return ERRNO_FAULT;
    }
    match crate::wasi_p3::tmpl::template_render(tmpl_handle, ctx_handle) {
        Ok(rendered) => {
            let bytes = rendered.as_bytes();
            if bytes.len() > buf_cap as usize {
                return ERRNO_NOBUFS;
            }
            if !bytes.is_empty() {
                let dst = unsafe {
                    core::slice::from_raw_parts_mut(
                        c.mem_ptr_mut(buf_ptr as u32, bytes.len() as u64),
                        bytes.len(),
                    )
                };
                dst.copy_from_slice(bytes);
            }
            c.write_u32(len_ptr as u32, bytes.len() as u32);
            ERRNO_SUCCESS
        }
        Err(err) => {
            let msg = alloc::format!("[tmpl] render error: {err}\n");
            platform::debug(msg.as_bytes());
            c.write_u32(len_ptr as u32, 0);
            -1
        }
    }
}

pub(super) extern "C" fn wasi_tmpl_free(handle: i32) -> i32 {
    crate::wasi_p3::tmpl::template_free(handle);
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_tmpl_ctx_free(handle: i32) -> i32 {
    crate::wasi_p3::tmpl::context_free(handle);
    ERRNO_SUCCESS
}

// ── Host function table ─────────────────────────────────────────────────────

macro_rules! host_fn_addr {
    ($f:expr) => {
        $f as *const () as u64
    };
}

fn p1_func(
    name: &'static str,
    addr: u64,
    params: &[wasmparser::ValType],
    results: &[wasmparser::ValType],
) -> HostFunc {
    host_func_in_module(ImportModule::WasiPreview1, name, addr, params, results)
}

fn p3_func(
    wasi_prefix: &'static str,
    name: &'static str,
    addr: u64,
    params: &[wasmparser::ValType],
    results: &[wasmparser::ValType],
) -> HostFunc {
    host_func_in_module(
        ImportModule::WasiNamespace(wasi_prefix),
        name,
        addr,
        params,
        results,
    )
}

fn append_wasi_p1_core_host_functions(out: &mut Vec<HostFunc>) {
    out.extend([
        p1_func(
            "args_get",
            host_fn_addr!(wasi_args_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "args_sizes_get",
            host_fn_addr!(wasi_args_sizes_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "environ_get",
            host_fn_addr!(wasi_environ_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "environ_sizes_get",
            host_fn_addr!(wasi_environ_sizes_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "clock_time_get",
            host_fn_addr!(wasi_clock_time_get),
            &[I32, I64, I32],
            &[I32],
        ),
        p1_func("fd_close", host_fn_addr!(wasi_fd_close), &[I32], &[I32]),
        p1_func(
            "fd_fdstat_get",
            host_fn_addr!(wasi_fd_fdstat_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "fd_filestat_get",
            host_fn_addr!(wasi_fd_filestat_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "fd_prestat_get",
            host_fn_addr!(wasi_fd_prestat_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "fd_prestat_dir_name",
            host_fn_addr!(wasi_fd_prestat_dir_name),
            &[I32, I32, I32],
            &[I32],
        ),
        p1_func(
            "fd_read",
            host_fn_addr!(wasi_fd_read),
            &[I32, I32, I32, I32],
            &[I32],
        ),
        p1_func(
            "fd_seek",
            host_fn_addr!(wasi_fd_seek),
            &[I32, I64, I32, I32],
            &[I32],
        ),
        p1_func(
            "fd_write",
            host_fn_addr!(wasi_fd_write),
            &[I32, I32, I32, I32],
            &[I32],
        ),
        p1_func(
            "path_open",
            host_fn_addr!(wasi_path_open),
            &[I32, I32, I32, I32, I32, I64, I64, I32, I32],
            &[I32],
        ),
        p1_func("proc_exit", host_fn_addr!(wasi_proc_exit), &[I32], &[]),
        p1_func(
            "random_get",
            host_fn_addr!(wasi_random_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func(
            "clock_res_get",
            host_fn_addr!(wasi_clock_res_get),
            &[I32, I32],
            &[I32],
        ),
        p1_func("sched_yield", host_fn_addr!(wasi_sched_yield), &[], &[I32]),
        p1_func(
            "poll_oneoff",
            host_fn_addr!(wasi_poll_oneoff),
            &[I32, I32, I32, I32],
            &[I32],
        ),
        p1_func(
            "fd_readdir",
            host_fn_addr!(wasi_fd_readdir),
            &[I32, I32, I32, I64, I32],
            &[I32],
        ),
        p1_func(
            "path_create_directory",
            host_fn_addr!(wasi_path_create_directory),
            &[I32, I32, I32],
            &[I32],
        ),
        p1_func(
            "path_remove_directory",
            host_fn_addr!(wasi_path_remove_directory),
            &[I32, I32, I32],
            &[I32],
        ),
        p1_func(
            "path_unlink_file",
            host_fn_addr!(wasi_path_unlink_file),
            &[I32, I32, I32],
            &[I32],
        ),
        p1_func("fd_sync", host_fn_addr!(wasi_fd_sync), &[I32], &[I32]),
        p1_func(
            "fd_datasync",
            host_fn_addr!(wasi_fd_datasync),
            &[I32],
            &[I32],
        ),
        p1_func("fd_tell", host_fn_addr!(wasi_fd_tell), &[I32, I32], &[I32]),
    ]);
}

fn append_wasi_p3_and_tmpl_host_functions(out: &mut Vec<HostFunc>) {
    const NS_CLOCKS: &str = "wasi:clocks";
    const NS_RANDOM: &str = "wasi:random";
    const NS_CLI: &str = "wasi:cli";
    const NS_FS: &str = "wasi:filesystem";
    const NS_HTTP: &str = "wasi:http";
    const NS_SOCKETS: &str = "wasi:sockets";
    const NS_TMPL: &str = "wasi:tmpl";

    out.extend([
        p3_func(
            NS_CLOCKS,
            "now",
            host_fn_addr!(wasi_p3_clock_now),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_CLOCKS,
            "resolution",
            host_fn_addr!(wasi_p3_clock_resolution),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_RANDOM,
            "get-random-u64",
            host_fn_addr!(wasi_p3_get_random_u64),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_RANDOM,
            "get-random-bytes",
            host_fn_addr!(wasi_p3_get_random_bytes),
            &[I32, I32],
            &[I32],
        ),
        p3_func(
            NS_CLI,
            "get-stdin",
            host_fn_addr!(wasi_p3_get_stdin),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_CLI,
            "get-stdout",
            host_fn_addr!(wasi_p3_get_stdout),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_CLI,
            "get-stderr",
            host_fn_addr!(wasi_p3_get_stderr),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_CLI,
            "get-environment",
            host_fn_addr!(wasi_p3_get_environment),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_CLI,
            "get-arguments",
            host_fn_addr!(wasi_p3_get_arguments),
            &[I32, I32],
            &[I32],
        ),
        p3_func(NS_CLI, "p3-exit", host_fn_addr!(wasi_p3_exit), &[I32], &[]),
        p3_func(
            NS_FS,
            "open-at",
            host_fn_addr!(wasi_p3_open_at),
            &[I32, I32, I32, I32, I32, I64, I64, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_FS,
            "stat",
            host_fn_addr!(wasi_p3_stat),
            &[I32, I32],
            &[I32],
        ),
        p3_func(
            NS_FS,
            "read-directory",
            host_fn_addr!(wasi_p3_read_directory),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_FS,
            "get-directories",
            host_fn_addr!(wasi_p3_get_directories),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_HTTP,
            "handle",
            host_fn_addr!(wasi_p3_http_handle),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_SOCKETS,
            "create-tcp-socket",
            host_fn_addr!(wasi_p3_tcp_create),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_SOCKETS,
            "bind",
            host_fn_addr!(wasi_p3_tcp_bind),
            &[I32, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_SOCKETS,
            "listen",
            host_fn_addr!(wasi_p3_tcp_listen),
            &[I32, I32],
            &[I32],
        ),
        p3_func(
            NS_SOCKETS,
            "accept",
            host_fn_addr!(wasi_p3_tcp_accept),
            &[I32, I32],
            &[I32],
        ),
        p3_func(
            NS_SOCKETS,
            "connect",
            host_fn_addr!(wasi_p3_tcp_connect),
            &[I32, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_SOCKETS,
            "send",
            host_fn_addr!(wasi_p3_tcp_send),
            &[I32, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_SOCKETS,
            "recv",
            host_fn_addr!(wasi_p3_tcp_recv),
            &[I32, I32, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_TMPL,
            "tmpl-parse",
            host_fn_addr!(wasi_tmpl_parse),
            &[I32, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_TMPL,
            "tmpl-ctx-new",
            host_fn_addr!(wasi_tmpl_ctx_new),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_TMPL,
            "tmpl-ctx-set-str",
            host_fn_addr!(wasi_tmpl_ctx_set_str),
            &[I32, I32, I32, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_TMPL,
            "tmpl-render",
            host_fn_addr!(wasi_tmpl_render),
            &[I32, I32, I32, I32, I32],
            &[I32],
        ),
        p3_func(
            NS_TMPL,
            "tmpl-free",
            host_fn_addr!(wasi_tmpl_free),
            &[I32],
            &[I32],
        ),
        p3_func(
            NS_TMPL,
            "tmpl-ctx-free",
            host_fn_addr!(wasi_tmpl_ctx_free),
            &[I32],
            &[I32],
        ),
    ]);
}

/// Build the complete list of WASI host functions (P1 + P3).
pub fn wasi_host_functions() -> Vec<HostFunc> {
    let mut out = Vec::with_capacity(56);
    append_wasi_p1_core_host_functions(&mut out);
    append_wasi_p3_and_tmpl_host_functions(&mut out);
    out
}
