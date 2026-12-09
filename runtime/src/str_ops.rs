//! String operations module — `extern "C"` wrappers for HR-Lang `str::*` functions.

use std::{
    ffi::{CStr, CString},
    os::raw::c_char,
};

use crate::{bytes_to_c_string_unchecked, from_c_str, handles, string_into_c_string};

/// `str::len(s)` → number of bytes in the string.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_len(s: *const c_char) -> i64 {
    if s.is_null() {
        return 0;
    }
    if let Some(len) = crate::str_buf::try_growable_str_len(s) {
        return len as i64;
    }
    // SAFETY: `s` is non-null and NUL-terminated.
    unsafe { CStr::from_ptr(s) }.to_bytes().len() as i64
}

/// `str::trim(s)` → new string with leading/trailing whitespace removed.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_trim(s: *const c_char) -> *mut c_char {
    let rs = unsafe { from_c_str(s) };
    // SAFETY: `rs` originates from a NUL-terminated `CStr`, so its subslice contains no NUL bytes.
    unsafe { bytes_to_c_string_unchecked(rs.trim().as_bytes()) }
}

/// `str::split(s, delim)` → handle to a string array.
///
/// Returns a handle ID. Use `hr_array_len` / `hr_array_get_str` to access elements.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_split(s: *const c_char, delim: *const c_char) -> i64 {
    let rs = unsafe { from_c_str(s) };
    let rd = unsafe { from_c_str(delim) };
    let parts: Vec<CString> = rs
        .split(rd)
        // SAFETY: Every subslice of NUL-free `rs` contains zero interior NUL bytes.
        .map(|p| unsafe { CString::from_vec_unchecked(p.as_bytes().to_vec()) })
        .collect();
    handles::register_cstrings(parts)
}

/// `str::contains(haystack, needle)` → 1 if found, 0 otherwise.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_contains(haystack: *const c_char, needle: *const c_char) -> i64 {
    let h = unsafe { from_c_str(haystack) };
    let n = unsafe { from_c_str(needle) };
    if h.contains(n) {
        1
    } else {
        0
    }
}

/// `str::replace(s, from, to)` → new string with all occurrences replaced.
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_replace(
    s: *const c_char,
    from: *const c_char,
    to: *const c_char,
) -> *mut c_char {
    let rs = unsafe { from_c_str(s) };
    let rf = unsafe { from_c_str(from) };
    let rt = unsafe { from_c_str(to) };
    string_into_c_string(rs.replace(rf, rt))
}

/// `str::to_upper(s)` → new uppercase string.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_to_upper(s: *const c_char) -> *mut c_char {
    let rs = unsafe { from_c_str(s) };
    string_into_c_string(rs.to_uppercase())
}

/// `str::to_lower(s)` → new lowercase string.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_to_lower(s: *const c_char) -> *mut c_char {
    let rs = unsafe { from_c_str(s) };
    string_into_c_string(rs.to_lowercase())
}

/// `str::starts_with(s, prefix)` → 1 if `s` starts with `prefix`, 0 otherwise.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_starts_with(s: *const c_char, prefix: *const c_char) -> i64 {
    let rs = unsafe { from_c_str(s) };
    let rp = unsafe { from_c_str(prefix) };
    i64::from(rs.starts_with(rp))
}

/// `str::ends_with(s, suffix)` → 1 if `s` ends with `suffix`, 0 otherwise.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_ends_with(s: *const c_char, suffix: *const c_char) -> i64 {
    let rs = unsafe { from_c_str(s) };
    let rsu = unsafe { from_c_str(suffix) };
    i64::from(rs.ends_with(rsu))
}

/// `str::chars(s)` → handle to a string array of individual characters.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_chars(s: *const c_char) -> i64 {
    let rs = unsafe { from_c_str(s) };
    if rs.is_ascii() {
        let mut out = Vec::with_capacity(rs.len());
        for &b in rs.as_bytes() {
            // SAFETY: `rs` originates from a `CStr`, so `b != 0` and `[b, 0]` has one trailing NUL.
            out.push(unsafe { CString::from_vec_with_nul_unchecked(vec![b, 0]) });
        }
        return handles::register_cstrings(out);
    }
    let mut out = Vec::with_capacity(rs.chars().count());
    let mut enc = [0u8; 4];
    for ch in rs.chars() {
        let encoded = ch.encode_utf8(&mut enc).as_bytes();
        let mut buf = Vec::with_capacity(encoded.len() + 1);
        buf.extend_from_slice(encoded);
        buf.push(0);
        // SAFETY: `rs` originates from a `CStr`, so `ch != '\0'` and `buf` has one trailing NUL.
        out.push(unsafe { CString::from_vec_with_nul_unchecked(buf) });
    }
    handles::register_cstrings(out)
}

