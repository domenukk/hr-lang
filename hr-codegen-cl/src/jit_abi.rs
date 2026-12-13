//! Kernel-facing C ABI entrypoints (`hr_jit_compile`, `hr_jit_exec`, `hr_jit_register_symbol`).

use alloc::collections::BTreeMap;

use super::*;
use crate::jit_runtime::SpinLock;

const DEFAULT_PAGE_SIZE: usize = 4096;
const CODE_ADDR_ALIGN: usize = 8;
const MAX_JIT_SRC_BYTES: usize = 16 * 1024 * 1024;
const MAX_JIT_CODE_BYTES: usize = 64 * 1024 * 1024;
const MAX_SYMBOL_NAME_BYTES: usize = 4096;
const PROT_READ: i32 = 0x1;
const PROT_WRITE: i32 = 0x2;
const PROT_EXEC: i32 = 0x4;

struct JitAbiState {
    symbols: SymbolTable,
    spans: BTreeMap<usize, usize>,
    last_rx: Option<(usize, usize)>,
}

impl JitAbiState {
    const fn new() -> Self {
        Self {
            symbols: SymbolTable {
                symbols: BTreeMap::new(),
            },
            spans: BTreeMap::new(),
            last_rx: None,
        }
    }
}

static JIT_ABI_STATE: SpinLock<JitAbiState> = SpinLock::new(JitAbiState::new());
static MPROTECT_LOCK: SpinLock<()> = SpinLock::new(());

/// Returns a snapshot of the runtime symbols registered via [`hr_jit_register_symbol`].
pub fn snapshot_registered_symbols() -> SymbolTable {
    JIT_ABI_STATE.lock().symbols.clone()
}

fn host_bare_metal_triple() -> Result<Triple, HrError> {
    #[cfg(target_arch = "x86_64")]
    let triple_str: Option<&str> = Some("x86_64-unknown-none");
    #[cfg(target_arch = "aarch64")]
    let triple_str: Option<&str> = Some("aarch64-unknown-none");
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let triple_str: Option<&str> = None;

    let Some(raw) = triple_str else {
        return Err(HrError::new(
            hr_frontend::error::ErrorKind::Runtime,
            alloc::string::String::from(
                "Cranelift host JIT requires target_arch = x86_64 or aarch64",
            ),
            None,
        ));
    };
    raw.parse::<Triple>().map_err(|err| {
        HrError::new(
            hr_frontend::error::ErrorKind::Runtime,
            alloc::format!("unsupported host target triple {raw:?} for Cranelift JIT: {err}"),
            None,
        )
    })
}

/// Compiles HR-Lang `source` for the active host architecture (`x86_64-unknown-none` or
/// `aarch64-unknown-none`) using the registered runtime symbol table and target base address.
pub fn compile_jit_for_host_at(source: &str, code_buf_base: u64) -> HrResult<Vec<u8>> {
    let triple = host_bare_metal_triple().map_err(|err| alloc::vec![err])?;
    let symbols = snapshot_registered_symbols();
    compile_jit_at(source, triple, &symbols, code_buf_base)
}

#[cfg(unix)]
#[inline]
fn host_page_size() -> usize {
    #[cfg(target_os = "linux")]
    const SC_PAGESIZE: i32 = 30;
    #[cfg(target_os = "macos")]
    const SC_PAGESIZE: i32 = 29;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    const SC_PAGESIZE: i32 = 30;

    extern "C" {
        fn sysconf(name: i32) -> isize;
    }

    // SAFETY: `sysconf(_SC_PAGESIZE)` is async-signal-safe and takes no pointers.
    let raw = unsafe { sysconf(SC_PAGESIZE) };
    if raw > 0 {
        let sz = raw as usize;
        if sz.is_power_of_two() {
            return sz;
        }
    }
    DEFAULT_PAGE_SIZE
}

#[cfg(not(unix))]
#[inline]
fn host_page_size() -> usize {
    DEFAULT_PAGE_SIZE
}

#[inline]
fn page_align_range_with(addr: usize, len: usize, page_size: usize) -> Option<(usize, usize)> {
    if addr == 0 || len == 0 || !page_size.is_power_of_two() {
        return None;
    }
    let page_mask = page_size - 1;
    let page_base = addr & !page_mask;
    let end = addr.checked_add(len)?;
    let aligned_end = end.checked_add(page_mask)? & !page_mask;
    Some((page_base, aligned_end - page_base))
}

