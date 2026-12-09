//! Platform abstraction layer for HR-OS.
//!
//! This module declares `extern "C"` functions that are implemented in
//! `runtime_nostd` and resolved at link time. This pattern avoids circular
//! Cargo dependencies while giving `hr_wasm` clean, arch-independent
//! access to hardware I/O.
//!
//! All arch-specific code (x86_64 serial I/O, aarch64 UART, TSC vs generic
//! timer, RDRAND vs software PRNG) lives in `runtime_nostd`. This module
//! only contains safe wrappers around the extern declarations.

// ── Extern declarations (resolved at link time from runtime_nostd) ──────────
//
// In production builds, these symbols are provided by runtime_nostd at kernel
// link time. In test builds, the `test_stubs` module below provides
// #[no_mangle] implementations so cargo test can link.

extern "C" {
    /// Write `len` bytes from `buf` to the serial console.
    fn hr_platform_serial_write(buf: *const u8, len: usize);

    /// Read up to `max_len` bytes from serial input.
    /// Returns the number of bytes read.
    fn hr_platform_serial_read(buf: *mut u8, max_len: usize) -> usize;

    /// Write `len` bytes from `buf` to a kernel file descriptor.
    /// Returns bytes written or negative error.
    fn hr_platform_fd_write(fd: i32, buf: *const u8, len: usize) -> i64;

    /// Read up to `max_len` bytes from a kernel file descriptor.
    /// Returns bytes read or negative error.
    fn hr_platform_fd_read(fd: i32, buf: *mut u8, max_len: usize) -> i64;

    /// Close a kernel file descriptor.
    fn hr_platform_fd_close(fd: i32) -> i64;

    /// Seek within a kernel file descriptor.
    /// Returns the new cursor position, or negative error.
    fn hr_platform_fd_seek(fd: i32, offset: i64, whence: i32) -> i64;

    /// Get file size for a kernel file descriptor.
    /// Writes the size to `size_out`. Returns 0 on success, negative on error.
    fn hr_platform_fd_filestat(fd: i32, size_out: *mut u64) -> i32;

    /// Open a file by null-terminated path. Returns fd or negative error.
    fn hr_platform_path_open(path: *const u8) -> i64;

    /// Get monotonic clock time in nanoseconds.
    fn hr_platform_clock_monotonic() -> u64;

    /// Fill `buf` with `len` random bytes. Returns bytes generated.
    fn hr_platform_random(buf: *mut u8, len: usize) -> usize;

    /// Terminate the current process.
    fn hr_platform_exit(code: i32) -> !;

    /// Write debug message to serial.
    fn hr_platform_debug(msg: *const u8, len: usize);

    /// Write debug number to serial.
    fn hr_platform_debug_num(val: i64);

    /// Create a TCP socket. Returns a socket fd or negative error.
    fn hr_platform_tcp_socket_create() -> i64;

    /// Bind a TCP socket to an IPv4 address and port.
    /// Returns 0 on success, negative on error.
    fn hr_platform_tcp_bind(fd: i32, addr: u32, port: u16) -> i64;

    /// Listen on a TCP socket with the given backlog.
    /// Returns 0 on success, negative on error.
    fn hr_platform_tcp_listen(fd: i32, backlog: i32) -> i64;

    /// Accept an incoming connection. Returns new socket fd or negative error.
    fn hr_platform_tcp_accept(fd: i32) -> i64;

    /// Connect to a remote IPv4 address and port.
    /// Returns 0 on success, negative on error.
    fn hr_platform_tcp_connect(fd: i32, addr: u32, port: u16) -> i64;

    /// Send data on a connected socket.
    /// Returns bytes sent, or negative error.
    fn hr_platform_tcp_send(fd: i32, buf: *const u8, len: usize) -> i64;

    /// Receive data from a connected socket.
    /// Returns bytes received, or negative error.
    fn hr_platform_tcp_recv(fd: i32, buf: *mut u8, len: usize) -> i64;

    /// Create a UDP socket. Returns a socket fd or negative error.
    fn hr_platform_udp_socket_create() -> i64;

    /// Bind a UDP socket to an IPv4 address and port.
    /// Returns 0 on success, negative on error.
    fn hr_platform_udp_bind(fd: i32, addr: u32, port: u16) -> i64;

    /// Send data to a remote IPv4 address and port via UDP.
    /// Returns bytes sent, or negative error.
    fn hr_platform_udp_sendto(fd: i32, buf: *const u8, len: usize, addr: u32, port: u16) -> i64;

    /// Receive data + verified remote `(src_ipv4_be, src_port)` from a UDP socket.
    /// Defaults to calling `hr_platform_udp_recvfrom` when sender address is unavailable.
    fn hr_platform_udp_recvfrom(fd: i32, buf: *mut u8, max_len: usize) -> i64;

    /// Get current heap usage in bytes (ALLOC_OFFSET).
    fn hr_platform_heap_used() -> usize;
}

