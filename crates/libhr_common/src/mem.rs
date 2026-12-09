//! Shared Memory Helpers & Utilities.

/// Architectural 4 KiB page size in bytes (`4096`).
pub const PAGE_SIZE: usize = 4096;
/// Bitmask for the in-page byte offset (`PAGE_SIZE - 1`).
pub const PAGE_MASK: usize = PAGE_SIZE - 1;

/// Byte width of a 64-bit SWAR word (`8`).
#[cfg(target_endian = "little")]
pub(crate) const SWAR_WORD_BYTES: usize = core::mem::size_of::<u64>();
/// Bitmask for 8-byte SWAR alignment (`7`).
#[cfg(target_endian = "little")]
pub(crate) const SWAR_ALIGN_MASK: usize = SWAR_WORD_BYTES - 1;
/// Broadcast `0x01` across all 8 lanes of a `u64` for Mycroft zero-byte detection.
#[cfg(target_endian = "little")]
pub(crate) const SWAR_LO_BYTES: u64 = 0x0101_0101_0101_0101;
/// Broadcast `0x80` across all 8 lanes of a `u64` for Mycroft zero-byte detection.
#[cfg(target_endian = "little")]
pub(crate) const SWAR_HI_BYTES: u64 = 0x8080_8080_8080_8080;

/// Mycroft zero-byte detector: returns a non-zero mask with bit 7 set in the lowest zero byte
/// lane (and zero in all lower lanes) iff `word` contains at least one `0x00` byte.
#[cfg(target_endian = "little")]
#[inline(always)]
pub(crate) const fn swar_has_zero_byte(word: u64) -> u64 {
    word.wrapping_sub(SWAR_LO_BYTES) & !word & SWAR_HI_BYTES
}

/// Overflow-checked alignment up to the nearest multiple of power-of-two `align`.
/// Returns `None` if `align` is not a power of two or `addr + (align - 1)` overflows.
#[inline]
pub const fn checked_align_up(addr: usize, align: usize) -> Option<usize> {
    if !align.is_power_of_two() {
        return None;
    }
    let mask = align - 1;
    match addr.checked_add(mask) {
        Some(sum) => Some(sum & !mask),
        None => None,
    }
}

/// Align an address up to the nearest multiple of `align` (which must be a power of two).
/// Panics on non-power-of-two `align` or arithmetic overflow instead of silently wrapping to `0`.
#[inline]
pub const fn align_up(addr: usize, align: usize) -> usize {
    match checked_align_up(addr, align) {
        Some(aligned) => aligned,
        None => panic!("libhr_common::mem::align_up: invalid align or address overflow"),
    }
}

/// Align an address down to the nearest multiple of `align` (which must be a power of two).
#[inline]
pub const fn align_down(addr: usize, align: usize) -> usize {
    assert!(
        align.is_power_of_two(),
        "libhr_common::mem::align_down: align must be power of two"
    );
    addr & !(align - 1)
}

/// Overflow-free calculation of the number of 4 KiB pages required for `size_bytes`.
#[inline]
pub const fn checked_page_count(size_bytes: usize) -> Option<usize> {
    Some(size_bytes.div_ceil(PAGE_SIZE))
}

/// Calculate the number of 4 KiB pages required for a byte range without integer overflow.
#[inline]
pub const fn page_count(size_bytes: usize) -> usize {
    size_bytes.div_ceil(PAGE_SIZE)
}

/// Fast memory copy wrapper.
///
/// # Safety
/// Caller must ensure `src` is valid for reads of `len` bytes and `dest` is valid for writes of `len` bytes.
#[inline]
pub unsafe fn hr_memcpy(dest: *mut u8, src: *const u8, len: usize) -> *mut u8 {
    c_memcpy(dest, src, len)
}