#[inline(always)]
fn non_neg_i64_to_usize_sat(v: i64) -> usize {
    debug_assert!(v >= 0);
    match usize::try_from(v) {
        Ok(u) => u,
        Err(err) => {
            debug_assert!(
                (v as u64) > (usize::MAX as u64),
                "unexpected usize conversion error for {v}: {err}"
            );
            usize::MAX
        }
    }
}

/// `str::slice(s, start, end)` → substring `[start..end]`.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_slice(s: *const c_char, start: i64, end: i64) -> *mut c_char {
    if s.is_null() || end <= 0 {
        // SAFETY: Empty byte slice has no NULs.
        return unsafe { bytes_to_c_string_unchecked(b"") };
    }
    let st_clamped = start.max(0);
    if end <= st_clamped {
        // SAFETY: Empty byte slice has no NULs.
        return unsafe { bytes_to_c_string_unchecked(b"") };
    }
    // Single-pass bounded ASCII prefix scan up to `end` (skips full `strlen` + UTF-8 scan).
    let en_limit = non_neg_i64_to_usize_sat(end);
    if en_limit <= 4096 {
        let ptr = s.cast::<u8>();
        let mut idx = 0usize;
        let mut ascii_ok = true;
        while idx < en_limit {
            // SAFETY: `s` is NUL-terminated; loop halts immediately on the first NUL byte.
            let b = unsafe { *ptr.add(idx) };
            if b == 0 {
                break;
            }
            if b >= 0x80 {
                ascii_ok = false;
                break;
            }
            idx += 1;
        }
        if ascii_ok {
            let st = non_neg_i64_to_usize_sat(st_clamped).min(idx);
            // SAFETY: `ptr[st..idx]` contains verified non-NUL ASCII bytes (`1..=0x7f`).
            let sub = unsafe { std::slice::from_raw_parts(ptr.add(st), idx - st) };
            return unsafe { bytes_to_c_string_unchecked(sub) };
        }
    }
    let raw_bytes = unsafe { std::ffi::CStr::from_ptr(s) }.to_bytes();
    if raw_bytes.is_ascii() {
        let st = non_neg_i64_to_usize_sat(st_clamped).min(raw_bytes.len());
        let en = non_neg_i64_to_usize_sat(end.max(st_clamped)).clamp(st, raw_bytes.len());
        // SAFETY: `raw_bytes` comes from a `CStr` with no interior NULs.
        return unsafe { bytes_to_c_string_unchecked(&raw_bytes[st..en]) };
    }
    let Ok(rs) = core::str::from_utf8(raw_bytes) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    let st_idx = non_neg_i64_to_usize_sat(st_clamped);
    let en_idx = non_neg_i64_to_usize_sat(end.max(st_clamped));
    let mut byte_start = rs.len();
    let mut byte_end = rs.len();
    for (char_pos, (byte_pos, _)) in rs.char_indices().enumerate() {
        if char_pos == st_idx {
            byte_start = byte_pos;
        }
        if char_pos == en_idx {
            byte_end = byte_pos;
            break;
        }
    }
    let sliced = &rs.as_bytes()[byte_start..byte_end.max(byte_start)];
    // SAFETY: Valid UTF-8 subslice of a `CStr` contains no interior NULs.
    unsafe { bytes_to_c_string_unchecked(sliced) }
}

/// `str::index_of(s, needle)` → byte/char index of `needle` in `s`, or -1.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_index_of(s: *const c_char, needle: *const c_char) -> i64 {
    let rs = unsafe { from_c_str(s) };
    let rn = unsafe { from_c_str(needle) };
    rs.find(rn).map_or(-1, |i| i as i64)
}

/// Maximum bytes allocated by a single runtime string repeat/pad call (64 MiB).
const MAX_RUNTIME_STR_BYTES: usize = 64 * 1024 * 1024;

/// `str::repeat(s, count)` → string repeated `count` times.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_repeat(s: *const c_char, count: i64) -> *mut c_char {
    let rs = unsafe { from_c_str(s) };
    if count <= 0 || rs.is_empty() {
        // SAFETY: Empty byte slice has no NULs.
        return unsafe { bytes_to_c_string_unchecked(b"") };
    }
    let Ok(cnt) = usize::try_from(count) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    let src = rs.as_bytes();
    let Some(payload_len) = src.len().checked_mul(cnt) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    let Some(alloc_len) = payload_len.checked_add(1) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    if payload_len > MAX_RUNTIME_STR_BYTES {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    }
    let mut buf = Vec::with_capacity(alloc_len);
    for _ in 0..cnt {
        buf.extend_from_slice(src);
    }
    buf.push(0);
    // SAFETY: `src` came from a `CStr` (no NULs), repeated `cnt` times, with one trailing NUL.
    unsafe { CString::from_vec_with_nul_unchecked(buf) }.into_raw()
}

