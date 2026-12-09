use std::{
    os::raw::c_char,
    sync::{OnceLock, RwLock},
};

#[cfg(feature = "regex")]
use regex::Regex;
use rustc_hash::FxHashMap;

use crate::handles;
#[cfg(not(feature = "regex"))]
use crate::regex_engine::Regex;

const MAX_REGEX_CACHE_ENTRIES: usize = 256;

static REGEX_CACHE: OnceLock<RwLock<FxHashMap<String, Regex>>> = OnceLock::new();

fn compile_cached_regex(pat: &str) -> Result<Regex, String> {
    let cache = REGEX_CACHE.get_or_init(|| RwLock::new(FxHashMap::default()));
    {
        let read_guard = cache.read().unwrap_or_else(|e| e.into_inner());
        if let Some(re) = read_guard.get(pat) {
            return Ok(re.clone());
        }
    }
    let re = Regex::new(pat).map_err(|e| e.to_string())?;
    {
        let mut write_guard = cache.write().unwrap_or_else(|e| e.into_inner());
        if !write_guard.contains_key(pat) && write_guard.len() >= MAX_REGEX_CACHE_ENTRIES {
            write_guard.clear();
        }
        write_guard.insert(pat.to_string(), re.clone());
    }
    Ok(re)
}

/// Helper: read a C string into a Rust `&str`. Returns `""` on null.
///
/// # Safety
/// `ptr` must be null or point to a valid NUL-terminated C string.
unsafe fn c_to_str<'a>(ptr: *const c_char) -> &'a str {
    unsafe { crate::from_c_str(ptr) }
}

/// Helper: create a heap-allocated C string from a Rust `&str`.
fn to_c(s: &str) -> *mut c_char {
    match std::ffi::CString::new(s) {
        Ok(cs) => cs.into_raw(),
        Err(err) => {
            eprintln!(
                "[HR-Runtime] regex_ops CString interior NUL at {}: {err}",
                err.nul_position()
            );
            std::ptr::null_mut()
        }
    }
}

/// `rx::vibes_with(pattern, text)` — test if text matches a regex.
/// Returns 1 (love) or 0 (nah).
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_vibes_with(pattern: *const c_char, text: *const c_char) -> i64 {
    let pat = unsafe { c_to_str(pattern) };
    let txt = unsafe { c_to_str(text) };
    match compile_cached_regex(pat) {
        Ok(re) => i64::from(re.is_match(txt)),
        Err(err) => {
            eprintln!("[HR-Runtime] rx::vibes_with invalid pattern '{pat}': {err}");
            0
        }
    }
}

/// `rx::sus(pattern, text)` — find first match as `Option[$_$]` (`{2, str_ptr}` or `{0, 0}`).
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_sus(pattern: *const c_char, text: *const c_char) -> crate::HrResult {
    let pat = unsafe { c_to_str(pattern) };
    let txt = unsafe { c_to_str(text) };
    match compile_cached_regex(pat) {
        Ok(re) => match re.find_iter(txt).next() {
            Some(m) => crate::HrResult::ok_str(to_c(m.as_str())),
            None => crate::HrResult { tag: 0, payload: 0 },
        },
        Err(err) => {
            eprintln!("[HR-Runtime] rx::sus invalid pattern '{pat}': {err}");
            crate::HrResult { tag: 0, payload: 0 }
        }
    }
}

/// `rx::busted(pattern, text)` — capture groups from first match as `Option[[$_$]]`.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_busted(
    pattern: *const c_char,
    text: *const c_char,
) -> crate::HrResult {
    let pat = unsafe { c_to_str(pattern) };
    let txt = unsafe { c_to_str(text) };
    match compile_cached_regex(pat) {
        Ok(re) => {
            #[cfg(feature = "regex")]
            {
                match re.captures(txt) {
                    Some(caps) => {
                        let groups: Vec<std::ffi::CString> = caps
                            .iter()
                            .map(|m| {
                                let slice = m.map_or("", |g| g.as_str());
                                // SAFETY: `txt` comes from a NUL-terminated `CStr`, so subslices contain no NUL.
                                unsafe {
                                    std::ffi::CString::from_vec_unchecked(slice.as_bytes().to_vec())
                                }
                            })
                            .collect();
                        crate::HrResult::ok_int(handles::register_cstrings(groups))
                    }
                    None => crate::HrResult { tag: 0, payload: 0 },
                }
            }
            #[cfg(not(feature = "regex"))]
            {
                match re.find_iter(txt).next() {
                    Some(m) => {
                        let cstr = unsafe {
                            std::ffi::CString::from_vec_unchecked(m.as_str().as_bytes().to_vec())
                        };
                        crate::HrResult::ok_int(handles::register_cstrings(vec![cstr]))
                    }
                    None => crate::HrResult { tag: 0, payload: 0 },
                }
            }
        }
        Err(err) => {
            eprintln!("[HR-Runtime] rx::busted invalid pattern '{pat}': {err}");
            crate::HrResult { tag: 0, payload: 0 }
        }
    }
}

