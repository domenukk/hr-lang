//! IO operations module — `extern "C"` wrappers for HR-Lang `io::*` functions.

use std::os::raw::c_char;

use crate::{from_c_str, handles, to_c_string, HrResult};

/// `io::read_line()` → reads a line from stdin.
#[no_mangle]
pub extern "C" fn hr_io_read_line() -> *mut c_char {
    let mut input = String::new();
    match std::io::stdin().read_line(&mut input) {
        Ok(_) => to_c_string(input.trim_end_matches('\n')),
        Err(err) => {
            eprintln!("[HR-Runtime] read_line error: {err}");
            to_c_string("")
        }
    }
}

/// `io::read_file(path)` → returns file contents as string, or empty on error.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_read_file(path: *const c_char) -> *mut c_char {
    let p = unsafe { from_c_str(path) };
    match std::fs::read_to_string(p) {
        Ok(content) => to_c_string(&content),
        Err(e) => {
            eprintln!("[HR-Runtime] read_file error: {e}");
            to_c_string("")
        }
    }
}

/// `io::write_file(path, content)` → returns 0 on success, -1 on error.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_io_write_file(path: *const c_char, content: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    let c = unsafe { from_c_str(content) };
    match std::fs::write(p, c) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("[HR-Runtime] write_file error for '{p}': {err}");
            -1
        }
    }
}

/// `io::file_exists(path)` → 1 if exists, 0 otherwise.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_file_exists(path: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    if std::path::Path::new(p).exists() {
        1
    } else {
        0
    }
}

/// `io::list_dir(path)` → handle to a string array of directory entries.
///
/// Returns a handle ID. Use `hr_array_len`/`hr_array_get_str` to access.
/// Returns -1 on error.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_list_dir(path: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    match std::fs::read_dir(p) {
        Ok(entries) => {
            let mut names = Vec::new();
            for entry in entries {
                match entry {
                    Ok(e) => names.push(e.file_name().to_string_lossy().into_owned()),
                    Err(err) => eprintln!("[HR-Runtime] list_dir entry error in '{p}': {err}"),
                }
            }
            handles::register_string_array(names)
        }
        Err(err) => {
            eprintln!("[HR-Runtime] list_dir error for '{p}': {err}");
            -1
        }
    }
}

/// `io::create_dir(path)` → returns 0 on success, -1 on error.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_create_dir(path: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    match std::fs::create_dir_all(p) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("[HR-Runtime] create_dir error for '{p}': {err}");
            -1
        }
    }
}

/// `io::remove_file(path)` → returns 0 on success, -1 on error.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_remove_file(path: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    match std::fs::remove_file(p) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("[HR-Runtime] remove_file error for '{p}': {err}");
            -1
        }
    }
}

/// `io::env_var(name)` → HrResult. `tag == 1` means found, `tag == 0` means not found.
///
/// # Safety
/// `name` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_env_var(name: *const c_char) -> HrResult {
    let n = unsafe { from_c_str(name) };
    match std::env::var(n) {
        Ok(val) => HrResult::ok_str(to_c_string(&val)),
        Err(std::env::VarError::NotPresent) => HrResult { tag: 0, payload: 0 },
        Err(err @ std::env::VarError::NotUnicode(_)) => {
            eprintln!("[HR-Runtime] env_var '{n}' error: {err}");
            HrResult { tag: 0, payload: 0 }
        }
    }
}

/// `io::args()` → handle to a string array of command-line arguments.
#[no_mangle]
pub extern "C" fn hr_io_args() -> i64 {
    let args: Vec<String> = std::env::args().collect();
    handles::register_string_array(args)
}

/// `io::file_size(path)` → file size in bytes, or -1 on error.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_file_size(path: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    match std::fs::metadata(p) {
        Ok(meta) => meta.len() as i64,
        Err(err) => {
            eprintln!("[HR-Runtime] file_size error for '{p}': {err}");
            -1
        }
    }
}

struct MimeSpec {
    text: &'static str,
    cstr: &'static std::ffi::CStr,
}

const MIME_OCTET_STREAM: MimeSpec = MimeSpec {
    text: "application/octet-stream",
    cstr: c"application/octet-stream",
};