/// `str::reverse(s)` → reversed string.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_reverse(s: *const c_char) -> *mut c_char {
    let rs = unsafe { from_c_str(s) };
    let raw = rs.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len() + 1);
    if raw.is_ascii() {
        bytes.extend_from_slice(raw);
        bytes.reverse();
    } else {
        let mut enc = [0u8; 4];
        for ch in rs.chars().rev() {
            bytes.extend_from_slice(ch.encode_utf8(&mut enc).as_bytes());
        }
    }
    bytes.push(0);
    // SAFETY: `rs` came from a `CStr` (no NUL chars), reversed, with one trailing NUL.
    unsafe { CString::from_vec_with_nul_unchecked(bytes) }.into_raw()
}

#[inline]
unsafe fn pad_str_impl(
    s: *const c_char,
    width: i64,
    pad: *const c_char,
    pad_left: bool,
) -> *mut c_char {
    let s_raw: &[u8] = if s.is_null() {
        b""
    } else {
        unsafe { std::ffi::CStr::from_ptr(s) }.to_bytes()
    };
    // Fast single-allocation path for ASCII input + single-byte ASCII pad character.
    let first_pad: u8 = if pad.is_null() {
        b' '
    } else {
        let b = unsafe { *pad.cast::<u8>() };
        if b == 0 {
            b' '
        } else {
            b
        }
    };
    if first_pad < 0x80 && s_raw.is_ascii() {
        let cur_len = s_raw.len() as i64;
        if cur_len >= width {
            // SAFETY: `s_raw` comes from a `CStr` without interior NUL bytes.
            return unsafe { bytes_to_c_string_unchecked(s_raw) };
        }
        let Some(diff) = width.checked_sub(cur_len) else {
            return unsafe { bytes_to_c_string_unchecked(b"") };
        };
        let Ok(pad_count) = usize::try_from(diff) else {
            return unsafe { bytes_to_c_string_unchecked(b"") };
        };
        let Some(total_len) = s_raw.len().checked_add(pad_count) else {
            return unsafe { bytes_to_c_string_unchecked(b"") };
        };
        if total_len > MAX_RUNTIME_STR_BYTES {
            return unsafe { bytes_to_c_string_unchecked(b"") };
        }
        let Some(alloc_len) = total_len.checked_add(1) else {
            return unsafe { bytes_to_c_string_unchecked(b"") };
        };
        let mut buf: Vec<u8> = Vec::with_capacity(alloc_len);
        // SAFETY: `buf` has capacity `total_len + 1`; writes exact `s_raw` + `pad_count` non-NUL
        // ASCII bytes plus a trailing NUL terminator.
        unsafe {
            let dst = buf.as_mut_ptr();
            if pad_left {
                std::ptr::write_bytes(dst, first_pad, pad_count);
                std::ptr::copy_nonoverlapping(s_raw.as_ptr(), dst.add(pad_count), s_raw.len());
            } else {
                std::ptr::copy_nonoverlapping(s_raw.as_ptr(), dst, s_raw.len());
                std::ptr::write_bytes(dst.add(s_raw.len()), first_pad, pad_count);
            }
            *dst.add(total_len) = 0;
            buf.set_len(total_len + 1);
            return CString::from_vec_with_nul_unchecked(buf).into_raw();
        }
    }
    let rs = match core::str::from_utf8(s_raw) {
        Ok(s) => s,
        Err(err) => {
            eprintln!(
                "[HR-Runtime] str_pad invalid UTF-8 at byte {}: {err}",
                err.valid_up_to()
            );
            ""
        }
    };
    let rp = unsafe { from_c_str(pad) };
    let cur_len = if rs.is_ascii() {
        rs.len() as i64
    } else {
        rs.chars().count() as i64
    };
    if cur_len >= width {
        // SAFETY: `rs` came from a `CStr` with no interior NULs.
        return unsafe { bytes_to_c_string_unchecked(rs.as_bytes()) };
    }
    let Some(diff) = width.checked_sub(cur_len) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    let Ok(pad_count) = usize::try_from(diff) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    let rp_bytes = rp.as_bytes();
    let mut pad_utf8 = [0u8; 4];
    let pad_bytes: &[u8] = match rp_bytes.first() {
        None => b" ",
        Some(&b) if b < 0x80 => std::slice::from_ref(&rp_bytes[0]),
        Some(_) => match rp.chars().next() {
            Some(c) => c.encode_utf8(&mut pad_utf8).as_bytes(),
            None => b" ",
        },
    };
    let Some(pad_byte_len) = pad_count.checked_mul(pad_bytes.len()) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    let Some(total_len) = rs.len().checked_add(pad_byte_len) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    let Some(alloc_len) = total_len.checked_add(1) else {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    };
    if total_len > MAX_RUNTIME_STR_BYTES {
        return unsafe { bytes_to_c_string_unchecked(b"") };
    }
    let mut buf = Vec::with_capacity(alloc_len);
    if !pad_left {
        buf.extend_from_slice(rs.as_bytes());
    }
    if pad_bytes.len() == 1 {
        buf.resize(buf.len() + pad_count, pad_bytes[0]);
    } else {
        for _ in 0..pad_count {
            buf.extend_from_slice(pad_bytes);
        }
    }
    if pad_left {
        buf.extend_from_slice(rs.as_bytes());
    }
    buf.push(0);
    // SAFETY: Both `rs` and `pad_bytes` originate from `CStr`s (or `' '`) with no NUL bytes.
    unsafe { CString::from_vec_with_nul_unchecked(buf) }.into_raw()
}

