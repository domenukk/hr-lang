//! Exclusive page-aligned W^X JIT code buffer (`JitCodeBuffer`) with deterministic `RW -> RX`
//! sealing, architectural I-cache synchronization, and leak-safe teardown on `Drop`.

use crate::platform;

pub(crate) const MAX_JIT_CODE_BYTES: usize = 256 * 1024 * 1024;

const PROT_READ: i32 = 0x1;
const PROT_WRITE: i32 = 0x2;
const PROT_EXEC: i32 = 0x4;
#[cfg(unix)]
const MAP_PRIVATE: i32 = 0x2;
#[cfg(all(unix, target_os = "linux"))]
const MAP_ANONYMOUS: i32 = 0x20;
#[cfg(all(unix, not(target_os = "linux")))]
const MAP_ANONYMOUS: i32 = 0x1000;
#[cfg(all(unix, target_os = "macos"))]
const MAP_JIT: i32 = 0x0800;
#[cfg(all(unix, any(target_os = "linux", target_os = "android")))]
const SC_PAGESIZE: i32 = 30;
#[cfg(all(unix, any(target_os = "macos", target_os = "ios")))]
const SC_PAGESIZE: i32 = 29;
#[cfg(all(unix, any(target_os = "freebsd", target_os = "dragonfly")))]
const SC_PAGESIZE: i32 = 47;
#[cfg(all(unix, any(target_os = "netbsd", target_os = "openbsd")))]
const SC_PAGESIZE: i32 = 28;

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

fn runtime_page_size() -> usize {
    #[cfg(all(
        unix,
        any(
            target_os = "linux",
            target_os = "android",
            target_os = "macos",
            target_os = "ios",
            target_os = "freebsd",
            target_os = "dragonfly",
            target_os = "netbsd",
            target_os = "openbsd",
        )
    ))]
    {
        extern "C" {
            fn sysconf(name: i32) -> isize;
        }
        let queried = unsafe { sysconf(SC_PAGESIZE) };
        if queried > 0 {
            let page = queried as usize;
            if page.is_power_of_two() && page >= libhr_common::PAGE_SIZE {
                return page;
            }
        }
    }
    libhr_common::PAGE_SIZE
}

#[cfg(all(unix, target_os = "macos"))]
#[inline]
unsafe fn set_macos_jit_write_protect(write_protected: bool) {
    extern "C" {
        fn pthread_jit_write_protect_np(enabled: i32);
    }
    pthread_jit_write_protect_np(i32::from(write_protected));
}

fn align_up_page(len: usize) -> Result<usize, &'static str> {
    if len == 0 || len > MAX_JIT_CODE_BYTES {
        return Err("invalid wasm JIT code region size");
    }
    let page_mask = runtime_page_size() - 1;
    len.checked_add(page_mask)
        .map(|v| v & !page_mask)
        .ok_or("compiled code page alignment overflow")
}

/// Fill exclusive JIT code pages with architectural breakpoint/trap bytes before installing code.
unsafe fn fill_trap_padding(ptr: *mut u8, len: usize) {
    #[cfg(target_arch = "x86_64")]
    {
        const X86_INT3: u8 = 0xCC;
        core::ptr::write_bytes(ptr, X86_INT3, len);
    }
    #[cfg(target_arch = "aarch64")]
    {
        const AARCH64_BRK0_LE: [u8; 4] = 0xD420_0000u32.to_le_bytes();
        let mut off = 0usize;
        while off + 4 <= len {
            core::ptr::copy_nonoverlapping(AARCH64_BRK0_LE.as_ptr(), ptr.add(off), 4);
            off += 4;
        }
    }
}

/// Exclusive page-aligned W^X JIT executable buffer with deterministic `RW` restore + unmap on `Drop`.
///
/// Never calls `mprotect` on arbitrary caller heap `Vec<u8>` slices, preventing shared-page
/// heap allocator corruption.
pub struct JitCodeBuffer {
    ptr: *mut u8,
    mapped_len: usize,
    is_executable: bool,
    #[cfg(not(unix))]
    raw_alloc_ptr: *mut u8,
    #[cfg(not(unix))]
    raw_alloc_len: usize,
}

