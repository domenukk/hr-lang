//! Shared Zero-Copy String Utilities.

use alloc::string::{String, ToString};

/// Concatenate two string slices into a new owned String.
#[inline]
pub fn hr_str_concat(s1: &str, s2: &str) -> String {
    let mut s = String::with_capacity(s1.len() + s2.len());
    s.push_str(s1);
    s.push_str(s2);
    s
}

/// Duplicate a string slice into a new owned String.
#[inline]
pub fn hr_str_dup(s: &str) -> String {
    s.to_string()
}

/// Measure length of null-terminated C string.
///
/// # Safety
/// Caller must ensure `s` points to a valid null-terminated string (or is null).
#[inline]
pub unsafe fn hr_str_len(s: *const u8) -> usize {
    c_strlen(s)
}

#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
#[inline(always)]
unsafe fn c_strlen_sse2(s: *const u8) -> usize {
    use core::arch::x86_64::{
        __m128i, _mm_cmpeq_epi8, _mm_load_si128, _mm_movemask_epi8, _mm_setzero_si128,
    };
    const SSE2_LANES: usize = 16;
    const SSE2_ALIGN_MASK: usize = SSE2_LANES - 1;

    let zero = _mm_setzero_si128();
    let offset = (s as usize) & SSE2_ALIGN_MASK;
    let mut aligned = s.wrapping_sub(offset);

    // 16-byte aligned load stays strictly inside the same 4 KiB page as `s`.
    let first_vec = _mm_load_si128(aligned.cast::<__m128i>());
    let first_mask = (_mm_movemask_epi8(_mm_cmpeq_epi8(first_vec, zero)) as u32) >> offset;
    if first_mask != 0 {
        return first_mask.trailing_zeros() as usize;
    }

    aligned = aligned.add(SSE2_LANES);
    loop {
        let vec = _mm_load_si128(aligned.cast::<__m128i>());
        let mask = _mm_movemask_epi8(_mm_cmpeq_epi8(vec, zero)) as u32;
        if mask != 0 {
            return (aligned as usize - s as usize) + mask.trailing_zeros() as usize;
        }
        aligned = aligned.add(SSE2_LANES);
    }
}

#[cfg(all(
    target_endian = "little",
    any(test, not(all(target_arch = "x86_64", target_feature = "sse2")))
))]
#[inline(always)]
pub(crate) unsafe fn c_strlen_swar(s: *const u8) -> usize {
    use crate::mem::{swar_has_zero_byte, SWAR_ALIGN_MASK, SWAR_WORD_BYTES};
    const BITS_PER_BYTE: usize = 8;
    const BYTE_SHIFT_LOG2: u32 = 3;

    let offset = (s as usize) & SWAR_ALIGN_MASK;
    let mut aligned = s.wrapping_sub(offset);

    // 8-byte aligned load stays strictly inside the same 4 KiB page as `s`.
    let mut word = aligned.cast::<u64>().read();
    if offset != 0 {
        // Fill pre-pointer lanes with 0xFF so pre-pointer NUL bytes cannot trigger or borrow into [offset..8).
        let pre_mask = (1u64 << (offset * BITS_PER_BYTE)) - 1;
        word |= pre_mask;
    }
    let first_mask = swar_has_zero_byte(word);
    if first_mask != 0 {
        return ((first_mask.trailing_zeros() >> BYTE_SHIFT_LOG2) as usize) - offset;
    }

    aligned = aligned.add(SWAR_WORD_BYTES);
    loop {
        let word = aligned.cast::<u64>().read();
        let mask = swar_has_zero_byte(word);
        if mask != 0 {
            return (aligned as usize - s as usize)
                + ((mask.trailing_zeros() >> BYTE_SHIFT_LOG2) as usize);
        }
        aligned = aligned.add(SWAR_WORD_BYTES);
    }
}

