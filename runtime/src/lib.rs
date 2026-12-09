//! HR-Lang Runtime Library
//!
//! Provides all stdlib functions as `extern "C"` symbols for compiled HR-Lang
//! binaries. Each module corresponds to an HR-Lang stdlib module (math, str,
//! io, etc.) and exports `#[no_mangle] pub extern "C"` functions with the
//! `hr_<module>_<func>` naming convention.

pub(crate) mod fast_map;
pub(crate) mod fast_slab;
pub mod fmt_ops;
pub mod handles;
pub mod handles_ext;
pub mod hashmap_ops;
pub mod http_ops;
pub mod io_ops;
pub mod log_ops;
pub mod math;
pub mod net_ops;
pub mod print_ops;
pub mod process_ops;
#[cfg(not(feature = "regex"))]
pub mod regex_engine;
pub mod regex_ops;
pub mod rizz_ops;
pub mod script_ops;
pub mod slob;
pub mod str_buf;
pub mod str_ops;
pub mod sync_ops;
pub mod tcp_alloc;
pub mod thread_ops;
pub mod time_ops;

use std::{
    ffi::{CStr, CString},
    os::raw::c_char,
};

pub use fmt_ops::*;
pub use handles_ext::{
    hr_handle_retain, hr_hashmap_clear, hr_hashmap_contains_int, hr_hashmap_entries,
    hr_hashmap_get_int_str, hr_hashmap_get_int_word, hr_hashmap_get_option_int_str,
    hr_hashmap_get_option_int_word, hr_hashmap_get_option_word, hr_hashmap_get_word,
    hr_hashmap_insert_int_str, hr_hashmap_insert_int_word, hr_hashmap_insert_word,
    hr_hashmap_keys_word, hr_hashmap_remove_int, hr_hashmap_values_word,
};
pub use http_ops::*;
pub use io_ops::*;
pub use log_ops::*;
pub use math::*;
pub use net_ops::*;
pub use print_ops::*;
pub use process_ops::*;
pub use regex_ops::*;
pub use rizz_ops::*;
pub use script_ops::*;
pub use slob::*;
pub use str_buf::{hr_str_append_owned, hr_str_is_growable, hr_str_to_float};
pub use str_ops::*;
pub use sync_ops::*;
pub use tcp_alloc::*;
pub use thread_ops::*;
pub use time_ops::*;

// ── C-compatible result type ────────────────────────────────────

/// C-compatible `{ ptr, len }` direct view over a live thread-local `[d-_-b]` slice.
#[repr(C)]
pub struct HrIntSlice {
    pub ptr: *mut i64,
    pub len: i64,
}

/// C-compatible `{ tag, payload }` two-word tagged result matching Option/Result register ABI.
#[repr(C)]
pub struct HrTaggedResult {
    pub tag: i64,
    pub payload: i64,
}

/// Unified C-compatible tagged result: {tag: i64, payload: i64}.
/// - tag = 1 for success, 0 for error.
/// - On success: payload is the value (handle ID or ptrtoint'd string).
/// - On error: payload is a ptrtoint'd error string (caller must free via inttoptr).
///
/// This 16-byte struct fits in two registers on x86-64, avoiding sret ABI issues.
#[repr(C)]
pub struct HrResult {
    pub tag: i64,
    pub payload: i64,
}

impl HrResult {
    /// Create a success result with an integer payload.
    fn ok_int(val: i64) -> Self {
        HrResult {
            tag: 1,
            payload: val,
        }
    }

    /// Create a success result with a string pointer payload.
    /// Uses tag=2 to distinguish from integer payloads (tag=1).
    fn ok_str(ptr: *mut c_char) -> Self {
        HrResult {
            tag: 2,
            payload: ptr as usize as i64,
        }
    }

    /// Create an error result with a string message.
    fn err(msg: &str) -> Self {
        let ptr = to_c_string(msg);
        HrResult {
            tag: 0,
            payload: ptr as usize as i64,
        }
    }
}

// ── String utility functions ────────────────────────────────────

const DEC_PAIRS: &[u8; 200] = b"\
0001020304050607080910111213141516171819\
2021222324252627282930313233343536373839\
4041424344454647484950515253545556575859\
6061626364656667686970717273747576777879\
8081828384858687888990919293949596979899";

#[inline(always)]
pub(crate) fn write_u64_rev(buf: &mut [u8], mut cursor: usize, mut mag: u64) -> usize {
    while mag >= 100 {
        let pair = ((mag % 100) as usize) * 2;
        mag /= 100;
        cursor -= 2;
        buf[cursor] = DEC_PAIRS[pair];
        buf[cursor + 1] = DEC_PAIRS[pair + 1];
    }
    if mag >= 10 {
        let pair = (mag as usize) * 2;
        cursor -= 2;
        buf[cursor] = DEC_PAIRS[pair];
        buf[cursor + 1] = DEC_PAIRS[pair + 1];
    } else {
        cursor -= 1;
        buf[cursor] = b'0' + (mag as u8);
    }
    cursor
}

