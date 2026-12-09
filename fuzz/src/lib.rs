//! Coverage-guided `LibAFL` (`0.16.1`) grammar, binary, and differential fuzzing
//! library for HR-Lang and `hr_wasm`.

extern crate alloc;

pub mod hr_grammar;
mod hr_grammar_rules;
pub mod wasm_fuzz;
pub mod wasm_vm;

use std::{
    cell::UnsafeCell,
    sync::{
        atomic::{compiler_fence, Ordering},
        Mutex, OnceLock,
    },
};

use libafl::{feedbacks::MapFeedbackMetadata, observers::StdMapObserver, HasNamedMetadata};
use serde::{Deserialize, Serialize};
pub use wasm_fuzz::{build_wasm_seed_corpus, run_wasm_translate_fuzzer};
pub use wasm_vm::{eval_wasm_i32_export, WasmEvalError, WasmEvalOutcome};

pub const COV_MAP_SIZE: usize = 65_536;
pub const FUZZ_ITERS_ENV: &str = "FUZZ_ITERS";

/// Active 64 KiB edge-map base written only under [`inprocess_fuzzer_lock`] and read
/// lock-free without function calls inside [`__sanitizer_cov_trace_pc_guard`] (preventing
/// unoptimized `sancov-module` builds from recursing through instrumented `core::sync::atomic`
/// helper calls).
static mut ACTIVE_SANCOV_MAP_PTR: *mut u8 = core::ptr::null_mut();
/// Monotonic guard-ID allocator incremented during single-threaded `.init_array` module startup.
static mut NEXT_SANCOV_GUARD_ID: u32 = 1;

/// LLVM `SanitizerCoverage`
/// (`RUSTFLAGS="-C passes=sancov-module -C llvm-args=-sanitizer-coverage-level=3 -C llvm-args=-sanitizer-coverage-trace-pc-guard"`
/// with `--target <host-triple>` so build scripts/proc-macros remain uninstrumented)
/// initializer assigning unique non-zero guard indices into the 64 KiB `LibAFL` edge map.
///
/// # Safety
/// `start` and `stop` must form a valid mutable slice of `u32` guard slots emitted by LLVM.
#[no_mangle]
pub unsafe extern "C" fn __sanitizer_cov_trace_pc_guard_init(start: *mut u32, stop: *mut u32) {
    let mut cur = start as usize;
    let end = stop as usize;
    if cur == 0 || end == 0 || cur >= end {
        return;
    }
    let id_ptr = &raw mut NEXT_SANCOV_GUARD_ID;
    while cur < end {
        let id = unsafe { *id_ptr };
        unsafe { *id_ptr = id.wrapping_add(1) };
        let mapped = ((id as usize) % (COV_MAP_SIZE - 1)) + 1;
        unsafe { *(cur as *mut u32) = mapped as u32 };
        cur += 4;
    }
}

/// LLVM `SanitizerCoverage` per-edge callback incrementing the active `CoverageBuffer` map slot.
///
/// Intentionally performs zero Rust library calls so `-C opt-level=0` `sancov-module` builds
/// cannot instrument any callee into re-entering `__sanitizer_cov_trace_pc_guard`.
///
/// # Safety
/// `guard` must point to a valid `u32` guard initialized by [`__sanitizer_cov_trace_pc_guard_init`].
#[no_mangle]
pub unsafe extern "C" fn __sanitizer_cov_trace_pc_guard(guard: *mut u32) {
    if (guard as usize) == 0 {
        return;
    }
    let idx = unsafe { *guard } as usize;
    if idx == 0 {
        return;
    }
    let map_addr = unsafe { ACTIVE_SANCOV_MAP_PTR } as usize;
    if map_addr == 0 {
        return;
    }
    let slot_idx = idx & (COV_MAP_SIZE - 1);
    let slot = (map_addr + slot_idx) as *mut u8;
    let cur = unsafe { *slot };
    if cur < u8::MAX {
        unsafe { *slot = cur + 1 };
    }
}

/// Returns the number of LLVM `SanitizerCoverage` edge guards registered in this binary (`0` on non-sancov builds).
#[must_use]
pub fn registered_sancov_guards() -> usize {
    // SAFETY: `NEXT_SANCOV_GUARD_ID` is initialized before `main()` by `.init_array` ctors.
    let next_id = unsafe { NEXT_SANCOV_GUARD_ID };
    next_id.saturating_sub(1) as usize
}

/// Host-embedder `hr_platform_*` callbacks required by `hr_wasm::platform::kernel` when
/// linking `hr-fuzz` (including LLVM `SanitizerCoverage` builds whose `.init_array` guard
/// constructors retain all `hr_wasm` CGUs).
mod hr_wasm_host_platform {
    use std::sync::OnceLock;
    use std::time::Instant;

    #[no_mangle]
    pub extern "C" fn hr_platform_debug(_msg: *const u8, _len: usize) {}