/// `str::pad_start(s, width, pad)` → left-padded string.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_pad_start(
    s: *const c_char,
    width: i64,
    pad: *const c_char,
) -> *mut c_char {
    unsafe { pad_str_impl(s, width, pad, true) }
}

/// `str::pad_end(s, width, pad)` → right-padded string.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_pad_end(
    s: *const c_char,
    width: i64,
    pad: *const c_char,
) -> *mut c_char {
    unsafe { pad_str_impl(s, width, pad, false) }
}

/// Reverse an array in-place and return its handle.
#[no_mangle]
pub extern "C" fn hr_array_reverse(handle: i64) -> i64 {
    if crate::fast_slab::try_reverse(handle) {
        return handle;
    }
    if let Some(obj) = handles::get(handle) {
        match obj.as_ref() {
            handles::NativeObject::IntArray(mtx) => {
                crate::lock_recover(mtx).reverse();
            }
            handles::NativeObject::MutableStringArray(mtx) => {
                crate::lock_recover(mtx).reverse();
            }
            _ => {}
        }
    }
    handle
}

const JOIN_INT_BUF_LEN: usize = 24;
const JOIN_INT_EST_BYTES: usize = 8;

fn join_i64_slice(values: &[i64], sep: &[u8]) -> *mut c_char {
    let est = values
        .len()
        .saturating_mul(sep.len().saturating_add(JOIN_INT_EST_BYTES))
        .saturating_add(1);
    let mut buf = Vec::with_capacity(est.min(MAX_RUNTIME_STR_BYTES.saturating_add(1)));
    let mut num_buf = [0u8; JOIN_INT_BUF_LEN];
    for (i, &val) in values.iter().enumerate() {
        if i > 0 && !sep.is_empty() {
            buf.extend_from_slice(sep);
        }
        if val == 0 {
            buf.push(b'0');
        } else {
            let mut cursor =
                crate::write_u64_rev(&mut num_buf, JOIN_INT_BUF_LEN, val.unsigned_abs());
            if val < 0 {
                cursor -= 1;
                num_buf[cursor] = b'-';
            }
            buf.extend_from_slice(&num_buf[cursor..]);
        }
    }
    buf.push(0);
    // SAFETY: `sep` comes from a `CStr` (no interior NULs) and digits/`'-'` contain no NUL bytes.
    unsafe { CString::from_vec_with_nul_unchecked(buf) }.into_raw()
}

fn join_cstring_slice(values: &[CString], sep: &[u8]) -> *mut c_char {
    let payload_len: usize = values
        .iter()
        .map(|cs| cs.as_bytes().len())
        .sum::<usize>()
        .saturating_add(values.len().saturating_sub(1).saturating_mul(sep.len()));
    let mut buf = Vec::with_capacity(payload_len.saturating_add(1));
    for (i, cs) in values.iter().enumerate() {
        if i > 0 && !sep.is_empty() {
            buf.extend_from_slice(sep);
        }
        buf.extend_from_slice(cs.as_bytes());
    }
    buf.push(0);
    // SAFETY: `values` and `sep` originate from `CString`/`CStr` without interior NUL bytes.
    unsafe { CString::from_vec_with_nul_unchecked(buf) }.into_raw()
}

/// Join an array into a string separated by `sep`.
///
/// # Safety
/// `sep` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_array_join(handle: i64, sep: *const c_char) -> *mut c_char {
    let sep_bytes: &[u8] = if sep.is_null() {
        b""
    } else {
        // SAFETY: `sep` is non-null and NUL-terminated.
        unsafe { CStr::from_ptr(sep) }.to_bytes()
    };
    if let Some(snapshot) = crate::fast_slab::try_snapshot(handle) {
        return join_i64_slice(&snapshot, sep_bytes);
    }
    if let Some(obj) = handles::get(handle) {
        match obj.as_ref() {
            handles::NativeObject::IntArray(mtx) => {
                let v = crate::lock_recover(mtx);
                return join_i64_slice(&v.elems, sep_bytes);
            }
            handles::NativeObject::StringArray(v) => {
                return join_cstring_slice(v, sep_bytes);
            }
            handles::NativeObject::MutableStringArray(mtx) => {
                let v = crate::lock_recover(mtx);
                return join_cstring_slice(&v, sep_bytes);
            }
            _ => {}
        }
    }
    // SAFETY: Empty byte slice contains no NUL bytes.
    unsafe { bytes_to_c_string_unchecked(b"") }
}