/// Allocate a new C string from a byte slice guaranteed not to contain interior NUL bytes.
///
/// # Safety
/// `bytes` must not contain any `0` (`NUL`) byte.
#[inline(always)]
pub(crate) unsafe fn bytes_to_c_string_unchecked(bytes: &[u8]) -> *mut c_char {
    let len = bytes.len();
    let mut buf: Vec<u8> = Vec::with_capacity(len + 1);
    // SAFETY: `buf` has capacity `len + 1`, `bytes` has length `len` without interior NULs,
    // and we write a single trailing NUL at offset `len`.
    unsafe {
        let dst = buf.as_mut_ptr();
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, len);
        *dst.add(len) = 0;
        buf.set_len(len + 1);
        CString::from_vec_with_nul_unchecked(buf).into_raw()
    }
}

/// Convert an owned `String` into a C string in-place without a second buffer copy when possible.
/// Returns null if `s` contains an interior NUL byte.
#[inline]
pub(crate) fn string_into_c_string(s: String) -> *mut c_char {
    let mut bytes = s.into_bytes();
    if bytes.contains(&0) {
        return std::ptr::null_mut();
    }
    bytes.reserve_exact(1);
    bytes.push(0);
    // SAFETY: Verified no interior NUL bytes above, and appended a single trailing NUL byte.
    unsafe { CString::from_vec_with_nul_unchecked(bytes) }.into_raw()
}

/// Allocate a new C string from a Rust `&str`. Returns null on failure
/// (e.g. interior NUL byte).
#[inline]
fn to_c_string(s: &str) -> *mut c_char {
    let bytes = s.as_bytes();
    if bytes.contains(&0) {
        return std::ptr::null_mut();
    }
    // SAFETY: Verified `bytes` contains no interior NUL byte.
    unsafe { bytes_to_c_string_unchecked(bytes) }
}

/// Locks a mutex, recovering the inner guard if a prior thread panicked while holding it.
#[inline(always)]
pub(crate) fn lock_recover<T>(mtx: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mtx.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Converts a `&str` into a `CString`, truncating at any unexpected interior NUL byte and logging.
#[inline]
pub(crate) fn cstring_from_str(s: &str) -> CString {
    match CString::new(s) {
        Ok(cs) => cs,
        Err(nul_err) => {
            let nul_pos = nul_err.nul_position();
            eprintln!("[HR-Runtime] interior NUL byte at offset {nul_pos}; truncating CString");
            let mut bytes = nul_err.into_vec();
            bytes.truncate(nul_pos);
            match CString::new(bytes) {
                Ok(cs) => cs,
                Err(retry_err) => {
                    eprintln!(
                        "[HR-Runtime] unexpected NUL byte at {} after truncation",
                        retry_err.nul_position()
                    );
                    CString::default()
                }
            }
        }
    }
}

/// Convert a C string pointer to a Rust `&str`. Returns `""` on null or
/// invalid UTF-8.
///
/// # Safety
/// `ptr` must be null or point to a valid NUL-terminated C string.
#[inline]
pub(crate) unsafe fn from_c_str<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        return "";
    }
    let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes();
    if bytes.is_ascii() {
        // SAFETY: All ASCII bytes (`<= 0x7F`) are valid UTF-8.
        return unsafe { std::str::from_utf8_unchecked(bytes) };
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(err) => {
            eprintln!(
                "[HR-Runtime] invalid UTF-8 in C string at byte {}: {err}",
                err.valid_up_to()
            );
            ""
        }
    }
}

/// Free a runtime-allocated string. No-op if `ptr` is null.
///
/// # Safety
/// `ptr` must be null or have been allocated by `CString::into_raw`.
#[no_mangle]
pub unsafe extern "C" fn hr_str_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        // SAFETY: `ptr` is non-null and owned by `hr-runtime` (`hr_str_append_owned` or `CString`).
        unsafe {
            if !str_buf::try_free_growable_str(ptr) {
                drop(CString::from_raw(ptr));
            }
        }
    }
}

/// Duplicate a C string, returning a new heap-allocated copy.
///
/// # Safety
/// `ptr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_dup(ptr: *const c_char) -> *mut c_char {
    if ptr.is_null() {
        return std::ptr::null_mut();
    }
    unsafe { CStr::from_ptr(ptr) }.to_owned().into_raw()
}

