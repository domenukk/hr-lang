//! Shared in-process HR-OS kernel socket table, loopback TCP ring bus,
//! WASI platform host shims (`hr_platform_*`), and Cranelift JIT runners
//! for `hr_wasm` + `hr-codegen-cl` end-to-end integration tests.

use std::{
    collections::VecDeque,
    ffi::CStr,
    path::{Path, PathBuf},
    process::Command,
    ptr, slice,
    sync::{
        atomic::{AtomicU64, Ordering},
        Condvar, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};

use hr_codegen_cl::{compile_jit_at, hr_jit_register_symbol, SymbolTable};
use hr_wasm::runtime::{get_active_task_context, wasm_longjmp, PROC_EXIT_JMP_BUF};

// ── Named Constants ─────────────────────────────────────────────────────────

pub const SOCKET_FD_BASE: i64 = 100;
const MAX_SOCKETS: usize = 32;
const MAX_LOOPBACK_PAIRS: usize = 8;
const LOOPBACK_RING_CAP: usize = 4096;

const STDOUT_FD: i32 = 1;
const STDERR_FD: i32 = 2;

const ERRNO_EBADF: i64 = -9;
const ERRNO_ENFILE: i64 = -23;
const ERRNO_ESPIPE: i64 = -29;
const ERRNO_ENOENT: i64 = -2;
const ERRNO_EOPNOTSUPP: i64 = -95;
const ERRNO_ENOTCONN: i64 = -107;
const ERRNO_ETIMEDOUT: i64 = -110;
pub const ERRNO_ECONNREFUSED: i64 = -111;

pub const WASM_SERVER_PORT: u16 = 8080;
pub const HR_SERVER_PORT: u16 = 9090;
pub const CONCURRENT_STRESS_PORT: u16 = 7070;
pub const UNBOUND_TEST_PORT: u16 = 9999;

pub const WASM_CODE_REGION_BYTES: usize = 4 * 1024 * 1024;
pub const WASM_MEM_REGION_BYTES: usize = 8 * 1024 * 1024;
pub const HR_CODE_REGION_BYTES: usize = 256 * 1024;

const IO_WAIT_TIMEOUT: Duration = Duration::from_secs(10);
const LISTEN_READY_TIMEOUT: Duration = Duration::from_secs(10);

const HOST_TRIPLE_STR: &str = "x86_64-unknown-none";
const WASM_TARGET_TRIPLE: &str = "wasm32-wasip1";
pub const WASM_SERVER_BIN_NAME: &str = "wasm_webserver.wasm";
pub const WASM_CLIENT_BIN_NAME: &str = "wasm_http_client.wasm";

// ── Strong Socket & Loopback State Types ────────────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SocketState {
    Closed,
    Created,
    Bound,
    Listening,
    Established,
}

#[derive(Clone, Copy, Debug)]
struct KernelSocketSlot {
    state: SocketState,
    port: u16,
}

impl Default for KernelSocketSlot {
    fn default() -> Self {
        Self {
            state: SocketState::Closed,
            port: 0,
        }
    }
}

struct LoopbackPair {
    active: bool,
    accepted: bool,
    client_closed: bool,
    server_closed: bool,
    port: u16,
    listener_fd: i64,
    server_fd: i64,
    client_fd: i64,
    c2s: VecDeque<u8>,
    s2c: VecDeque<u8>,
}

impl Default for LoopbackPair {
    fn default() -> Self {
        Self {
            active: false,
            accepted: false,
            client_closed: false,
            server_closed: false,
            port: 0,
            listener_fd: -1,
            server_fd: -1,
            client_fd: -1,
            c2s: VecDeque::with_capacity(LOOPBACK_RING_CAP),
            s2c: VecDeque::with_capacity(LOOPBACK_RING_CAP),
        }
    }
}

impl LoopbackPair {
    fn matches_client_side(&self, fd: i64) -> bool {
        !self.client_closed && fd == self.client_fd
    }

    fn matches_server_side(&self, fd: i64) -> bool {
        !self.server_closed && (fd == self.server_fd || (!self.accepted && fd == self.listener_fd))
    }

    fn reclaim_if_closed(&mut self) {
        if self.client_closed && self.server_closed {
            self.c2s.clear();
            self.s2c.clear();
            self.active = false;
        }
    }
}

struct KernelNetBus {
    sockets: [KernelSocketSlot; MAX_SOCKETS],
    pairs: [LoopbackPair; MAX_LOOPBACK_PAIRS],
}