/// Check if an integer array contains `val`.
#[no_mangle]
pub extern "C" fn hr_array_contains_int(handle: i64, val: i64) -> i64 {
    if let Some(found) = crate::fast_slab::try_contains(handle, val) {
        return i64::from(found);
    }
    if let Some(obj) = handles::get(handle) {
        if let handles::NativeObject::IntArray(mtx) = obj.as_ref() {
            let v = crate::lock_recover(mtx);
            return i64::from(v.contains(&val));
        }
    }
    0
}

/// Check if a string array contains `val`.
///
/// # Safety
/// `val` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_array_contains_str(handle: i64, val: *const c_char) -> i64 {
    let target: &[u8] = if val.is_null() {
        b""
    } else {
        // SAFETY: `val` is non-null and NUL-terminated.
        unsafe { CStr::from_ptr(val) }.to_bytes()
    };
    handles::with_object_or(handle, 0, |obj| match obj {
        handles::NativeObject::StringArray(v) => {
            i64::from(v.iter().any(|cs| cs.as_bytes() == target))
        }
        handles::NativeObject::MutableStringArray(mtx) => {
            let v = crate::lock_recover(mtx);
            i64::from(v.iter().any(|cs| cs.as_bytes() == target))
        }
        _ => 0,
    })
}

/// Remove a key from a GenericHashMap.
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_remove(handle: i64, key: *const c_char) {
    let k = unsafe { from_c_str(key) };
    handles::hashmap_remove_str(handle, k);
}

/// Get all values of a GenericHashMap as a StringArray handle.
#[no_mangle]
pub extern "C" fn hr_hashmap_values(handle: i64) -> i64 {
    handles::hashmap_values_str(handle)
}

/// Print a newline character to stdout.
#[no_mangle]
pub extern "C" fn hr_print_newline() {
    println!();
}

/// Read a 16-bit unsigned integer from a verified `hr_malloc` buffer or simulated memory.
#[no_mangle]
pub extern "C" fn hr_memory_read_u16(addr: i64) -> i64 {
    if let Some(val) = crate::tcp_alloc::with_live_malloc_slice(addr, 2, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 2)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this read.
        unsafe { std::ptr::read_unaligned(ptr.cast::<u16>()) }
    }) {
        return i64::from(val);
    }
    let map = crate::lock_recover(crate::sim_mem());
    let b0 = map.get(&addr).map_or(0, |&b| b);
    let b1 = map.get(&addr.wrapping_add(1)).map_or(0, |&b| b);
    i64::from(u16::from_le_bytes([b0, b1]))
}

/// Write a 16-bit unsigned integer to a verified `hr_malloc` buffer or simulated memory.
#[no_mangle]
pub extern "C" fn hr_memory_write_u16(addr: i64, val: i64) {
    if crate::tcp_alloc::with_live_malloc_slice(addr, 2, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 2)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this write.
        unsafe { std::ptr::write_unaligned(ptr.cast::<u16>(), val as u16) };
    })
    .is_some()
    {
        return;
    }
    let mut map = crate::lock_recover(crate::sim_mem());
    for (i, &b) in (val as u16).to_le_bytes().iter().enumerate() {
        map.insert(addr.wrapping_add(i as i64), b);
    }
}

/// Read a 32-bit unsigned integer from a verified `hr_malloc` buffer or simulated memory.
#[no_mangle]
pub extern "C" fn hr_memory_read_u32(addr: i64) -> i64 {
    if let Some(val) = crate::tcp_alloc::with_live_malloc_slice(addr, 4, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 4)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this read.
        unsafe { std::ptr::read_unaligned(ptr.cast::<u32>()) }
    }) {
        return i64::from(val);
    }
    let map = crate::lock_recover(crate::sim_mem());
    let mut bytes = [0u8; 4];
    for (i, slot) in bytes.iter_mut().enumerate() {
        *slot = map.get(&addr.wrapping_add(i as i64)).map_or(0, |&b| b);
    }
    i64::from(u32::from_le_bytes(bytes))
}

/// Read a 64-bit unsigned integer from a verified `hr_malloc` buffer or simulated memory.
#[no_mangle]
pub extern "C" fn hr_memory_read_u64(addr: i64) -> i64 {
    if let Some(val) = crate::tcp_alloc::with_live_malloc_slice(addr, 8, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 8)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this read.
        unsafe { std::ptr::read_unaligned(ptr.cast::<u64>()) }
    }) {
        return val as i64;
    }
    let map = crate::lock_recover(crate::sim_mem());
    let mut bytes = [0u8; 8];
    for (i, slot) in bytes.iter_mut().enumerate() {
        *slot = map.get(&addr.wrapping_add(i as i64)).map_or(0, |&b| b);
    }
    u64::from_le_bytes(bytes) as i64
}

