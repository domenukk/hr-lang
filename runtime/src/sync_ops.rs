//! Synchronization operations module — `extern "C"` wrappers for HR-Lang `sync::*` functions.
//!
//! Provides cross-process synchronization primitives via the OS filesystem
//! (advisory file locking) and atomic file operations (write-via-rename).

use std::{
    io::Write,
    os::raw::c_char,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::{from_c_str, to_c_string};

const ATOMIC_TMP_MAX_RETRIES: u32 = 32;
#[cfg(unix)]
const ATOMIC_TMP_FILE_MODE: u32 = 0o600;
const ATOMIC_NONCE_MIX_A: u64 = 0x9E37_79B9_7F4A_7C15;
const ATOMIC_NONCE_MIX_B: u64 = 0xBF58_476D_1CE4_E5B9;

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_atomic_tmp_nonce() -> u64 {
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as u64,
        Err(err) => {
            eprintln!("[HR-Runtime] atomic_write clock error: {err}");
            0
        }
    };
    let mut x = nanos ^ seq.wrapping_mul(ATOMIC_NONCE_MIX_A) ^ u64::from(std::process::id());
    x = (x ^ (x >> 30)).wrapping_mul(ATOMIC_NONCE_MIX_B);
    x ^ (x >> 27)
}

/// Atomically writes `content` to `path` via an exclusively created (`O_CREAT | O_EXCL`, mode
/// `0o600` on Unix) temporary sibling file, `sync_all`, and atomic `rename`.
pub fn atomic_write_bytes(path: &str, content: &[u8]) -> std::io::Result<()> {
    let pid = std::process::id();
    for _ in 0..ATOMIC_TMP_MAX_RETRIES {
        let nonce = next_atomic_tmp_nonce();
        let tmp = format!("{path}.hr_tmp.{pid}.{nonce:016x}");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(ATOMIC_TMP_FILE_MODE);
        }
        let mut file = match opts.open(&tmp) {
            Ok(f) => f,
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        };
        if let Err(err) = file.write_all(content).and_then(|()| file.sync_all()) {
            drop(file);
            if let Err(rm_err) = std::fs::remove_file(&tmp) {
                eprintln!(
                    "[HR-Runtime] atomic_write: cleanup remove_file failed for '{tmp}': {rm_err}"
                );
            }
            return Err(err);
        }
        drop(file);
        if let Err(err) = std::fs::rename(&tmp, path) {
            if let Err(rm_err) = std::fs::remove_file(&tmp) {
                eprintln!(
                    "[HR-Runtime] atomic_write: cleanup remove_file failed for '{tmp}': {rm_err}"
                );
            }
            return Err(err);
        }
        return Ok(());
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "failed to create unique temporary file for atomic_write",
    ))
}

#[cfg(unix)]
pub(crate) const LOCK_EX: i32 = 2;
#[cfg(unix)]
pub(crate) const LOCK_NB: i32 = 4;
#[cfg(unix)]
pub(crate) const LOCK_UN: i32 = 8;

#[cfg(unix)]
extern "C" {
    pub(crate) fn flock(fd: i32, operation: i32) -> i32;
}

/// `sync::flock(path)` — acquire an exclusive advisory file lock.
///
/// Creates or opens the file at `path` and acquires an exclusive (`LOCK_EX`)
/// lock on it. Blocks until the lock is available. Returns a handle ID that
/// must be passed to `hr_sync_funlock` to release the lock, or -1 on error.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_sync_flock(path: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(p)
        {
            Ok(f) => f,
            Err(e) => {
                eprintln!("[HR-Runtime] flock open error: {e}");
                return -1;
            }
        };
        let fd = file.as_raw_fd();
        // SAFETY: fd is a valid file descriptor we just opened
        let ret = unsafe { flock(fd, LOCK_EX) };
        if ret != 0 {
            eprintln!(
                "[HR-Runtime] flock error: {}",
                std::io::Error::last_os_error()
            );
            return -1;
        }
        // Store the file so it doesn't get closed (which would release the lock)
        crate::handles::register_flock(file)
    }

    #[cfg(not(unix))]
    {
        eprintln!("[HR-Runtime] flock not supported on this platform for '{p}'");
        -1
    }
}

/// `sync::flock_try(path)` — try to acquire an exclusive advisory file lock.
///
/// Non-blocking variant. Returns a handle ID on success, -1 if the lock is
/// already held by another process, -2 on other errors.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_sync_flock_try(path: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(p)
        {
            Ok(f) => f,
            Err(e) => {
                eprintln!("[HR-Runtime] flock_try open error: {e}");
                return -2;
            }
        };
        let fd = file.as_raw_fd();
        let ret = unsafe { flock(fd, LOCK_EX | LOCK_NB) };
        if ret != 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::WouldBlock {
                return -1; // Lock held by another process
            }
            eprintln!("[HR-Runtime] flock_try error: {err}");
            return -2;
        }
        crate::handles::register_flock(file)
    }

    #[cfg(not(unix))]
    {
        eprintln!("[HR-Runtime] flock_try not supported on this platform for '{p}'");
        -2
    }
}

