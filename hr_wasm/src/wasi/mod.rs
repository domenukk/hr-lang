//! WASI Preview 1 host function implementations for HR-OS.
//!
//! Each WASI function is implemented as a native `extern "C"` function that
//! JIT-compiled wasm code calls indirectly. All I/O is routed through the
//! arch-independent `platform` module — no inline asm or arch-specific code
//! exists in this file.
//!
//! The WASI functions receive wasm linear memory addresses as arguments.
//! These are offsets into the guest's linear memory, translated to host
//! pointers via `WasiCtx::mem_ptr`.

mod caps;
mod fs_poll;
mod p3_host;

pub use caps::{
    is_prohibited_ipv4, validate_tcp_bind_addr, validate_tcp_connect_addr, validate_tcp_port,
    WasiFdEntry, WasiFdKind, WasiFdRights, WasiNetPolicy, MAX_WASI_FDS,
};
use caps::{
    FIRST_DYNAMIC_GUEST_FD, PREOPEN_GUEST_FD, STDERR_GUEST_FD, STDIN_GUEST_FD, STDOUT_GUEST_FD,
};
pub(crate) use fs_poll::resolve_active_sandbox_path;
pub use fs_poll::resolve_sandboxed_host_path;
use fs_poll::{
    wasi_fd_readdir, wasi_path_create_directory, wasi_path_open, wasi_path_remove_directory,
    wasi_path_unlink_file, wasi_poll_oneoff,
};
pub use p3_host::wasi_host_functions;
use wasmparser::ValType;

use crate::{
    platform,
    translate::{HostFunc, ImportModule},
};

pub const ERRNO_SUCCESS: i32 = 0;
pub const ERRNO_BADF: i32 = 8;
const ERRNO_FAULT: i32 = 21;
pub const ERRNO_INVAL: i32 = 28;
const ERRNO_NFILE: i32 = 41;
pub(crate) const ERRNO_NOBUFS: i32 = 42;
const ERRNO_NOENT: i32 = 44;
const ERRNO_NOSYS: i32 = 52;
const ERRNO_SPIPE: i32 = 70;
pub const ERRNO_NOTCAPABLE: i32 = 76;

// ── WASI constants ──────────────────────────────────────────────────────────

/// Maximum `iovec`/`ciovec` entries accepted in a single `fd_read`/`fd_write`.
pub const MAX_WASI_IOVECS: i32 = 8192;
/// Maximum total bytes transferred in a single `fd_read`/`fd_write` call (4 MiB).
pub const MAX_WASI_SINGLE_IO_BYTES: u32 = 4 * 1024 * 1024;
/// Stack coalescing threshold for small multi-iovec writes.
const STACK_WRITE_BUF_CAP: usize = 4096;
/// Streaming sub-chunk cap per single platform write call.
const STREAM_WRITE_CHUNK_BYTES: usize = 65_536;

const PREOPENTYPE_DIR: i32 = 0;
const PREOPENED_ROOT_FD: i32 = PREOPEN_GUEST_FD as i32;
/// Default non-root sandbox directory prefix — NEVER exposes host `"/"` or bare CWD!
pub const DEFAULT_SANDBOX_ROOT: &[u8] = b"/sandbox/wasm";
const MAX_SANDBOX_ROOT_LEN: usize = 120;

pub const MAX_WASI_MEMORY_BYTES: u64 = 64 * 1024 * 1024; // 64 MB ceiling
pub const MAX_WASI_MEMORY_PAGES: u32 = 1024;

// ── WASI context ────────────────────────────────────────────────────────────

/// Runtime context for a WASI instance.
///
/// Stores linear memory bounds, per-instance virtual FD capability table, default-deny
/// network policy, explicit non-root filesystem sandbox directory, and isolated template store.
#[repr(C)]
pub struct WasiCtx {
    pub memory_base: u64,
    pub memory_size: u64,
    pub exit_code: i32,
    pub exited: bool,
    pub args: [u8; 256],
    pub args_count: u32,
    pub args_len: u32,
    pub net_policy: WasiNetPolicy,
    sandbox_root: [u8; MAX_SANDBOX_ROOT_LEN],
    sandbox_root_len: usize,
    fds: [WasiFdEntry; MAX_WASI_FDS],
    tmpl_store: Option<alloc::boxed::Box<crate::wasi_p3::tmpl::TmplStore>>,
}

impl WasiCtx {
    /// Create a new WASI context with standard descriptors `0..=3`, confined non-root sandbox
    /// directory (`DEFAULT_SANDBOX_ROOT`), and default-deny networking (`WasiNetPolicy::DENY_ALL`).
    pub fn new(memory_base: u64, memory_size: u64) -> Self {
        Self::with_net_policy(memory_base, memory_size, WasiNetPolicy::DENY_ALL)
    }