impl JitCodeBuffer {
    /// Allocate an exclusive page-aligned `PROT_READ | PROT_WRITE` region holding at least `size` bytes.
    pub fn allocate(size: usize) -> Result<Self, &'static str> {
        let page_size = runtime_page_size();
        let mapped_len = align_up_page(size)?;
        #[cfg(unix)]
        {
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
            }
            #[cfg(target_os = "macos")]
            let (init_prot, init_flags) = (
                PROT_READ | PROT_WRITE | PROT_EXEC,
                MAP_PRIVATE | MAP_ANONYMOUS | MAP_JIT,
            );
            #[cfg(not(target_os = "macos"))]
            let (init_prot, init_flags) = (PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS);

            let map_failed = usize::MAX as *mut u8;
            let raw = unsafe {
                mmap(
                    core::ptr::null_mut(),
                    mapped_len,
                    init_prot,
                    init_flags,
                    -1,
                    0,
                )
            };
            if raw.is_null() || raw == map_failed {
                return Err("mmap(PROT_READ | PROT_WRITE) failed for exclusive wasm JIT pages");
            }
            if (raw as usize) & (page_size - 1) != 0 {
                let rc = unsafe { munmap(raw, mapped_len) };
                if rc != 0 {
                    platform::debug(b"[WASM-RT] munmap failed after unaligned mmap\n");
                }
                return Err("mmap returned non-page-aligned JIT buffer");
            }
            #[cfg(target_os = "macos")]
            unsafe {
                // Keep thread-local APRR write access enabled until `write_and_seal_rx` seals `R-X`.
                set_macos_jit_write_protect(false);
            }
            Ok(Self {
                ptr: raw,
                mapped_len,
                is_executable: false,
            })
        }
        #[cfg(not(unix))]
        {
            // Over-allocate with full leading + trailing page margin at standard 16-byte heap
            // alignment so `self.ptr` is guaranteed `page_size`-aligned even on simple bump/freelist
            // allocators, and `[self.ptr, self.ptr + mapped_len)` never shares a hardware page with
            // any allocator block header or neighboring heap object during W^X `mprotect`.
            const RAW_HEAP_ALIGN: usize = 16;
            let raw_alloc_len = mapped_len
                .checked_add(page_size.saturating_mul(2))
                .ok_or("wasm JIT buffer guard padding overflow")?;
            let layout = core::alloc::Layout::from_size_align(raw_alloc_len, RAW_HEAP_ALIGN)
                .map_err(|err| {
                    let msg = alloc::format!("[WASM-RT] invalid JIT buffer layout: {err}\n");
                    platform::debug(msg.as_bytes());
                    "invalid layout for wasm JIT buffer"
                })?;
            let raw_alloc_ptr = unsafe { alloc::alloc::alloc_zeroed(layout) };
            if raw_alloc_ptr.is_null() {
                return Err("failed to allocate exclusive page-aligned wasm JIT pages");
            }
            let aligned_addr = ((raw_alloc_ptr as usize) + page_size) & !(page_size - 1);
            Ok(Self {
                ptr: aligned_addr as *mut u8,
                mapped_len,
                is_executable: false,
                raw_alloc_ptr,
                raw_alloc_len,
            })
        }
    }

    #[cfg(unix)]
    unsafe fn release_unix_mapping(&mut self) {
        if self.ptr.is_null() || self.mapped_len == 0 {
            return;
        }
        extern "C" {
            fn munmap(addr: *mut u8, len: usize) -> i32;
        }
        let rc = munmap(self.ptr, self.mapped_len);
        if rc != 0 {
            platform::debug(b"[WASM-RT] munmap failed on JitCodeBuffer cleanup\n");
        }
        self.ptr = core::ptr::null_mut();
        self.mapped_len = 0;
        self.is_executable = false;
    }

    /// Page-aligned base address of this exclusive code mapping.
    #[inline]
    pub fn base_addr(&self) -> u64 {
        self.ptr as u64
    }

    /// Total mapped page-aligned byte capacity.
    #[inline]
    pub fn mapped_len(&self) -> usize {
        self.mapped_len
    }

    /// Returns `true` once transitioned to `PROT_READ | PROT_EXEC`.
    #[inline]
    pub fn is_executable(&self) -> bool {
        self.is_executable
    }

    /// Copy `code` into the writable mapping, flush the I-cache, and transition `RW -> RX` (strict W^X).
    pub fn write_and_seal_rx(&mut self, code: &[u8]) -> Result<(), &'static str> {
        if self.ptr.is_null() || self.mapped_len == 0 {
            return Err("invalid unmapped wasm JIT code region");
        }
        if code.is_empty() {
            return Err("wasm module contains no executable code");
        }
        if code.len() > self.mapped_len {
            return Err("compiled code too large for code region");
        }
        let sealed_len = align_up_page(code.len())?;
        #[cfg(not(all(unix, target_os = "macos")))]
        extern "C" {
            fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
        }
        unsafe {
            #[cfg(all(unix, target_os = "macos"))]
            {
                set_macos_jit_write_protect(false);
                self.is_executable = false;
                fill_trap_padding(self.ptr, sealed_len);
                core::ptr::copy_nonoverlapping(code.as_ptr(), self.ptr, code.len());
                set_macos_jit_write_protect(true);
                flush_jit_icache(self.ptr as *const u8, code.len());
                self.is_executable = true;
            }
            #[cfg(not(all(unix, target_os = "macos")))]
            {
                if self.is_executable {
                    if mprotect(self.ptr, self.mapped_len, PROT_READ | PROT_WRITE) != 0 {
                        #[cfg(unix)]
                        self.release_unix_mapping();
                        return Err("mprotect(PROT_READ | PROT_WRITE) failed for wasm code region");
                    }
                    self.is_executable = false;
                }
                fill_trap_padding(self.ptr, sealed_len);
                core::ptr::copy_nonoverlapping(code.as_ptr(), self.ptr, code.len());
                flush_jit_icache(self.ptr as *const u8, code.len());
                if mprotect(self.ptr, self.mapped_len, PROT_READ | PROT_EXEC) != 0 {
                    #[cfg(unix)]
                    self.release_unix_mapping();
                    return Err("mprotect(PROT_READ | PROT_EXEC) failed for wasm code region");
                }
                self.is_executable = true;
            }
        }
        Ok(())
    }
}

