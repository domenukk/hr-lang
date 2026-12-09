//! TCP C-ABI wrappers and size-header heap allocator helpers for compiled HR-Lang binaries.

use std::{
    collections::BTreeMap,
    os::raw::c_char,
    sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard},
};

/// Active `hr_malloc` user-pointer regions `(user_ptr_addr -> usable_byte_len)`.
/// Used to validate `hr_free` (eliminating arbitrary/double-free UB) and to sandbox
/// `hr_memory_{read,write}_*` so direct host dereferences only occur inside live `hr_malloc` buffers.
static LIVE_MALLOC_REGIONS: OnceLock<RwLock<BTreeMap<usize, usize>>> = OnceLock::new();

#[inline]
fn live_malloc_regions() -> &'static RwLock<BTreeMap<usize, usize>> {
    LIVE_MALLOC_REGIONS.get_or_init(|| RwLock::new(BTreeMap::new()))
}

#[inline]
fn read_live_malloc_regions() -> RwLockReadGuard<'static, BTreeMap<usize, usize>> {
    match live_malloc_regions().read() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[inline]
fn write_live_malloc_regions() -> RwLockWriteGuard<'static, BTreeMap<usize, usize>> {
    match live_malloc_regions().write() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[inline]
fn region_contains_range(regions: &BTreeMap<usize, usize>, start: usize, end: usize) -> bool {
    let Some((&base, &len)) = regions.range(..=start).next_back() else {
        return false;
    };
    match base.checked_add(len) {
        Some(region_end) => end <= region_end,
        None => false,
    }
}

/// Returns `true` iff `addr >= 0` and `[addr, addr + width)` lies strictly within an active
/// `hr_malloc` allocation.
pub fn is_live_malloc_range(addr: i64, width: usize) -> bool {
    if addr < 0 || width == 0 {
        return false;
    }
    let Ok(start) = usize::try_from(addr) else {
        return false;
    };
    let Some(end) = start.checked_add(width) else {
        return false;
    };
    let regions = read_live_malloc_regions();
    region_contains_range(&regions, start, end)
}

/// Executes `f` with a verified pointer `*mut u8` while holding the read lock on
/// `LIVE_MALLOC_REGIONS`, ensuring `[addr, addr + width)` remains live and cannot be freed
/// concurrently by `hr_free`. Returns `None` when outside all active `hr_malloc` buffers.
pub fn with_live_malloc_slice<R>(
    addr: i64,
    width: usize,
    f: impl FnOnce(*mut u8) -> R,
) -> Option<R> {
    if addr < 0 || width == 0 {
        return None;
    }
    let Ok(start) = usize::try_from(addr) else {
        return None;
    };
    let end = start.checked_add(width)?;
    let regions = read_live_malloc_regions();
    if !region_contains_range(&regions, start, end) {
        return None;
    }
    Some(f(start as *mut u8))
}

/// Create a simulated worker process with the given name.
///
/// # Safety
/// `name` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn proc_create(name: *const c_char) -> i64 {
    let n = unsafe { crate::from_c_str(name) };
    println!("[kernel stub] Created worker process: {n}");
    4242
}

#[no_mangle]
pub extern "C" fn hr_tcp_listen(port: i64) -> i64 {
    let Ok(port_u16) = u16::try_from(port) else {
        return -1;
    };
    let addr = format!("0.0.0.0:{port_u16}");
    let Ok(id) = crate::handles::bind_listener(&addr) else {
        return -1;
    };
    if let Some(obj) = crate::handles::get(id) {
        if let crate::handles::NativeObject::TcpListener(ref l) = obj.as_ref() {
            if let Err(err) = l.set_nonblocking(true) {
                eprintln!("[runtime] set_nonblocking failed on listener {id}: {err}");
            }
        }
    }
    id
}

#[no_mangle]
pub extern "C" fn hr_tcp_accept(listener_id: i64) -> i64 {
    match crate::handles::accept_on(listener_id) {
        Ok((stream_id, _addr)) => stream_id,
        Err(e) => {
            eprintln!("[runtime] tcp_accept failed on listener {listener_id}: {e}");
            -1
        }
    }
}

/// Send data over a TCP stream handle.
///
/// # Safety
/// `buf` must be null or point to at least `len` valid bytes.
#[no_mangle]
pub unsafe extern "C" fn hr_tcp_send(stream_id: i64, buf: *const c_char, len: i64) -> i64 {
    if buf.is_null() || len <= 0 {
        return 0;
    }
    let Ok(byte_len) = usize::try_from(len) else {
        return -1;
    };
    let slice = unsafe { std::slice::from_raw_parts(buf.cast::<u8>(), byte_len) };
    match crate::handles::write_stream_bytes(stream_id, slice) {
        Ok(()) => len,
        Err(err) => {
            eprintln!("[runtime] tcp_send failed on stream {stream_id}: {err}");
            -1
        }
    }
}