/// Measure length of null-terminated C string with null-pointer safety.
///
/// Uses 16-byte aligned SSE2 on `x86_64` and 64-bit aligned SWAR on `aarch64` / little-endian
/// targets without ever crossing a 4 KiB page boundary.
///
/// # Safety
/// If `s` is non-null, it must point to a valid null-terminated C string.
#[inline(always)]
pub unsafe fn c_strlen(s: *const u8) -> usize {
    if s.is_null() {
        return 0;
    }
    #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
    {
        c_strlen_sse2(s)
    }
    #[cfg(all(
        target_endian = "little",
        not(all(target_arch = "x86_64", target_feature = "sse2"))
    ))]
    {
        c_strlen_swar(s)
    }
    #[cfg(all(
        not(target_endian = "little"),
        not(all(target_arch = "x86_64", target_feature = "sse2"))
    ))]
    {
        let mut len = 0;
        while *s.add(len) != 0 {
            len += 1;
        }
        len
    }
}

/// Bounded C string length (`strnlen`).
///
/// # Safety
/// If `s` is non-null, it must be valid up to the first NUL or `maxlen` bytes.
#[inline]
pub unsafe fn c_strnlen(s: *const u8, maxlen: usize) -> usize {
    if s.is_null() || maxlen == 0 {
        return 0;
    }
    let nul_ptr = crate::mem::c_memchr(s, 0, maxlen);
    if nul_ptr.is_null() {
        maxlen
    } else {
        nul_ptr as usize - s as usize
    }
}

/// Explicit string deallocator (drops owned String).
#[inline]
pub fn hr_str_free(s: String) {
    drop(s);
}

/// Compare two null-terminated C strings for equality.
///
/// # Safety
/// Caller must ensure both `s1` and `s2` point to valid null-terminated strings (or are null).
#[inline]
pub unsafe fn hr_str_eq(s1: *const u8, s2: *const u8) -> bool {
    c_strcmp(s1, s2) == 0
}

/// Standard C `strcmp` with null-pointer safety and 64-bit aligned SWAR fast path.
///
/// # Safety
/// If non-null, `s1` and `s2` must point to valid null-terminated C strings.
#[inline]
pub unsafe fn c_strcmp(s1: *const u8, s2: *const u8) -> i32 {
    if core::ptr::eq(s1, s2) {
        return 0;
    }
    if s1.is_null() {
        return -1;
    }
    if s2.is_null() {
        return 1;
    }
    #[cfg(target_endian = "little")]
    {
        use crate::mem::{
            swar_has_zero_byte, PAGE_MASK, PAGE_SIZE, SWAR_ALIGN_MASK, SWAR_WORD_BYTES,
        };
        const SAFE_PAGE_OFFSET_MAX: usize = PAGE_SIZE - SWAR_WORD_BYTES;

        let mut p1 = s1;
        let mut p2 = s2;

        while ((p1 as usize) & SWAR_ALIGN_MASK) != 0 {
            let b1 = *p1;
            let b2 = *p2;
            if b1 != b2 {
                return (b1 as i32) - (b2 as i32);
            }
            if b1 == 0 {
                return 0;
            }
            p1 = p1.add(1);
            p2 = p2.add(1);
        }

        if ((p2 as usize) & SWAR_ALIGN_MASK) == 0 {
            loop {
                let w1 = p1.cast::<u64>().read();
                let w2 = p2.cast::<u64>().read();
                if w1 != w2 || swar_has_zero_byte(w1) != 0 {
                    break;
                }
                p1 = p1.add(SWAR_WORD_BYTES);
                p2 = p2.add(SWAR_WORD_BYTES);
            }
        } else {
            loop {
                if ((p2 as usize) & PAGE_MASK) <= SAFE_PAGE_OFFSET_MAX {
                    let w1 = p1.cast::<u64>().read();
                    let w2 = p2.cast::<u64>().read_unaligned();
                    if w1 != w2 || swar_has_zero_byte(w1) != 0 {
                        break;
                    }
                    p1 = p1.add(SWAR_WORD_BYTES);
                    p2 = p2.add(SWAR_WORD_BYTES);
                } else {
                    loop {
                        let b1 = *p1;
                        let b2 = *p2;
                        if b1 != b2 {
                            return (b1 as i32) - (b2 as i32);
                        }
                        if b1 == 0 {
                            return 0;
                        }
                        p1 = p1.add(1);
                        p2 = p2.add(1);
                        if ((p1 as usize) & SWAR_ALIGN_MASK) == 0 {
                            break;
                        }
                    }
                }
            }
        }

        loop {
            let b1 = *p1;
            let b2 = *p2;
            if b1 != b2 {
                return (b1 as i32) - (b2 as i32);
            }
            if b1 == 0 {
                return 0;
            }
            p1 = p1.add(1);
            p2 = p2.add(1);
        }
    }
    #[cfg(not(target_endian = "little"))]
    {
        let mut i = 0;
        loop {
            let b1 = *s1.add(i);
            let b2 = *s2.add(i);
            if b1 != b2 {
                return (b1 as i32) - (b2 as i32);
            }
            if b1 == 0 {
                return 0;
            }
            i += 1;
        }
    }
}