fn mime_spec(path: &str) -> MimeSpec {
    let Some(ext) = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
    else {
        return MIME_OCTET_STREAM;
    };
    if ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm") {
        MimeSpec {
            text: "text/html",
            cstr: c"text/html",
        }
    } else if ext.eq_ignore_ascii_case("css") {
        MimeSpec {
            text: "text/css",
            cstr: c"text/css",
        }
    } else if ext.eq_ignore_ascii_case("js") {
        MimeSpec {
            text: "application/javascript",
            cstr: c"application/javascript",
        }
    } else if ext.eq_ignore_ascii_case("json") {
        MimeSpec {
            text: "application/json",
            cstr: c"application/json",
        }
    } else if ext.eq_ignore_ascii_case("xml") {
        MimeSpec {
            text: "application/xml",
            cstr: c"application/xml",
        }
    } else if ext.eq_ignore_ascii_case("txt") {
        MimeSpec {
            text: "text/plain",
            cstr: c"text/plain",
        }
    } else if ext.eq_ignore_ascii_case("csv") {
        MimeSpec {
            text: "text/csv",
            cstr: c"text/csv",
        }
    } else if ext.eq_ignore_ascii_case("png") {
        MimeSpec {
            text: "image/png",
            cstr: c"image/png",
        }
    } else if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        MimeSpec {
            text: "image/jpeg",
            cstr: c"image/jpeg",
        }
    } else if ext.eq_ignore_ascii_case("gif") {
        MimeSpec {
            text: "image/gif",
            cstr: c"image/gif",
        }
    } else if ext.eq_ignore_ascii_case("svg") {
        MimeSpec {
            text: "image/svg+xml",
            cstr: c"image/svg+xml",
        }
    } else if ext.eq_ignore_ascii_case("ico") {
        MimeSpec {
            text: "image/x-icon",
            cstr: c"image/x-icon",
        }
    } else if ext.eq_ignore_ascii_case("pdf") {
        MimeSpec {
            text: "application/pdf",
            cstr: c"application/pdf",
        }
    } else if ext.eq_ignore_ascii_case("zip") {
        MimeSpec {
            text: "application/zip",
            cstr: c"application/zip",
        }
    } else if ext.eq_ignore_ascii_case("wasm") {
        MimeSpec {
            text: "application/wasm",
            cstr: c"application/wasm",
        }
    } else {
        MIME_OCTET_STREAM
    }
}

/// Returns the MIME type for `path` using `Path::extension` so extensionless paths
/// (e.g. `/var/www/html`, `/tmp/v1.0/readme`) map to `"application/octet-stream"`.
pub fn mime_type_str(path: &str) -> &'static str {
    mime_spec(path).text
}

/// `io::mime_type(path)` → static string for MIME type based on extension.
/// Returns a pointer to static data — caller must NOT free.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_io_mime_type(path: *const c_char) -> *const c_char {
    let p = unsafe { from_c_str(path) };
    mime_spec(p).cstr.as_ptr()
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    #[test]
    fn test_file_exists() {
        let path = c("/tmp");
        assert_eq!(unsafe { hr_io_file_exists(path.as_ptr()) }, 1);

        let bad = c("/nonexistent_hr_test_path_12345");
        assert_eq!(unsafe { hr_io_file_exists(bad.as_ptr()) }, 0);
    }

    #[test]
    fn test_write_and_read_file() {
        let path = c("/tmp/hr_runtime_test_file.txt");
        let content = c("hello from hr-runtime");

        let write_result = unsafe { hr_io_write_file(path.as_ptr(), content.as_ptr()) };
        assert_eq!(write_result, 0);

        let read_result = unsafe { hr_io_read_file(path.as_ptr()) };
        let read_str = unsafe { from_c_str(read_result) };
        assert_eq!(read_str, "hello from hr-runtime");
        unsafe { crate::hr_str_free(read_result) };

        // Cleanup
        std::fs::remove_file("/tmp/hr_runtime_test_file.txt")
            .expect("cleanup /tmp/hr_runtime_test_file.txt");
    }

    #[test]
    fn test_file_size() {
        let path = c("/tmp/hr_runtime_size_test.txt");
        let content = c("12345");
        unsafe { hr_io_write_file(path.as_ptr(), content.as_ptr()) };
        let size = unsafe { hr_io_file_size(path.as_ptr()) };
        assert_eq!(size, 5);
        std::fs::remove_file("/tmp/hr_runtime_size_test.txt")
            .expect("cleanup /tmp/hr_runtime_size_test.txt");
    }

    #[test]
    fn test_env_var() {
        std::env::set_var("HR_TEST_VAR_12345", "test_value");
        let name = c("HR_TEST_VAR_12345");
        let result = unsafe { hr_io_env_var(name.as_ptr()) };
        assert_eq!(
            result.tag, 2,
            "env_var should return tag=2 for string results"
        );
        let val = unsafe { from_c_str(result.payload as usize as *const c_char) };
        assert_eq!(val, "test_value");
        unsafe { crate::hr_str_free(result.payload as usize as *mut c_char) };
        std::env::remove_var("HR_TEST_VAR_12345");
    }

    #[test]
    fn test_mime_type() {
        let html = c("index.html");
        let mime = unsafe { hr_io_mime_type(html.as_ptr()) };
        let s = unsafe { from_c_str(mime) };
        assert_eq!(s, "text/html");

        let unknown = c("file.xyz");
        let mime2 = unsafe { hr_io_mime_type(unknown.as_ptr()) };
        let s2 = unsafe { from_c_str(mime2) };
        assert_eq!(s2, "application/octet-stream");

        for no_ext in ["/var/www/html", "/tmp/v1.0/readme", "html", ".html"] {
            let p = c(no_ext);
            let m = unsafe { hr_io_mime_type(p.as_ptr()) };
            assert_eq!(
                unsafe { from_c_str(m) },
                "application/octet-stream",
                "extensionless path '{no_ext}' must not be misclassified"
            );
        }
        let upper = c("/srv/site/INDEX.HTML");
        assert_eq!(
            unsafe { from_c_str(hr_io_mime_type(upper.as_ptr())) },
            "text/html"
        );
    }

    #[test]
    fn test_args() {
        let handle = hr_io_args();
        // Should have at least one arg (the test binary)
        assert!(handles::array_len(handle) >= 1);
        crate::hr_array_free(handle);
    }
}