impl KernelNetBus {
    fn new() -> Self {
        Self {
            sockets: std::array::from_fn(|_| KernelSocketSlot::default()),
            pairs: std::array::from_fn(|_| LoopbackPair::default()),
        }
    }

    fn alloc_socket(&mut self) -> Result<usize, i64> {
        for (idx, slot) in self.sockets.iter_mut().enumerate() {
            if slot.state == SocketState::Closed {
                slot.state = SocketState::Created;
                slot.port = 0;
                return Ok(idx);
            }
        }
        Err(ERRNO_ENFILE)
    }

    fn alloc_pair(&mut self) -> Result<usize, i64> {
        for (idx, pair) in self.pairs.iter_mut().enumerate() {
            if !pair.active {
                *pair = LoopbackPair::default();
                return Ok(idx);
            }
        }
        Err(ERRNO_ENFILE)
    }

    fn socket_idx(fd: i64) -> Option<usize> {
        if fd < SOCKET_FD_BASE {
            return None;
        }
        let idx = (fd - SOCKET_FD_BASE) as usize;
        (idx < MAX_SOCKETS).then_some(idx)
    }

    fn active_pairs_for_port(&self, port: u16) -> usize {
        self.pairs
            .iter()
            .filter(|pair| pair.active && pair.port == port)
            .count()
    }

    fn is_port_listening(&self, port: u16) -> bool {
        self.sockets
            .iter()
            .any(|s| s.state == SocketState::Listening && s.port == port)
    }
}

struct SyncKernelNet {
    inner: Mutex<KernelNetBus>,
    cv: Condvar,
}

static KERNEL_NET: LazyLock<SyncKernelNet> = LazyLock::new(|| SyncKernelNet {
    inner: Mutex::new(KernelNetBus::new()),
    cv: Condvar::new(),
});

static CONSOLE_LOG: LazyLock<Mutex<Vec<u8>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static MONOTONIC_NS: AtomicU64 = AtomicU64::new(1_000_000);

/// Serializes scenarios that mutate `hr_wasm`'s single-instance `PROC_EXIT_JMP_BUF`
/// and `ACTIVE_TASK_CTX` globals when Cargo runs `--test-threads=2`.
pub static WASM_RUNTIME_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

fn append_console_bytes(bytes: &[u8]) {
    match CONSOLE_LOG.lock() {
        Ok(mut guard) => guard.extend_from_slice(bytes),
        Err(poisoned) => {
            eprintln!("[TEST-WARN] CONSOLE_LOG mutex poisoned: {poisoned}");
            poisoned.into_inner().extend_from_slice(bytes);
        }
    }
}

pub fn console_offset() -> usize {
    match CONSOLE_LOG.lock() {
        Ok(guard) => guard.len(),
        Err(poisoned) => {
            eprintln!("[TEST-WARN] CONSOLE_LOG mutex poisoned: {poisoned}");
            poisoned.into_inner().len()
        }
    }
}

pub fn console_text_since(offset: usize) -> String {
    match CONSOLE_LOG.lock() {
        Ok(guard) => String::from_utf8_lossy(&guard[offset..]).into_owned(),
        Err(poisoned) => {
            eprintln!("[TEST-WARN] CONSOLE_LOG mutex poisoned: {poisoned}");
            let inner = poisoned.into_inner();
            String::from_utf8_lossy(&inner[offset..]).into_owned()
        }
    }
}

pub fn active_loopback_pairs_on_port(port: u16) -> usize {
    KERNEL_NET
        .inner
        .lock()
        .unwrap_or_else(|e| panic!("KERNEL_NET mutex poisoned: {e}"))
        .active_pairs_for_port(port)
}

pub fn wait_until_port_listening(port: u16) {
    let deadline = Instant::now() + LISTEN_READY_TIMEOUT;
    let mut bus = KERNEL_NET
        .inner
        .lock()
        .unwrap_or_else(|e| panic!("KERNEL_NET mutex poisoned: {e}"));
    while !bus.is_port_listening(port) {
        let now = Instant::now();
        assert!(
            now < deadline,
            "timed out waiting for server to listen on port {port}"
        );
        let remaining = deadline.saturating_duration_since(now);
        let (next_bus, _) = KERNEL_NET
            .cv
            .wait_timeout(bus, remaining)
            .unwrap_or_else(|e| panic!("KERNEL_NET condvar poisoned: {e}"));
        bus = next_bus;
    }
}

// ── RAII Page-Aligned Memory Mapping for Cranelift JIT & Wasm Linear Memory ─