// ── Safe wrappers ───────────────────────────────────────────────────────────

/// Write a byte slice to the serial console.
pub fn serial_write(data: &[u8]) {
    unsafe {
        hr_platform_serial_write(data.as_ptr(), data.len());
    }
}

/// Read bytes from serial input into `buf`. Returns bytes read.
pub fn serial_read(buf: &mut [u8]) -> usize {
    unsafe { hr_platform_serial_read(buf.as_mut_ptr(), buf.len()) }
}

/// Write data to a file descriptor. Returns bytes written or negative error.
pub fn fd_write(fd: i32, data: &[u8]) -> i64 {
    unsafe { hr_platform_fd_write(fd, data.as_ptr(), data.len()) }
}

/// Read data from a file descriptor. Returns bytes read or negative error.
pub fn fd_read(fd: i32, buf: &mut [u8]) -> i64 {
    unsafe { hr_platform_fd_read(fd, buf.as_mut_ptr(), buf.len()) }
}

/// Close a file descriptor.
pub fn fd_close(fd: i32) -> i64 {
    unsafe { hr_platform_fd_close(fd) }
}

/// Seek within a file descriptor. Returns new cursor position or negative error.
pub fn fd_seek(fd: i32, offset: i64, whence: i32) -> i64 {
    unsafe { hr_platform_fd_seek(fd, offset, whence) }
}

/// Get file size for a file descriptor. Returns 0 on success, negative on error.
pub fn fd_filestat(fd: i32, size_out: &mut u64) -> i32 {
    unsafe { hr_platform_fd_filestat(fd, size_out as *mut u64) }
}

/// Open a file by null-terminated path. Returns fd or negative error.
pub fn path_open(path: &[u8]) -> i64 {
    // path must be null-terminated
    unsafe { hr_platform_path_open(path.as_ptr()) }
}

/// Get monotonic clock time in nanoseconds.
pub fn clock_monotonic_ns() -> u64 {
    unsafe { hr_platform_clock_monotonic() }
}

/// Fill buffer with random bytes. Returns bytes generated.
pub fn random_fill(buf: &mut [u8]) -> usize {
    unsafe { hr_platform_random(buf.as_mut_ptr(), buf.len()) }
}

/// Terminate the current process with exit code.
pub fn exit(code: i32) -> ! {
    unsafe { hr_platform_exit(code) }
}

/// Write a debug message to serial (for diagnostics).
pub fn debug(msg: &[u8]) {
    unsafe {
        hr_platform_debug(msg.as_ptr(), msg.len());
    }
}

/// Write a debug number to serial.
pub fn debug_num(val: i64) {
    unsafe {
        hr_platform_debug_num(val);
    }
}

/// Create a TCP socket. Returns socket fd or negative error.
pub fn tcp_socket_create() -> i64 {
    unsafe { hr_platform_tcp_socket_create() }
}

/// Bind a TCP socket to an IPv4 address and port.
/// Returns 0 on success, negative on error.
pub fn tcp_bind(fd: i32, addr: u32, port: u16) -> i64 {
    unsafe { hr_platform_tcp_bind(fd, addr, port) }
}

/// Listen on a TCP socket with the given backlog.
/// Returns 0 on success, negative on error.
pub fn tcp_listen(fd: i32, backlog: i32) -> i64 {
    unsafe { hr_platform_tcp_listen(fd, backlog) }
}