impl Drop for JitCodeBuffer {
    fn drop(&mut self) {
        if self.ptr.is_null() || self.mapped_len == 0 {
            return;
        }
        unsafe {
            #[cfg(all(unix, target_os = "macos"))]
            {
                set_macos_jit_write_protect(true);
                self.release_unix_mapping();
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                extern "C" {
                    fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
                }
                if self.is_executable {
                    let rc = mprotect(self.ptr, self.mapped_len, PROT_READ | PROT_WRITE);
                    if rc != 0 {
                        platform::debug(
                            b"[WASM-RT] mprotect(PROT_READ | PROT_WRITE) failed on JitCodeBuffer drop\n",
                        );
                    }
                    self.is_executable = false;
                }
                self.release_unix_mapping();
            }
            #[cfg(not(unix))]
            {
                extern "C" {
                    fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
                }
                if self.is_executable {
                    let rc = mprotect(self.ptr, self.mapped_len, PROT_READ | PROT_WRITE);
                    if rc != 0 {
                        platform::debug(
                            b"[WASM-RT] ERROR: mprotect(RW) failed on JitCodeBuffer drop; leaking R-X pages safely\n",
                        );
                        self.ptr = core::ptr::null_mut();
                        self.raw_alloc_ptr = core::ptr::null_mut();
                        self.raw_alloc_len = 0;
                        self.mapped_len = 0;
                        return;
                    }
                    self.is_executable = false;
                }
                const RAW_HEAP_ALIGN: usize = 16;
                if !self.raw_alloc_ptr.is_null() && self.raw_alloc_len > 0 {
                    match core::alloc::Layout::from_size_align(self.raw_alloc_len, RAW_HEAP_ALIGN) {
                        Ok(layout) => alloc::alloc::dealloc(self.raw_alloc_ptr, layout),
                        Err(err) => {
                            let msg = alloc::format!(
                                "[WASM-RT] invalid layout on JitCodeBuffer drop: {err}\n"
                            );
                            platform::debug(msg.as_bytes());
                        }
                    }
                }
                self.ptr = core::ptr::null_mut();
                self.raw_alloc_ptr = core::ptr::null_mut();
                self.raw_alloc_len = 0;
                self.mapped_len = 0;
            }
        }
    }
}