pub struct MmapRegion {
    ptr: *mut u8,
    len: usize,
}

unsafe impl Send for MmapRegion {}
unsafe impl Sync for MmapRegion {}

impl MmapRegion {
    pub fn new_rw(len: usize) -> Self {
        let raw = unsafe {
            libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        assert_ne!(
            raw,
            libc::MAP_FAILED,
            "mmap({len}) failed for JIT/WASM region"
        );
        Self {
            ptr: raw.cast::<u8>(),
            len,
        }
    }

    pub fn new_rwx(len: usize) -> Self {
        let raw = unsafe {
            libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        assert_ne!(
            raw,
            libc::MAP_FAILED,
            "mmap({len}, RW) failed for in-kernel JIT code region"
        );
        Self {
            ptr: raw.cast::<u8>(),
            len,
        }
    }

    pub fn addr(&self) -> u64 {
        self.ptr as u64
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn make_rx(&self) {
        let rc = unsafe {
            libc::mprotect(
                self.ptr.cast::<libc::c_void>(),
                self.len,
                libc::PROT_READ | libc::PROT_EXEC,
            )
        };
        assert_eq!(rc, 0, "mprotect(PROT_READ | PROT_EXEC) failed: rc={rc}");
    }
}

impl Drop for MmapRegion {
    fn drop(&mut self) {
        let rc = unsafe { libc::munmap(self.ptr.cast::<libc::c_void>(), self.len) };
        if rc != 0 {
            eprintln!(
                "[TEST-WARN] munmap({:p}, {}) failed with rc={rc}",
                self.ptr, self.len
            );
        }
    }
}

// ── `hr_platform_*` Host Implementations (Kernel Platform ABI for `hr_wasm`) ─

#[no_mangle]
pub unsafe extern "C" fn hr_platform_serial_write(buf: *const u8, len: usize) {
    if !buf.is_null() && len > 0 {
        append_console_bytes(slice::from_raw_parts(buf, len));
    }
}

#[no_mangle]
pub extern "C" fn hr_platform_serial_read(_buf: *mut u8, _max_len: usize) -> usize {
    0
}

#[no_mangle]
pub unsafe extern "C" fn hr_platform_fd_write(fd: i32, buf: *const u8, len: usize) -> i64 {
    if fd == STDOUT_FD || fd == STDERR_FD {
        if !buf.is_null() && len > 0 {
            append_console_bytes(slice::from_raw_parts(buf, len));
        }
        return len as i64;
    }
    if i64::from(fd) >= SOCKET_FD_BASE {
        return hr_tcp_send(i64::from(fd), buf as i64, len as i64);
    }
    ERRNO_EBADF
}

#[no_mangle]
pub unsafe extern "C" fn hr_platform_fd_read(fd: i32, buf: *mut u8, max_len: usize) -> i64 {
    if i64::from(fd) >= SOCKET_FD_BASE {
        return hr_tcp_recv(i64::from(fd), buf as i64, max_len as i64);
    }
    0
}

#[no_mangle]
pub extern "C" fn hr_platform_fd_close(fd: i32) -> i64 {
    if i64::from(fd) >= SOCKET_FD_BASE {
        return hr_tcp_close(i64::from(fd));
    }
    0
}

#[no_mangle]
pub extern "C" fn hr_platform_fd_seek(_fd: i32, _offset: i64, _whence: i32) -> i64 {
    ERRNO_ESPIPE
}

#[no_mangle]
pub extern "C" fn hr_platform_fd_filestat(_fd: i32, _size_out: *mut u64) -> i32 {
    -1
}

#[no_mangle]
pub extern "C" fn hr_platform_path_open(_path: *const u8) -> i64 {
    ERRNO_ENOENT
}

#[no_mangle]
pub extern "C" fn hr_platform_clock_monotonic() -> u64 {
    MONOTONIC_NS.fetch_add(1_000, Ordering::Relaxed)
}

#[no_mangle]
pub unsafe extern "C" fn hr_platform_random(buf: *mut u8, len: usize) -> usize {
    if !buf.is_null() {
        for i in 0..len {
            *buf.add(i) = ((i as u8).wrapping_mul(31)).wrapping_add(17);
        }
    }
    len
}

#[no_mangle]
pub unsafe extern "C" fn hr_platform_exit(code: i32) -> ! {
    let task_ctx = get_active_task_context();
    if !task_ctx.is_null() && !(*task_ctx).wasi_ctx.is_null() {
        (*(*task_ctx).wasi_ctx).exit_code = code;
        (*(*task_ctx).wasi_ctx).exited = true;
    }
    let jump_val = if code == 0 { 1 } else { i64::from(code) };
    wasm_longjmp(ptr::addr_of!(PROC_EXIT_JMP_BUF), jump_val)
}

static DEBUG_LINE_BUF: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

#[no_mangle]
pub unsafe extern "C" fn hr_platform_debug(msg: *const u8, len: usize) {
    if msg.is_null() || len == 0 {
        return;
    }
    let text = String::from_utf8_lossy(slice::from_raw_parts(msg, len));
    let mut buf = match DEBUG_LINE_BUF.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    buf.push_str(&text);
    while let Some(nl) = buf.find('\n') {
        let line: String = buf.drain(..=nl).collect();
        if line.contains("FAIL") || line.contains("err") || line.contains("unhandled") {
            eprint!("{line}");
        }
    }
}

#[no_mangle]
pub extern "C" fn hr_platform_debug_num(val: i64) {
    let mut buf = match DEBUG_LINE_BUF.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    buf.push_str(&val.to_string());
}

#[no_mangle]
pub extern "C" fn hr_platform_tcp_socket_create() -> i64 {
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in socket_create: {e}");
            return ERRNO_EBADF;
        }
    };
    match bus.alloc_socket() {
        Ok(idx) => SOCKET_FD_BASE + idx as i64,
        Err(err) => err,
    }
}

#[no_mangle]
pub extern "C" fn hr_platform_tcp_bind(fd: i32, _addr: u32, port: u16) -> i64 {
    let Some(idx) = KernelNetBus::socket_idx(i64::from(fd)) else {
        return ERRNO_EBADF;
    };
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in bind: {e}");
            return ERRNO_EBADF;
        }
    };
    if bus.sockets[idx].state == SocketState::Closed {
        return ERRNO_EBADF;
    }
    bus.sockets[idx].port = port;
    bus.sockets[idx].state = SocketState::Bound;
    0
}