/// Concatenate two C strings, returning a new heap-allocated result.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_concat(a: *const c_char, b: *const c_char) -> *mut c_char {
    let bytes_a = if a.is_null() {
        &[][..]
    } else if let Some(len) = str_buf::try_growable_str_len(a) {
        // SAFETY: `a` is a live growable string buffer with `len` initialized NUL-free bytes.
        unsafe { std::slice::from_raw_parts(a.cast::<u8>(), len) }
    } else {
        unsafe { CStr::from_ptr(a) }.to_bytes()
    };
    let bytes_b = if b.is_null() {
        &[][..]
    } else if let Some(len) = str_buf::try_growable_str_len(b) {
        // SAFETY: `b` is a live growable string buffer with `len` initialized NUL-free bytes.
        unsafe { std::slice::from_raw_parts(b.cast::<u8>(), len) }
    } else {
        unsafe { CStr::from_ptr(b) }.to_bytes()
    };
    let total_len = bytes_a.len() + bytes_b.len();
    let mut buf: Vec<u8> = Vec::with_capacity(total_len + 1);
    // SAFETY: `buf` has exact capacity `total_len + 1`, `bytes_a` and `bytes_b` come from
    // valid NUL-free C strings, and we write both payloads plus one trailing NUL byte.
    unsafe {
        let dst = buf.as_mut_ptr();
        if !bytes_a.is_empty() {
            std::ptr::copy_nonoverlapping(bytes_a.as_ptr(), dst, bytes_a.len());
        }
        if !bytes_b.is_empty() {
            std::ptr::copy_nonoverlapping(bytes_b.as_ptr(), dst.add(bytes_a.len()), bytes_b.len());
        }
        *dst.add(total_len) = 0;
        buf.set_len(total_len + 1);
        CString::from_vec_with_nul_unchecked(buf).into_raw()
    }
}

/// Convert an integer to its string representation using a stack digit buffer (single allocation).
#[no_mangle]
pub extern "C" fn hr_int_to_str(val: i64) -> *mut c_char {
    if val == 0 {
        // SAFETY: Literal `"0"` contains no interior NUL bytes.
        return unsafe { bytes_to_c_string_unchecked(b"0") };
    }
    let mut stack_buf = [0u8; 24];
    let buf_len = stack_buf.len();
    let mut cursor = write_u64_rev(&mut stack_buf, buf_len, val.unsigned_abs());
    if val < 0 {
        cursor -= 1;
        stack_buf[cursor] = b'-';
    }
    // SAFETY: ASCII '-' and '0'..'9' digits never contain NUL bytes.
    unsafe { bytes_to_c_string_unchecked(&stack_buf[cursor..]) }
}

/// Convert an unsigned 64-bit integer to its decimal string representation (single allocation).
#[no_mangle]
pub extern "C" fn hr_uint_to_str(val: u64) -> *mut c_char {
    if val == 0 {
        // SAFETY: Literal `"0"` contains no interior NUL bytes.
        return unsafe { bytes_to_c_string_unchecked(b"0") };
    }
    let mut stack_buf = [0u8; 24];
    let buf_len = stack_buf.len();
    let cursor = write_u64_rev(&mut stack_buf, buf_len, val);
    // SAFETY: ASCII '0'..'9' digits never contain NUL bytes.
    unsafe { bytes_to_c_string_unchecked(&stack_buf[cursor..]) }
}

/// Convert a string representation back to an unsigned 64-bit integer.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_to_uint(s: *const c_char) -> u64 {
    if s.is_null() {
        return 0;
    }
    let string = unsafe { from_c_str(s) };
    match string.trim().parse::<u64>() {
        Ok(v) => v,
        Err(err) => {
            eprintln!("[HR-Runtime] hr_str_to_uint parse error for '{string}': {err}");
            0
        }
    }
}

/// Convert a string representation back to an integer.
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_to_int(s: *const c_char) -> i64 {
    if s.is_null() {
        return 0;
    }
    let string = unsafe { from_c_str(s) };
    match string.trim().parse::<i64>() {
        Ok(v) => v,
        Err(err) => {
            eprintln!("[HR-Runtime] hr_str_to_int parse error for '{string}': {err}");
            0
        }
    }
}

