//! Wasm module loading and execution runtime.
//!
//! Provides the high-level API to compile and execute a `.wasm` binary
//! within HR-OS, including memory setup, data segment initialization,
//! global/table initialization, and WASI context wiring.
//!
//! All I/O and diagnostics go through `crate::platform`, keeping this
//! module entirely arch-independent.

use alloc::vec::Vec;
use core::{
    slice,
    sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering},
};

pub use crate::jit_buffer::JitCodeBuffer;
use crate::{
    jit_buffer::MAX_JIT_CODE_BYTES,
    platform,
    translate::{
        compile_wasm, CompiledModule, EntryReturnKind, WASM_CALL_DEPTH, WASM_FUNC_ADDRS,
        WASM_FUNC_ADDRS_LIMIT, WASM_GLOBALS, WASM_GLOBALS_LIMIT, WASM_GLOBAL_TYPES, WASM_TABLE,
        WASM_TABLE_LIMIT, WASM_TABLE_TYPES,
    },
    wasi::{self, WasiCtx},
};

const WASM_PAGE_BYTES: usize = 65_536;
const MAX_WASM_MEM_PAGES: u32 = 1024;
const MAX_WASM_MEM_BYTES: u64 = 64 * 1024 * 1024;
const JMP_VAL_TRAP: i64 = 2;

/// Structured runtime trap codes captured and unwound cleanly by [`run_wasm`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WasmTrapKind {
    None = 0,
    CallStackExhausted = 1,
    OutOfBoundsMemory = 2,
}

impl WasmTrapKind {
    const fn message(self) -> &'static str {
        match self {
            Self::None => "wasm trap",
            Self::CallStackExhausted => "wasm trap: call stack exhausted",
            Self::OutOfBoundsMemory => "wasm trap: out of bounds memory access",
        }
    }
}

// ── Per-task WASI and JIT execution context (multi-tenancy) ──────────────

/// Per-task context holding isolated WASI state, JIT table addresses, call depth, and code regions.
#[repr(C)]
pub struct TaskContext {
    pub task_id: u32,
    pub call_depth: u32,
    pub trap_kind: WasmTrapKind,
    pub jmp_buf_armed: bool,
    pub wasi_ctx: *mut WasiCtx,
    pub func_addrs: [u64; WASM_FUNC_ADDRS_LIMIT],
    pub jit_code_base: u64,
    pub jit_code_size: usize,
}

/// Record a runtime trap, reset recursion depth, and unwind to [`run_wasm`] if armed.
///
/// # Safety
/// Must be called on the active Wasm execution thread with valid `ACTIVE_TASK_CTX` / `PROC_EXIT_JMP_BUF`.
pub unsafe fn raise_wasm_trap(kind: WasmTrapKind) {
    WASM_CALL_DEPTH = 0;
    let task_ctx = get_active_task_context();
    if !task_ctx.is_null() {
        core::ptr::write_volatile(core::ptr::addr_of_mut!((*task_ctx).call_depth), 0);
        core::ptr::write_volatile(core::ptr::addr_of_mut!((*task_ctx).trap_kind), kind);
        if core::ptr::read_volatile(core::ptr::addr_of!((*task_ctx).jmp_buf_armed)) {
            core::ptr::write_volatile(core::ptr::addr_of_mut!((*task_ctx).jmp_buf_armed), false);
            wasm_longjmp(core::ptr::addr_of!(PROC_EXIT_JMP_BUF), JMP_VAL_TRAP);
        }
    }
}

/// Process Control Block (PCB) representing an active WASI tenant.
#[repr(C)]
pub struct PCB {
    pub pid: u32,
    pub active: bool,
    pub task_ctx: TaskContext,
}

impl Drop for TaskContext {
    fn drop(&mut self) {
        let self_ptr = self as *mut TaskContext;
        match ACTIVE_TASK_CTX.compare_exchange(
            self_ptr,
            core::ptr::null_mut(),
            Ordering::AcqRel,
            Ordering::Relaxed,
        ) {
            Ok(prev) => debug_assert_eq!(prev, self_ptr),
            Err(other) => debug_assert_ne!(other, self_ptr),
        }
    }
}

static ACTIVE_TASK_CTX: AtomicPtr<TaskContext> = AtomicPtr::new(core::ptr::null_mut());
static ACTIVE_TASK_OWNER: AtomicUsize = AtomicUsize::new(0);
static NEXT_PID: AtomicU32 = AtomicU32::new(1);
/// Serializes global Wasm JIT execution tables (`WASM_TABLE`, `WASM_TABLE_TYPES`, `WASM_GLOBALS`,
/// `WASM_FUNC_ADDRS`, `ACTIVE_MEM_PAGES`, `PROC_EXIT_JMP_BUF`, `ACTIVE_TASK_CTX`, `WASI_CTX`)
/// across concurrent host/kernel callers while still permitting nested same-thread re-entry.
static WASM_RUNTIME_LOCK: AtomicBool = AtomicBool::new(false);
static WASM_RUNTIME_OWNER: AtomicUsize = AtomicUsize::new(0);
static WASM_RUNTIME_DEPTH: AtomicUsize = AtomicUsize::new(0);