#[no_mangle]
pub extern "C" fn hr_platform_tcp_listen(fd: i32, _backlog: i32) -> i64 {
    let Some(idx) = KernelNetBus::socket_idx(i64::from(fd)) else {
        return ERRNO_EBADF;
    };
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in listen: {e}");
            return ERRNO_EBADF;
        }
    };
    if bus.sockets[idx].state == SocketState::Closed {
        return ERRNO_EBADF;
    }
    bus.sockets[idx].state = SocketState::Listening;
    KERNEL_NET.cv.notify_all();
    0
}

#[no_mangle]
pub extern "C" fn hr_platform_tcp_accept(fd: i32) -> i64 {
    hr_tcp_accept(i64::from(fd))
}

#[no_mangle]
pub extern "C" fn hr_platform_tcp_connect(fd: i32, _addr: u32, port: u16) -> i64 {
    hr_tcp_connect_fd(i64::from(fd), i64::from(port))
}

#[no_mangle]
pub unsafe extern "C" fn hr_platform_tcp_send(fd: i32, buf: *const u8, len: usize) -> i64 {
    hr_tcp_send(i64::from(fd), buf as i64, len as i64)
}

#[no_mangle]
pub unsafe extern "C" fn hr_platform_tcp_recv(fd: i32, buf: *mut u8, len: usize) -> i64 {
    hr_tcp_recv(i64::from(fd), buf as i64, len as i64)
}

#[no_mangle]
pub extern "C" fn hr_platform_udp_socket_create() -> i64 {
    ERRNO_EOPNOTSUPP
}

#[no_mangle]
pub extern "C" fn hr_platform_udp_bind(_fd: i32, _addr: u32, _port: u16) -> i64 {
    ERRNO_EOPNOTSUPP
}

#[no_mangle]
pub extern "C" fn hr_platform_udp_sendto(
    _fd: i32,
    _buf: *const u8,
    _len: usize,
    _addr: u32,
    _port: u16,
) -> i64 {
    ERRNO_EOPNOTSUPP
}

#[no_mangle]
pub extern "C" fn hr_platform_udp_recvfrom(_fd: i32, _buf: *mut u8, _max_len: usize) -> i64 {
    ERRNO_EOPNOTSUPP
}

#[no_mangle]
pub extern "C" fn hr_platform_heap_used() -> usize {
    0
}

// ── HR-OS Kernel TCP & Runtime FFI Symbols (Called by Compiled HR-Lang Apps) ─