/// Convert a float to its string representation using a stack buffer (single heap allocation).
#[no_mangle]
pub extern "C" fn hr_float_to_str(val: f64) -> *mut c_char {
    if val.is_finite()
        && val.fract() == 0.0
        && (-9_007_199_254_740_992.0..=9_007_199_254_740_992.0).contains(&val)
    {
        if val == 0.0 {
            let lit: &[u8] = if val.is_sign_negative() { b"-0" } else { b"0" };
            // SAFETY: ASCII literal contains no NUL bytes.
            return unsafe { bytes_to_c_string_unchecked(lit) };
        }
        return hr_int_to_str(val as i64);
    }
    const FAST_FLOAT_DECIMAL_BOUND: f64 = 100_000_000_000.0;
    if val.is_finite() && (-FAST_FLOAT_DECIMAL_BOUND..=FAST_FLOAT_DECIMAL_BOUND).contains(&val) {
        // Fast exact branch for common dyadic fractions (multiples of 1/16: .5, .25, .75, .125, .0625)
        // avoiding a 14-cycle floating-point division verification.
        let s16 = val * 16.0;
        let s16_trunc = s16 as i64;
        if (s16_trunc as f64) == s16 {
            let abs16 = s16_trunc.unsigned_abs();
            let int_part = abs16 >> 4;
            let rem16 = (abs16 & 15) as usize;
            let mut buf = [0u8; 32];
            let mut pos = buf.len();
            if rem16 != 0 {
                const DYADIC_FRAC: [&[u8]; 16] = [
                    b"", b".0625", b".125", b".1875", b".25", b".3125", b".375", b".4375", b".5",
                    b".5625", b".625", b".6875", b".75", b".8125", b".875", b".9375",
                ];
                let frac_s = DYADIC_FRAC[rem16];
                pos -= frac_s.len();
                buf[pos..pos + frac_s.len()].copy_from_slice(frac_s);
            }
            pos = write_u64_rev(&mut buf, pos, int_part);
            if val.is_sign_negative() {
                pos -= 1;
                buf[pos] = b'-';
            }
            // SAFETY: ASCII '-', '.', and '0'..'9' digits contain no NUL bytes.
            return unsafe { bytes_to_c_string_unchecked(&buf[pos..]) };
        }
        let scaled = val * 10_000.0;
        if scaled.fract() == 0.0 {
            let scaled_i64 = scaled as i64;
            if (scaled_i64 as f64) / 10_000.0 == val {
                let mut buf = [0u8; 32];
                let mut pos = buf.len();
                let abs_scaled = scaled_i64.unsigned_abs();
                let int_part = abs_scaled / 10_000;
                let mut frac = (abs_scaled % 10_000) as u32;
                let mut frac_digits = 4usize;
                while frac > 0 && frac.is_multiple_of(10) {
                    frac /= 10;
                    frac_digits -= 1;
                }
                for _ in 0..frac_digits {
                    pos -= 1;
                    buf[pos] = b'0' + (frac % 10) as u8;
                    frac /= 10;
                }
                pos -= 1;
                buf[pos] = b'.';
                pos = write_u64_rev(&mut buf, pos, int_part);
                if val.is_sign_negative() {
                    pos -= 1;
                    buf[pos] = b'-';
                }
                // SAFETY: ASCII '-', '.', and '0'..'9' digits never contain NUL bytes.
                return unsafe { bytes_to_c_string_unchecked(&buf[pos..]) };
            }
        }
    }
    let mut stack_buf = [0u8; 64];
    let mut cursor = std::io::Cursor::new(&mut stack_buf[..]);
    match std::io::Write::write_fmt(&mut cursor, format_args!("{val}")) {
        Ok(()) => {
            let len = cursor.position() as usize;
            // SAFETY: Standard `f64` `Display` formatting emits ASCII without NUL bytes.
            return unsafe { bytes_to_c_string_unchecked(&stack_buf[..len]) };
        }
        Err(err) => {
            debug_assert_eq!(err.kind(), std::io::ErrorKind::WriteZero);
        }
    }
    let s = format!("{val}");
    string_into_c_string(s)
}

/// Convert a boolean (i64: 0 = nah, nonzero = love) to its heap-allocated C string representation.
/// Caller owns the returned pointer and may release it with [`hr_str_free`].
#[no_mangle]
pub extern "C" fn hr_bool_to_str(val: i64) -> *mut c_char {
    if val != 0 {
        // SAFETY: `"love"` contains no NUL bytes.
        unsafe { bytes_to_c_string_unchecked(b"love") }
    } else {
        // SAFETY: `"nah"` contains no NUL bytes.
        unsafe { bytes_to_c_string_unchecked(b"nah") }
    }
}