#[inline]
pub(crate) fn current_runtime_thread_token() -> usize {
    #[cfg(test)]
    {
        extern crate std;
        std::thread_local! {
            static THREAD_TOKEN: u8 = const { 0 };
        }
        THREAD_TOKEN.with(|slot| (slot as *const u8 as usize) | 1)
    }
    #[cfg(all(not(test), unix))]
    {
        extern "C" {
            fn pthread_self() -> usize;
        }
        let tid = unsafe { pthread_self() };
        tid | 1
    }
    #[cfg(all(not(test), not(unix), not(feature = "userspace")))]
    {
        #[cfg(target_arch = "aarch64")]
        {
            let tp: usize;
            unsafe {
                core::arch::asm!("mrs {}, tpidr_el0", out(reg) tp, options(nomem, nostack, preserves_flags));
            }
            if tp != 0 {
                return tp | 1;
            }
        }
        extern "C" {
            fn hr_get_current_pid() -> i64;
        }
        let pid = unsafe { hr_get_current_pid() } as usize;
        (pid << 1) | 1
    }
    #[cfg(all(not(test), not(unix), feature = "userspace"))]
    {
        #[cfg(target_arch = "aarch64")]
        {
            let tp: usize;
            unsafe {
                core::arch::asm!("mrs {}, tpidr_el0", out(reg) tp, options(nomem, nostack, preserves_flags));
            }
            if tp != 0 {
                return tp | 1;
            }
            let pid: usize;
            unsafe {
                core::arch::asm!(
                    "svc #0",
                    in("x8") libhr_common::syscall::SYS_GETPID as u64,
                    lateout("x0") pid,
                    options(nomem, nostack, preserves_flags),
                );
            }
            (pid << 1) | 1
        }
        #[cfg(target_arch = "x86_64")]
        {
            let pid: usize;
            unsafe {
                core::arch::asm!(
                    "syscall",
                    in("rax") libhr_common::syscall::SYS_GETPID as u64,
                    lateout("rax") pid,
                    out("rcx") _,
                    out("r11") _,
                    options(nomem, nostack, preserves_flags),
                );
            }
            (pid << 1) | 1
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            1
        }
    }
}

/// Exclusive/re-entrant lock guard over global Wasm execution state.
pub struct WasmRuntimeLockGuard {
    is_outermost: bool,
}