#[no_mangle]
pub extern "C" fn hr_tcp_listen(port: i64) -> i64 {
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in hr_tcp_listen: {e}");
            return ERRNO_EBADF;
        }
    };
    let idx = match bus.alloc_socket() {
        Ok(idx) => idx,
        Err(err) => return err,
    };
    bus.sockets[idx].port = port as u16;
    bus.sockets[idx].state = SocketState::Listening;
    KERNEL_NET.cv.notify_all();
    SOCKET_FD_BASE + idx as i64
}

#[no_mangle]
pub extern "C" fn hr_tcp_accept(listener_fd: i64) -> i64 {
    let Some(idx) = KernelNetBus::socket_idx(listener_fd) else {
        return ERRNO_EBADF;
    };
    let deadline = Instant::now() + IO_WAIT_TIMEOUT;
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in hr_tcp_accept: {e}");
            return ERRNO_EBADF;
        }
    };
    loop {
        if bus.sockets[idx].state != SocketState::Listening {
            return ERRNO_EBADF;
        }
        for pair in &mut bus.pairs {
            if pair.active && !pair.accepted && pair.listener_fd == listener_fd {
                pair.accepted = true;
                let server_fd = pair.server_fd;
                KERNEL_NET.cv.notify_all();
                return server_fd;
            }
        }
        let now = Instant::now();
        if now >= deadline {
            eprintln!("[TCP-ERR] hr_tcp_accept({listener_fd}) timed out");
            return ERRNO_ETIMEDOUT;
        }
        let wait_dur = deadline.saturating_duration_since(now);
        match KERNEL_NET.cv.wait_timeout(bus, wait_dur) {
            Ok((next_bus, _)) => bus = next_bus,
            Err(e) => {
                eprintln!("[TCP-ERR] condvar poisoned in hr_tcp_accept: {e}");
                return ERRNO_EBADF;
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn hr_tcp_connect_fd(client_fd: i64, port: i64) -> i64 {
    let Some(client_idx) = KernelNetBus::socket_idx(client_fd) else {
        return ERRNO_EBADF;
    };
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in hr_tcp_connect_fd: {e}");
            return ERRNO_EBADF;
        }
    };
    if bus.sockets[client_idx].state == SocketState::Closed {
        return ERRNO_EBADF;
    }

    let target_port = port as u16;
    let Some(listener_idx) = bus
        .sockets
        .iter()
        .position(|s| s.state == SocketState::Listening && s.port == target_port)
    else {
        return ERRNO_ECONNREFUSED;
    };

    let server_idx = match bus.alloc_socket() {
        Ok(idx) => idx,
        Err(err) => return err,
    };
    let pair_idx = match bus.alloc_pair() {
        Ok(idx) => idx,
        Err(err) => {
            bus.sockets[server_idx].state = SocketState::Closed;
            return err;
        }
    };

    bus.sockets[client_idx].state = SocketState::Established;
    bus.sockets[client_idx].port = target_port;
    bus.sockets[server_idx].state = SocketState::Established;
    bus.sockets[server_idx].port = target_port;

    let listener_fd = SOCKET_FD_BASE + listener_idx as i64;
    let server_fd = SOCKET_FD_BASE + server_idx as i64;
    let pair = &mut bus.pairs[pair_idx];
    pair.active = true;
    pair.port = target_port;
    pair.listener_fd = listener_fd;
    pair.server_fd = server_fd;
    pair.client_fd = client_fd;

    KERNEL_NET.cv.notify_all();
    0
}

#[no_mangle]
pub extern "C" fn hr_tcp_connect(port: i64) -> i64 {
    let client_fd = hr_platform_tcp_socket_create();
    if client_fd < 0 {
        return client_fd;
    }
    let rc = hr_tcp_connect_fd(client_fd, port);
    if rc < 0 {
        if let Some(idx) = KernelNetBus::socket_idx(client_fd) {
            let mut bus = match KERNEL_NET.inner.lock() {
                Ok(guard) => guard,
                Err(poisoned) => {
                    eprintln!("[TCP-ERR] mutex poisoned in hr_tcp_connect cleanup: {poisoned}");
                    poisoned.into_inner()
                }
            };
            bus.sockets[idx].state = SocketState::Closed;
        }
        return rc;
    }
    client_fd
}

#[no_mangle]
pub unsafe extern "C" fn hr_tcp_send(fd: i64, buf: i64, len: i64) -> i64 {
    if len <= 0 || buf == 0 {
        return 0;
    }
    let data = slice::from_raw_parts(buf as *const u8, len as usize);
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in hr_tcp_send: {e}");
            return ERRNO_EBADF;
        }
    };
    for pair in &mut bus.pairs {
        if !pair.active {
            continue;
        }
        if pair.matches_client_side(fd) {
            if pair.server_closed {
                return ERRNO_ENOTCONN;
            }
            let room = LOOPBACK_RING_CAP.saturating_sub(pair.c2s.len());
            let count = room.min(data.len());
            pair.c2s.extend(&data[..count]);
            KERNEL_NET.cv.notify_all();
            return count as i64;
        }
        if pair.matches_server_side(fd) {
            if pair.client_closed {
                return ERRNO_ENOTCONN;
            }
            let room = LOOPBACK_RING_CAP.saturating_sub(pair.s2c.len());
            let count = room.min(data.len());
            pair.s2c.extend(&data[..count]);
            KERNEL_NET.cv.notify_all();
            return count as i64;
        }
    }
    ERRNO_ENOTCONN
}