/// Word-parallel `#![no_std]` C `memcpy` implementation with null-pointer safety.
/// Uses `read_volatile`/`write_volatile` in the byte tail so LLVM `LoopIdiomRecognize`
/// never lowers `c_memcpy` into a recursive call to `memcpy`.
///
/// # Safety
/// If `n > 0` and pointers are non-null, `src` and `dest` must be valid for `n` non-overlapping bytes.
#[inline(always)]
pub unsafe fn c_memcpy(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if dest.is_null() || src.is_null() || n == 0 {
        return dest;
    }
    #[cfg(all(target_arch = "x86_64", not(test)))]
    {
        core::arch::asm!(
            "rep movsb",
            inout("rdi") dest => _,
            inout("rsi") src => _,
            inout("rcx") n => _,
            options(nostack, preserves_flags)
        );
        dest
    }
    #[cfg(not(all(target_arch = "x86_64", not(test))))]
    {
        let mut i = 0;
        while i + 8 <= n {
            let word = core::ptr::read_unaligned(src.add(i) as *const u64);
            core::ptr::write_unaligned(dest.add(i) as *mut u64, word);
            i += 8;
        }
        while i < n {
            core::ptr::write_volatile(dest.add(i), core::ptr::read_volatile(src.add(i)));
            i += 1;
        }
        dest
    }
}

/// Word-parallel `#![no_std]` C `memset` implementation with null-pointer safety.
/// Uses `rep stosb` on bare-metal `x86_64` and `write_volatile` in the byte tail so LLVM
/// `LoopIdiomRecognize` never lowers `c_memset` into a recursive call to `memset`.
///
/// # Safety
/// If `n > 0` and `dest` is non-null, `dest` must be valid for writes of `n` bytes.
#[inline(always)]
pub unsafe fn c_memset(dest: *mut u8, val: i32, n: usize) -> *mut u8 {
    if dest.is_null() || n == 0 {
        return dest;
    }
    #[cfg(all(target_arch = "x86_64", not(test)))]
    {
        core::arch::asm!(
            "rep stosb",
            inout("rdi") dest => _,
            in("al") val as u8,
            inout("rcx") n => _,
            options(nostack, preserves_flags)
        );
        dest
    }
    #[cfg(not(all(target_arch = "x86_64", not(test))))]
    {
        let byte = val as u8;
        let word = u64::from_ne_bytes([byte; 8]);
        let mut i = 0;
        while i + 8 <= n {
            core::ptr::write_unaligned(dest.add(i) as *mut u64, word);
            i += 8;
        }
        while i < n {
            core::ptr::write_volatile(dest.add(i), byte);
            i += 1;
        }
        dest
    }
}

/// Word-parallel `#![no_std]` C `memmove` implementation supporting overlapping regions.
/// Uses `read_volatile`/`write_volatile` in the byte tail so LLVM `LoopIdiomRecognize`
/// never lowers `c_memmove` into a recursive call to `memmove`/`memcpy`.
///
/// # Safety
/// If `n > 0` and pointers are non-null, `src` and `dest` must be valid for `n` bytes.
#[inline(always)]
pub unsafe fn c_memmove(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if dest.is_null() || src.is_null() || n == 0 || core::ptr::eq(dest, src) {
        return dest;
    }
    #[cfg(all(target_arch = "x86_64", not(test)))]
    if (dest as usize) < (src as usize) || (dest as usize).wrapping_sub(src as usize) >= n {
        core::arch::asm!(
            "rep movsb",
            inout("rdi") dest => _,
            inout("rsi") src => _,
            inout("rcx") n => _,
            options(nostack, preserves_flags)
        );
        return dest;
    }
    if (dest as usize) < (src as usize) {
        let mut i = 0;
        while i + 8 <= n && (src as usize).wrapping_sub(dest as usize) >= 8 {
            let word = core::ptr::read_unaligned(src.add(i) as *const u64);
            core::ptr::write_unaligned(dest.add(i) as *mut u64, word);
            i += 8;
        }
        while i < n {
            core::ptr::write_volatile(dest.add(i), core::ptr::read_volatile(src.add(i)));
            i += 1;
        }
    } else {
        let mut i = n;
        while i >= 8 && (dest as usize).wrapping_sub(src as usize) >= 8 {
            i -= 8;
            let word = core::ptr::read_unaligned(src.add(i) as *const u64);
            core::ptr::write_unaligned(dest.add(i) as *mut u64, word);
        }
        while i > 0 {
            i -= 1;
            core::ptr::write_volatile(dest.add(i), core::ptr::read_volatile(src.add(i)));
        }
    }
    dest
}