impl WasmRuntimeLockGuard {
    /// Acquire exclusive access to the global Wasm execution tables (re-entrant on same thread).
    pub fn acquire() -> Self {
        let me = current_runtime_thread_token();
        if WASM_RUNTIME_LOCK.load(Ordering::Acquire)
            && WASM_RUNTIME_OWNER.load(Ordering::Acquire) == me
        {
            WASM_RUNTIME_DEPTH.fetch_add(1, Ordering::Relaxed);
            return Self {
                is_outermost: false,
            };
        }
        loop {
            match WASM_RUNTIME_LOCK.compare_exchange_weak(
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
        WASM_RUNTIME_OWNER.store(me, Ordering::Release);
        WASM_RUNTIME_DEPTH.store(1, Ordering::Release);
        Self { is_outermost: true }
    }
}

impl Drop for WasmRuntimeLockGuard {
    fn drop(&mut self) {
        if !self.is_outermost {
            WASM_RUNTIME_DEPTH.fetch_sub(1, Ordering::Relaxed);
            return;
        }
        WASM_RUNTIME_DEPTH.store(0, Ordering::Release);
        WASM_RUNTIME_OWNER.store(0, Ordering::Release);
        WASM_RUNTIME_LOCK.store(false, Ordering::Release);
    }
}

/// Installs `ctx` as the active task context pointer.
///
/// # Safety
/// `ctx` must be either null or point to a valid, initialized [`TaskContext`] that outlives
/// its installation, and must only be mutated on the active single-threaded execution path.
pub unsafe fn set_active_task_context(ctx: *mut TaskContext) {
    if ctx.is_null() {
        ACTIVE_TASK_CTX.store(core::ptr::null_mut(), Ordering::Release);
        ACTIVE_TASK_OWNER.store(0, Ordering::Release);
    } else {
        ACTIVE_TASK_OWNER.store(current_runtime_thread_token(), Ordering::Release);
        ACTIVE_TASK_CTX.store(ctx, Ordering::Release);
    }
}

/// Returns the active task context installed on the calling execution thread (or null).
///
/// # Safety
/// The installed pointer remains valid until uninstalled or automatically cleared on `Drop`.
pub unsafe fn get_active_task_context() -> *mut TaskContext {
    let ptr = ACTIVE_TASK_CTX.load(Ordering::Acquire);
    if ptr.is_null() {
        return core::ptr::null_mut();
    }
    #[cfg(test)]
    if ACTIVE_TASK_OWNER.load(Ordering::Acquire) != current_runtime_thread_token() {
        return core::ptr::null_mut();
    }
    ptr
}

/// RAII guard restoring `ACTIVE_TASK_CTX`, `WASI_CTX`, `PROC_EXIT_JMP_BUF`,
/// and active linear-memory page counters when `run_wasm` exits, preventing
/// dangling stack pointers or corrupted outer `setjmp` buffers across nested invocations.
struct ActiveTaskGuard {
    prev_task_ctx: *mut TaskContext,
    prev_wasi_ctx: *mut WasiCtx,
    prev_jmp_buf: JmpBuf,
    prev_active_mem_pages: u32,
    prev_active_mem_max_pages: u32,
    prev_call_depth: u32,
    prev_globals: Vec<u64>,
    prev_global_types: Vec<u8>,
    prev_table: Vec<u64>,
    prev_table_types: Vec<u32>,
    prev_func_addrs: Vec<u64>,
    // Dropped LAST so all global state restoration completes while holding `WASM_RUNTIME_LOCK`.
    _runtime_lock: WasmRuntimeLockGuard,
}

impl ActiveTaskGuard {
    unsafe fn enter(task_ctx: *mut TaskContext, wasi_ctx: *mut WasiCtx) -> Self {
        let runtime_lock = WasmRuntimeLockGuard::acquire();
        let prev_task_ctx = get_active_task_context();
        let prev_wasi_ctx = wasi::get_wasi_ctx_raw();
        let prev_jmp_buf = core::ptr::read(core::ptr::addr_of!(PROC_EXIT_JMP_BUF));
        let prev_active_mem_pages = crate::translate::ACTIVE_MEM_PAGES;
        let prev_active_mem_max_pages = crate::translate::ACTIVE_MEM_MAX_PAGES;
        let prev_call_depth = WASM_CALL_DEPTH;
        WASM_CALL_DEPTH = 0;
        let prev_globals = slice::from_raw_parts(
            core::ptr::addr_of!(WASM_GLOBALS).cast::<u64>(),
            WASM_GLOBALS_LIMIT,
        )
        .to_vec();
        let prev_global_types = slice::from_raw_parts(
            core::ptr::addr_of!(WASM_GLOBAL_TYPES).cast::<u8>(),
            WASM_GLOBALS_LIMIT,
        )
        .to_vec();
        let prev_table = slice::from_raw_parts(
            core::ptr::addr_of!(WASM_TABLE).cast::<u64>(),
            WASM_TABLE_LIMIT,
        )
        .to_vec();
        let prev_table_types = slice::from_raw_parts(
            core::ptr::addr_of!(WASM_TABLE_TYPES).cast::<u32>(),
            WASM_TABLE_LIMIT,
        )
        .to_vec();
        let prev_func_addrs = slice::from_raw_parts(
            core::ptr::addr_of!(WASM_FUNC_ADDRS).cast::<u64>(),
            WASM_FUNC_ADDRS_LIMIT,
        )
        .to_vec();
        wasi::set_wasi_ctx(wasi_ctx);
        set_active_task_context(task_ctx);
        Self {
            prev_task_ctx,
            prev_wasi_ctx,
            prev_jmp_buf,
            prev_active_mem_pages,
            prev_active_mem_max_pages,
            prev_call_depth,
            prev_globals,
            prev_global_types,
            prev_table,
            prev_table_types,
            prev_func_addrs,
            _runtime_lock: runtime_lock,
        }
    }
}

impl Drop for ActiveTaskGuard {
    fn drop(&mut self) {
        unsafe {
            core::ptr::write(
                core::ptr::addr_of_mut!(PROC_EXIT_JMP_BUF),
                self.prev_jmp_buf,
            );
            crate::translate::ACTIVE_MEM_PAGES = self.prev_active_mem_pages;
            crate::translate::ACTIVE_MEM_MAX_PAGES = self.prev_active_mem_max_pages;
            WASM_CALL_DEPTH = self.prev_call_depth;
            slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(WASM_GLOBALS).cast::<u64>(),
                WASM_GLOBALS_LIMIT,
            )
            .copy_from_slice(&self.prev_globals);
            slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(WASM_GLOBAL_TYPES).cast::<u8>(),
                WASM_GLOBALS_LIMIT,
            )
            .copy_from_slice(&self.prev_global_types);
            slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(WASM_TABLE).cast::<u64>(),
                WASM_TABLE_LIMIT,
            )
            .copy_from_slice(&self.prev_table);
            slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(WASM_TABLE_TYPES).cast::<u32>(),
                WASM_TABLE_LIMIT,
            )
            .copy_from_slice(&self.prev_table_types);
            slice::from_raw_parts_mut(
                core::ptr::addr_of_mut!(WASM_FUNC_ADDRS).cast::<u64>(),
                WASM_FUNC_ADDRS_LIMIT,
            )
            .copy_from_slice(&self.prev_func_addrs);
            set_active_task_context(self.prev_task_ctx);
            wasi::set_wasi_ctx(self.prev_wasi_ctx);
        }
    }
}