/// Compare two C strings for equality. Returns 1 if equal, 0 otherwise.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_str_eq(a: *const c_char, b: *const c_char) -> i64 {
    extern "C" {
        fn strcmp(s1: *const c_char, s2: *const c_char) -> std::os::raw::c_int;
    }
    if a == b {
        return 1;
    }
    if a.is_null() {
        // SAFETY: `b != a` so `b` is non-null and NUL-terminated.
        return i64::from(unsafe { *b } == 0);
    }
    if b.is_null() {
        // SAFETY: `a != b` so `a` is non-null and NUL-terminated.
        return i64::from(unsafe { *a } == 0);
    }
    // SAFETY: Both `a` and `b` are non-null NUL-terminated strings; index 0 is always readable.
    let first_a = unsafe { *a.cast::<u8>() };
    let first_b = unsafe { *b.cast::<u8>() };
    if first_a != first_b {
        return 0;
    }
    if first_a == 0 {
        return 1;
    }
    // SAFETY: Both strings had non-NUL byte 0, so `a.add(1)` and `b.add(1)` are valid C strings.
    i64::from(unsafe { strcmp(a.add(1), b.add(1)) } == 0)
}

/// Rolls back the active-spawned-thread counter incremented by [`hr_thread_will_spawn`] when
/// OS thread creation (`pthread_create`) fails before launching the worker thread.
#[no_mangle]
pub extern "C" fn hr_thread_spawn_failed() {
    fast_slab::notify_thread_joined();
}

// ── Runtime init/cleanup ────────────────────────────────────────

/// Initialize the HR-Lang runtime. Called at the start of `__hr_main`.
/// Currently a no-op; reserved for future resource initialization.
#[no_mangle]
pub extern "C" fn hr_runtime_init() {
    // Future: initialize logging, handle registry pre-allocation, etc.
}

/// Clean up the HR-Lang runtime. Called before process exit.
/// Drops all remaining handles to release OS resources.
#[no_mangle]
pub extern "C" fn hr_runtime_cleanup() {
    handles::cleanup();
}

// ── Array handle support ────────────────────────────────────────

/// Get the length of any array handle (StringArray, IntArray, MutableStringArray).
#[no_mangle]
pub extern "C" fn hr_array_len(handle: i64) -> i64 {
    handles::array_len(handle)
}

/// Get the string at `index` from a string array handle.
/// Returns a freshly owned `CString::into_raw()` pointer — caller must free via `hr_str_free`.
///
/// # Safety
/// The handle must refer to a valid `StringArray` or `MutableStringArray` in the registry.
#[no_mangle]
pub unsafe extern "C-unwind" fn hr_array_get_str(handle: i64, index: i64) -> *mut c_char {
    handles::array_get_str(handle, index)
}

/// Get the integer at `index` from an integer array handle.
#[no_mangle]
pub extern "C-unwind" fn hr_array_get_int(handle: i64, index: i64) -> i64 {
    handles::array_get_int(handle, index)
}

/// Free an array handle, releasing its data.
#[no_mangle]
pub extern "C" fn hr_array_free(handle: i64) {
    handles::remove(handle);
}

/// Clear all elements from a mutable array handle in-place.
#[no_mangle]
pub extern "C" fn hr_array_clear(handle: i64) {
    handles::array_clear(handle);
}

/// Create a new empty mutable string array handle.
#[no_mangle]
pub extern "C" fn hr_array_new_str() -> i64 {
    handles::array_new_str()
}

/// Create a new empty integer array handle.
#[no_mangle]
pub extern "C" fn hr_array_new_int() -> i64 {
    handles::array_new_int()
}

fn checked_boxed_elem_size(elem_size: i64) -> u32 {
    match u32::try_from(elem_size) {
        Ok(sz) => sz,
        Err(err) => {
            eprintln!("[HR-Runtime] invalid boxed elem_size {elem_size}: {err}");
            0
        }
    }
}

/// Create a new empty array handle whose elements are uniquely owned `malloc(elem_size)` boxes.
#[no_mangle]
pub extern "C" fn hr_array_new_boxed(elem_size: i64) -> i64 {
    let sz = checked_boxed_elem_size(elem_size);
    handles::array_new_boxed(sz)
}

/// Create a boxed-element array populated from `len` `malloc(elem_size)` pointer words.
///
/// # Safety
/// When `len > 0`, `ptr` must be non-null and valid to read `len` initialized `i64` words.
#[no_mangle]
pub unsafe extern "C" fn hr_array_from_boxed(ptr: *const i64, len: i64, elem_size: i64) -> i64 {
    let sz = checked_boxed_elem_size(elem_size);
    if ptr.is_null() || len <= 0 {
        return handles::array_new_boxed(sz);
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    handles::array_from_boxed_slice(slice, sz)
}

/// Push a string onto a mutable string array handle.
///
/// # Safety
/// `value` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_array_push_str(handle: i64, value: *const c_char) {
    let s = unsafe { from_c_str(value) };
    handles::array_push_str(handle, s);
}