    /// Create a new WASI context with an explicit [`WasiNetPolicy`].
    pub fn with_net_policy(memory_base: u64, memory_size: u64, net_policy: WasiNetPolicy) -> Self {
        let capped_size = core::cmp::min(memory_size, MAX_WASI_MEMORY_BYTES);
        let mut fds = [WasiFdEntry::CLOSED; MAX_WASI_FDS];
        fds[STDIN_GUEST_FD] = WasiFdEntry {
            host_fd: 0,
            rights: WasiFdRights::STDIN_DEFAULT,
            inheriting_rights: WasiFdRights::NONE,
            kind: WasiFdKind::Stdin,
            owned_host_fd: false,
        };
        fds[STDOUT_GUEST_FD] = WasiFdEntry {
            host_fd: 1,
            rights: WasiFdRights::STDOUT_DEFAULT,
            inheriting_rights: WasiFdRights::NONE,
            kind: WasiFdKind::Stdout,
            owned_host_fd: false,
        };
        fds[STDERR_GUEST_FD] = WasiFdEntry {
            host_fd: 2,
            rights: WasiFdRights::STDOUT_DEFAULT,
            inheriting_rights: WasiFdRights::NONE,
            kind: WasiFdKind::Stderr,
            owned_host_fd: false,
        };
        fds[PREOPEN_GUEST_FD] = WasiFdEntry {
            host_fd: PREOPENED_ROOT_FD,
            rights: WasiFdRights::PREOPEN_DEFAULT,
            inheriting_rights: WasiFdRights::FILE_DEFAULT,
            kind: WasiFdKind::PreopenDir,
            owned_host_fd: false,
        };

        let mut sandbox_root = [0u8; MAX_SANDBOX_ROOT_LEN];
        sandbox_root[..DEFAULT_SANDBOX_ROOT.len()].copy_from_slice(DEFAULT_SANDBOX_ROOT);
        let mut ctx = WasiCtx {
            memory_base,
            memory_size: capped_size,
            exit_code: 0,
            exited: false,
            args: [0u8; 256],
            args_count: 1,
            args_len: 5,
            net_policy,
            sandbox_root,
            sandbox_root_len: DEFAULT_SANDBOX_ROOT.len(),
            fds,
            tmpl_store: None,
        };
        ctx.args[..5].copy_from_slice(b"wasm\0");
        ctx
    }

    /// Update the active [`WasiNetPolicy`] on this instance.
    pub fn set_net_policy(&mut self, policy: WasiNetPolicy) {
        self.net_policy = policy;
    }

    /// Override inheriting rights on a preopened directory descriptor (e.g., read-only confinement).
    pub fn set_dir_inheriting_rights(
        &mut self,
        guest_fd: i32,
        inheriting: WasiFdRights,
    ) -> Result<(), i32> {
        if guest_fd < 0 {
            return Err(ERRNO_BADF);
        }
        let Some(slot) = self.fds.get_mut(guest_fd as usize) else {
            return Err(ERRNO_BADF);
        };
        if slot.kind != WasiFdKind::PreopenDir {
            return Err(ERRNO_BADF);
        }
        slot.inheriting_rights = inheriting;
        Ok(())
    }

    /// Configure an explicit per-context sandbox directory root (must be absolute and NEVER `"/"`).
    pub fn set_sandbox_root(&mut self, root: &[u8]) -> Result<(), i32> {
        let mut trimmed = root;
        while trimmed.len() > 1 && trimmed.ends_with(b"/") {
            trimmed = &trimmed[..trimmed.len() - 1];
        }
        if trimmed.len() < 2
            || trimmed.len() > MAX_SANDBOX_ROOT_LEN
            || trimmed[0] != b'/'
            || trimmed.contains(&0)
            || trimmed.contains(&b'\\')
        {
            return Err(ERRNO_NOTCAPABLE);
        }
        for seg in trimmed[1..].split(|&b| b == b'/') {
            if seg.is_empty() || seg == b"." || seg == b".." {
                return Err(ERRNO_NOTCAPABLE);
            }
        }
        self.sandbox_root = [0u8; MAX_SANDBOX_ROOT_LEN];
        self.sandbox_root[..trimmed.len()].copy_from_slice(trimmed);
        self.sandbox_root_len = trimmed.len();
        Ok(())
    }

    /// Returns the configured non-root sandbox directory prefix (empty if disabled).
    #[inline]
    pub fn sandbox_root(&self) -> &[u8] {
        &self.sandbox_root[..self.sandbox_root_len]
    }

    /// Disable all filesystem access by clearing the sandbox root.
    pub fn clear_sandbox_root(&mut self) {
        self.sandbox_root = [0u8; MAX_SANDBOX_ROOT_LEN];
        self.sandbox_root_len = 0;
    }

    /// Look up a guest virtual descriptor and verify `required` capability rights.
    #[inline]
    pub fn lookup_fd(&self, guest_fd: i32, required: WasiFdRights) -> Result<WasiFdEntry, i32> {
        if guest_fd < 0 {
            return Err(ERRNO_BADF);
        }
        let Some(&entry) = self.fds.get(guest_fd as usize) else {
            return Err(ERRNO_BADF);
        };
        if entry.kind == WasiFdKind::Closed {
            return Err(ERRNO_BADF);
        }
        if !entry.rights.contains(required) {
            return Err(ERRNO_BADF);
        }
        Ok(entry)
    }

    /// Look up a guest TCP socket descriptor and verify `required` socket rights.
    #[inline]
    pub(super) fn lookup_tcp_socket(
        &self,
        guest_fd: i32,
        required: WasiFdRights,
    ) -> Result<i32, i32> {
        let entry = self.lookup_fd(guest_fd, required)?;
        if entry.kind != WasiFdKind::TcpSocket || entry.host_fd < 0 {
            return Err(ERRNO_BADF);
        }
        Ok(entry.host_fd)
    }