/// Word-parallel `#![no_std]` C `memcmp` implementation with null-pointer safety.
///
/// # Safety
/// If `n > 0` and pointers are non-null, `s1` and `s2` must be valid for reads of `n` bytes.
#[inline]
pub unsafe fn c_memcmp(s1: *const u8, s2: *const u8, n: usize) -> i32 {
    if s1.is_null() || s2.is_null() || n == 0 {
        return 0;
    }
    let mut i = 0;
    while i + 8 <= n {
        let w1 = core::ptr::read_unaligned(s1.add(i) as *const u64);
        let w2 = core::ptr::read_unaligned(s2.add(i) as *const u64);
        if w1 != w2 {
            let mut j = 0;
            while j < 8 {
                let a = *s1.add(i + j);
                let b = *s2.add(i + j);
                if a != b {
                    return (a as i32) - (b as i32);
                }
                j += 1;
            }
        }
        i += 8;
    }
    while i < n {
        let a = *s1.add(i);
        let b = *s2.add(i);
        if a != b {
            return (a as i32) - (b as i32);
        }
        i += 1;
    }
    0
}

#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
#[inline(always)]
unsafe fn c_memchr_sse2(s: *const u8, byte: u8, n: usize) -> *const u8 {
    use core::arch::x86_64::{
        __m128i, _mm_cmpeq_epi8, _mm_load_si128, _mm_movemask_epi8, _mm_set1_epi8,
    };
    const SSE2_LANES: usize = 16;
    const SSE2_ALIGN_MASK: usize = SSE2_LANES - 1;

    let needle = _mm_set1_epi8(byte as i8);
    let offset = (s as usize) & SSE2_ALIGN_MASK;
    let mut aligned = s.wrapping_sub(offset);
    let first_avail = SSE2_LANES - offset;

    // 16-byte aligned load stays strictly inside the same 4 KiB page as `s`.
    let first_vec = _mm_load_si128(aligned.cast::<__m128i>());
    let first_mask = (_mm_movemask_epi8(_mm_cmpeq_epi8(first_vec, needle)) as u32) >> offset;
    if first_mask != 0 {
        let idx = first_mask.trailing_zeros() as usize;
        if idx < n {
            return s.add(idx);
        }
        return core::ptr::null();
    }
    if n <= first_avail {
        return core::ptr::null();
    }

    let mut rem = n - first_avail;
    aligned = aligned.add(SSE2_LANES);
    while rem >= SSE2_LANES {
        let vec = _mm_load_si128(aligned.cast::<__m128i>());
        let mask = _mm_movemask_epi8(_mm_cmpeq_epi8(vec, needle)) as u32;
        if mask != 0 {
            return aligned.add(mask.trailing_zeros() as usize);
        }
        aligned = aligned.add(SSE2_LANES);
        rem -= SSE2_LANES;
    }
    if rem > 0 {
        // `aligned` is 16-byte aligned and `rem >= 1`, so this 16-byte chunk stays in the same 4 KiB page.
        let vec = _mm_load_si128(aligned.cast::<__m128i>());
        let mask = _mm_movemask_epi8(_mm_cmpeq_epi8(vec, needle)) as u32;
        if mask != 0 {
            let idx = mask.trailing_zeros() as usize;
            if idx < rem {
                return aligned.add(idx);
            }
        }
    }
    core::ptr::null()
}

#[cfg(all(
    target_endian = "little",
    any(test, not(all(target_arch = "x86_64", target_feature = "sse2")))
))]
#[inline(always)]
pub(crate) unsafe fn c_memchr_swar(s: *const u8, byte: u8, n: usize) -> *const u8 {
    const BITS_PER_BYTE: usize = 8;
    const BYTE_SHIFT_LOG2: u32 = 3;

    let needle_word = u64::from_ne_bytes([byte; SWAR_WORD_BYTES]);
    let offset = (s as usize) & SWAR_ALIGN_MASK;
    let mut aligned = s.wrapping_sub(offset);
    let first_avail = SWAR_WORD_BYTES - offset;

    // 8-byte aligned load stays strictly inside the same 4 KiB page as `s`.
    let mut xored = aligned.cast::<u64>().read() ^ needle_word;
    if offset != 0 {
        // Fill pre-pointer lanes with 0xFF so pre-pointer matches never trigger or borrow into [offset..8).
        let pre_mask = (1u64 << (offset * BITS_PER_BYTE)) - 1;
        xored |= pre_mask;
    }
    let first_mask = swar_has_zero_byte(xored);
    if first_mask != 0 {
        let idx = ((first_mask.trailing_zeros() >> BYTE_SHIFT_LOG2) as usize) - offset;
        if idx < n {
            return s.add(idx);
        }
        return core::ptr::null();
    }
    if n <= first_avail {
        return core::ptr::null();
    }

    let mut rem = n - first_avail;
    aligned = aligned.add(SWAR_WORD_BYTES);
    while rem >= SWAR_WORD_BYTES {
        let xored = aligned.cast::<u64>().read() ^ needle_word;
        let mask = swar_has_zero_byte(xored);
        if mask != 0 {
            return aligned.add((mask.trailing_zeros() >> BYTE_SHIFT_LOG2) as usize);
        }
        aligned = aligned.add(SWAR_WORD_BYTES);
        rem -= SWAR_WORD_BYTES;
    }
    if rem > 0 {
        let xored = aligned.cast::<u64>().read() ^ needle_word;
        let mask = swar_has_zero_byte(xored);
        if mask != 0 {
            let idx = (mask.trailing_zeros() >> BYTE_SHIFT_LOG2) as usize;
            if idx < rem {
                return aligned.add(idx);
            }
        }
    }
    core::ptr::null()
}