    #[no_mangle]
    pub extern "C" fn hr_platform_debug_num(_val: i64) {}

    #[no_mangle]
    pub extern "C" fn hr_platform_serial_write(_buf: *const u8, _len: usize) {}

    #[no_mangle]
    pub extern "C" fn hr_platform_serial_read(_buf: *mut u8, _max_len: usize) -> usize {
        0
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_fd_write(_fd: i32, _buf: *const u8, _len: usize) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_fd_read(_fd: i32, _buf: *mut u8, _max_len: usize) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_fd_close(_fd: i32) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_fd_seek(_fd: i32, _offset: i64, _whence: i32) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_fd_filestat(_fd: i32, _size_out: *mut u64) -> i32 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_path_open(_path: *const u8) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_clock_monotonic() -> u64 {
        static START: OnceLock<Instant> = OnceLock::new();
        let origin = START.get_or_init(Instant::now);
        origin.elapsed().as_nanos().min(u128::from(u64::MAX)) as u64
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_random(_buf: *mut u8, _len: usize) -> usize {
        0
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_exit(code: i32) -> ! {
        std::process::exit(code)
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_tcp_socket_create() -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_tcp_bind(_fd: i32, _addr: u32, _port: u16) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_tcp_listen(_fd: i32, _backlog: i32) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_tcp_accept(_fd: i32) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_tcp_connect(_fd: i32, _addr: u32, _port: u16) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_tcp_send(_fd: i32, _buf: *const u8, _len: usize) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_tcp_recv(_fd: i32, _buf: *mut u8, _len: usize) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_udp_socket_create() -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_udp_bind(_fd: i32, _addr: u32, _port: u16) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_udp_sendto(
        _fd: i32,
        _buf: *const u8,
        _len: usize,
        _addr: u32,
        _port: u16,
    ) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_udp_recvfrom(_fd: i32, _buf: *mut u8, _max_len: usize) -> i64 {
        -1
    }

    #[no_mangle]
    pub extern "C" fn hr_platform_heap_used() -> usize {
        0
    }
}

/// Summary metrics reported by an in-process `LibAFL` fuzzing run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FuzzRunStats {
    pub seed_count: usize,
    pub rounds: usize,
    pub executions: u64,
    pub corpus_size: usize,
    pub covered_edges: usize,
    pub objectives: usize,
    pub differential_checks: usize,
}

/// Process-wide lock serializing `LibAFL` `InProcessExecutor` instances that install
/// process-global `InProcessHooks` crash/timeout handlers (`GLOBAL_STATE`).
pub fn inprocess_fuzzer_lock() -> &'static Mutex<()> {
    static FUZZER_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    FUZZER_LOCK.get_or_init(|| Mutex::new(()))
}

/// Process-wide lock serializing access to targets with shared mutable static tables.
pub fn global_target_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Parses `FUZZ_ITERS` from the process environment, returning `default_iters` when unset.
pub fn parse_fuzz_iters_env(default_iters: usize) -> Result<usize, String> {
    match std::env::var(FUZZ_ITERS_ENV) {
        Ok(raw) => raw
            .trim()
            .parse::<usize>()
            .map_err(|err| format!("invalid {FUZZ_ITERS_ENV}={raw:?}: {err}")),
        Err(std::env::VarError::NotPresent) => Ok(default_iters),
        Err(std::env::VarError::NotUnicode(raw)) => {
            Err(format!("non-UTF-8 {FUZZ_ITERS_ENV}={raw:?}"))
        }
    }
}

/// Heap-pinned 8-bit software edge counter map paired with [`StdMapObserver`].
pub struct CoverageBuffer {
    cell: Box<UnsafeCell<[u8; COV_MAP_SIZE]>>,
}

impl Default for CoverageBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl CoverageBuffer {
    #[must_use]
    pub fn new() -> Self {
        Self {
            cell: Box::new(UnsafeCell::new([0u8; COV_MAP_SIZE])),
        }
    }

    /// Creates a [`StdMapObserver`] backed by this heap-pinned counter array.
    ///
    /// # Safety
    /// The caller must ensure no harness writes alias an active observer borrow;
    /// `InProcessExecutor` runs `pre_exec`, the harness closure, and feedback sequentially.
    #[must_use]
    pub unsafe fn make_observer(&self, name: &'static str) -> StdMapObserver<'_, u8, false> {
        let raw_ptr = self.cell.get().cast::<u8>();
        unsafe { StdMapObserver::from_mut_ptr(name, raw_ptr, COV_MAP_SIZE) }
    }

    #[must_use]
    pub fn recorder(&self) -> SoftwareEdgeRecorder {
        let ptr = self.cell.get().cast::<u8>();
        compiler_fence(Ordering::Release);
        // SAFETY: Serialized by `inprocess_fuzzer_lock` around each `InProcessExecutor` run.
        unsafe { ACTIVE_SANCOV_MAP_PTR = ptr };
        compiler_fence(Ordering::SeqCst);
        SoftwareEdgeRecorder {
            map_ptr: ptr,
            prev_loc: 0x5A5A,
            owns_sancov_bind: true,
        }
    }
}

/// AFL-style `(prev_loc >> 1) ^ loc` software edge transition recorder + active `SanitizerCoverage` map binder.
pub struct SoftwareEdgeRecorder {
    map_ptr: *mut u8,
    prev_loc: u16,
    owns_sancov_bind: bool,
}

impl Drop for SoftwareEdgeRecorder {
    fn drop(&mut self) {
        if self.owns_sancov_bind {
            compiler_fence(Ordering::Release);
            // SAFETY: Matches bind in `CoverageBuffer::recorder` under `inprocess_fuzzer_lock`.
            unsafe { ACTIVE_SANCOV_MAP_PTR = core::ptr::null_mut() };
            compiler_fence(Ordering::SeqCst);
        }
    }
}

impl SoftwareEdgeRecorder {
    #[must_use]
    pub const fn detached() -> Self {
        Self {
            map_ptr: core::ptr::null_mut(),
            prev_loc: 0,
            owns_sancov_bind: false,
        }
    }

    #[inline]
    pub fn record_loc(&mut self, loc: u16) {
        if self.map_ptr.is_null() {
            return;
        }
        let edge = (((self.prev_loc >> 1) ^ loc) as usize) & (COV_MAP_SIZE - 1);
        self.prev_loc = loc;
        unsafe {
            let slot = self.map_ptr.add(edge);
            *slot = (*slot).saturating_add(1);
        }
    }

    #[inline]
    pub fn record_bucket(&mut self, base: u16, value: usize) {
        let mixed = base.wrapping_add((value as u16).wrapping_mul(0x9E37));
        self.record_loc(mixed);
    }
}

/// Counts non-zero entries recorded in `LibAFL`'s `MapFeedbackMetadata<u8>`.
pub fn count_covered_edges<S: HasNamedMetadata>(state: &S) -> usize {
    state
        .named_metadata_map()
        .get_all::<MapFeedbackMetadata<u8>>()
        .and_then(|mut it| it.next())
        .map_or(0, |meta| {
            meta.history_map.iter().filter(|&&c| c != 0).count()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wasm_i32_vm_matches_hr_codegen_programs() {
        let src = "cook calc |d-_-b n| ~> d-_-b {uwu} \
            jk acc ~> 0 >_< \
            grind i <-- 1..=n {uwu} acc ~> acc +_+ (i *_* i) >_< {owo} \
            cooked acc >_< {owo} \
            cooked (calc 6 //) >_<";
        let wasm =
            hr_lang::wasm_codegen::compile_source_to_wasm(src).expect("wasm codegen must succeed");
        let out = eval_wasm_i32_export(&wasm, "_start", 4096).expect("wasm vm must succeed");
        assert_eq!(out.return_value, 91);
        assert!(!out.i32_overflowed);
    }

    #[test]
    fn test_wasm_vm_void_callee_does_not_corrupt_stack_and_negative_data_offset() {
        // Func 0: () -> () [nop, end]; Func 1 ("entry"): () -> i32 [i32.const 77, call 0, end]
        // Data segment with negative `i32.const -1` (`0x7f`) offset must zero-extend without panic.
        let wasm = vec![
            0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x60, 0x00, 0x00,
            0x60, 0x00, 0x01, 0x7f, 0x03, 0x03, 0x02, 0x00, 0x01, 0x05, 0x03, 0x01, 0x00, 0x01,
            0x07, 0x09, 0x01, 0x05, b'e', b'n', b't', b'r', b'y', 0x00, 0x01, 0x0a, 0x0d, 0x02,
            0x03, 0x00, 0x01, 0x0b, 0x07, 0x00, 0x41, 0xcd, 0x00, 0x10, 0x00, 0x0b, 0x0b, 0x07,
            0x01, 0x00, 0x41, 0x7f, 0x0b, 0x01, 0xaa,
        ];
        let out =
            eval_wasm_i32_export(&wasm, "entry", 256).expect("void callee must preserve stack");
        assert_eq!(out.return_value, 77);
    }

    #[test]
    fn test_libafl_wasm_translate_havoc_corpus_growth_350_iters() {
        let stats = run_wasm_translate_fuzzer(350, 0x5741_534D)
            .expect("fuzz_wasm_translate LibAFL harness must succeed");
        assert!(
            stats.corpus_size > stats.seed_count,
            "expected Wasm corpus growth above {} seeds, got {}",
            stats.seed_count,
            stats.corpus_size
        );
        assert!(stats.covered_edges > 0, "expected non-zero Wasm map edges");
        assert_eq!(stats.objectives, 0, "expected zero Wasm crash objectives");
    }
}