// ── proc_exit longjmp support ───────────────────────────────────────────────
//
// WASI `proc_exit` is specified as `-> !` (never returns). Rust's stdlib
// compiled to wasm32-wasip1 places an `unreachable` instruction after
// calling proc_exit, which our JIT compiles to a CPU trap. To avoid the
// trap we use setjmp/longjmp semantics: save the execution context before
// calling the wasm entry function, and restore it from proc_exit.

/// Saved CPU context for setjmp/longjmp.
#[cfg(target_arch = "x86_64")]
#[derive(Clone, Copy)]
#[repr(C)]
pub struct JmpBuf {
    pub rbx: u64,
    pub rbp: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rsp: u64,
    pub rip: u64,
}

#[cfg(target_arch = "aarch64")]
#[derive(Clone, Copy)]
#[repr(C)]
pub struct JmpBuf {
    pub x19: u64,
    pub x20: u64,
    pub x21: u64,
    pub x22: u64,
    pub x23: u64,
    pub x24: u64,
    pub x25: u64,
    pub x26: u64,
    pub x27: u64,
    pub x28: u64,
    pub x29: u64, // frame pointer
    pub x30: u64, // link register
    pub sp: u64,
    // NEON/FP callee-saved registers (AAPCS64 requires d8-d15 preserved)
    pub d8: u64,
    pub d9: u64,
    pub d10: u64,
    pub d11: u64,
    pub d12: u64,
    pub d13: u64,
    pub d14: u64,
    pub d15: u64,
}

/// Global jump buffer used by `wasi_proc_exit` to return control to `run_wasm`.
#[cfg(target_arch = "x86_64")]
pub static mut PROC_EXIT_JMP_BUF: JmpBuf = JmpBuf {
    rbx: 0,
    rbp: 0,
    r12: 0,
    r13: 0,
    r14: 0,
    r15: 0,
    rsp: 0,
    rip: 0,
};

#[cfg(target_arch = "aarch64")]
pub static mut PROC_EXIT_JMP_BUF: JmpBuf = JmpBuf {
    x19: 0,
    x20: 0,
    x21: 0,
    x22: 0,
    x23: 0,
    x24: 0,
    x25: 0,
    x26: 0,
    x27: 0,
    x28: 0,
    x29: 0,
    x30: 0,
    sp: 0,
    d8: 0,
    d9: 0,
    d10: 0,
    d11: 0,
    d12: 0,
    d13: 0,
    d14: 0,
    d15: 0,
};

/// Save callee-saved registers into `buf`. Returns 0 on the initial call,
/// or the value passed to `wasm_longjmp` when restored.
///
/// # Safety
/// `buf` must point to a valid, writable [`JmpBuf`] whose stack frame remains live
/// for any subsequent matching [`wasm_longjmp`] call.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
pub unsafe extern "C" fn wasm_setjmp(buf: *mut JmpBuf) -> i64 {
    core::arch::naked_asm!(
        "mov [rdi],      rbx",
        "mov [rdi + 8],  rbp",
        "mov [rdi + 16], r12",
        "mov [rdi + 24], r13",
        "mov [rdi + 32], r14",
        "mov [rdi + 40], r15",
        "lea rax, [rsp + 8]", // RSP as it will be after our ret
        "mov [rdi + 48], rax",
        "mov rax, [rsp]", // return address
        "mov [rdi + 56], rax",
        "xor eax, eax", // return 0 (first time)
        "ret",
    );
}

/// Save callee-saved registers into `buf` on AArch64.
///
/// # Safety
/// `buf` must point to a valid, writable [`JmpBuf`] whose stack frame remains live
/// for any subsequent matching [`wasm_longjmp`] call.
#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
pub unsafe extern "C" fn wasm_setjmp(buf: *mut JmpBuf) -> i64 {
    core::arch::naked_asm!(
        "stp x19, x20, [x0, #0]",
        "stp x21, x22, [x0, #16]",
        "stp x23, x24, [x0, #32]",
        "stp x25, x26, [x0, #48]",
        "stp x27, x28, [x0, #64]",
        "stp x29, x30, [x0, #80]",
        "mov x1, sp",
        "str x1, [x0, #96]",
        "stp d8, d9, [x0, #104]",
        "stp d10, d11, [x0, #120]",
        "stp d12, d13, [x0, #136]",
        "stp d14, d15, [x0, #152]",
        "mov x0, #0",
        "ret",
    );
}