/// Push an integer onto an integer array handle.
#[no_mangle]
pub extern "C" fn hr_array_push_int(handle: i64, value: i64) {
    handles::array_push_int(handle, value);
}

/// Pop the last string from a mutable string array. Returns null if empty.
/// Caller must free the returned string with hr_str_free.
#[no_mangle]
pub extern "C" fn hr_array_pop_str(handle: i64) -> *mut c_char {
    handles::array_pop_str(handle)
}

/// Pop the last integer from an integer array. Returns 0 if empty.
#[no_mangle]
pub extern "C" fn hr_array_pop_int(handle: i64) -> i64 {
    handles::array_pop_int(handle)
}

/// Return a direct `{ ptr, len }` slice view for a live TLS integer array, or `{ null, 0 }`
/// when the handle is shared, promoted, non-int, or invalid.
#[no_mangle]
pub extern "C" fn hr_int_array_slice(handle: i64) -> HrIntSlice {
    fast_slab::try_int_array_slice(handle)
}

/// Return a raw mutable pointer to the `#[repr(C)]` `{ ptr, len, cap }` prefix of a live unboxed
/// TLS integer-array slot for loop-hoisted inline `yeet` fast paths, or null otherwise.
#[no_mangle]
pub extern "C" fn hr_int_array_slot_ptr(handle: i64) -> *mut u8 {
    fast_slab::try_int_array_slot_ptr(handle)
}

/// Construct a new integer array by bulk-copying `len` `i64` elements from `ptr`
/// (allocates an empty array if `len <= 0` or `ptr.is_null()`).
///
/// # Safety
/// When `len > 0` and `!ptr.is_null()`, `ptr` must be valid for reads of `len` contiguous `i64`s.
#[no_mangle]
pub unsafe extern "C" fn hr_array_from_ints(ptr: *const i64, len: i64) -> i64 {
    if len <= 0 || ptr.is_null() {
        return handles::array_new_int();
    }
    let Ok(count) = usize::try_from(len) else {
        return handles::array_new_int();
    };
    let slice = unsafe { std::slice::from_raw_parts(ptr, count) };
    handles::array_from_int_slice(slice)
}

/// Atomically pop the trailing element of an integer array, returning `{ 1, val }` on success
/// or `{ 0, 0 }` when empty or invalid.
#[no_mangle]
pub extern "C" fn hr_array_try_pop_int(handle: i64) -> HrTaggedResult {
    handles::array_try_pop_int(handle)
}

/// Check if a handle is an integer array. Returns 1 if true, 0 otherwise.
#[no_mangle]
pub extern "C" fn hr_array_is_int(handle: i64) -> i64 {
    if handles::is_int_array(handle) {
        1
    } else {
        0
    }
}

/// Check if a handle is any kind of array or plain string. Returns 1 if true, 0 otherwise.
#[no_mangle]
pub extern "C" fn hr_array_is_any(handle: i64) -> i64 {
    if handles::is_any_array(handle) || handles::get_string(handle).is_some() {
        1
    } else {
        0
    }
}

/// Print an array or plain string handle.
#[no_mangle]
pub extern "C" fn hr_print_array(handle: i64) {
    // Check for PlainString handles first
    if let Some(s) = handles::get_string(handle) {
        println!("{s}");
        return;
    }
    handles::print_array(handle);
}

/// Set the integer at `index` in an IntArray handle.
#[no_mangle]
pub extern "C-unwind" fn hr_array_set_int(handle: i64, index: i64, value: i64) {
    handles::array_set_int(handle, index, value);
}

/// Set the string at `index` in a MutableStringArray handle.
///
/// # Safety
/// `value` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C-unwind" fn hr_array_set_str(handle: i64, index: i64, value: *const c_char) {
    let s = unsafe { from_c_str(value) };
    handles::array_set_str(handle, index, s);
}

/// Run a closure mapping over an array handle, producing a new array handle.
///
/// # Safety
/// `closure_ptr` must be a valid function pointer with ABI `extern "C" fn(i64) -> i64`.
#[no_mangle]
pub unsafe extern "C-unwind" fn hr_array_map(handle: i64, closure_ptr: i64) -> i64 {
    handles::array_map(handle, closure_ptr)
}

/// Run a closure filtering over an array handle, producing a new array handle.
///
/// # Safety
/// `closure_ptr` must be a valid function pointer with ABI `extern "C" fn(i64) -> i64`.
#[no_mangle]
pub unsafe extern "C-unwind" fn hr_array_filter(handle: i64, closure_ptr: i64) -> i64 {
    handles::array_filter(handle, closure_ptr)
}

// ── HashMap / field access support ──────────────────────────────

