//! Thread operations module — `extern "C"` wrappers for HR-Lang `thread::*` and
//! safe single-take `side_quest` / `loot` pthread handle registry.

use std::{
    ffi::c_void,
    sync::{Mutex, OnceLock},
};

use rustc_hash::FxHashMap;

#[cfg(unix)]
extern "C" {
    // `pthread_t` is `unsigned long` on Linux/BSD and an opaque pointer on Darwin/macOS,
    // matching `usize` on both 32-bit and 64-bit Unix targets without adding a `libc` dependency.
    fn pthread_join(thread: usize, retval: *mut *mut c_void) -> std::os::raw::c_int;
}

struct ThreadHandleRegistry {
    next_id: i64,
    handles: FxHashMap<i64, u64>,
}

impl ThreadHandleRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            handles: FxHashMap::default(),
        }
    }
}

static THREAD_REGISTRY: OnceLock<Mutex<ThreadHandleRegistry>> = OnceLock::new();

fn thread_registry() -> &'static Mutex<ThreadHandleRegistry> {
    THREAD_REGISTRY.get_or_init(|| Mutex::new(ThreadHandleRegistry::new()))
}

/// Flushes calling-thread TLS array handles into the shared global registry and marks an active
/// spawned OS thread prior to `pthread_create`.
#[no_mangle]
pub extern "C" fn hr_thread_will_spawn() {
    crate::fast_slab::notify_thread_will_spawn();
}

/// Registers a raw OS `pthread_t` value and returns a positive monotonic 1-indexed handle ID.
/// Returns `0` when `raw_tid == 0`.
#[no_mangle]
pub extern "C" fn hr_thread_register(raw_tid: u64) -> i64 {
    if raw_tid == 0 {
        return 0;
    }
    let mut guard = thread_registry()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut id = guard.next_id;
    while id <= 0 || guard.handles.contains_key(&id) {
        id = if id == i64::MAX { 1 } else { id + 1 };
    }
    guard.next_id = if id == i64::MAX { 1 } else { id + 1 };
    guard.handles.insert(id, raw_tid);
    id
}

/// Atomically takes a registered `pthread_t` handle by ID and joins it outside the registry lock.
///
/// If `handle` is `<= 0`, unknown/forged (e.g. `42`), or already joined, sets `*out_ok = 0`
/// and returns `null` without invoking `pthread_join`.
///
/// # Safety
/// `out_ok` may be null or must point to a valid writable `i64`.
#[no_mangle]
pub unsafe extern "C" fn hr_thread_join_take(handle: i64, out_ok: *mut i64) -> *mut c_void {
    if !out_ok.is_null() {
        unsafe { *out_ok = 0 };
    }
    if handle <= 0 {
        return std::ptr::null_mut();
    }
    let raw_tid = {
        let mut guard = thread_registry()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.handles.remove(&handle)
    };
    let Some(tid) = raw_tid else {
        return std::ptr::null_mut();
    };
    #[cfg(unix)]
    {
        let Ok(native_tid) = usize::try_from(tid) else {
            crate::fast_slab::notify_thread_joined();
            return std::ptr::null_mut();
        };
        let mut retval: *mut c_void = std::ptr::null_mut();
        // SAFETY: `native_tid` was registered once from a live `pthread_t` and atomically removed
        // from `THREAD_REGISTRY`, ensuring `pthread_join` is invoked at most once per thread.
        let rc = unsafe { pthread_join(native_tid, &mut retval) };
        crate::fast_slab::notify_thread_joined();
        if rc == 0 {
            if !out_ok.is_null() {
                unsafe { *out_ok = 1 };
            }
            return retval;
        }
        std::ptr::null_mut()
    }
    #[cfg(not(unix))]
    {
        eprintln!("[HR-Runtime] hr_thread_join_take unsupported on non-unix target (tid={tid})");
        std::ptr::null_mut()
    }
}

/// `thread::sleep(ms)` — sleep for `ms` milliseconds.
#[no_mangle]
pub extern "C" fn hr_thread_sleep(ms: i64) {
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_thread_sleep() {
        let start = std::time::Instant::now();
        hr_thread_sleep(10);
        let elapsed = start.elapsed().as_millis();
        assert!(
            elapsed >= 5,
            "sleep should take at least ~10ms, took {elapsed}ms"
        );
    }

    #[test]
    fn test_thread_sleep_zero() {
        hr_thread_sleep(0);
    }

    #[test]
    fn test_thread_sleep_negative() {
        hr_thread_sleep(-1);
    }

    #[test]
    fn test_thread_registry_rejects_zero_negative_and_forged_handles() {
        assert_eq!(hr_thread_register(0), 0);
        for bad in [-5, 0, 42, 999_999] {
            let mut ok: i64 = 1;
            let ptr = unsafe { hr_thread_join_take(bad, &mut ok) };
            assert!(ptr.is_null(), "forged handle {bad} must return null");
            assert_eq!(ok, 0, "forged handle {bad} must set out_ok = 0");
        }
    }
}