#[inline]
fn page_align_range(addr: usize, len: usize) -> Option<(usize, usize)> {
    page_align_range_with(addr, len, host_page_size())
}

fn insert_span_locked(state: &mut JitAbiState, aligned_base: usize, aligned_len: usize) {
    let new_end = aligned_base.saturating_add(aligned_len);
    let overlapping: Vec<usize> = state
        .spans
        .iter()
        .filter_map(|(&base, &len)| {
            let end = base.saturating_add(len);
            if base < new_end && aligned_base < end {
                Some(base)
            } else {
                None
            }
        })
        .collect();
    for base in overlapping {
        state.spans.remove(&base);
    }
    state.spans.insert(aligned_base, aligned_len);
}

pub(crate) fn record_jit_code_span(addr: usize, len: usize) {
    let Some((aligned_base, aligned_len)) = page_align_range(addr, len) else {
        return;
    };
    let mut state = JIT_ABI_STATE.lock();
    insert_span_locked(&mut state, aligned_base, aligned_len);
    if let Some((last_base, last_len)) = state.last_rx {
        let last_end = last_base.saturating_add(last_len);
        let new_end = aligned_base.saturating_add(aligned_len);
        if last_base < new_end && aligned_base < last_end {
            state.last_rx = None;
        }
    }
}

fn lookup_jit_code_span(code_addr: usize) -> ((usize, usize), bool) {
    let page_size = host_page_size();
    let page_base = code_addr & !(page_size - 1);
    let state = JIT_ABI_STATE.lock();
    if let Some((last_base, last_len)) = state.last_rx {
        if last_base != 0
            && last_len != 0
            && code_addr >= last_base
            && code_addr < last_base.saturating_add(last_len)
        {
            return ((last_base, last_len), true);
        }
    }
    if let Some((&base, &len)) = state.spans.range(..=code_addr).next_back() {
        if base != 0 && len != 0 && code_addr < base.saturating_add(len) {
            let already_rx = state.last_rx == Some((base, len));
            return ((base, len), already_rx);
        }
    }
    ((page_base, page_size), false)
}

#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn flush_jit_icache(code_ptr: *const u8, code_len: usize) {
    if code_ptr.is_null() || code_len == 0 {
        return;
    }
    const MIN_CACHE_LINE: usize = 16;
    let start = (code_ptr as usize) & !(MIN_CACHE_LINE - 1);
    let end = (code_ptr as usize).saturating_add(code_len);
    let mut daddr = start;
    while daddr < end {
        core::arch::asm!(
            "dc cvau, {addr}",
            addr = in(reg) daddr,
            options(nostack, preserves_flags)
        );
        daddr = daddr.saturating_add(MIN_CACHE_LINE);
    }
    core::arch::asm!("dsb ish", options(nostack, preserves_flags));
    let mut iaddr = start;
    while iaddr < end {
        core::arch::asm!(
            "ic ivau, {addr}",
            addr = in(reg) iaddr,
            options(nostack, preserves_flags)
        );
        iaddr = iaddr.saturating_add(MIN_CACHE_LINE);
    }
    core::arch::asm!("dsb ish", "isb", options(nostack, preserves_flags));
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
unsafe fn flush_jit_icache(_code_ptr: *const u8, _code_len: usize) {}