/// Look up a named field from a handle-based object (e.g. HttpRequest).
/// Returns a borrowed pointer to handle-owned data — caller must NOT free.
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_get(handle: i64, key: *const c_char) -> *mut c_char {
    let field = unsafe { from_c_str(key) };
    // Try GenericHashMap first (already returns owned duplicated CString)
    let plain = handles::hashmap_get_plain(handle, field);
    if !plain.is_null() {
        return plain;
    }
    // Fall back to HttpRequest field access, then header lookup
    let result = handles::http_req_field(handle, field);
    if !result.is_null() {
        return result;
    }
    let header = handles::http_req_header(handle, field);
    if !header.is_null() {
        return header;
    }
    std::ptr::null_mut()
}

// ── Tuple / integer index support ───────────────────────────────

/// Create a new empty tuple handle.
#[no_mangle]
pub extern "C" fn hr_tuple_new() -> i64 {
    hr_array_new_int()
}

/// Push an element to a tuple handle.
#[no_mangle]
pub extern "C" fn hr_tuple_push(handle: i64, val: i64) {
    hr_array_push_int(handle, val);
}

/// Get a field from a tuple-like handle by integer index.
/// Returns the value as i64 (pointers are stored as ptrtoint'd i64 values).
#[no_mangle]
pub extern "C-unwind" fn hr_tuple_get(handle: i64, index: i64) -> i64 {
    if handles::is_int_array(handle) {
        hr_array_get_int(handle, index)
    } else {
        handles::accept_pair_get(handle, index)
    }
}

/// Check if a handle is a tuple-like object (IntArray or AcceptPair).
/// Returns 1 if true, 0 otherwise.
#[no_mangle]
pub extern "C" fn hr_is_tuple(handle: i64) -> i64 {
    if handles::is_int_array(handle) || handles::is_accept_pair(handle) {
        1
    } else {
        0
    }
}

// ── Generic HashMap C-ABI functions ───────────────────────────────

/// Create a new empty hashmap handle.
#[no_mangle]
pub extern "C" fn hr_hashmap_new() -> i64 {
    handles::hashmap_new()
}

/// Insert a key-value pair into a hashmap handle.
///
/// # Safety
/// `key` and `value` must point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_insert(handle: i64, key: *const c_char, value: *const c_char) {
    let k = unsafe { from_c_str(key) };
    let v = unsafe { from_c_str(value) };
    handles::hashmap_insert(handle, k, v);
}

/// Get a value from a hashmap, returning an Option-like {i64, i64} struct.
/// Returns {1, ptrtoint(ptr)} for Some(value), {0, 0} for None.
///
/// # Safety
/// `key` must point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_get_option(handle: i64, key: *const c_char) -> HrOptionResult {
    let k = unsafe { from_c_str(key) };
    let (tag, ptr) = handles::hashmap_get_option(handle, k);
    let owned_ptr = if tag != 0 && !ptr.is_null() {
        ptr
    } else {
        std::ptr::null_mut()
    };
    HrOptionResult {
        tag,
        payload: owned_ptr as usize as i64,
    }
}

/// C-ABI compatible {tag, payload} return type for Option-returning functions.
#[repr(C)]
pub struct HrOptionResult {
    pub tag: i64,
    pub payload: i64,
}

/// Check whether a key exists in a hashmap handle.
///
/// # Safety
/// `key` must point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_contains(handle: i64, key: *const c_char) -> i64 {
    let k = unsafe { from_c_str(key) };
    if handles::hashmap_contains(handle, k) {
        1
    } else {
        0
    }
}

/// Get the number of entries in a hashmap handle.
#[no_mangle]
pub extern "C" fn hr_hashmap_len(handle: i64) -> i64 {
    handles::hashmap_len(handle)
}

/// Get all keys from a hashmap as a StringArray handle.
#[no_mangle]
pub extern "C" fn hr_hashmap_keys(handle: i64) -> i64 {
    handles::hashmap_keys(handle)
}

// ── Struct C-ABI functions ───────────────────────────────────────

/// Get a named field from a struct handle.
/// Returns the raw i64 value (integer or ptrtoint'd string pointer).
///
/// # Safety
/// `field` must point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_struct_get_field(handle: i64, field: *const c_char) -> i64 {
    if field.is_null() {
        return 0;
    }
    let bytes = unsafe { CStr::from_ptr(field) }.to_bytes();
    handles::struct_get_field_bytes(handle, bytes)
}

/// Create a new empty struct handle.
#[no_mangle]
pub extern "C" fn hr_struct_new() -> i64 {
    handles::struct_new()
}