/// Accept an incoming connection on a listening socket.
/// Returns a new socket fd, or negative error.
pub fn tcp_accept(fd: i32) -> i64 {
    unsafe { hr_platform_tcp_accept(fd) }
}

/// Connect a socket to a remote IPv4 address and port.
/// Returns 0 on success, negative on error.
pub fn tcp_connect(fd: i32, addr: u32, port: u16) -> i64 {
    unsafe { hr_platform_tcp_connect(fd, addr, port) }
}

/// Send data on a connected socket.
/// Returns bytes sent, or negative error.
pub fn tcp_send(fd: i32, data: &[u8]) -> i64 {
    unsafe { hr_platform_tcp_send(fd, data.as_ptr(), data.len()) }
}

/// Receive data from a connected socket into `buf`.
/// Returns bytes received, or negative error.
pub fn tcp_recv(fd: i32, buf: &mut [u8]) -> i64 {
    unsafe { hr_platform_tcp_recv(fd, buf.as_mut_ptr(), buf.len()) }
}

/// Create a UDP socket. Returns socket fd or negative error.
pub fn udp_socket_create() -> i64 {
    unsafe { hr_platform_udp_socket_create() }
}

/// Bind a UDP socket to an IPv4 address and port.
/// Returns 0 on success, negative on error.
pub fn udp_bind(fd: i32, addr: u32, port: u16) -> i64 {
    unsafe { hr_platform_udp_bind(fd, addr, port) }
}

/// Send data to a remote IPv4 address and port via UDP.
/// Returns bytes sent, or negative error.
pub fn udp_sendto(fd: i32, data: &[u8], addr: u32, port: u16) -> i64 {
    unsafe { hr_platform_udp_sendto(fd, data.as_ptr(), data.len(), addr, port) }
}

/// Receive data from a UDP socket into `buf`.
/// Returns bytes received, or negative error.
pub fn udp_recvfrom(fd: i32, buf: &mut [u8]) -> i64 {
    unsafe { hr_platform_udp_recvfrom(fd, buf.as_mut_ptr(), buf.len()) }
}

/// Receive a UDP datagram together with the peer's `(src_ipv4_be, src_port)`.
///
/// The kernel UDP stub does not expose peer `sockaddr_in` via `hr_platform_udp_recvfrom`, so
/// unless test hooks supply an explicit sender tuple, returns `(0, 0)` (rejected by strict DNS).
pub fn udp_recvfrom_addr(fd: i32, buf: &mut [u8]) -> Result<(usize, u32, u16), i64> {
    let n = udp_recvfrom(fd, buf);
    if n < 0 {
        return Err(n);
    }
    #[cfg(test)]
    {
        let src_ip = test_stubs::MOCK_UDP_SRC_IP.load(core::sync::atomic::Ordering::SeqCst);
        let src_port =
            test_stubs::MOCK_UDP_SRC_PORT.load(core::sync::atomic::Ordering::SeqCst) as u16;
        Ok((n as usize, src_ip, src_port))
    }
    #[cfg(not(test))]
    Ok((n as usize, 0, 0))
}

/// Get current heap usage in bytes.
pub fn heap_used() -> usize {
    unsafe { hr_platform_heap_used() }
}

// ── Test stubs (provide symbols so cargo test can link) ─────────────────────
//
// These are minimal no-op implementations that let pure-logic unit tests
// compile without the kernel's runtime_nostd library. Tests should NOT
// exercise code paths that actually call platform I/O.