/// Compile HR-Lang source to native machine code at `code_buf`.
///
/// Returns the number of bytes written, or a negative error code:
/// * `-1`: Invalid arguments or empty/invalid UTF-8 source
/// * `-2`: Compilation error
/// * `-3`: Output buffer too small
/// * `-4`: `mprotect` W^X page-permission transition failed
///
/// # Safety
/// `src_addr` must point to a valid UTF-8 string buffer of at least `src_len` bytes.
/// `code_buf` must point to a mapped memory buffer of at least `code_buf_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hr_jit_compile(
    src_addr: i64,
    src_len: i64,
    code_buf: i64,
    code_buf_len: i64,
) -> i64 {
    if src_addr <= 0 || src_len <= 0 || code_buf <= 0 || code_buf_len <= 0 {
        return -1;
    }

    #[cfg(target_arch = "aarch64")]
    let (src_addr, code_buf) = {
        const RAM_BASE: i64 = 0x40000000;
        const MMIO_THRESH: i64 = 0x08000000;
        let sa = if src_addr < MMIO_THRESH {
            src_addr + RAM_BASE
        } else {
            src_addr
        };
        let cb = if code_buf < MMIO_THRESH {
            code_buf + RAM_BASE
        } else {
            code_buf
        };
        (sa, cb)
    };

    let src_u = src_addr as usize;
    let src_len_u = src_len as usize;
    let cb_u = code_buf as usize;
    let cb_len_u = code_buf_len as usize;
    let page_size = host_page_size();
    let required_align = if cfg!(unix) {
        page_size
    } else {
        CODE_ADDR_ALIGN
    };
    if src_u < page_size
        || cb_u < page_size
        || src_len_u > MAX_JIT_SRC_BYTES
        || cb_len_u > MAX_JIT_CODE_BYTES
        || (cb_u & (required_align - 1)) != 0
        || src_u.checked_add(src_len_u).is_none()
        || cb_u.checked_add(cb_len_u).is_none()
    {
        return -1;
    }

    let src = core::slice::from_raw_parts(src_addr as *const u8, src_len_u);
    let Ok(source_str) = core::str::from_utf8(src) else {
        return -1;
    };

    let Ok(triple) = host_bare_metal_triple() else {
        return -1;
    };

    let sym_snapshot = {
        let state = JIT_ABI_STATE.lock();
        state.symbols.clone()
    };

    let code = match compile_jit_at(source_str, triple, &sym_snapshot, code_buf as u64) {
        Ok(c) => c,
        Err(errors) => {
            serial_debug(b"[CL] compilation failed: ");
            for e in &errors {
                for &b in e.message.as_bytes() {
                    if (0x20..0x7f).contains(&b) {
                        serial_debug(&[b]);
                    }
                }
                serial_debug(b"\r\n");
            }
            return -2;
        }
    };

    if code.is_empty() || code.len() > cb_len_u {
        return if code.is_empty() { -2 } else { -3 };
    }

    let Some((aligned_base, aligned_len)) = page_align_range_with(cb_u, code.len(), page_size)
    else {
        return -1;
    };

    extern "C" {
        fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
    }

    let _mprotect_guard = MPROTECT_LOCK.lock();
    if mprotect(aligned_base as *mut u8, aligned_len, PROT_READ | PROT_WRITE) != 0 {
        serial_debug(b"[CL] mprotect(PROT_READ | PROT_WRITE) failed\r\n");
        return -4;
    }
    let out = core::slice::from_raw_parts_mut(code_buf as *mut u8, code.len());
    out.copy_from_slice(&code);
    flush_jit_icache(code_buf as *const u8, code.len());
    if mprotect(aligned_base as *mut u8, aligned_len, PROT_READ | PROT_EXEC) != 0 {
        serial_debug(b"[CL] mprotect(PROT_READ | PROT_EXEC) failed\r\n");
        return -4;
    }

    {
        let mut state = JIT_ABI_STATE.lock();
        insert_span_locked(&mut state, aligned_base, aligned_len);
        state.last_rx = Some((aligned_base, aligned_len));
    }

    code.len() as i64
}

#[cfg(not(all(target_arch = "x86_64", target_os = "none")))]
pub(crate) fn serial_debug(_msg: &[u8]) {}

#[cfg(all(target_arch = "x86_64", target_os = "none"))]
pub(crate) fn serial_debug(msg: &[u8]) {
    for &b in msg {
        unsafe {
            loop {
                let lsr: u8;
                core::arch::asm!(
                    "in al, dx",
                    out("al") lsr,
                    in("dx") 0x3FDu16,
                    options(nostack, preserves_flags)
                );
                if lsr & 0x20 != 0 {
                    break;
                }
            }
            core::arch::asm!(
                "out dx, al",
                in("al") b,
                in("dx") 0x3F8u16,
                options(nostack, preserves_flags)
            );
        }
    }
}