/// Set a field on a struct handle.
///
/// # Safety
/// `field` must point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_struct_set_field(handle: i64, field: *const c_char, value: i64) {
    if field.is_null() {
        return;
    }
    let bytes = unsafe { CStr::from_ptr(field) }.to_bytes();
    handles::struct_set_field_bytes(handle, bytes, value);
}

/// Clones the object associated with the handle.
#[no_mangle]
pub extern "C" fn hr_clone(handle: i64) -> i64 {
    handles::clone_handle(handle)
}

/// Native memcpy wrapper for LLVM codegen string operations.
///
/// # Safety
/// `dst` and `src` must be valid for reads/writes of `n` bytes, and must not overlap.
#[no_mangle]
pub unsafe extern "C" fn hr_memcpy(
    dst: *mut std::ffi::c_void,
    src: *const std::ffi::c_void,
    n: usize,
) -> *mut std::ffi::c_void {
    std::ptr::copy_nonoverlapping(src, dst, n);
    dst
}

// ── Template Stubs for Compiled Mode ──

/// # Safety
/// Caller must ensure pointers are valid.
#[no_mangle]
pub unsafe extern "C" fn hr_template_parse(source: *const c_char) -> i64 {
    let src = unsafe { from_c_str(source) };
    handles::template_parse(src)
}

/// # Safety
/// Caller must ensure handles are valid.
#[no_mangle]
pub unsafe extern "C" fn hr_template_blank(handle: i64) -> i64 {
    handles::template_blank(handle)
}

/// # Safety
/// Caller must ensure handles are valid.
#[no_mangle]
pub unsafe extern "C" fn hr_template_flex(handle: i64, ctx_handle: i64) -> *mut c_char {
    match handles::template_flex(handle, ctx_handle) {
        Some(s) => cstring_from_str(&s).into_raw(),
        None => CString::default().into_raw(),
    }
}

/// # Safety
/// Caller must ensure handles are valid.
#[no_mangle]
pub unsafe extern "C" fn hr_template_peek_at(handle: i64) -> *mut c_char {
    match handles::template_peek_at(handle) {
        Some(s) => cstring_from_str(&s).into_raw(),
        None => CString::default().into_raw(),
    }
}

/// # Safety
/// Caller must ensure handles and pointers are valid.
#[no_mangle]
pub unsafe extern "C" fn hr_template_context_put_on(
    ctx_handle: i64,
    key: *const c_char,
    val: *const c_char,
) {
    let k = unsafe { from_c_str(key) };
    let v = unsafe { from_c_str(val) };
    handles::template_context_put_on(ctx_handle, k, v);
}

// ── HR-OS / Boot / Kernel FFI userspace stubs ──

static SIMULATED_PHYSICAL_MEM: std::sync::OnceLock<
    std::sync::Mutex<rustc_hash::FxHashMap<i64, u8>>,
> = std::sync::OnceLock::new();

pub(crate) fn sim_mem() -> &'static std::sync::Mutex<rustc_hash::FxHashMap<i64, u8>> {
    SIMULATED_PHYSICAL_MEM.get_or_init(|| std::sync::Mutex::new(rustc_hash::FxHashMap::default()))
}

#[no_mangle]
pub extern "C" fn hr_memory_write_u8(addr: i64, val: i64) {
    if crate::tcp_alloc::with_live_malloc_slice(addr, 1, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 1)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this write.
        unsafe { std::ptr::write_unaligned(ptr, val as u8) };
    })
    .is_some()
    {
        return;
    }
    let mut map = lock_recover(sim_mem());
    map.insert(addr, val as u8);
}

#[no_mangle]
pub extern "C" fn hr_memory_write_u32(addr: i64, val: i64) {
    if crate::tcp_alloc::with_live_malloc_slice(addr, 4, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 4)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this write.
        unsafe { std::ptr::write_unaligned(ptr.cast::<u32>(), val as u32) };
    })
    .is_some()
    {
        return;
    }
    let mut map = lock_recover(sim_mem());
    let bytes = (val as u32).to_le_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        map.insert(addr.wrapping_add(i as i64), b);
    }
}

#[no_mangle]
pub extern "C" fn hr_memory_read_u8(addr: i64) -> i64 {
    if let Some(byte) = crate::tcp_alloc::with_live_malloc_slice(addr, 1, |ptr| {
        // SAFETY: `with_live_malloc_slice` verified `[addr, addr + 1)` lies in a live `hr_malloc`
        // buffer and holds the region read lock across this read.
        unsafe { std::ptr::read_unaligned(ptr) }
    }) {
        return i64::from(byte);
    }
    let map = lock_recover(sim_mem());
    map.get(&addr).map_or(0, |&b| i64::from(b))
}