/// Restore callee-saved registers from `buf` and resume at the saved RIP/LR,
/// making `wasm_setjmp` appear to return `val`.
///
/// # Safety
/// `buf` must have been populated by an earlier [`wasm_setjmp`] call whose stack frame
/// has not yet returned.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
pub unsafe extern "C" fn wasm_longjmp(buf: *const JmpBuf, val: i64) -> ! {
    core::arch::naked_asm!(
        "mov rbx, [rdi]",
        "mov rbp, [rdi + 8]",
        "mov r12, [rdi + 16]",
        "mov r13, [rdi + 24]",
        "mov r14, [rdi + 32]",
        "mov r15, [rdi + 40]",
        "mov rsp, [rdi + 48]",
        "mov rax, rsi",   // return val
        "jmp [rdi + 56]", // resume at saved RIP
    );
}

/// Restore callee-saved registers from `buf` on AArch64 and resume at the saved LR.
///
/// # Safety
/// `buf` must have been populated by an earlier [`wasm_setjmp`] call whose stack frame
/// has not yet returned.
#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
pub unsafe extern "C" fn wasm_longjmp(buf: *const JmpBuf, val: i64) -> ! {
    core::arch::naked_asm!(
        "ldp x19, x20, [x0, #0]",
        "ldp x21, x22, [x0, #16]",
        "ldp x23, x24, [x0, #32]",
        "ldp x25, x26, [x0, #48]",
        "ldp x27, x28, [x0, #64]",
        "ldp x29, x30, [x0, #80]",
        "ldr x2, [x0, #96]",
        "mov sp, x2",
        "ldp d8, d9, [x0, #104]",
        "ldp d10, d11, [x0, #120]",
        "ldp d12, d13, [x0, #136]",
        "ldp d14, d15, [x0, #152]",
        "mov x0, x1",
        "ret",
    );
}

/// Result of running a wasm module.
pub struct WasmResult {
    /// Exit code from proc_exit or function return value.
    pub exit_code: i32,
}

fn verify_compiled_regions(
    module: &CompiledModule,
    code_size: usize,
    mem_size: usize,
) -> Result<(), &'static str> {
    if module.code.is_empty() {
        return Err("wasm module contains no executable code");
    }
    if !module.has_valid_entry {
        let Some(err_msg) = module.entry_error else {
            return Err("wasm module has no valid 0-parameter integer/void entry function");
        };
        return Err(err_msg);
    }
    if !module.entry_is_start_only && module.entry_offset >= module.code.len() {
        return Err("wasm module entry_offset out of code bounds");
    }
    if module.code.len() > code_size {
        return Err("compiled code too large for code region");
    }
    if module.memory_min_bytes > mem_size as u64 {
        return Err("wasm memory requirements exceed available memory");
    }
    if module.memory_min_bytes > MAX_WASM_MEM_BYTES {
        return Err("wasm memory requirements exceed 64MB ceiling");
    }
    Ok(())
}

unsafe fn invoke_typed_entry(entry_addr: u64, kind: EntryReturnKind) -> i64 {
    match kind {
        EntryReturnKind::Void => {
            let entry_fn: extern "C" fn() = core::mem::transmute(entry_addr as *const ());
            entry_fn();
            0
        }
        EntryReturnKind::I32 => {
            let entry_fn: extern "C" fn() -> i32 = core::mem::transmute(entry_addr as *const ());
            i64::from(entry_fn())
        }
        EntryReturnKind::I64 => {
            let entry_fn: extern "C" fn() -> i64 = core::mem::transmute(entry_addr as *const ());
            entry_fn()
        }
    }
}

/// Execute a WebAssembly module with default-deny networking ([`wasi::WasiNetPolicy::DENY_ALL`]).
///
/// Only `code_region.1` (maximum JIT code capacity) is used; `code_region.0` is ignored because
/// [`JitCodeBuffer::allocate`] always allocates exclusive W^X pages.
///
/// # Safety
/// `memory_region` must span valid, writable, non-aliasing memory of `memory_region.1` bytes.
pub unsafe fn run_wasm(
    wasm_bytes: &[u8],
    code_region: (u64, usize),
    memory_region: (u64, usize),
) -> Result<WasmResult, &'static str> {
    run_wasm_with_capacity(
        wasm_bytes,
        code_region.1,
        memory_region,
        wasi::WasiNetPolicy::DENY_ALL,
    )
}