#[no_mangle]
pub unsafe extern "C" fn hr_tcp_recv(fd: i64, buf: i64, max_len: i64) -> i64 {
    if max_len <= 0 || buf == 0 {
        return 0;
    }
    let out = slice::from_raw_parts_mut(buf as *mut u8, max_len as usize);
    let deadline = Instant::now() + IO_WAIT_TIMEOUT;
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in hr_tcp_recv: {e}");
            return ERRNO_EBADF;
        }
    };
    loop {
        let mut found_pair = false;
        for pair in &mut bus.pairs {
            if !pair.active {
                continue;
            }
            if pair.matches_client_side(fd) {
                found_pair = true;
                if !pair.s2c.is_empty() {
                    let count = out.len().min(pair.s2c.len());
                    for (slot, byte) in out.iter_mut().zip(pair.s2c.drain(..count)) {
                        *slot = byte;
                    }
                    pair.reclaim_if_closed();
                    KERNEL_NET.cv.notify_all();
                    return count as i64;
                }
                if pair.server_closed {
                    pair.reclaim_if_closed();
                    return 0;
                }
                break;
            }
            if pair.matches_server_side(fd) {
                found_pair = true;
                if !pair.c2s.is_empty() {
                    let count = out.len().min(pair.c2s.len());
                    for (slot, byte) in out.iter_mut().zip(pair.c2s.drain(..count)) {
                        *slot = byte;
                    }
                    pair.reclaim_if_closed();
                    KERNEL_NET.cv.notify_all();
                    return count as i64;
                }
                if pair.client_closed {
                    pair.reclaim_if_closed();
                    return 0;
                }
                break;
            }
        }
        if !found_pair {
            return ERRNO_ENOTCONN;
        }
        let now = Instant::now();
        if now >= deadline {
            eprintln!("[TCP-ERR] hr_tcp_recv({fd}) timed out");
            return ERRNO_ETIMEDOUT;
        }
        let wait_dur = deadline.saturating_duration_since(now);
        match KERNEL_NET.cv.wait_timeout(bus, wait_dur) {
            Ok((next_bus, _)) => bus = next_bus,
            Err(e) => {
                eprintln!("[TCP-ERR] condvar poisoned in hr_tcp_recv: {e}");
                return ERRNO_EBADF;
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn hr_tcp_close(fd: i64) -> i64 {
    let mut bus = match KERNEL_NET.inner.lock() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("[TCP-ERR] mutex poisoned in hr_tcp_close: {e}");
            return ERRNO_EBADF;
        }
    };
    let KernelNetBus { sockets, pairs, .. } = &mut *bus;
    if let Some(listener_idx) = KernelNetBus::socket_idx(fd) {
        if sockets[listener_idx].state == SocketState::Listening {
            sockets[listener_idx].state = SocketState::Closed;
            sockets[listener_idx].port = 0;
            for pair in pairs.iter_mut() {
                if pair.active && pair.listener_fd == fd {
                    pair.listener_fd = -1;
                    if !pair.accepted && !pair.server_closed {
                        pair.server_closed = true;
                        if let Some(s_idx) = KernelNetBus::socket_idx(pair.server_fd) {
                            sockets[s_idx].state = SocketState::Closed;
                            sockets[s_idx].port = 0;
                        }
                        pair.server_fd = -1;
                        pair.reclaim_if_closed();
                    }
                }
            }
            KERNEL_NET.cv.notify_all();
            return 0;
        }
    }
    for pair in pairs {
        if !pair.active {
            continue;
        }
        if pair.matches_client_side(fd) {
            pair.client_closed = true;
            pair.client_fd = -1;
            if let Some(idx) = KernelNetBus::socket_idx(fd) {
                sockets[idx].state = SocketState::Closed;
                sockets[idx].port = 0;
            }
            pair.reclaim_if_closed();
            KERNEL_NET.cv.notify_all();
            return 0;
        }
        if pair.matches_server_side(fd) {
            pair.server_closed = true;
            if fd == pair.server_fd {
                pair.server_fd = -1;
                if let Some(idx) = KernelNetBus::socket_idx(fd) {
                    sockets[idx].state = SocketState::Closed;
                    sockets[idx].port = 0;
                }
            }
            pair.reclaim_if_closed();
            KERNEL_NET.cv.notify_all();
            return 0;
        }
    }
    if let Some(idx) = KernelNetBus::socket_idx(fd) {
        sockets[idx].state = SocketState::Closed;
        sockets[idx].port = 0;
        KERNEL_NET.cv.notify_all();
        return 0;
    }
    ERRNO_EBADF
}

#[no_mangle]
pub unsafe extern "C" fn hr_malloc(size: i64) -> i64 {
    let alloc_len = size.max(1) as usize;
    libc::calloc(1, alloc_len) as i64
}

#[no_mangle]
pub unsafe extern "C" fn hr_free(ptr_addr: i64) {
    if ptr_addr != 0 {
        libc::free(ptr_addr as *mut libc::c_void);
    }
}

#[no_mangle]
pub unsafe extern "C" fn hr_str_len(s: i64) -> i64 {
    if s == 0 {
        return 0;
    }
    CStr::from_ptr(s as *const libc::c_char).to_bytes().len() as i64
}

#[no_mangle]
pub unsafe extern "C" fn hr_str_concat(lhs: i64, rhs: i64) -> i64 {
    let left = if lhs == 0 {
        &[][..]
    } else {
        CStr::from_ptr(lhs as *const libc::c_char).to_bytes()
    };
    let right = if rhs == 0 {
        &[][..]
    } else {
        CStr::from_ptr(rhs as *const libc::c_char).to_bytes()
    };
    let total = left.len() + right.len();
    let dst = libc::calloc(1, total + 1).cast::<u8>();
    assert!(!dst.is_null(), "calloc failed in hr_str_concat");
    ptr::copy_nonoverlapping(left.as_ptr(), dst, left.len());
    ptr::copy_nonoverlapping(right.as_ptr(), dst.add(left.len()), right.len());
    *dst.add(total) = 0;
    dst as i64
}

#[no_mangle]
pub unsafe extern "C" fn hr_print_str(s: i64) {
    if s != 0 {
        let bytes = CStr::from_ptr(s as *const libc::c_char).to_bytes();
        append_console_bytes(bytes);
    }
}

#[no_mangle]
pub extern "C" fn hr_print_int(val: i64) {
    append_console_bytes(val.to_string().as_bytes());
}

// ── Test Execution Helpers (Cranelift HR-Lang JIT + Cranelift WASM JIT) ─────

pub fn build_hr_symbol_table() -> SymbolTable {
    let mut syms = SymbolTable::new();
    syms.add("hr_tcp_listen", hr_tcp_listen as *const () as u64);
    syms.add("hr_tcp_accept", hr_tcp_accept as *const () as u64);
    syms.add("hr_tcp_connect", hr_tcp_connect as *const () as u64);
    syms.add("hr_tcp_connect_fd", hr_tcp_connect_fd as *const () as u64);
    syms.add("hr_tcp_send", hr_tcp_send as *const () as u64);
    syms.add("hr_tcp_recv", hr_tcp_recv as *const () as u64);
    syms.add("hr_tcp_close", hr_tcp_close as *const () as u64);
    syms.add("hr_malloc", hr_malloc as *const () as u64);
    syms.add("hr_free", hr_free as *const () as u64);
    syms.add("hr_str_len", hr_str_len as *const () as u64);
    syms.add("hr_str_concat", hr_str_concat as *const () as u64);
    syms.add("hr_print_str", hr_print_str as *const () as u64);
    syms.add("hr_print_int", hr_print_int as *const () as u64);
    syms.add(
        "hr_wasm_run",
        hr_wasm_run_loopback_for_test as *const () as u64,
    );
    syms
}

unsafe extern "C" fn hr_wasm_run_loopback_for_test(
    wasm_addr: i64,
    wasm_len: i64,
    code_addr: i64,
    code_len: i64,
    mem_addr: i64,
    mem_len: i64,
) -> i64 {
    if wasm_addr <= 0
        || code_addr <= 0
        || mem_addr <= 0
        || wasm_len <= 0
        || code_len <= 0
        || mem_len <= 0
    {
        return -1;
    }
    let wasm = core::slice::from_raw_parts(wasm_addr as *const u8, wasm_len as usize);
    match hr_wasm::runtime::run_wasm_with_net_policy(
        wasm,
        (code_addr as u64, code_len as usize),
        (mem_addr as u64, mem_len as usize),
        hr_wasm::wasi::WasiNetPolicy::LOOPBACK_ONLY,
    ) {
        Ok(res) => res.exit_code as i64,
        Err(err) => {
            eprintln!("[WASM-HARNESS] run_wasm_with_net_policy failed: {err}");
            -2
        }
    }
}

pub fn register_global_hr_jit_symbols() {
    let syms = build_hr_symbol_table();
    for (name, &addr) in syms.iter() {
        let rc =
            unsafe { hr_jit_register_symbol(name.as_ptr() as i64, name.len() as i64, addr as i64) };
        assert_eq!(rc, 0, "hr_jit_register_symbol({name}) failed with rc={rc}");
    }
}

pub struct CompiledHrApp {
    code_region: MmapRegion,
}

impl CompiledHrApp {
    pub fn compile(source: &str) -> Self {
        let triple = HOST_TRIPLE_STR
            .parse()
            .unwrap_or_else(|e| panic!("invalid target triple {HOST_TRIPLE_STR}: {e}"));
        let syms = build_hr_symbol_table();
        let region = MmapRegion::new_rw(HR_CODE_REGION_BYTES);
        let code = compile_jit_at(source, triple, &syms, region.addr())
            .unwrap_or_else(|errs| panic!("HR-Lang JIT compilation failed: {errs:?}"));
        assert!(
            code.len() <= region.len(),
            "compiled HR-Lang code ({}) exceeds region ({})",
            code.len(),
            region.len()
        );
        unsafe {
            ptr::copy_nonoverlapping(code.as_ptr(), region.ptr, code.len());
        }
        region.make_rx();
        Self {
            code_region: region,
        }
    }

    pub fn run(&self) -> i64 {
        let entry: extern "C" fn() -> i64 =
            unsafe { std::mem::transmute(self.code_region.ptr as *const ()) };
        entry()
    }
}

pub fn resolve_wasm_binary_path(bin_name: &str) -> PathBuf {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_dir = manifest_dir.join("../wasm_webserver");
    let wasm_path = workspace_dir
        .join("target")
        .join(WASM_TARGET_TRIPLE)
        .join("release")
        .join(bin_name);
    if !wasm_path.exists() {
        let use_offline = std::env::var("CARGO_NET_OFFLINE").as_deref() == Ok("true")
            || manifest_dir.join("../target/.cargo_home_mirror").exists();
        let mut cmd = Command::new("cargo");
        cmd.env("RUSTUP_TOOLCHAIN", "stable").arg("build");
        if use_offline {
            cmd.arg("--offline");
        }
        let status = cmd
            .args(["--release", "--target", WASM_TARGET_TRIPLE, "-j", "2"])
            .current_dir(&workspace_dir)
            .status()
            .unwrap_or_else(|e| panic!("failed to invoke cargo build in wasm_webserver: {e}"));
        assert!(
            status.success(),
            "cargo build of wasm_webserver failed: {status}"
        );
    }
    wasm_path
}

pub fn execute_raw_wasm_module(wasm_bytes: &[u8]) -> i32 {
    assert_eq!(
        &wasm_bytes[..4],
        b"\0asm",
        "input must be raw WebAssembly bytecode with zero external preprocessing"
    );
    let code_region = MmapRegion::new_rwx(WASM_CODE_REGION_BYTES);
    let mem_region = MmapRegion::new_rw(WASM_MEM_REGION_BYTES);
    let res = unsafe {
        hr_wasm::runtime::run_wasm_with_net_policy(
            wasm_bytes,
            (code_region.addr(), code_region.len()),
            (mem_region.addr(), mem_region.len()),
            hr_wasm::wasi::WasiNetPolicy::LOOPBACK_ONLY,
        )
    }
    .unwrap_or_else(|err| panic!("hr_wasm::runtime::run_wasm_with_net_policy failed: {err}"));
    res.exit_code
}
