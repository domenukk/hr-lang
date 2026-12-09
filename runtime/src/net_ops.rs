//! Network operations module — `extern "C"` wrappers for HR-Lang `net::*` functions.

use std::os::raw::c_char;

use crate::{from_c_str, handles, to_c_string, HrResult};

/// `net::open_up(addr)` — bind a TcpListener and return its handle.
///
/// # Safety
/// `addr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_net_open_up(addr: *const c_char) -> HrResult {
    let addr_str = unsafe { from_c_str(addr) };
    match handles::bind_listener(addr_str) {
        Ok(handle_id) => HrResult::ok_int(handle_id),
        Err(e) => HrResult::err(&e.to_string()),
    }
}

/// `net::slide_into(addr)` — connect to a remote TCP address, return stream handle.
///
/// # Safety
/// `addr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_net_slide_into(addr: *const c_char) -> HrResult {
    let addr_str = unsafe { from_c_str(addr) };
    match handles::connect_to(addr_str) {
        Ok(handle_id) => HrResult::ok_int(handle_id),
        Err(e) => HrResult::err(&e),
    }
}

/// `net::let_in(listener_handle)` — accept a connection, return stream handle + addr.
///
/// Returns a success result where the payload is a handle to a tuple-like
/// pair stored in the handle registry: (stream_handle, addr_string).
/// The caller uses `@0` and `@1` to access the individual fields.
#[no_mangle]
pub extern "C" fn hr_net_let_in(listener_handle: i64) -> HrResult {
    match handles::accept_on(listener_handle) {
        Ok((stream_id, addr)) => {
            let pair_handle = handles::register_accept_pair(stream_id, &addr);
            HrResult::ok_int(pair_handle)
        }
        Err(e) => HrResult::err(&e),
    }
}

/// `net::binge(stream_handle)` — read all available data as string.
#[no_mangle]
pub extern "C" fn hr_net_binge(stream_handle: i64) -> HrResult {
    match handles::read_stream_all(stream_handle) {
        Ok(data) => HrResult::ok_str(to_c_string(&data)),
        Err(e) => HrResult::err(&e),
    }
}

/// `net::rant(stream_handle, data)` — write string to stream.
///
/// # Safety
/// `data` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_net_rant(stream_handle: i64, data: *const c_char) -> HrResult {
    let d = unsafe { from_c_str(data) };
    match handles::write_stream(stream_handle, d) {
        Ok(()) => HrResult::ok_int(0),
        Err(e) => HrResult::err(&e),
    }
}

/// `net::ghost(handle)` — close/drop a handle.
#[no_mangle]
pub extern "C" fn hr_net_ghost(handle: i64) {
    handles::remove(handle);
}

/// `net::read_bytes(stream_handle, max_len)` — read up to `max_len` bytes as string.
#[no_mangle]
pub extern "C" fn hr_net_read_bytes(stream_handle: i64, max_len: i64) -> HrResult {
    if max_len < 0 {
        return HrResult::err("net::read_bytes cannot read negative byte count");
    }
    let Ok(count) = usize::try_from(max_len) else {
        return HrResult::err("net::read_bytes byte count exceeds platform address space");
    };
    match handles::read_stream(stream_handle, count) {
        Ok(data) => HrResult::ok_str(to_c_string(&data)),
        Err(e) => HrResult::err(&e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_bytes_rejects_negative_len() {
        let res = hr_net_read_bytes(1, -1);
        assert_eq!(res.tag, 0);
        unsafe { crate::hr_str_free(res.payload as usize as *mut c_char) };
    }
}