/// Write a 64-bit unsigned integer to a verified `hr_malloc` buffer or simulated memory.
#[no_mangle]
pub extern "C" fn hr_memory_write_u64(addr: i64, val: i64) {
    if crate::tcp_alloc::with_live_malloc_slice(addr, 8, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 8)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this write.
        unsafe { std::ptr::write_unaligned(ptr.cast::<u64>(), val as u64) };
    })
    .is_some()
    {
        return;
    }
    let mut map = crate::lock_recover(crate::sim_mem());
    for (i, &b) in (val as u64).to_le_bytes().iter().enumerate() {
        map.insert(addr.wrapping_add(i as i64), b);
    }
}

/// Host GCC C-ABI forwarder for `hr_memory_read_u8`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_read_u8(addr: i64) -> i64 {
    crate::hr_memory_read_u8(addr)
}

/// Host GCC C-ABI forwarder for `hr_memory_write_u8`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_write_u8(addr: i64, val: i64) {
    crate::hr_memory_write_u8(addr, val);
}

/// Host GCC C-ABI forwarder for `hr_memory_read_u16`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_read_u16(addr: i64) -> i64 {
    hr_memory_read_u16(addr)
}

/// Host GCC C-ABI forwarder for `hr_memory_write_u16`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_write_u16(addr: i64, val: i64) {
    hr_memory_write_u16(addr, val);
}

/// Host GCC C-ABI forwarder for `hr_memory_read_u32`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_read_u32(addr: i64) -> i64 {
    hr_memory_read_u32(addr)
}

/// Host GCC C-ABI forwarder for `hr_memory_write_u32`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_write_u32(addr: i64, val: i64) {
    crate::hr_memory_write_u32(addr, val);
}

/// Host GCC C-ABI forwarder for `hr_memory_read_u64`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_read_u64(addr: i64) -> i64 {
    hr_memory_read_u64(addr)
}

/// Host GCC C-ABI forwarder for `hr_memory_write_u64`.
#[no_mangle]
pub extern "C" fn hr_rt_memory_write_u64(addr: i64, val: i64) {
    hr_memory_write_u64(addr, val);
}

/// Read an 8-bit value from a memory-mapped I/O port.
#[no_mangle]
pub extern "C" fn hr_io_read_u8(port: i64) -> i64 {
    crate::hr_memory_read_u8(port)
}

/// Write an 8-bit value to a memory-mapped I/O port.
#[no_mangle]
pub extern "C" fn hr_io_write_u8(port: i64, val: i64) {
    crate::hr_memory_write_u8(port, val);
}

/// Read a 16-bit value from a memory-mapped I/O port.
#[no_mangle]
pub extern "C" fn hr_io_read_u16(port: i64) -> i64 {
    hr_memory_read_u16(port)
}

/// Write a 16-bit value to a memory-mapped I/O port.
#[no_mangle]
pub extern "C" fn hr_io_write_u16(port: i64, val: i64) {
    hr_memory_write_u16(port, val);
}

/// Read a 32-bit value from a memory-mapped I/O port.
#[no_mangle]
pub extern "C" fn hr_io_read_u32(port: i64) -> i64 {
    hr_memory_read_u32(port)
}

/// Write a 32-bit value to a memory-mapped I/O port.
#[no_mangle]
pub extern "C" fn hr_io_write_u32(port: i64, val: i64) {
    crate::hr_memory_write_u32(port, val);
}

/// Return architecture identifier (`1` for `x86_64`, `2` for `aarch64`, `0` otherwise).
#[no_mangle]
pub extern "C" fn hr_arch_id() -> i64 {
    #[cfg(target_arch = "aarch64")]
    {
        2
    }
    #[cfg(target_arch = "x86_64")]
    {
        1
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        0
    }
}

/// Maximum number of bit-addressed slots in `owned_mask` passed to [`hr_str_join_parts`].
pub const MAX_JOIN_OWNED_MASK_BITS: usize = u64::BITS as usize;

unsafe fn free_owned_join_parts(parts: &[*const c_char], owned_mask: u64) {
    if owned_mask == 0 {
        return;
    }
    let limit = parts.len().min(MAX_JOIN_OWNED_MASK_BITS);
    let mut freed = [std::ptr::null::<c_char>(); MAX_JOIN_OWNED_MASK_BITS];
    let mut freed_len = 0usize;
    for (idx, &ptr) in parts[..limit].iter().enumerate() {
        if ((owned_mask >> idx) & 1) != 0 && !ptr.is_null() && !freed[..freed_len].contains(&ptr) {
            freed[freed_len] = ptr;
            freed_len += 1;
            unsafe { crate::hr_str_free(ptr.cast_mut()) };
        }
    }
}