    /// Allocate a dynamic guest descriptor (`4..MAX_WASI_FDS`) mapped to `host_fd`.
    pub fn register_host_fd(
        &mut self,
        host_fd: i32,
        kind: WasiFdKind,
        rights: WasiFdRights,
        owned_host_fd: bool,
    ) -> Result<i32, i32> {
        self.register_host_fd_with_inheriting(
            host_fd,
            kind,
            rights,
            WasiFdRights::NONE,
            owned_host_fd,
        )
    }

    pub(super) fn register_host_fd_with_inheriting(
        &mut self,
        host_fd: i32,
        kind: WasiFdKind,
        rights: WasiFdRights,
        inheriting_rights: WasiFdRights,
        owned_host_fd: bool,
    ) -> Result<i32, i32> {
        if host_fd < 0 || kind == WasiFdKind::Closed {
            return Err(ERRNO_BADF);
        }
        for (slot_idx, slot) in self.fds.iter_mut().enumerate().skip(FIRST_DYNAMIC_GUEST_FD) {
            if slot.kind == WasiFdKind::Closed {
                *slot = WasiFdEntry {
                    host_fd,
                    rights,
                    inheriting_rights,
                    kind,
                    owned_host_fd,
                };
                return Ok(slot_idx as i32);
            }
        }
        Err(ERRNO_NFILE)
    }

    /// Close a guest virtual descriptor, closing its underlying host FD only when owned.
    pub fn close_guest_fd(&mut self, guest_fd: i32) -> i32 {
        if guest_fd < 0 {
            return ERRNO_BADF;
        }
        let Some(slot) = self.fds.get_mut(guest_fd as usize) else {
            return ERRNO_BADF;
        };
        if slot.kind == WasiFdKind::Closed || !slot.rights.contains(WasiFdRights::CLOSE) {
            return ERRNO_BADF;
        }
        let entry = *slot;
        *slot = WasiFdEntry::CLOSED;
        if entry.owned_host_fd && entry.host_fd >= 0 {
            let rc = platform::fd_close(entry.host_fd);
            if rc < 0 {
                platform::debug(b"[WASI] platform::fd_close failed for owned descriptor\n");
                return ERRNO_BADF;
            }
        }
        ERRNO_SUCCESS
    }

    /// Validate that a wasm linear memory range [wasm_addr, wasm_addr + len) is within bounds (SEC-03).
    #[inline]
    pub fn validate_mem(&self, wasm_addr: u32, len: u64) -> Result<(), i32> {
        let end = match (wasm_addr as u64).checked_add(len) {
            Some(e) => e,
            None => return Err(ERRNO_FAULT),
        };
        if end > self.memory_size {
            Err(ERRNO_FAULT)
        } else {
            Ok(())
        }
    }

    /// Translate a wasm memory offset to a host pointer.
    fn mem_ptr(&self, wasm_addr: u32, len: u64) -> *const u8 {
        assert!(
            (wasm_addr as u64) + len <= self.memory_size,
            "out of bounds wasm memory access"
        );
        (self.memory_base + wasm_addr as u64) as *const u8
    }

    /// Translate a wasm memory offset to a mutable host pointer.
    fn mem_ptr_mut(&self, wasm_addr: u32, len: u64) -> *mut u8 {
        assert!(
            (wasm_addr as u64) + len <= self.memory_size,
            "out of bounds wasm memory access"
        );
        (self.memory_base + wasm_addr as u64) as *mut u8
    }

    /// Write a u32 to wasm memory at the given offset.
    fn write_u32(&self, wasm_addr: u32, val: u32) {
        unsafe {
            let ptr = self.mem_ptr_mut(wasm_addr, 4) as *mut u32;
            core::ptr::write_unaligned(ptr, val);
        }
    }

    /// Read a u32 from wasm memory at the given offset.
    fn read_u32(&self, wasm_addr: u32) -> u32 {
        unsafe {
            let ptr = self.mem_ptr(wasm_addr, 4) as *const u32;
            core::ptr::read_unaligned(ptr)
        }
    }

    /// Write a u64 to wasm memory at the given offset.
    fn write_u64(&self, wasm_addr: u32, val: u64) {
        unsafe {
            let ptr = self.mem_ptr_mut(wasm_addr, 8) as *mut u64;
            core::ptr::write_unaligned(ptr, val);
        }
    }
}

impl Drop for WasiCtx {
    fn drop(&mut self) {
        let self_ptr = self as *mut WasiCtx;
        match WASI_CTX.compare_exchange(
            self_ptr,
            core::ptr::null_mut(),
            core::sync::atomic::Ordering::AcqRel,
            core::sync::atomic::Ordering::Relaxed,
        ) {
            Ok(prev) => debug_assert_eq!(prev, self_ptr),
            Err(other) => debug_assert_ne!(other, self_ptr),
        }
        if let Some(ref mut store) = self.tmpl_store {
            store.clear();
        }
        self.tmpl_store = None;
        for slot in &mut self.fds {
            if slot.kind != WasiFdKind::Closed && slot.owned_host_fd && slot.host_fd >= 0 {
                let host_fd = slot.host_fd;
                *slot = WasiFdEntry::CLOSED;
                let rc = platform::fd_close(host_fd);
                if rc < 0 {
                    platform::debug(b"[WASI] failed to close owned host fd on WasiCtx drop\n");
                }
            } else {
                *slot = WasiFdEntry::CLOSED;
            }
        }
    }
}