/// Execute a WebAssembly module with an explicit [`wasi::WasiNetPolicy`] and W^X JIT pages.
///
/// Only `code_region.1` (maximum JIT code capacity) is used; `code_region.0` is ignored because
/// [`JitCodeBuffer::allocate`] always allocates exclusive W^X pages.
///
/// # Safety
/// `memory_region` must span valid, writable, non-aliasing memory of `memory_region.1` bytes.
pub unsafe fn run_wasm_with_net_policy(
    wasm_bytes: &[u8],
    code_region: (u64, usize),
    memory_region: (u64, usize),
    net_policy: wasi::WasiNetPolicy,
) -> Result<WasmResult, &'static str> {
    run_wasm_with_capacity(wasm_bytes, code_region.1, memory_region, net_policy)
}

/// Execute a WebAssembly module allocating an exclusive W^X [`JitCodeBuffer`] of `max_code_bytes`
/// bytes and enforcing `net_policy`.
///
/// # Safety
/// `memory_region` must span valid, writable, non-aliasing memory of `memory_region.1` bytes.
pub unsafe fn run_wasm_with_capacity(
    wasm_bytes: &[u8],
    max_code_bytes: usize,
    memory_region: (u64, usize),
    net_policy: wasi::WasiNetPolicy,
) -> Result<WasmResult, &'static str> {
    let (mem_base, mem_size) = memory_region;
    if max_code_bytes == 0 || max_code_bytes > MAX_JIT_CODE_BYTES {
        return Err("invalid wasm code region");
    }
    if mem_base == 0 && mem_size > 0 {
        return Err("invalid wasm linear memory region");
    }
    let mut jit_buf = JitCodeBuffer::allocate(max_code_bytes)?;
    let exec_base = jit_buf.base_addr();
    let pid = NEXT_PID.fetch_add(1, Ordering::Relaxed).max(1);
    let mut wasi_ctx = WasiCtx::with_net_policy(mem_base, 0, net_policy);
    let tenant_root = alloc::format!("/sandbox/task_{pid}");
    wasi_ctx
        .set_sandbox_root(tenant_root.as_bytes())
        .map_err(|errno| {
            let msg =
                alloc::format!("[WASM-RT] failed to configure sandbox root (errno={errno})\n");
            crate::platform::debug(msg.as_bytes());
            "failed to configure wasm tenant sandbox root"
        })?;
    let mut pcb = PCB {
        pid,
        active: true,
        task_ctx: TaskContext {
            task_id: pid,
            call_depth: 0,
            trap_kind: WasmTrapKind::None,
            jmp_buf_armed: false,
            wasi_ctx: &mut wasi_ctx as *mut WasiCtx,
            func_addrs: [0; WASM_FUNC_ADDRS_LIMIT],
            jit_code_base: exec_base,
            jit_code_size: jit_buf.mapped_len(),
        },
    };
    let _active_guard = ActiveTaskGuard::enter(
        &mut pcb.task_ctx as *mut TaskContext,
        &mut wasi_ctx as *mut WasiCtx,
    );

    // ── 2. Compile & verify regions ─────────────────────────────────────
    let host_funcs = wasi::wasi_host_functions();
    let module = compile_wasm(wasm_bytes, &host_funcs, exec_base, mem_base)?;
    verify_compiled_regions(&module, max_code_bytes, mem_size)?;

    // ── 3. Seal exclusive JIT pages (W^X: RW during copy, R-X during execution) ──
    jit_buf.write_and_seal_rx(&module.code)?;

    // ── 4. Initialize linear memory, globals, and tables ────────────────
    wasi_ctx.memory_size = module.memory_min_bytes.min(wasi::MAX_WASI_MEMORY_BYTES);
    if module.memory_min_bytes > 0 {
        core::ptr::write_bytes(mem_base as *mut u8, 0, module.memory_min_bytes as usize);
    }
    initialize_data_segments(&module, mem_base, module.memory_min_bytes)?;
    init_globals(&module, mem_size);
    init_tables(&module);
    for (i, &addr) in module.func_addrs.iter().enumerate() {
        if i < WASM_FUNC_ADDRS_LIMIT {
            crate::translate::WASM_FUNC_ADDRS[i] = addr;
            pcb.task_ctx.func_addrs[i] = addr;
        }
    }

    let start_addr = match module.start_func_idx {
        Some(idx) => {
            let addr = *module
                .func_addrs
                .get(idx as usize)
                .ok_or("wasm start function address missing")?;
            if addr == 0 {
                return Err("wasm start function has null address");
            }
            Some(addr)
        }
        None => None,
    };

    // ── 5. Execute StartSection (if any) + entry with setjmp/longjmp recovery ──
    let entry_addr = exec_base + module.entry_offset as u64;
    let entry_kind = module.entry_return_kind;
    let entry_is_start_only = module.entry_is_start_only;

    core::ptr::write_volatile(&mut pcb.task_ctx.call_depth, 0);
    core::ptr::write_volatile(&mut pcb.task_ctx.trap_kind, WasmTrapKind::None);
    core::ptr::write_volatile(&mut pcb.task_ctx.jmp_buf_armed, true);

    let jmp_result = wasm_setjmp(core::ptr::addr_of_mut!(PROC_EXIT_JMP_BUF));
    let result = if jmp_result != 0 {
        core::ptr::write_volatile(&mut pcb.task_ctx.jmp_buf_armed, false);
        core::ptr::write_volatile(&mut pcb.task_ctx.call_depth, 0);
        WASM_CALL_DEPTH = 0;
        let trap = core::ptr::read_volatile(&pcb.task_ctx.trap_kind);
        if jmp_result == JMP_VAL_TRAP || trap != WasmTrapKind::None {
            return Err(trap.message());
        }
        core::ptr::read_volatile(&wasi_ctx.exit_code) as i64
    } else {
        if let Some(s_addr) = start_addr {
            let start_fn: extern "C" fn() = core::mem::transmute(s_addr as *const ());
            start_fn();
        }
        let ret = if entry_is_start_only {
            0
        } else {
            invoke_typed_entry(entry_addr, entry_kind)
        };
        core::ptr::write_volatile(&mut pcb.task_ctx.jmp_buf_armed, false);
        core::ptr::write_volatile(&mut pcb.task_ctx.call_depth, 0);
        WASM_CALL_DEPTH = 0;
        ret
    };

    let exit_code = if core::ptr::read_volatile(&wasi_ctx.exited) {
        core::ptr::read_volatile(&wasi_ctx.exit_code)
    } else {
        result as i32
    };
    Ok(WasmResult { exit_code })
}