/// Concatenate `count` NUL-terminated C string parts in a single heap allocation, freeing any
/// non-null input `i < 64` whose `(owned_mask >> i) & 1 != 0` via [`crate::hr_str_free`].
///
/// # Safety
/// If `count > 0` and `ptrs` is non-null, `ptrs` must reference `count` readable `*const c_char`
/// pointers, each null or pointing to a valid NUL-terminated C string. Every non-null element
/// flagged in `owned_mask` must have been allocated by `CString::into_raw`.
#[no_mangle]
pub unsafe extern "C" fn hr_str_join_parts(
    ptrs: *const *const c_char,
    owned_mask: u64,
    count: usize,
) -> *mut c_char {
    if ptrs.is_null() || count == 0 {
        // SAFETY: Empty byte slice has no NUL bytes.
        return unsafe { bytes_to_c_string_unchecked(b"") };
    }
    let parts = unsafe { std::slice::from_raw_parts(ptrs, count) };
    let mut stack_lens = [0usize; MAX_JOIN_OWNED_MASK_BITS];
    let mut heap_lens: Vec<usize> = if count > MAX_JOIN_OWNED_MASK_BITS {
        vec![0usize; count]
    } else {
        Vec::new()
    };
    let lens: &mut [usize] = if count > MAX_JOIN_OWNED_MASK_BITS {
        &mut heap_lens[..]
    } else {
        &mut stack_lens[..count]
    };

    let mut total_len = 0usize;
    let mut overflowed = false;
    for (slot, &ptr) in lens.iter_mut().zip(parts.iter()) {
        if !ptr.is_null() {
            let len = unsafe { std::ffi::CStr::from_ptr(ptr) }.to_bytes().len();
            *slot = len;
            match total_len.checked_add(len) {
                Some(sum) if sum <= MAX_RUNTIME_STR_BYTES => total_len = sum,
                _ => {
                    overflowed = true;
                    break;
                }
            }
        }
    }

    let result = if overflowed {
        // SAFETY: Empty byte slice has no NUL bytes.
        unsafe { bytes_to_c_string_unchecked(b"") }
    } else {
        let mut buf = Vec::with_capacity(total_len + 1);
        for (&ptr, &len) in parts.iter().zip(lens.iter()) {
            if len > 0 {
                let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) };
                buf.extend_from_slice(bytes);
            }
        }
        buf.push(0);
        // SAFETY: Every copied slice originates from a valid `CStr` without interior NULs,
        // and a single trailing NUL byte is appended.
        unsafe { CString::from_vec_with_nul_unchecked(buf) }.into_raw()
    };

    unsafe { free_owned_join_parts(parts, owned_mask) };
    result
}

const CHAR_CODE_ASCII_SCAN_LIMIT: usize = 4096;

/// Return the Unicode scalar codepoint (`i64`) at character index `idx` of `s`, or `0` if out of bounds.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_char_code_at(s: *const c_char, idx: i64) -> i64 {
    if s.is_null() || idx < 0 {
        return 0;
    }
    let Ok(target) = usize::try_from(idx) else {
        return 0;
    };
    // O(1) length check for growable buffers skips full `strlen`.
    if let Some(byte_len) = crate::str_buf::try_growable_str_len(s) {
        if target >= byte_len {
            return 0;
        }
        // SAFETY: `s` points to `byte_len` valid non-NUL bytes of a live growable string.
        let bytes = unsafe { std::slice::from_raw_parts(s.cast::<u8>(), byte_len) };
        if bytes[..=target].is_ascii() {
            return i64::from(bytes[target]);
        }
        return match std::str::from_utf8(bytes) {
            Ok(text) => text.chars().nth(target).map_or(0, |c| c as i64),
            Err(err) => {
                eprintln!(
                    "[HR-Runtime] hr_str_char_code_at invalid UTF-8 at byte {}: {err}",
                    err.valid_up_to()
                );
                0
            }
        };
    }
    // Bounded ASCII prefix scan up to `target + 1` avoids O(N^2) scanning on long strings.
    if target < CHAR_CODE_ASCII_SCAN_LIMIT {
        let ptr = s.cast::<u8>();
        let mut pos = 0usize;
        let mut ascii_ok = true;
        while pos <= target {
            // SAFETY: `s` is NUL-terminated; loop halts immediately on the first NUL byte.
            let b = unsafe { *ptr.add(pos) };
            if b == 0 {
                return 0;
            }
            if b >= 0x80 {
                ascii_ok = false;
                break;
            }
            pos += 1;
        }
        if ascii_ok {
            // SAFETY: Verified `ptr[0..=target]` are non-NUL ASCII bytes (`1..=0x7F`).
            return i64::from(unsafe { *ptr.add(target) });
        }
    }
    // SAFETY: `s` is non-null and NUL-terminated.
    let raw_bytes = unsafe { CStr::from_ptr(s) }.to_bytes();
    if target >= raw_bytes.len() {
        return 0;
    }
    if raw_bytes[..=target].is_ascii() {
        return i64::from(raw_bytes[target]);
    }
    match std::str::from_utf8(raw_bytes) {
        Ok(text) => text.chars().nth(target).map_or(0, |c| c as i64),
        Err(err) => {
            eprintln!(
                "[HR-Runtime] hr_str_char_code_at invalid UTF-8 at byte {}: {err}",
                err.valid_up_to()
            );
            0
        }
    }
}