// ── Global WASI context ─────────────────────────────────────────────────────

static WASI_CTX: core::sync::atomic::AtomicPtr<WasiCtx> =
    core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());
static WASI_CTX_OWNER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Set the global WASI context for the calling execution thread (cleared automatically on `Drop`).
///
/// # Safety
/// `ctx` must be null or point to a valid, initialized [`WasiCtx`].
pub unsafe fn set_wasi_ctx(ctx: *mut WasiCtx) {
    use core::sync::atomic::Ordering;
    if ctx.is_null() {
        WASI_CTX.store(core::ptr::null_mut(), Ordering::Release);
        WASI_CTX_OWNER.store(0, Ordering::Release);
    } else {
        WASI_CTX_OWNER.store(
            crate::runtime::current_runtime_thread_token(),
            Ordering::Release,
        );
        WASI_CTX.store(ctx, Ordering::Release);
    }
}

/// Read the raw global WASI context pointer for the calling thread (for RAII save/restore).
///
/// # Safety
/// Safe atomic pointer load.
pub unsafe fn get_wasi_ctx_raw() -> *mut WasiCtx {
    use core::sync::atomic::Ordering;
    let ptr = WASI_CTX.load(Ordering::Acquire);
    if ptr.is_null() {
        return core::ptr::null_mut();
    }
    #[cfg(test)]
    if WASI_CTX_OWNER.load(Ordering::Acquire) != crate::runtime::current_runtime_thread_token() {
        return core::ptr::null_mut();
    }
    ptr
}

#[inline]
fn try_active_ctx() -> Option<&'static mut WasiCtx> {
    unsafe {
        let task_ctx = crate::runtime::get_active_task_context();
        if !task_ctx.is_null() && !(*task_ctx).wasi_ctx.is_null() {
            return Some(&mut *(*task_ctx).wasi_ctx);
        }
        let raw = get_wasi_ctx_raw();
        if !raw.is_null() {
            return Some(&mut *raw);
        }
        None
    }
}

/// Returns the active instance's [`WasiNetPolicy`], failing closed (`DENY_ALL`) when unconfigured.
#[inline]
pub fn active_net_policy() -> WasiNetPolicy {
    try_active_ctx().map_or(WasiNetPolicy::DENY_ALL, |c| c.net_policy)
}

/// Runs `f` against the active `WasiCtx`'s isolated [`TmplStore`], or returns `Err(f)` intact if
/// no `WasiCtx` is currently installed.
pub(crate) fn with_active_ctx_tmpl_store<F, R>(f: F) -> Result<R, F>
where
    F: FnOnce(&mut crate::wasi_p3::tmpl::TmplStore) -> R,
{
    let Some(c) = try_active_ctx() else {
        return Err(f);
    };
    let store = c
        .tmpl_store
        .get_or_insert_with(|| alloc::boxed::Box::new(crate::wasi_p3::tmpl::TmplStore::new()));
    Ok(f(store))
}

pub(super) fn ctx() -> &'static mut WasiCtx {
    try_active_ctx().expect("WASI context not initialized")
}

// ── WASI function implementations ───────────────────────────────────────────

/// args_get(argv: i32, argv_buf: i32) -> errno
pub(super) extern "C" fn wasi_args_get(argv_ptr: i32, argv_buf_ptr: i32) -> i32 {
    let c = ctx();
    if argv_ptr < 0 || argv_buf_ptr < 0 {
        return ERRNO_FAULT;
    }
    let req_argv = (c.args_count as u64) * 4;
    let req_buf = c.args_len as u64;
    if (argv_ptr as u64) + req_argv > c.memory_size
        || (argv_buf_ptr as u64) + req_buf > c.memory_size
    {
        return ERRNO_FAULT;
    }
    let mut buf_offset = argv_buf_ptr as u32;
    let mut argv_offset = argv_ptr as u32;
    let mut i = 0u32;
    let mut arg_start = 0usize;

    while i < c.args_count {
        c.write_u32(argv_offset, buf_offset);
        argv_offset += 4;

        while arg_start < c.args_len as usize {
            let byte = c.args[arg_start];
            unsafe {
                *c.mem_ptr_mut(buf_offset, 1) = byte;
            }
            buf_offset += 1;
            arg_start += 1;
            if byte == 0 {
                break;
            }
        }
        i += 1;
    }
    ERRNO_SUCCESS
}