/// Bounded C `strncmp` with null-pointer safety and 64-bit aligned SWAR fast path.
///
/// # Safety
/// If non-null and `n > 0`, `s1` and `s2` must be valid up to NUL or `n` bytes.
#[inline]
pub unsafe fn c_strncmp(s1: *const u8, s2: *const u8, n: usize) -> i32 {
    if n == 0 || core::ptr::eq(s1, s2) {
        return 0;
    }
    if s1.is_null() {
        return -1;
    }
    if s2.is_null() {
        return 1;
    }
    #[cfg(target_endian = "little")]
    {
        use crate::mem::{
            swar_has_zero_byte, PAGE_MASK, PAGE_SIZE, SWAR_ALIGN_MASK, SWAR_WORD_BYTES,
        };
        const SAFE_PAGE_OFFSET_MAX: usize = PAGE_SIZE - SWAR_WORD_BYTES;

        let mut p1 = s1;
        let mut p2 = s2;
        let mut rem = n;

        while rem > 0 && ((p1 as usize) & SWAR_ALIGN_MASK) != 0 {
            let c1 = *p1;
            let c2 = *p2;
            if c1 != c2 {
                return (c1 as i32) - (c2 as i32);
            }
            if c1 == 0 {
                return 0;
            }
            p1 = p1.add(1);
            p2 = p2.add(1);
            rem -= 1;
        }

        if ((p2 as usize) & SWAR_ALIGN_MASK) == 0 {
            while rem >= SWAR_WORD_BYTES {
                let w1 = p1.cast::<u64>().read();
                let w2 = p2.cast::<u64>().read();
                if w1 != w2 || swar_has_zero_byte(w1) != 0 {
                    break;
                }
                p1 = p1.add(SWAR_WORD_BYTES);
                p2 = p2.add(SWAR_WORD_BYTES);
                rem -= SWAR_WORD_BYTES;
            }
        } else {
            while rem >= SWAR_WORD_BYTES {
                if ((p2 as usize) & PAGE_MASK) <= SAFE_PAGE_OFFSET_MAX {
                    let w1 = p1.cast::<u64>().read();
                    let w2 = p2.cast::<u64>().read_unaligned();
                    if w1 != w2 || swar_has_zero_byte(w1) != 0 {
                        break;
                    }
                    p1 = p1.add(SWAR_WORD_BYTES);
                    p2 = p2.add(SWAR_WORD_BYTES);
                    rem -= SWAR_WORD_BYTES;
                } else {
                    for _ in 0..SWAR_WORD_BYTES {
                        let c1 = *p1;
                        let c2 = *p2;
                        if c1 != c2 {
                            return (c1 as i32) - (c2 as i32);
                        }
                        if c1 == 0 {
                            return 0;
                        }
                        p1 = p1.add(1);
                        p2 = p2.add(1);
                        rem -= 1;
                    }
                }
            }
        }

        while rem > 0 {
            let c1 = *p1;
            let c2 = *p2;
            if c1 != c2 {
                return (c1 as i32) - (c2 as i32);
            }
            if c1 == 0 {
                return 0;
            }
            p1 = p1.add(1);
            p2 = p2.add(1);
            rem -= 1;
        }
        0
    }
    #[cfg(not(target_endian = "little"))]
    {
        for i in 0..n {
            let c1 = *s1.add(i);
            let c2 = *s2.add(i);
            if c1 != c2 {
                return (c1 as i32) - (c2 as i32);
            }
            if c1 == 0 {
                return 0;
            }
        }
        0
    }
}