/// Execute compiled machine code (`extern "C" fn() -> i64`) at `code_addr`.
///
/// # Safety
/// `code_addr` must point to valid compiled machine code with `fn() -> i64` ABI.
#[no_mangle]
pub unsafe extern "C" fn hr_jit_exec(code_addr: i64) -> i64 {
    if code_addr <= 0 {
        return -1;
    }
    #[cfg(target_arch = "aarch64")]
    let code_addr = {
        const RAM_BASE: i64 = 0x40000000;
        const MMIO_THRESH: i64 = 0x08000000;
        if code_addr < MMIO_THRESH {
            code_addr + RAM_BASE
        } else {
            code_addr
        }
    };
    let addr_u = code_addr as usize;
    let page_size = host_page_size();
    let page_base = addr_u & !(page_size - 1);
    if page_base == 0 || (addr_u & (CODE_ADDR_ALIGN - 1)) != 0 {
        return -1;
    }
    let ((protect_base, protect_len), already_rx) = lookup_jit_code_span(addr_u);
    if !already_rx {
        extern "C" {
            fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
        }
        let _mprotect_guard = MPROTECT_LOCK.lock();
        flush_jit_icache(protect_base as *const u8, protect_len);
        if mprotect(protect_base as *mut u8, protect_len, PROT_READ | PROT_EXEC) != 0 {
            serial_debug(b"[CL] hr_jit_exec mprotect(PROT_READ | PROT_EXEC) failed\r\n");
            return -1;
        }
        let mut state = JIT_ABI_STATE.lock();
        state.last_rx = Some((protect_base, protect_len));
    }
    let func: extern "C" fn() -> i64 = core::mem::transmute(code_addr as *const u8);
    func()
}

/// Register an external symbol in the global symbol table for compiled JIT code.
///
/// # Safety
/// `name_addr` must point to a valid UTF-8 string of `name_len` bytes, and `func_addr`
/// must be a valid executable function address.
#[no_mangle]
pub unsafe extern "C" fn hr_jit_register_symbol(
    name_addr: i64,
    name_len: i64,
    func_addr: i64,
) -> i64 {
    if name_addr <= 0 || name_len <= 0 || func_addr <= 0 {
        return -1;
    }
    #[cfg(target_arch = "aarch64")]
    let name_addr = {
        const RAM_BASE: i64 = 0x40000000;
        const MMIO_THRESH: i64 = 0x08000000;
        if name_addr < MMIO_THRESH {
            name_addr + RAM_BASE
        } else {
            name_addr
        }
    };
    let name_u = name_addr as usize;
    let len_u = name_len as usize;
    let min_valid_addr = host_page_size();
    if name_u < min_valid_addr
        || (func_addr as usize) < min_valid_addr
        || len_u > MAX_SYMBOL_NAME_BYTES
        || name_u.checked_add(len_u).is_none()
    {
        return -1;
    }
    let name_slice = core::slice::from_raw_parts(name_addr as *const u8, len_u);
    let Ok(name) = core::str::from_utf8(name_slice) else {
        return -2;
    };

    let mut state = JIT_ABI_STATE.lock();
    state.symbols.add(name, func_addr as u64);
    0
}

#[cfg(test)]
mod tests {
    use super::{
        lookup_jit_code_span, page_align_range_with, record_jit_code_span, DEFAULT_PAGE_SIZE,
    };

    #[test]
    fn test_jit_page_align_range_boundaries_and_overflow() {
        assert_eq!(page_align_range_with(0, 4096, DEFAULT_PAGE_SIZE), None);
        assert_eq!(page_align_range_with(0x1000, 0, DEFAULT_PAGE_SIZE), None);
        assert_eq!(
            page_align_range_with(0x1000, 1, DEFAULT_PAGE_SIZE),
            Some((0x1000, 4096))
        );
        assert_eq!(
            page_align_range_with(0x1000, 4096, DEFAULT_PAGE_SIZE),
            Some((0x1000, 4096))
        );
        assert_eq!(
            page_align_range_with(0x1F00, 512, DEFAULT_PAGE_SIZE),
            Some((0x1000, 8192))
        );
        assert_eq!(
            page_align_range_with(usize::MAX - 16, 64, DEFAULT_PAGE_SIZE),
            None
        );
    }