/// args_sizes_get(argc: i32, argv_buf_size: i32) -> errno
pub(super) extern "C" fn wasi_args_sizes_get(argc_ptr: i32, argv_buf_size_ptr: i32) -> i32 {
    let c = ctx();
    if argc_ptr < 0 || argv_buf_size_ptr < 0 {
        return ERRNO_FAULT;
    }
    if (argc_ptr as u64 + 4) > c.memory_size || (argv_buf_size_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u32(argc_ptr as u32, c.args_count);
    c.write_u32(argv_buf_size_ptr as u32, c.args_len);
    ERRNO_SUCCESS
}

/// environ_get(environ: i32, environ_buf: i32) -> errno
pub(super) extern "C" fn wasi_environ_get(_environ: i32, _environ_buf: i32) -> i32 {
    ERRNO_SUCCESS // no environment variables
}

/// environ_sizes_get(environc: i32, environ_buf_size: i32) -> errno
pub(super) extern "C" fn wasi_environ_sizes_get(
    environc_ptr: i32,
    environ_buf_size_ptr: i32,
) -> i32 {
    crate::platform::debug(b"[WASI] environ_sizes_get\n");
    let c = ctx();
    if environc_ptr < 0 || environ_buf_size_ptr < 0 {
        return ERRNO_FAULT;
    }
    if (environc_ptr as u64 + 4) > c.memory_size
        || (environ_buf_size_ptr as u64 + 4) > c.memory_size
    {
        return ERRNO_FAULT;
    }
    c.write_u32(environc_ptr as u32, 0);
    c.write_u32(environ_buf_size_ptr as u32, 0);
    ERRNO_SUCCESS
}

/// clock_time_get(id: i32, precision: i64, timestamp: i32) -> errno
pub(super) extern "C" fn wasi_clock_time_get(_id: i32, _precision: i64, timestamp_ptr: i32) -> i32 {
    let c = ctx();
    if timestamp_ptr < 0 || (timestamp_ptr as u64 + 8) > c.memory_size {
        return ERRNO_FAULT;
    }
    let timestamp = platform::clock_monotonic_ns();
    unsafe {
        let ptr = c.mem_ptr_mut(timestamp_ptr as u32, 8) as *mut u64;
        core::ptr::write_unaligned(ptr, timestamp);
    }
    ERRNO_SUCCESS
}

/// fd_close(fd: i32) -> errno
pub(super) extern "C" fn wasi_fd_close(fd: i32) -> i32 {
    ctx().close_guest_fd(fd)
}

/// fd_fdstat_get(fd: i32, fdstat: i32) -> errno
pub(super) extern "C" fn wasi_fd_fdstat_get(fd: i32, fdstat_ptr: i32) -> i32 {
    let c = ctx();
    if fdstat_ptr < 0 || (fdstat_ptr as u64 + 24) > c.memory_size {
        return ERRNO_FAULT;
    }
    let entry = match c.lookup_fd(fd, WasiFdRights::STAT) {
        Ok(entry) => entry,
        Err(errno) => return errno,
    };
    let rights_mask = entry.rights.to_wasi_p1_rights();
    let inheriting_mask = entry.inheriting_rights.to_wasi_p1_rights();
    let buf = c.mem_ptr_mut(fdstat_ptr as u32, 24);
    unsafe {
        core::ptr::write_bytes(buf, 0, 24);
        *buf = entry.kind.wasi_filetype();
        let rights_ptr = buf.add(8) as *mut u64;
        core::ptr::write_unaligned(rights_ptr, rights_mask);
        let inh_ptr = buf.add(16) as *mut u64;
        core::ptr::write_unaligned(inh_ptr, inheriting_mask);
    }
    ERRNO_SUCCESS
}

/// fd_prestat_get(fd: i32, prestat: i32) -> errno
pub(super) extern "C" fn wasi_fd_prestat_get(fd: i32, prestat_ptr: i32) -> i32 {
    let c = ctx();
    if prestat_ptr < 0 || (prestat_ptr as u64 + 8) > c.memory_size {
        return ERRNO_FAULT;
    }
    let Ok(entry) = c.lookup_fd(fd, WasiFdRights::NONE) else {
        return ERRNO_BADF;
    };
    if entry.kind == WasiFdKind::PreopenDir {
        c.write_u32(prestat_ptr as u32, PREOPENTYPE_DIR as u32);
        c.write_u32(prestat_ptr as u32 + 4, 1); // name_len = 1 for "/"
        ERRNO_SUCCESS
    } else {
        ERRNO_BADF
    }
}

/// fd_prestat_dir_name(fd: i32, path: i32, path_len: i32) -> errno
pub(super) extern "C" fn wasi_fd_prestat_dir_name(fd: i32, path_ptr: i32, path_len: i32) -> i32 {
    let c = ctx();
    if path_ptr < 0 || path_len < 0 || (path_ptr as u64 + path_len as u64) > c.memory_size {
        return ERRNO_FAULT;
    }
    let Ok(entry) = c.lookup_fd(fd, WasiFdRights::NONE) else {
        return ERRNO_BADF;
    };
    if entry.kind == WasiFdKind::PreopenDir && path_len >= 1 {
        unsafe {
            *c.mem_ptr_mut(path_ptr as u32, 1) = b'/';
        }
        ERRNO_SUCCESS
    } else {
        ERRNO_BADF
    }
}

/// fd_read(fd: i32, iovs: i32, iovs_len: i32, nread: i32) -> errno
pub(super) extern "C" fn wasi_fd_read(
    fd: i32,
    iovs_ptr: i32,
    iovs_len: i32,
    nread_ptr: i32,
) -> i32 {
    let c = ctx();
    if !(0..=MAX_WASI_IOVECS).contains(&iovs_len) {
        return ERRNO_INVAL;
    }
    if iovs_ptr < 0 || nread_ptr < 0 {
        return ERRNO_FAULT;
    }
    let iovs_ptr_u64 = iovs_ptr as u32 as u64;
    let iovs_span = match (iovs_len as u32 as u64).checked_mul(8) {
        Some(s) => s,
        None => return ERRNO_FAULT,
    };
    let iovs_end = match iovs_ptr_u64.checked_add(iovs_span) {
        Some(e) => e,
        None => return ERRNO_FAULT,
    };
    let nread_end = match (nread_ptr as u32 as u64).checked_add(4) {
        Some(e) => e,
        None => return ERRNO_FAULT,
    };
    if iovs_end > c.memory_size || nread_end > c.memory_size {
        return ERRNO_FAULT;
    }
    let entry = match c.lookup_fd(fd, WasiFdRights::READ) {
        Ok(entry) => entry,
        Err(errno) => return errno,
    };

    let mut total_span: u32 = 0;
    for i in 0..iovs_len {
        let iov_base_u64 = iovs_ptr_u64 + (i as u32 as u64) * 8;
        let iov_base = iov_base_u64 as u32;
        let buf_addr = c.read_u32(iov_base);
        let buf_len = c.read_u32(iov_base + 4);
        if buf_len == 0 {
            continue;
        }
        let buf_end = match (buf_addr as u64).checked_add(buf_len as u64) {
            Some(e) => e,
            None => return ERRNO_FAULT,
        };
        if buf_end > c.memory_size {
            return ERRNO_FAULT;
        }
        total_span = match total_span.checked_add(buf_len) {
            Some(s) => s,
            None => return ERRNO_FAULT,
        };
    }

    let mut total_read = 0u32;
    let mut remaining_budget = MAX_WASI_SINGLE_IO_BYTES;
    if total_span > 0 {
        for i in 0..iovs_len {
            if remaining_budget == 0 {
                break;
            }
            let iov_base = (iovs_ptr_u64 + (i as u32 as u64) * 8) as u32;
            let buf_addr = c.read_u32(iov_base);
            let buf_len = c.read_u32(iov_base + 4);
            if buf_len == 0 {
                continue;
            }
            let req_len = buf_len.min(remaining_budget);
            let host_buf = c.mem_ptr_mut(buf_addr, req_len as u64);
            let result = unsafe {
                platform::fd_read(
                    entry.host_fd,
                    core::slice::from_raw_parts_mut(host_buf, req_len as usize),
                )
            };
            if result > 0 {
                let got = (result as u64).min(req_len as u64) as u32;
                let Some(next_total) = total_read.checked_add(got) else {
                    return ERRNO_FAULT;
                };
                total_read = next_total;
                remaining_budget -= got;
                if got < buf_len {
                    break; // Short read or single-call budget cap reached
                }
            } else {
                break;
            }
        }
    }

    c.write_u32(nread_ptr as u32, total_read);
    ERRNO_SUCCESS
}

/// fd_seek(fd: i32, offset: i64, whence: i32, newoffset: i32) -> errno
pub(super) extern "C" fn wasi_fd_seek(
    fd: i32,
    offset: i64,
    whence: i32,
    newoffset_ptr: i32,
) -> i32 {
    let c = ctx();
    if newoffset_ptr < 0 {
        return ERRNO_FAULT;
    }
    if (newoffset_ptr as u64 + 8) > c.memory_size {
        return ERRNO_FAULT;
    }
    let entry = match c.lookup_fd(fd, WasiFdRights::NONE) {
        Ok(entry) => entry,
        Err(errno) => return errno,
    };
    if !entry.rights.contains(WasiFdRights::SEEK) {
        return match entry.kind {
            WasiFdKind::Stdin | WasiFdKind::Stdout | WasiFdKind::Stderr | WasiFdKind::TcpSocket => {
                ERRNO_SPIPE
            }
            _ => ERRNO_BADF,
        };
    }
    let new_pos = platform::fd_seek(entry.host_fd, offset, whence);
    unsafe {
        let ptr = c.mem_ptr_mut(newoffset_ptr as u32, 8) as *mut u64;
        if new_pos < 0 {
            core::ptr::write_unaligned(ptr, 0);
        } else {
            core::ptr::write_unaligned(ptr, new_pos as u64);
        }
    }
    ERRNO_SUCCESS
}

/// Stream a single validated guest slice to `host_fd` in bounded chunks without heap allocation.
/// Returns `(bytes_written, short_or_err)`.
fn stream_write_slice(host_fd: i32, data: &[u8]) -> (u32, bool) {
    let mut written: u32 = 0;
    let mut offset: usize = 0;
    while offset < data.len() {
        let chunk_len = (data.len() - offset).min(STREAM_WRITE_CHUNK_BYTES);
        let rc = platform::fd_write(host_fd, &data[offset..offset + chunk_len]);
        if rc <= 0 {
            return (written, true);
        }
        let step = (rc as usize).min(chunk_len);
        written = written.saturating_add(step as u32);
        offset += step;
        if step < chunk_len {
            return (written, true);
        }
    }
    (written, false)
}

/// fd_write(fd: i32, iovs: i32, iovs_len: i32, nwritten: i32) -> errno
///
/// Routes through the per-`WasiCtx` capability table and streams multi-`iovec`
/// writes without heap allocation so aliased `iovec` arrays can never trigger OOM.
pub(super) extern "C" fn wasi_fd_write(
    fd: i32,
    iovs_ptr: i32,
    iovs_len: i32,
    nwritten_ptr: i32,
) -> i32 {
    let c = ctx();
    if !(0..=MAX_WASI_IOVECS).contains(&iovs_len) {
        return ERRNO_INVAL;
    }
    if iovs_ptr < 0 || nwritten_ptr < 0 {
        return ERRNO_FAULT;
    }
    let iovs_ptr_u64 = iovs_ptr as u32 as u64;
    let iovs_span = match (iovs_len as u32 as u64).checked_mul(8) {
        Some(s) => s,
        None => return ERRNO_FAULT,
    };
    let iovs_end = match iovs_ptr_u64.checked_add(iovs_span) {
        Some(e) => e,
        None => return ERRNO_FAULT,
    };
    if iovs_end > c.memory_size || (nwritten_ptr as u64 + 4) > c.memory_size {
        return ERRNO_FAULT;
    }
    let entry = match c.lookup_fd(fd, WasiFdRights::WRITE) {
        Ok(entry) => entry,
        Err(errno) => return errno,
    };

    if iovs_len == 0 {
        c.write_u32(nwritten_ptr as u32, 0);
        return ERRNO_SUCCESS;
    }

    // Zero-allocation fast path for single-buffer writes (e.g. `write_all` / buffered `println!`).
    if iovs_len == 1 {
        let iov_base = iovs_ptr_u64 as u32;
        let buf_addr = c.read_u32(iov_base);
        let buf_len = c.read_u32(iov_base + 4);
        if buf_len == 0 {
            c.write_u32(nwritten_ptr as u32, 0);
            return ERRNO_SUCCESS;
        }
        match (buf_addr as u64).checked_add(buf_len as u64) {
            Some(e) if e <= c.memory_size => {}
            _ => return ERRNO_FAULT,
        }
        let capped_len = buf_len.min(MAX_WASI_SINGLE_IO_BYTES);
        let host_buf = c.mem_ptr(buf_addr, capped_len as u64);
        let data = unsafe { core::slice::from_raw_parts(host_buf, capped_len as usize) };
        let result = platform::fd_write(entry.host_fd, data);
        let written = if result >= 0 {
            (result as u64).min(capped_len as u64) as u32
        } else {
            0
        };
        c.write_u32(nwritten_ptr as u32, written);
        return ERRNO_SUCCESS;
    }

    // Pre-validate every iovec against guest memory bounds using overflow-safe u64 math.
    let mut total_bytes: u64 = 0;
    for i in 0..iovs_len {
        let iov_base = (iovs_ptr_u64 + (i as u32 as u64) * 8) as u32;
        let buf_addr = c.read_u32(iov_base);
        let buf_len = c.read_u32(iov_base + 4);
        if buf_len == 0 {
            continue;
        }
        match (buf_addr as u64).checked_add(buf_len as u64) {
            Some(end) if end <= c.memory_size => {}
            _ => return ERRNO_FAULT,
        }
        total_bytes = match total_bytes.checked_add(buf_len as u64) {
            Some(sum) => sum,
            None => return ERRNO_FAULT,
        };
    }

    if total_bytes == 0 {
        c.write_u32(nwritten_ptr as u32, 0);
        return ERRNO_SUCCESS;
    }

    let mut total_written = 0u32;

    if total_bytes <= STACK_WRITE_BUF_CAP as u64 {
        let mut stack_buf = [0u8; STACK_WRITE_BUF_CAP];
        let mut cursor = 0usize;
        for i in 0..iovs_len {
            let iov_base = (iovs_ptr_u64 + (i as u32 as u64) * 8) as u32;
            let buf_addr = c.read_u32(iov_base);
            let buf_len = c.read_u32(iov_base + 4) as usize;
            if buf_len == 0 {
                continue;
            }
            let host_buf = c.mem_ptr(buf_addr, buf_len as u64);
            let data = unsafe { core::slice::from_raw_parts(host_buf, buf_len) };
            stack_buf[cursor..cursor + buf_len].copy_from_slice(data);
            cursor += buf_len;
        }
        let result = platform::fd_write(entry.host_fd, &stack_buf[..cursor]);
        if result >= 0 {
            total_written = (result as usize).min(cursor) as u32;
        }
    } else {
        // Stream chunk-by-chunk per iovec with zero heap allocation, capped at MAX_WASI_SINGLE_IO_BYTES.
        let mut remaining_budget = MAX_WASI_SINGLE_IO_BYTES;
        for i in 0..iovs_len {
            if remaining_budget == 0 {
                break;
            }
            let iov_base = (iovs_ptr_u64 + (i as u32 as u64) * 8) as u32;
            let buf_addr = c.read_u32(iov_base);
            let buf_len = c.read_u32(iov_base + 4);
            if buf_len == 0 {
                continue;
            }
            let send_len = buf_len.min(remaining_budget);
            let host_buf = c.mem_ptr(buf_addr, send_len as u64);
            let data = unsafe { core::slice::from_raw_parts(host_buf, send_len as usize) };
            let (wrote, stopped) = stream_write_slice(entry.host_fd, data);
            total_written = match total_written.checked_add(wrote) {
                Some(sum) => sum,
                None => return ERRNO_FAULT,
            };
            remaining_budget -= wrote;
            if stopped || send_len < buf_len {
                break;
            }
        }
    }

    c.write_u32(nwritten_ptr as u32, total_written);
    ERRNO_SUCCESS
}

/// proc_exit(rval: i32) -> !
///
/// WASI specifies proc_exit as divergent (`-> !`). Rust's stdlib places an
/// `unreachable` wasm instruction after the call, which our JIT compiles to
/// a CPU trap. We use longjmp to return control to `run_wasm` instead.
pub(super) extern "C" fn wasi_proc_exit(rval: i32) -> ! {
    let c = ctx();
    c.exit_code = rval;
    c.exited = true;
    unsafe {
        crate::runtime::wasm_longjmp(core::ptr::addr_of!(crate::runtime::PROC_EXIT_JMP_BUF), 1);
    }
}

/// random_get(buf: i32, buf_len: i32) -> errno
pub(super) extern "C" fn wasi_random_get(buf_ptr: i32, buf_len: i32) -> i32 {
    let c = ctx();
    if buf_ptr < 0 || buf_len < 0 || (buf_ptr as u64 + buf_len as u64) > c.memory_size {
        return ERRNO_FAULT;
    }
    let ptr = c.mem_ptr_mut(buf_ptr as u32, buf_len as u64);
    let buf = unsafe { core::slice::from_raw_parts_mut(ptr, buf_len as usize) };
    crate::wasi_p3::random::fill_csprng_bytes(buf);
    ERRNO_SUCCESS
}

/// fd_filestat_get(fd: i32, filestat: i32) -> errno
///
/// WASI filestat struct layout (64 bytes):
///   dev(u64), ino(u64), filetype(u8+7pad), nlink(u64), size(u64), atim(u64), mtim(u64), ctim(u64)
pub(super) extern "C" fn wasi_fd_filestat_get(fd: i32, filestat_ptr: i32) -> i32 {
    let c = ctx();
    if filestat_ptr < 0 || (filestat_ptr as u64 + 64) > c.memory_size {
        return ERRNO_FAULT;
    }
    let entry = match c.lookup_fd(fd, WasiFdRights::STAT) {
        Ok(entry) => entry,
        Err(errno) => return errno,
    };
    let buf = c.mem_ptr_mut(filestat_ptr as u32, 64);
    unsafe {
        core::ptr::write_bytes(buf, 0, 64);
        *buf.add(16) = entry.kind.wasi_filetype();
        let nlink_ptr = buf.add(24) as *mut u64;
        core::ptr::write_unaligned(nlink_ptr, 1);

        if entry.kind == WasiFdKind::RegularFile {
            let mut file_size: u64 = 0;
            let ret = platform::fd_filestat(entry.host_fd, &mut file_size);
            if ret == 0 {
                let size_ptr = buf.add(32) as *mut u64;
                core::ptr::write_unaligned(size_ptr, file_size);
            }
        }
    }
    ERRNO_SUCCESS
}

/// clock_res_get(id: i32, resolution: i32) -> errno
pub(super) extern "C" fn wasi_clock_res_get(_id: i32, resolution_ptr: i32) -> i32 {
    let c = ctx();
    if resolution_ptr < 0 {
        return ERRNO_FAULT;
    }
    let Some(res_end) = (resolution_ptr as u32 as u64).checked_add(8) else {
        return ERRNO_FAULT;
    };
    if res_end > c.memory_size {
        return ERRNO_FAULT;
    }
    c.write_u64(resolution_ptr as u32, 1_000_000);
    ERRNO_SUCCESS
}

/// sched_yield() -> errno
pub(super) extern "C" fn wasi_sched_yield() -> i32 {
    ERRNO_SUCCESS
}

pub(super) extern "C" fn wasi_fd_sync(fd: i32) -> i32 {
    match ctx().lookup_fd(fd, WasiFdRights::SYNC) {
        Ok(_) => ERRNO_SUCCESS,
        Err(errno) => errno,
    }
}

pub(super) extern "C" fn wasi_fd_datasync(fd: i32) -> i32 {
    match ctx().lookup_fd(fd, WasiFdRights::SYNC) {
        Ok(_) => ERRNO_SUCCESS,
        Err(errno) => errno,
    }
}

pub(super) extern "C" fn wasi_fd_tell(fd: i32, newoffset_ptr: i32) -> i32 {
    wasi_fd_seek(fd, 0, 1, newoffset_ptr)
}

/// Construct a `HostFunc` from namespace, name, address, and type signature slices.
pub(super) fn host_func_in_module(
    module: ImportModule,
    name: &'static str,
    addr: u64,
    params: &[ValType],
    results: &[ValType],
) -> HostFunc {
    HostFunc {
        module,
        name,
        addr,
        params: params.to_vec(),
        results: results.to_vec(),
    }
}

#[cfg(test)]
mod security_hardening_tests;
#[cfg(test)]
mod wasi_tests;