#[inline]
const fn ascii_to_lower(c: u8) -> u8 {
    if c >= b'A' && c <= b'Z' {
        c + 32
    } else {
        c
    }
}

/// Case-insensitive C `strcasecmp` with null-pointer safety.
///
/// # Safety
/// If non-null, `s1` and `s2` must point to valid null-terminated C strings.
#[inline]
pub unsafe fn c_strcasecmp(s1: *const u8, s2: *const u8) -> i32 {
    if s1.is_null() || s2.is_null() {
        if s1.is_null() && s2.is_null() {
            return 0;
        }
        return if s1.is_null() { -1 } else { 1 };
    }
    let mut i = 0;
    loop {
        let c1 = ascii_to_lower(*s1.add(i));
        let c2 = ascii_to_lower(*s2.add(i));
        if c1 != c2 {
            return (c1 as i32) - (c2 as i32);
        }
        if c1 == 0 {
            return 0;
        }
        i += 1;
    }
}

/// Standard C `strcpy` with null-pointer safety.
///
/// # Safety
/// If non-null, `src` must be a valid C string and `dest` must have space for `c_strlen(src) + 1` bytes.
#[inline]
pub unsafe fn c_strcpy(dest: *mut u8, src: *const u8) -> *mut u8 {
    if dest.is_null() || src.is_null() {
        return dest;
    }
    let mut i = 0;
    loop {
        let b = *src.add(i);
        *dest.add(i) = b;
        if b == 0 {
            break;
        }
        i += 1;
    }
    dest
}

/// Bounded C `strncpy` with null-pointer safety.
///
/// # Safety
/// If non-null, `dest` must be valid for writes of `n` bytes.
#[inline]
pub unsafe fn c_strncpy(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if dest.is_null() || src.is_null() {
        return dest;
    }
    let mut i = 0;
    while i < n && *src.add(i) != 0 {
        *dest.add(i) = *src.add(i);
        i += 1;
    }
    while i < n {
        *dest.add(i) = 0;
        i += 1;
    }
    dest
}

/// Standard C `strcat` with null-pointer safety.
///
/// # Safety
/// If non-null, `dest` and `src` must be valid C strings and `dest` must have sufficient capacity.
#[inline]
pub unsafe fn c_strcat(dest: *mut u8, src: *const u8) -> *mut u8 {
    if dest.is_null() || src.is_null() {
        return dest;
    }
    let dest_len = c_strlen(dest);
    c_strcpy(dest.add(dest_len), src);
    dest
}

/// Bounded C `strncat` with null-pointer safety.
///
/// # Safety
/// If non-null, `dest` and `src` must be valid C strings and `dest` must have sufficient capacity.
#[inline]
pub unsafe fn c_strncat(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if dest.is_null() || src.is_null() {
        return dest;
    }
    let dest_len = c_strlen(dest);
    let mut i = 0;
    while i < n && *src.add(i) != 0 {
        *dest.add(dest_len + i) = *src.add(i);
        i += 1;
    }
    *dest.add(dest_len + i) = 0;
    dest
}

/// Standard C `strchr` with null-pointer safety.
///
/// # Safety
/// If non-null, `s` must point to a valid null-terminated C string.
#[inline]
pub unsafe fn c_strchr(s: *const u8, c: i32) -> *const u8 {
    if s.is_null() {
        return core::ptr::null();
    }
    let byte = c as u8;
    let mut p = s;
    loop {
        if *p == byte {
            return p;
        }
        if *p == 0 {
            return core::ptr::null();
        }
        p = p.add(1);
    }
}

/// Standard C `strrchr` with null-pointer safety.
///
/// # Safety
/// If non-null, `s` must point to a valid null-terminated C string.
#[inline]
pub unsafe fn c_strrchr(s: *const u8, c: i32) -> *const u8 {
    if s.is_null() {
        return core::ptr::null();
    }
    let byte = c as u8;
    let mut found: *const u8 = core::ptr::null();
    let mut p = s;
    loop {
        if *p == byte {
            found = p;
        }
        if *p == 0 {
            return found;
        }
        p = p.add(1);
    }
}

