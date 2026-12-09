//! Format operations module — helpers for HR-Lang `fmt::*` string formatting.
//!
//! Provides arity-specific variants (`hr_fmt_format_1` through `hr_fmt_format_6`)
//! that perform single-pass `{}` placeholder substitution with zero intermediate
//! allocations and zero cross-argument format injection.

use std::os::raw::c_char;

use crate::{from_c_str, string_into_c_string};

/// Substitutes positional `{}` placeholders from `args` in a single linear scan.
///
/// Scanning `template` once (rather than chaining `.replace(...)` per argument)
/// runs in $O(|template| + \sum |arg_i|)$ with one `String::with_capacity`
/// allocation and guarantees an earlier argument containing literal `"{}"` is
/// never overwritten by subsequent arguments.
fn format_placeholders(template: &str, args: &[&str]) -> String {
    let extra_len: usize = args.iter().map(|a| a.len()).sum();
    let mut out = String::with_capacity(template.len() + extra_len + 1);
    let mut rest = template;
    let mut arg_idx = 0usize;

    while arg_idx < args.len() {
        let Some(pos) = rest.find("{}") else {
            break;
        };
        out.push_str(&rest[..pos]);
        out.push_str(args[arg_idx]);
        rest = &rest[pos + 2..];
        arg_idx += 1;
    }
    out.push_str(rest);
    out
}

/// Format a template with 1 argument.
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_fmt_format_1(
    template: *const c_char,
    a1: *const c_char,
) -> *mut c_char {
    let t = unsafe { from_c_str(template) };
    let args = [unsafe { from_c_str(a1) }];
    string_into_c_string(format_placeholders(t, &args))
}

/// Format a template with 2 arguments.
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_fmt_format_2(
    template: *const c_char,
    a1: *const c_char,
    a2: *const c_char,
) -> *mut c_char {
    let t = unsafe { from_c_str(template) };
    let args = [unsafe { from_c_str(a1) }, unsafe { from_c_str(a2) }];
    string_into_c_string(format_placeholders(t, &args))
}

/// Format a template with 3 arguments.
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_fmt_format_3(
    template: *const c_char,
    a1: *const c_char,
    a2: *const c_char,
    a3: *const c_char,
) -> *mut c_char {
    let t = unsafe { from_c_str(template) };
    let args = [
        unsafe { from_c_str(a1) },
        unsafe { from_c_str(a2) },
        unsafe { from_c_str(a3) },
    ];
    string_into_c_string(format_placeholders(t, &args))
}

/// Format a template with 4 arguments.
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_fmt_format_4(
    template: *const c_char,
    a1: *const c_char,
    a2: *const c_char,
    a3: *const c_char,
    a4: *const c_char,
) -> *mut c_char {
    let t = unsafe { from_c_str(template) };
    let args = [
        unsafe { from_c_str(a1) },
        unsafe { from_c_str(a2) },
        unsafe { from_c_str(a3) },
        unsafe { from_c_str(a4) },
    ];
    string_into_c_string(format_placeholders(t, &args))
}

/// Format a template with 5 arguments.
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_fmt_format_5(
    template: *const c_char,
    a1: *const c_char,
    a2: *const c_char,
    a3: *const c_char,
    a4: *const c_char,
    a5: *const c_char,
) -> *mut c_char {
    let t = unsafe { from_c_str(template) };
    let args = [
        unsafe { from_c_str(a1) },
        unsafe { from_c_str(a2) },
        unsafe { from_c_str(a3) },
        unsafe { from_c_str(a4) },
        unsafe { from_c_str(a5) },
    ];
    string_into_c_string(format_placeholders(t, &args))
}

/// Format a template with 6 arguments.
///
/// # Safety
/// All pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_fmt_format_6(
    template: *const c_char,
    a1: *const c_char,
    a2: *const c_char,
    a3: *const c_char,
    a4: *const c_char,
    a5: *const c_char,
    a6: *const c_char,
) -> *mut c_char {
    let t = unsafe { from_c_str(template) };
    let args = [
        unsafe { from_c_str(a1) },
        unsafe { from_c_str(a2) },
        unsafe { from_c_str(a3) },
        unsafe { from_c_str(a4) },
        unsafe { from_c_str(a5) },
        unsafe { from_c_str(a6) },
    ];
    string_into_c_string(format_placeholders(t, &args))
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    #[test]
    fn test_format_1() {
        let t = c("Hello, {}!");
        let a = c("world");
        let result = unsafe { hr_fmt_format_1(t.as_ptr(), a.as_ptr()) };
        let s = unsafe { from_c_str(result) };
        assert_eq!(s, "Hello, world!");
        unsafe { crate::hr_str_free(result) };
    }

    #[test]
    fn test_format_2() {
        let t = c("{} + {} = ?");
        let a1 = c("1");
        let a2 = c("2");
        let result = unsafe { hr_fmt_format_2(t.as_ptr(), a1.as_ptr(), a2.as_ptr()) };
        let s = unsafe { from_c_str(result) };
        assert_eq!(s, "1 + 2 = ?");
        unsafe { crate::hr_str_free(result) };
    }

    #[test]
    fn test_format_no_placeholders() {
        let t = c("no placeholders here");
        let a = c("ignored");
        let result = unsafe { hr_fmt_format_1(t.as_ptr(), a.as_ptr()) };
        let s = unsafe { from_c_str(result) };
        assert_eq!(s, "no placeholders here");
        unsafe { crate::hr_str_free(result) };
    }

    #[test]
    fn test_single_pass_prevents_cross_argument_placeholder_injection() {
        let t = c("first=[{}], second=[{}]");
        let a1 = c("literal {} braces");
        let a2 = c("SECOND");
        let result = unsafe { hr_fmt_format_2(t.as_ptr(), a1.as_ptr(), a2.as_ptr()) };
        let s = unsafe { from_c_str(result) };
        assert_eq!(s, "first=[literal {} braces], second=[SECOND]");
        unsafe { crate::hr_str_free(result) };
    }
}