// ── Initialization helpers ──────────────────────────────────────────────────

/// Zero all global slots, then apply initial values from the compiled module.
unsafe fn init_globals(module: &CompiledModule, mem_size: usize) {
    use crate::translate::{WASM_GLOBALS, WASM_GLOBALS_LIMIT, WASM_GLOBAL_TYPES};

    for i in 0..WASM_GLOBALS_LIMIT {
        core::ptr::write(core::ptr::addr_of_mut!(WASM_GLOBALS[i]), 0);
        core::ptr::write(core::ptr::addr_of_mut!(WASM_GLOBAL_TYPES[i]), 0);
    }
    for &(idx, val, ty) in &module.initial_globals {
        if idx < WASM_GLOBALS_LIMIT {
            core::ptr::write(core::ptr::addr_of_mut!(WASM_GLOBALS[idx]), val);
            core::ptr::write(core::ptr::addr_of_mut!(WASM_GLOBAL_TYPES[idx]), ty);
        }
    }

    let region_pages = (mem_size / WASM_PAGE_BYTES) as u32;
    let module_max_pages = (module.memory_max_pages.min(MAX_WASM_MEM_PAGES as u64)) as u32;
    crate::translate::ACTIVE_MEM_PAGES = (module.memory_min_bytes / WASM_PAGE_BYTES as u64) as u32;
    crate::translate::ACTIVE_MEM_MAX_PAGES = region_pages.min(module_max_pages);
}

/// Zero all function table slots, then apply initial elements.
unsafe fn init_tables(module: &CompiledModule) {
    use crate::translate::{WASM_TABLE, WASM_TABLE_LIMIT, WASM_TABLE_TYPES};

    for i in 0..WASM_TABLE_LIMIT {
        core::ptr::write(core::ptr::addr_of_mut!(WASM_TABLE[i]), 0);
        core::ptr::write(core::ptr::addr_of_mut!(WASM_TABLE_TYPES[i]), 0);
    }
    for &(slot, fidx, type_idx) in &module.initial_table {
        if slot < WASM_TABLE_LIMIT {
            let func_addr = module.func_addrs.get(fidx).map_or(0, |&addr| addr);
            core::ptr::write(core::ptr::addr_of_mut!(WASM_TABLE[slot]), func_addr);
            core::ptr::write(core::ptr::addr_of_mut!(WASM_TABLE_TYPES[slot]), type_idx);
        }
    }
}

/// Copy parsed active data segments into linear memory.
fn initialize_data_segments(
    module: &CompiledModule,
    mem_base: u64,
    mem_size: u64,
) -> Result<(), &'static str> {
    for (offset, bytes) in &module.data_segments {
        let end = offset
            .checked_add(bytes.len() as u64)
            .ok_or("data segment offset overflow")?;
        if end > mem_size {
            return Err("data segment out of linear memory bounds");
        }
        let dest = (mem_base + *offset) as *mut u8;
        unsafe {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), dest, bytes.len());
        }
    }
    Ok(())
}