/// Receive data from a TCP stream handle into a buffer.
///
/// # Safety
/// `buf` must be null or point to a buffer of at least `max_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn hr_tcp_recv(stream_id: i64, buf: *mut c_char, max_len: i64) -> i64 {
    if buf.is_null() || max_len <= 0 {
        return 0;
    }
    let Ok(req_len) = usize::try_from(max_len) else {
        return -1;
    };
    match crate::handles::read_stream_bytes(stream_id, req_len) {
        Ok(bytes) => {
            let n = bytes.len().min(req_len);
            // SAFETY: Caller guarantees `buf` points to at least `max_len` writable bytes,
            // and `n <= req_len <= max_len`.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), n) };
            n as i64
        }
        Err(err) => {
            eprintln!("[runtime] tcp_recv failed on stream {stream_id}: {err}");
            -1
        }
    }
}

#[no_mangle]
pub extern "C" fn hr_tcp_close(stream_id: i64) -> i64 {
    crate::handles::remove(stream_id);
    0
}

#[no_mangle]
pub extern "C" fn hr_malloc(size: i64) -> *mut c_char {
    if size <= 0 {
        return std::ptr::null_mut();
    }
    let Ok(req_size) = usize::try_from(size) else {
        return std::ptr::null_mut();
    };
    let Some(total_size) = req_size.checked_add(1) else {
        return std::ptr::null_mut();
    };
    let header_size = std::mem::size_of::<usize>();
    let Some(alloc_size) = header_size.checked_add(total_size) else {
        return std::ptr::null_mut();
    };
    let layout =
        match std::alloc::Layout::from_size_align(alloc_size, std::mem::align_of::<usize>()) {
            Ok(l) => l,
            Err(err) => {
                eprintln!("[HR-Runtime] hr_malloc invalid layout (size={alloc_size}): {err}");
                return std::ptr::null_mut();
            }
        };
    let raw = unsafe { std::alloc::alloc_zeroed(layout) };
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    unsafe { *(raw as *mut usize) = alloc_size };
    let user_ptr = unsafe { raw.add(header_size) as *mut c_char };
    write_live_malloc_regions().insert(user_ptr as usize, req_size);
    user_ptr
}

/// Free a runtime-allocated buffer.
///
/// Validates `ptr` against `LIVE_MALLOC_REGIONS` so freeing an unknown/forged pointer or
/// double-freeing logs a warning and returns safely instead of invoking allocator UB.
///
/// # Safety
/// `ptr` may be null or any pointer; only live `hr_malloc` pointers are deallocated.
#[no_mangle]
pub unsafe extern "C" fn hr_free(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let addr = ptr as usize;
    let mut regions = write_live_malloc_regions();
    let Some(req_size) = regions.remove(&addr) else {
        drop(regions);
        eprintln!("[HR-Runtime] hr_free ignored unknown or already-freed pointer {ptr:p}");
        return;
    };
    let header_size = std::mem::size_of::<usize>();
    let expected_alloc_size = header_size + req_size + 1;
    let raw = unsafe { ptr.cast::<u8>().sub(header_size) };
    let stored_alloc_size = unsafe { *(raw as *const usize) };
    let alloc_size = if stored_alloc_size == expected_alloc_size {
        stored_alloc_size
    } else {
        expected_alloc_size
    };
    match std::alloc::Layout::from_size_align(alloc_size, std::mem::align_of::<usize>()) {
        Ok(layout) => {
            // Deallocate while still holding the write lock so no concurrent `with_live_malloc_slice`
            // reader can race with deallocation.
            unsafe { std::alloc::dealloc(raw, layout) };
        }
        Err(err) => {
            eprintln!("[HR-Runtime] hr_free invalid layout (size={alloc_size}): {err}");
        }
    }
}

#[cfg(test)]
mod malloc_safety_tests {
    use super::*;

    #[test]
    fn test_hr_malloc_overflow_and_roundtrip() {
        assert!(hr_malloc(0).is_null());
        assert!(hr_malloc(-1).is_null());
        assert!(hr_malloc(i64::MAX).is_null());
        let p = hr_malloc(32);
        assert!(!p.is_null());
        unsafe { hr_free(p) };
    }
}