    #[test]
    fn test_jit_span_map_retains_more_than_32_multipage_spans_and_rejects_unaligned() {
        let page_size = super::host_page_size();
        let span_stride = 4 * page_size;
        let multipage_len = 3 * page_size;
        const BASE_START: usize = 0x5000_0000;
        for i in 0..64usize {
            let base = BASE_START + i * span_stride;
            record_jit_code_span(base, multipage_len);
        }
        for i in 0..64usize {
            let base = BASE_START + i * span_stride;
            let (found_base, found_len) = lookup_jit_code_span(base + page_size + 64).0;
            assert_eq!(found_base, base);
            assert_eq!(found_len, multipage_len);
        }

        #[cfg(unix)]
        unsafe {
            let src = "cook main || ~> d-_-b {uwu} cooked 7 >_< {owo}";
            let unaligned_buf = [0u64; 1024];
            let base_addr = unaligned_buf.as_ptr() as usize;
            let unaligned_addr = if (base_addr & (super::host_page_size() - 1)) == 0 {
                base_addr + 8
            } else {
                base_addr
            };
            let rc = crate::hr_jit_compile(
                src.as_ptr() as i64,
                src.len() as i64,
                unaligned_addr as i64,
                4096,
            );
            assert_eq!(
                rc, -1,
                "unaligned code_buf must be rejected before mprotect"
            );
        }
    }

    #[test]
    #[cfg(all(target_arch = "x86_64", unix))]
    fn test_hr_jit_exec_protects_full_multipage_code_span() {
        use alloc::{format, string::String};

        use target_lexicon::Triple;

        use crate::{compile_jit_at, hr_jit_exec, SymbolTable};

        extern "C" {
            fn mmap(
                addr: *mut u8,
                len: usize,
                prot: i32,
                flags: i32,
                fd: i32,
                offset: i64,
            ) -> *mut u8;
            fn munmap(addr: *mut u8, len: usize) -> i32;
            fn fork() -> i32;
            fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
            fn _exit(status: i32) -> !;
        }

        const MAP_PRIVATE: i32 = 2;
        const MAP_ANONYMOUS: i32 = if cfg!(any(target_os = "linux", target_os = "android")) {
            0x20
        } else {
            0x1000
        };
        const BUF_LEN: usize = 32 * 1024;

        const STEP_COUNT: i64 = 80;
        let mut src = String::new();
        for idx in 0..STEP_COUNT {
            src.push_str(&format!(
                "cook step_{idx} |d-_-b acc| ~> d-_-b {{uwu}}\n\
                 \x20 jk d-_-b v ~> acc +_+ {idx} +_+ 1 >_<\n\
                 \x20 v ~> (v *_* 3) -_- (acc *_* 2) >_<\n\
                 \x20 cooked v >_<\n\
                 {{owo}}\n"
            ));
        }
        src.push_str("cook main || ~> d-_-b {uwu}\n  jk d-_-b total ~> 0 >_<\n");
        for idx in 0..STEP_COUNT {
            src.push_str(&format!("  total ~> step_{idx} total // >_<\n"));
        }
        src.push_str("  cooked total >_<\n{owo}\n");

        unsafe {
            let ptr = mmap(
                core::ptr::null_mut(),
                BUF_LEN,
                super::PROT_READ | super::PROT_WRITE,
                MAP_PRIVATE | MAP_ANONYMOUS,
                -1,
                0,
            );
            assert!(!ptr.is_null() && (ptr as isize) != -1, "mmap failed");

            let syms = SymbolTable::new();
            let code = compile_jit_at(&src, Triple::host(), &syms, ptr as u64)
                .expect("multipage JIT program must compile");
            assert!(
                code.len() > super::DEFAULT_PAGE_SIZE,
                "expected multi-page JIT code (> 4096 B), got {} B",
                code.len()
            );
            assert!(code.len() <= BUF_LEN);
            core::ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());

            let pid = fork();
            assert!(pid >= 0, "fork failed");
            if pid == 0 {
                let actual = hr_jit_exec(ptr as i64);
                // Each step_i(acc) computes (acc + i + 1)*3 - 2*acc = acc + 3*(i + 1).
                let expected = 3 * (STEP_COUNT * (STEP_COUNT + 1) / 2);
                if actual == expected {
                    _exit(0);
                } else {
                    _exit(2);
                }
            }

            let mut status: i32 = 0;
            let waited = waitpid(pid, &mut status, 0);
            let unmap_rc = munmap(ptr, BUF_LEN);
            assert_eq!(unmap_rc, 0);
            assert_eq!(waited, pid);
            let sig = status & 0x7F;
            let exit_code = (status >> 8) & 0xFF;
            assert!(
                sig == 0 && exit_code == 0,
                "multi-page hr_jit_exec child failed (signal={sig}, exit={exit_code})"
            );
        }
    }
}