/// `rx::mega_sus(pattern, text)` — find all matches, return as a string array handle.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_mega_sus(pattern: *const c_char, text: *const c_char) -> i64 {
    let pat = unsafe { c_to_str(pattern) };
    let txt = unsafe { c_to_str(text) };
    match compile_cached_regex(pat) {
        Ok(re) => {
            let matches: Vec<std::ffi::CString> = re
                .find_iter(txt)
                // SAFETY: `txt` originates from a NUL-terminated `CStr`.
                .map(|m| unsafe {
                    std::ffi::CString::from_vec_unchecked(m.as_str().as_bytes().to_vec())
                })
                .collect();
            handles::register_cstrings(matches)
        }
        Err(err) => {
            eprintln!("[HR-Runtime] rx::mega_sus invalid pattern '{pat}': {err}");
            handles::register_cstrings(Vec::new())
        }
    }
}

/// `rx::makeover(pattern, text, replacement)` — replace first match.
/// Returns a new heap-allocated C string (caller must free).
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_makeover(
    pattern: *const c_char,
    text: *const c_char,
    replacement: *const c_char,
) -> *mut c_char {
    let pat = unsafe { c_to_str(pattern) };
    let txt = unsafe { c_to_str(text) };
    let rep = unsafe { c_to_str(replacement) };
    match compile_cached_regex(pat) {
        Ok(re) => to_c(&re.replace(txt, rep)),
        Err(err) => {
            eprintln!("[HR-Runtime] rx::makeover invalid pattern '{pat}': {err}");
            to_c(txt)
        }
    }
}

/// `rx::full_makeover(pattern, text, replacement)` — replace all matches.
/// Returns a new heap-allocated C string (caller must free).
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_full_makeover(
    pattern: *const c_char,
    text: *const c_char,
    replacement: *const c_char,
) -> *mut c_char {
    let pat = unsafe { c_to_str(pattern) };
    let txt = unsafe { c_to_str(text) };
    let rep = unsafe { c_to_str(replacement) };
    match compile_cached_regex(pat) {
        Ok(re) => to_c(&re.replace_all(txt, rep)),
        Err(err) => {
            eprintln!("[HR-Runtime] rx::full_makeover invalid pattern '{pat}': {err}");
            to_c(txt)
        }
    }
}

/// `rx::break_up(pattern, text)` — split text by pattern, return as string array handle.
///
/// # Safety
/// Both pointers must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_break_up(pattern: *const c_char, text: *const c_char) -> i64 {
    let pat = unsafe { c_to_str(pattern) };
    let txt = unsafe { c_to_str(text) };
    match compile_cached_regex(pat) {
        Ok(re) => {
            let parts: Vec<std::ffi::CString> = re
                .split(txt)
                // SAFETY: `txt` originates from a NUL-terminated `CStr`.
                .map(|s| unsafe { std::ffi::CString::from_vec_unchecked(s.as_bytes().to_vec()) })
                .collect();
            handles::register_cstrings(parts)
        }
        Err(err) => {
            eprintln!("[HR-Runtime] rx::break_up invalid pattern '{pat}': {err}");
            handles::register_cstrings(Vec::new())
        }
    }
}

/// `rx::ayo(pattern)` — compile a regex, return as {tag, payload}.
/// On success: tag=1, payload=native_handle_id (matching interpreter format).
/// On error: tag=0, payload=error_string_ptr.
///
/// # Safety
/// `pattern` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_rx_ayo(pattern: *const c_char) -> crate::HrResult {
    let pat = unsafe { c_to_str(pattern) };
    match compile_cached_regex(pat) {
        Ok(_re) => {
            let handle_id = handles::register_string(pat.to_string());
            crate::HrResult::ok_int(handle_id)
        }
        Err(e) => crate::HrResult::err(&format!("Bad pattern '{}': {}", pat, e)),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    #[test]
    fn test_regex_cache_and_rx_ffi() {
        let pat = CString::new("[0-9]+").unwrap();
        let text = CString::new("id=42, code=1337").unwrap();
        let rep = CString::new("NUM").unwrap();
        unsafe {
            assert_eq!(hr_rx_vibes_with(pat.as_ptr(), text.as_ptr()), 1);
            let replaced = hr_rx_makeover(pat.as_ptr(), text.as_ptr(), rep.as_ptr());
            assert_eq!(c_to_str(replaced), "id=NUM, code=1337");
            crate::hr_str_free(replaced);

            let arr_handle = hr_rx_mega_sus(pat.as_ptr(), text.as_ptr());
            assert_eq!(crate::hr_array_len(arr_handle), 2);
            crate::hr_array_free(arr_handle);

            let ayo_ok = hr_rx_ayo(pat.as_ptr());
            assert_eq!(ayo_ok.tag, 1);

            let bad_pat = CString::new("[unclosed").unwrap();
            let ayo_err = hr_rx_ayo(bad_pat.as_ptr());
            assert_eq!(ayo_err.tag, 0);
        }
    }
}