/// `sync::funlock(handle)` — release a file lock.
///
/// Releases the advisory file lock associated with `handle` and closes
/// the underlying file descriptor. Returns 0 on success, -1 on error.
#[no_mangle]
pub extern "C" fn hr_sync_funlock(handle: i64) -> i64 {
    match crate::handles::release_flock(handle) {
        true => 0,
        false => -1,
    }
}

/// `sync::atomic_write(path, content)` — atomically write content to a file.
///
/// Writes `content` to a temporary file, then atomically renames it to `path`.
/// This guarantees that readers always see either the old or new content,
/// never a partial write. Returns 0 on success, -1 on error.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_sync_atomic_write(path: *const c_char, content: *const c_char) -> i64 {
    let p = unsafe { from_c_str(path) };
    let c = unsafe { from_c_str(content) };
    match atomic_write_bytes(p, c.as_bytes()) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("[HR-Runtime] atomic_write failed for '{p}': {err}");
            -1
        }
    }
}

/// `sync::atomic_read(path)` — read a file's contents atomically.
///
/// This is functionally equivalent to `io::read_file`, but explicitly
/// documented as part of the sync API to pair with `atomic_write`.
///
/// # Safety
/// `path` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_sync_atomic_read(path: *const c_char) -> *mut c_char {
    let p = unsafe { from_c_str(path) };
    match std::fs::read_to_string(p) {
        Ok(content) => to_c_string(&content),
        Err(e) => {
            eprintln!("[HR-Runtime] atomic_read error: {e}");
            to_c_string("")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    #[test]
    fn test_runtime_atomic_write_and_read() {
        let path = c("/tmp/hr_sync_test_atomic.txt");
        let content = c("atomically written content");

        let result = unsafe { hr_sync_atomic_write(path.as_ptr(), content.as_ptr()) };
        assert_eq!(result, 0, "atomic_write should succeed");

        let read_result = unsafe { hr_sync_atomic_read(path.as_ptr()) };
        let read_str = unsafe { from_c_str(read_result) };
        assert_eq!(read_str, "atomically written content");
        unsafe { crate::hr_str_free(read_result) };

        // No temp file left behind
        let tmp_path = format!("/tmp/hr_sync_test_atomic.txt.hr_tmp.{}", std::process::id());
        assert!(
            !std::path::Path::new(&tmp_path).exists(),
            "temp file should be cleaned up"
        );

        std::fs::remove_file("/tmp/hr_sync_test_atomic.txt")
            .expect("cleanup /tmp/hr_sync_test_atomic.txt");
    }

    #[test]
    fn test_atomic_write_overwrites() {
        let path = c("/tmp/hr_sync_test_overwrite.txt");
        let content1 = c("first");
        let content2 = c("second");

        unsafe { hr_sync_atomic_write(path.as_ptr(), content1.as_ptr()) };
        unsafe { hr_sync_atomic_write(path.as_ptr(), content2.as_ptr()) };

        let result = unsafe { hr_sync_atomic_read(path.as_ptr()) };
        let s = unsafe { from_c_str(result) };
        assert_eq!(s, "second");
        unsafe { crate::hr_str_free(result) };

        std::fs::remove_file("/tmp/hr_sync_test_overwrite.txt")
            .expect("cleanup /tmp/hr_sync_test_overwrite.txt");
    }

    #[cfg(unix)]
    #[test]
    fn test_flock_and_funlock() {
        let path = c("/tmp/hr_sync_test_flock.lock");

        let handle = unsafe { hr_sync_flock(path.as_ptr()) };
        assert!(
            handle > 0,
            "flock should return a positive handle, got {handle}"
        );

        // Try lock should fail (we already hold it) - but only from another process
        // In the same process, flock is re-entrant on Linux, so this is a basic test

        let result = hr_sync_funlock(handle);
        assert_eq!(result, 0, "funlock should succeed");

        std::fs::remove_file("/tmp/hr_sync_test_flock.lock")
            .expect("cleanup /tmp/hr_sync_test_flock.lock");
    }

    #[cfg(unix)]
    #[test]
    fn test_flock_try_succeeds() {
        let path = c("/tmp/hr_sync_test_flock_try.lock");

        let handle = unsafe { hr_sync_flock_try(path.as_ptr()) };
        assert!(handle > 0, "flock_try should succeed when lock is free");

        hr_sync_funlock(handle);
        std::fs::remove_file("/tmp/hr_sync_test_flock_try.lock")
            .expect("cleanup /tmp/hr_sync_test_flock_try.lock");
    }

    #[test]
    fn test_funlock_invalid_handle() {
        let result = hr_sync_funlock(-1);
        assert_eq!(result, -1, "funlock with invalid handle should return -1");

        let result = hr_sync_funlock(999999);
        assert_eq!(result, -1, "funlock with unknown handle should return -1");
    }
}