#[inline(never)]
pub fn retain_runtime_symbols() -> usize {
    crate::print_ops::retain_runtime_symbols_inner()
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    #[test]
    fn test_str_len() {
        let s = c("hello");
        assert_eq!(unsafe { hr_str_len(s.as_ptr()) }, 5);
        assert_eq!(unsafe { hr_str_len(std::ptr::null()) }, 0);
    }

    #[test]
    fn test_str_trim() {
        let s = c("  hello  ");
        let result = unsafe { hr_str_trim(s.as_ptr()) };
        let rs = unsafe { from_c_str(result) };
        assert_eq!(rs, "hello");
        unsafe { crate::hr_str_free(result) };
    }

    #[test]
    fn test_str_contains() {
        let h = c("hello world");
        let n = c("world");
        assert_eq!(unsafe { hr_str_contains(h.as_ptr(), n.as_ptr()) }, 1);

        let n2 = c("xyz");
        assert_eq!(unsafe { hr_str_contains(h.as_ptr(), n2.as_ptr()) }, 0);
    }

    #[test]
    fn test_str_replace() {
        let s = c("hello world");
        let from = c("world");
        let to = c("rust");
        let result = unsafe { hr_str_replace(s.as_ptr(), from.as_ptr(), to.as_ptr()) };
        let rs = unsafe { from_c_str(result) };
        assert_eq!(rs, "hello rust");
        unsafe { crate::hr_str_free(result) };
    }

    #[test]
    fn test_str_to_upper_lower() {
        let s = c("Hello");
        let upper = unsafe { hr_str_to_upper(s.as_ptr()) };
        assert_eq!(unsafe { from_c_str(upper) }, "HELLO");
        unsafe { crate::hr_str_free(upper) };

        let lower = unsafe { hr_str_to_lower(s.as_ptr()) };
        assert_eq!(unsafe { from_c_str(lower) }, "hello");
        unsafe { crate::hr_str_free(lower) };
    }

    #[test]
    fn test_str_split() {
        let s = c("a,b,c");
        let d = c(",");
        let handle = unsafe { hr_str_split(s.as_ptr(), d.as_ptr()) };
        assert_eq!(handles::array_len(handle), 3);

        let first = handles::array_get_str(handle, 0);
        assert_eq!(unsafe { from_c_str(first) }, "a");

        let third = handles::array_get_str(handle, 2);
        assert_eq!(unsafe { from_c_str(third) }, "c");

        crate::hr_array_free(handle);
    }

    #[test]
    fn test_chars_reverse_join_contains_and_char_code_at() {
        let uni = c("aé😀");
        let rev = unsafe { hr_str_reverse(uni.as_ptr()) };
        assert_eq!(unsafe { from_c_str(rev) }, "😀éa");
        unsafe { crate::hr_str_free(rev) };

        let asc = c("abcdef");
        let rev_asc = unsafe { hr_str_reverse(asc.as_ptr()) };
        assert_eq!(unsafe { from_c_str(rev_asc) }, "fedcba");
        unsafe { crate::hr_str_free(rev_asc) };

        let ch_arr = unsafe { hr_str_chars(uni.as_ptr()) };
        assert_eq!(handles::array_len(ch_arr), 3);
        let needle_e = c("é");
        assert_eq!(
            unsafe { hr_array_contains_str(ch_arr, needle_e.as_ptr()) },
            1
        );
        let sep = c("-");
        let joined = unsafe { hr_array_join(ch_arr, sep.as_ptr()) };
        assert_eq!(unsafe { from_c_str(joined) }, "a-é-😀");
        unsafe { crate::hr_str_free(joined) };
        crate::hr_array_free(ch_arr);

        let nums = unsafe { crate::hr_array_from_ints([-5, 0, 42].as_ptr(), 3) };
        let joined_nums = unsafe { hr_array_join(nums, sep.as_ptr()) };
        assert_eq!(unsafe { from_c_str(joined_nums) }, "-5-0-42");
        unsafe { crate::hr_str_free(joined_nums) };
        crate::hr_array_free(nums);

        assert_eq!(unsafe { hr_str_char_code_at(asc.as_ptr(), 2) }, 'c' as i64);
        assert_eq!(unsafe { hr_str_char_code_at(asc.as_ptr(), 99) }, 0);
        assert_eq!(unsafe { hr_str_char_code_at(uni.as_ptr(), 1) }, 'é' as i64);
        assert_eq!(unsafe { hr_str_char_code_at(uni.as_ptr(), 2) }, '😀' as i64);
    }
}