/// Standard C `strstr` substring search with null-pointer safety.
///
/// # Safety
/// If non-null, `haystack` and `needle` must point to valid null-terminated C strings.
#[inline]
pub unsafe fn c_strstr(haystack: *const u8, needle: *const u8) -> *const u8 {
    if needle.is_null() || *needle == 0 {
        return haystack;
    }
    if haystack.is_null() {
        return core::ptr::null();
    }
    let needle_len = c_strlen(needle);
    let mut h = haystack;
    while *h != 0 {
        let mut match_found = true;
        for i in 0..needle_len {
            if *h.add(i) == 0 || *h.add(i) != *needle.add(i) {
                match_found = false;
                break;
            }
        }
        if match_found {
            return h;
        }
        h = h.add(1);
    }
    core::ptr::null()
}

/// Standard C `strspn` prefix length.
///
/// # Safety
/// If non-null, `s` and `accept` must point to valid null-terminated C strings.
#[inline]
pub unsafe fn c_strspn(s: *const u8, accept: *const u8) -> usize {
    if s.is_null() || accept.is_null() {
        return 0;
    }
    let mut count = 0;
    while *s.add(count) != 0 {
        let c = *s.add(count);
        let mut found = false;
        let mut a = accept;
        while *a != 0 {
            if *a == c {
                found = true;
                break;
            }
            a = a.add(1);
        }
        if !found {
            break;
        }
        count += 1;
    }
    count
}

/// Standard C `strcspn` complement prefix length.
///
/// # Safety
/// If non-null, `s` and `reject` must point to valid null-terminated C strings.
#[inline]
pub unsafe fn c_strcspn(s: *const u8, reject: *const u8) -> usize {
    if s.is_null() || reject.is_null() {
        return 0;
    }
    let mut count = 0;
    while *s.add(count) != 0 {
        let c = *s.add(count);
        let mut found = false;
        let mut r = reject;
        while *r != 0 {
            if *r == c {
                found = true;
                break;
            }
            r = r.add(1);
        }
        if found {
            break;
        }
        count += 1;
    }
    count
}

/// Format an `i64` into a stack buffer `[u8; 32]` (null-terminated at index `31`),
/// returning the slice of formatted ASCII digits (excluding the trailing NUL).
#[inline]
pub fn format_i64_into(val: i64, buf: &mut [u8; 32]) -> &[u8] {
    buf[31] = 0;
    if val == i64::MIN {
        let min_bytes = b"-9223372036854775808";
        let start = 31 - min_bytes.len();
        buf[start..31].copy_from_slice(min_bytes);
        return &buf[start..31];
    }
    let mut i = 31;
    let is_neg = val < 0;
    let mut n = if is_neg { -val } else { val };
    if n == 0 {
        i -= 1;
        buf[i] = b'0';
    } else {
        while n > 0 {
            i -= 1;
            buf[i] = (n % 10) as u8 + b'0';
            n /= 10;
        }
    }
    if is_neg {
        i -= 1;
        buf[i] = b'-';
    }
    &buf[i..31]
}

/// Escape a string for JSON output.
pub fn escape_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                use core::fmt::Write;
                if let Err(err) = write!(out, "\\u{:04x}", c as u32) {
                    unreachable!("writing into String cannot fail: {err}");
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Parse a raw HTTP request header slice into method, path, version.
pub fn parse_request(req: &str) -> Option<(&str, &str, &str)> {
    let first_line = req.lines().next()?.trim();
    let mut parts = first_line.split_whitespace();
    let method = parts.next()?;
    let path = parts.next()?;
    let version = parts.next()?;
    Some((method, path, version))
}

/// Parse an HTTP request into (method, path, body).
pub fn parse_http_request(raw: &str) -> (String, String, String) {
    let Some(first_line) = raw.lines().next() else {
        return (String::new(), String::new(), String::new());
    };

    let mut first_line_parts = first_line.split_whitespace();
    let method = first_line_parts
        .next()
        .map_or_else(String::new, String::from);
    let path = first_line_parts
        .next()
        .map_or_else(|| String::from("/"), String::from);

    let body = if let Some(pos) = raw.find("\r\n\r\n") {
        raw[pos + 4..].to_string()
    } else if let Some(pos) = raw.find("\n\n") {
        raw[pos + 2..].to_string()
    } else {
        String::new()
    };

    (method, path, body)
}