/// Search for the first occurrence of `c` in the first `n` bytes of `s`.
///
/// Uses 16-byte aligned SSE2 on `x86_64` and 64-bit aligned SWAR on `aarch64` / little-endian
/// targets without ever crossing a 4 KiB page boundary.
///
/// # Safety
/// If `n > 0` and `s` is non-null, `s` must be valid for reads of `n` bytes.
#[inline]
pub unsafe fn c_memchr(s: *const u8, c: i32, n: usize) -> *const u8 {
    if s.is_null() || n == 0 {
        return core::ptr::null();
    }
    let byte = c as u8;
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        c_memchr_sse2(s, byte, n)
    }
    #[cfg(all(
        target_endian = "little",
        not(all(target_arch = "x86_64", target_feature = "sse2"))
    ))]
    {
        c_memchr_swar(s, byte, n)
    }
    #[cfg(all(
        not(target_endian = "little"),
        not(all(target_arch = "x86_64", target_feature = "sse2"))
    ))]
    {
        for i in 0..n {
            if *s.add(i) == byte {
                return s.add(i);
            }
        }
        core::ptr::null()
    }
}

/// Search backwards for the last occurrence of `c` in the first `n` bytes of `s`.
///
/// # Safety
/// If `n > 0` and `s` is non-null, `s` must be valid for reads of `n` bytes.
#[inline]
pub unsafe fn c_memrchr(s: *const u8, c: i32, n: usize) -> *const u8 {
    if s.is_null() || n == 0 {
        return core::ptr::null();
    }
    let byte = c as u8;
    let mut i = n;
    while i > 0 {
        i -= 1;
        if *s.add(i) == byte {
            return s.add(i);
        }
    }
    core::ptr::null()
}

/// BSD `bcmp` byte comparison.
///
/// # Safety
/// If `n > 0` and pointers are non-null, `s1` and `s2` must be valid for reads of `n` bytes.
#[inline]
pub unsafe fn c_bcmp(s1: *const u8, s2: *const u8, n: usize) -> i32 {
    if s1.is_null() || s2.is_null() {
        return if core::ptr::eq(s1, s2) { 0 } else { 1 };
    }
    if c_memcmp(s1, s2, n) == 0 {
        0
    } else {
        1
    }
}

pub use crate::kernel_layout::{
    FS_SERVER_OFF_CAP as FS_SERVER_CAP_OFFSET, FS_SERVER_OFF_PORT as FS_SERVER_PORT_OFFSET,
    MEM_FS_SERVER as FS_SERVER_BASE_ADDR,
};
/// Physical address storing the filesystem server IPC port ID (`FS_SERVER_BASE_ADDR + FS_SERVER_PORT_OFFSET`).
pub const FS_SERVER_PORT_ADDR: usize = FS_SERVER_BASE_ADDR + FS_SERVER_PORT_OFFSET;
/// Physical address storing the filesystem server capability token (`FS_SERVER_BASE_ADDR + FS_SERVER_CAP_OFFSET`).
pub const FS_SERVER_CAP_ADDR: usize = FS_SERVER_BASE_ADDR + FS_SERVER_CAP_OFFSET;