// ── FFI entry point ─────────────────────────────────────────────────────────

/// C-callable entry point for the HR-OS kernel.
///
/// Called by the `wasm` shell command. Takes raw memory addresses and sizes,
/// allocates exclusive W^X JIT pages of `code_len` bytes (the legacy
/// `_code_addr_reserved` ABI slot is never dereferenced or executed), and
/// delegates to [`run_wasm_with_capacity`].
///
/// Returns the wasm exit code (≥ 0) or a negative error code:
/// * -1: invalid parameters
/// * -2: compilation or runtime error
///
/// # Safety
/// `(wasm_addr, wasm_len)` must reference readable WebAssembly bytes and
/// `(mem_addr, mem_len)` must reference writable linear-memory storage without
/// aliasing active Rust stack/heap frames.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_run(
    wasm_addr: i64,
    wasm_len: i64,
    _code_addr_reserved: i64,
    code_len: i64,
    mem_addr: i64,
    mem_len: i64,
) -> i64 {
    const MAX_BUFFER_SIZE: i64 = 256 * 1024 * 1024; // 256 MB limit

    if wasm_addr <= 0 || mem_addr <= 0 {
        return -1;
    }
    if wasm_len <= 0 || code_len <= 0 || mem_len <= 0 {
        return -1;
    }
    if wasm_len > MAX_BUFFER_SIZE || code_len > MAX_BUFFER_SIZE || mem_len > MAX_BUFFER_SIZE {
        return -1;
    }

    let wasm_bytes = slice::from_raw_parts(wasm_addr as *const u8, wasm_len as usize);

    match run_wasm_with_capacity(
        wasm_bytes,
        code_len as usize,
        (mem_addr as u64, mem_len as usize),
        wasi::WasiNetPolicy::DENY_ALL,
    ) {
        Ok(result) => result.exit_code as i64,
        Err(msg) => {
            platform::debug(b"[WASM-RT] ERROR: ");
            platform::debug(msg.as_bytes());
            platform::debug(b"\n");
            -2
        }
    }
}

#[cfg(test)]
mod runtime_security_tests {
    use super::*;

    #[test]
    fn test_thread_token_distinct_across_threads_and_run_wasm_capacity_ignores_zero_code_base() {
        extern crate std;
        let _guard = crate::platform::test_stubs::MockPlatformGuard::acquire();
        let main_tok = current_runtime_thread_token();
        assert_ne!(main_tok, 0);
        assert_eq!(main_tok & 1, 1);
        assert_eq!(current_runtime_thread_token(), main_tok);

        let worker_tok = std::thread::spawn(current_runtime_thread_token)
            .join()
            .expect("worker thread must join");
        assert_ne!(worker_tok, 0);
        assert_eq!(worker_tok & 1, 1);
        assert_ne!(
            worker_tok, main_tok,
            "distinct threads must never alias runtime thread tokens"
        );

        // Minimal valid Wasm module exporting `_start() -> i32 { 42 }`.
        const RET42_WASM: &[u8] = &[
            0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01,
            0x7f, 0x03, 0x02, 0x01, 0x00, 0x07, 0x0a, 0x01, 0x06, b'_', b's', b't', b'a', b'r',
            b't', 0x00, 0x00, 0x0a, 0x06, 0x01, 0x04, 0x00, 0x41, 42, 0x0b,
        ];
        let mut linear_mem = alloc::vec![0u8; 65_536];
        let res = unsafe {
            run_wasm_with_capacity(
                RET42_WASM,
                65_536,
                (linear_mem.as_mut_ptr() as u64, linear_mem.len()),
                wasi::WasiNetPolicy::DENY_ALL,
            )
        }
        .expect("run_wasm_with_capacity must succeed");
        assert_eq!(res.exit_code, 42);

        // Legacy `hr_wasm_run` accepts `code_addr == 0` because JitCodeBuffer allocates W^X pages.
        let rc = unsafe {
            hr_wasm_run(
                RET42_WASM.as_ptr() as i64,
                RET42_WASM.len() as i64,
                0,
                65_536,
                linear_mem.as_mut_ptr() as i64,
                linear_mem.len() as i64,
            )
        };
        assert_eq!(rc, 42);
        let bad_rc = unsafe {
            hr_wasm_run(
                RET42_WASM.as_ptr() as i64,
                RET42_WASM.len() as i64,
                0,
                0,
                linear_mem.as_mut_ptr() as i64,
                linear_mem.len() as i64,
            )
        };
        assert_eq!(bad_rc, -1);
    }
}