#[cfg(test)]
pub(crate) mod test_stubs {
    use core::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};

    /// Test-only counter of platform I/O invocations on raw host FDs.
    pub static PLATFORM_FD_OP_CALLS: AtomicU32 = AtomicU32::new(0);
    /// Last host FD passed to `hr_platform_fd_close`.
    pub static LAST_CLOSED_HOST_FD: AtomicI32 = AtomicI32::new(-1);
    /// Count of `hr_platform_fd_close` calls observed in the active test window.
    pub static CLOSE_CALL_COUNT: AtomicU32 = AtomicU32::new(0);
    /// Optional simulated virtual file enabled for `wasi_p3::fs` and `wasi` seek/write tests.
    pub static MOCK_FILE_FD: AtomicI32 = AtomicI32::new(-1);
    pub static MOCK_FILE_CURSOR: AtomicI64 = AtomicI64::new(0);
    pub static MOCK_SEEK_COUNT: AtomicU32 = AtomicU32::new(0);
    pub static LAST_SEEK_OFFSET: AtomicI64 = AtomicI64::new(-1);
    pub static LAST_SEEK_WHENCE: AtomicI32 = AtomicI32::new(-1);
    /// Optional sink mode where `fd_write` accepts all bytes (for bounded multi-GiB iovec tests).
    pub static SINK_WRITE_ACCEPT_ALL: AtomicBool = AtomicBool::new(false);
    /// Optional mock file buffer (64 bytes) for offset=0 read/write round-trip verification.
    static mut MOCK_FILE_DATA: [u8; 64] = [0u8; 64];
    pub static MOCK_FILE_LEN: AtomicU32 = AtomicU32::new(0);
    /// Optional mock socket fd returned by `tcp_socket_create` (`-1` = disabled, default).
    pub static MOCK_NEXT_SOCKET_FD: AtomicI32 = AtomicI32::new(-1);
    pub static TCP_OP_CALLS: AtomicU32 = AtomicU32::new(0);
    pub static MOCK_UDP_SRC_IP: AtomicU32 = AtomicU32::new(0);
    pub static MOCK_UDP_SRC_PORT: AtomicU32 = AtomicU32::new(0);
    /// Last path passed to `hr_platform_path_open` (for sandbox-root confinement tests).
    static mut LAST_OPENED_PATH: [u8; 384] = [0u8; 384];
    pub static LAST_OPENED_PATH_LEN: AtomicU32 = AtomicU32::new(0);
    pub static MOCK_OPEN_RETURN_FD: AtomicI32 = AtomicI32::new(-1);

    pub fn last_opened_path_bytes() -> alloc::vec::Vec<u8> {
        let len = (LAST_OPENED_PATH_LEN.load(Ordering::SeqCst) as usize).min(384);
        unsafe {
            core::slice::from_raw_parts(core::ptr::addr_of!(LAST_OPENED_PATH).cast::<u8>(), len)
                .to_vec()
        }
    }

    /// Serialize tests that configure stateful mock platform hooks.
    static MOCK_LOCK: AtomicBool = AtomicBool::new(false);

    pub struct MockPlatformGuard;

    impl MockPlatformGuard {
        pub fn acquire() -> Self {
            loop {
                match MOCK_LOCK.compare_exchange_weak(
                    false,
                    true,
                    Ordering::Acquire,
                    Ordering::Relaxed,
                ) {
                    Ok(was_locked) => {
                        debug_assert!(!was_locked);
                        break;
                    }
                    Err(observed) => {
                        if observed {
                            core::hint::spin_loop();
                        }
                    }
                }
            }
            reset_mock_state();
            Self
        }
    }

    impl Drop for MockPlatformGuard {
        fn drop(&mut self) {
            reset_mock_state();
            MOCK_LOCK.store(false, Ordering::Release);
        }
    }

    fn reset_mock_state() {
        PLATFORM_FD_OP_CALLS.store(0, Ordering::SeqCst);
        LAST_CLOSED_HOST_FD.store(-1, Ordering::SeqCst);
        CLOSE_CALL_COUNT.store(0, Ordering::SeqCst);
        MOCK_FILE_FD.store(-1, Ordering::SeqCst);
        MOCK_FILE_CURSOR.store(0, Ordering::SeqCst);
        MOCK_SEEK_COUNT.store(0, Ordering::SeqCst);
        LAST_SEEK_OFFSET.store(-1, Ordering::SeqCst);
        LAST_SEEK_WHENCE.store(-1, Ordering::SeqCst);
        SINK_WRITE_ACCEPT_ALL.store(false, Ordering::SeqCst);
        MOCK_FILE_LEN.store(0, Ordering::SeqCst);
        MOCK_NEXT_SOCKET_FD.store(-1, Ordering::SeqCst);
        TCP_OP_CALLS.store(0, Ordering::SeqCst);
        MOCK_UDP_SRC_IP.store(0, Ordering::SeqCst);
        MOCK_UDP_SRC_PORT.store(0, Ordering::SeqCst);
        LAST_OPENED_PATH_LEN.store(0, Ordering::SeqCst);
        MOCK_OPEN_RETURN_FD.store(-1, Ordering::SeqCst);
        unsafe {
            core::ptr::write_bytes(core::ptr::addr_of_mut!(MOCK_FILE_DATA).cast::<u8>(), 0, 64);
        }
    }

    #[no_mangle]
    extern "C" fn hr_platform_serial_write(_buf: *const u8, _len: usize) {}
    #[no_mangle]
    extern "C" fn hr_platform_serial_read(_buf: *mut u8, _max_len: usize) -> usize {
        0
    }
    #[no_mangle]
    extern "C" fn hr_platform_fd_write(fd: i32, buf: *const u8, len: usize) -> i64 {
        PLATFORM_FD_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        if SINK_WRITE_ACCEPT_ALL.load(Ordering::SeqCst) {
            return len as i64;
        }
        let mock_fd = MOCK_FILE_FD.load(Ordering::SeqCst);
        if mock_fd >= 0 && fd == mock_fd && !buf.is_null() {
            let cur = MOCK_FILE_CURSOR.load(Ordering::SeqCst);
            if cur < 0 || (cur as usize) >= 64 {
                return -1;
            }
            let start = cur as usize;
            let count = len.min(64 - start);
            unsafe {
                let dst = core::ptr::addr_of_mut!(MOCK_FILE_DATA)
                    .cast::<u8>()
                    .add(start);
                core::ptr::copy_nonoverlapping(buf, dst, count);
            }
            let new_end = (start + count) as u32;
            MOCK_FILE_CURSOR.store(new_end as i64, Ordering::SeqCst);
            let prev_len = MOCK_FILE_LEN.load(Ordering::SeqCst);
            if new_end > prev_len {
                MOCK_FILE_LEN.store(new_end, Ordering::SeqCst);
            }
            return count as i64;
        }
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_fd_read(fd: i32, buf: *mut u8, max_len: usize) -> i64 {
        PLATFORM_FD_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        let mock_fd = MOCK_FILE_FD.load(Ordering::SeqCst);
        if mock_fd >= 0 && fd == mock_fd && !buf.is_null() {
            let cur = MOCK_FILE_CURSOR.load(Ordering::SeqCst);
            let file_len = MOCK_FILE_LEN.load(Ordering::SeqCst) as usize;
            if cur < 0 || (cur as usize) >= file_len {
                return 0;
            }
            let start = cur as usize;
            let count = max_len.min(file_len - start);
            unsafe {
                let src = core::ptr::addr_of!(MOCK_FILE_DATA).cast::<u8>().add(start);
                core::ptr::copy_nonoverlapping(src, buf, count);
            }
            MOCK_FILE_CURSOR.store((start + count) as i64, Ordering::SeqCst);
            return count as i64;
        }
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_fd_close(fd: i32) -> i64 {
        PLATFORM_FD_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        LAST_CLOSED_HOST_FD.store(fd, Ordering::SeqCst);
        CLOSE_CALL_COUNT.fetch_add(1, Ordering::SeqCst);
        0
    }
    #[no_mangle]
    extern "C" fn hr_platform_fd_seek(fd: i32, offset: i64, whence: i32) -> i64 {
        PLATFORM_FD_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        let mock_fd = MOCK_FILE_FD.load(Ordering::SeqCst);
        if mock_fd >= 0 && fd == mock_fd {
            MOCK_SEEK_COUNT.fetch_add(1, Ordering::SeqCst);
            LAST_SEEK_OFFSET.store(offset, Ordering::SeqCst);
            LAST_SEEK_WHENCE.store(whence, Ordering::SeqCst);
            let base = match whence {
                0 => 0i64,
                1 => MOCK_FILE_CURSOR.load(Ordering::SeqCst),
                2 => MOCK_FILE_LEN.load(Ordering::SeqCst) as i64,
                _ => return -1,
            };
            let Some(next) = base.checked_add(offset) else {
                return -1;
            };
            if next < 0 {
                return -1;
            }
            MOCK_FILE_CURSOR.store(next, Ordering::SeqCst);
            return next;
        }
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_fd_filestat(_fd: i32, _size_out: *mut u64) -> i32 {
        PLATFORM_FD_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_path_open(path: *const u8) -> i64 {
        if !path.is_null() {
            let mut n = 0usize;
            unsafe {
                while n < 384 && *path.add(n) != 0 {
                    *core::ptr::addr_of_mut!(LAST_OPENED_PATH)
                        .cast::<u8>()
                        .add(n) = *path.add(n);
                    n += 1;
                }
            }
            LAST_OPENED_PATH_LEN.store(n as u32, Ordering::SeqCst);
        }
        i64::from(MOCK_OPEN_RETURN_FD.load(Ordering::SeqCst))
    }
    #[no_mangle]
    extern "C" fn hr_platform_clock_monotonic() -> u64 {
        1_000_000
    }
    #[no_mangle]
    extern "C" fn hr_platform_random(buf: *mut u8, len: usize) -> usize {
        if buf.is_null() || len == 0 {
            return 0;
        }
        // Seed test platform randomness via OS `/dev/urandom` (never a predictable affine sequence).
        extern crate std;
        use std::io::Read;
        let out = unsafe { core::slice::from_raw_parts_mut(buf, len) };
        match std::fs::File::open("/dev/urandom") {
            Ok(mut f) => match f.read_exact(out) {
                Ok(()) => return len,
                Err(err) => {
                    std::eprintln!("[WASM-TEST] /dev/urandom read_exact failed: {err}");
                }
            },
            Err(err) => {
                std::eprintln!("[WASM-TEST] /dev/urandom open failed: {err}");
            }
        }
        static TEST_SEQ: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);
        let mut off = 0usize;
        while off < len {
            let s = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let digest = crate::wasi_p3::pkg::sha256(&s.to_le_bytes());
            let take = (len - off).min(digest.len());
            out[off..off + take].copy_from_slice(&digest[..take]);
            off += take;
        }
        len
    }
    #[no_mangle]
    extern "C" fn hr_platform_exit(_code: i32) -> ! {
        loop {
            core::hint::spin_loop();
        }
    }
    #[no_mangle]
    extern "C" fn hr_platform_debug(_msg: *const u8, _len: usize) {}
    #[no_mangle]
    extern "C" fn hr_platform_debug_num(_val: i64) {}
    #[no_mangle]
    extern "C" fn hr_platform_tcp_socket_create() -> i64 {
        let mock = MOCK_NEXT_SOCKET_FD.load(Ordering::SeqCst);
        if mock >= 0 {
            i64::from(mock)
        } else {
            -1
        }
    }
    #[no_mangle]
    extern "C" fn hr_platform_tcp_bind(_fd: i32, _addr: u32, _port: u16) -> i64 {
        TCP_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_tcp_listen(_fd: i32, _backlog: i32) -> i64 {
        TCP_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_tcp_accept(_fd: i32) -> i64 {
        TCP_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_tcp_connect(_fd: i32, _addr: u32, _port: u16) -> i64 {
        TCP_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_tcp_send(_fd: i32, _buf: *const u8, _len: usize) -> i64 {
        TCP_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_tcp_recv(_fd: i32, _buf: *mut u8, _len: usize) -> i64 {
        TCP_OP_CALLS.fetch_add(1, Ordering::SeqCst);
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_udp_socket_create() -> i64 {
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_udp_bind(_fd: i32, _addr: u32, _port: u16) -> i64 {
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_udp_sendto(
        _fd: i32,
        _buf: *const u8,
        _len: usize,
        _addr: u32,
        _port: u16,
    ) -> i64 {
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_udp_recvfrom(_fd: i32, _buf: *mut u8, _max_len: usize) -> i64 {
        -1
    }
    #[no_mangle]
    extern "C" fn hr_platform_heap_used() -> usize {
        0
    }
}
