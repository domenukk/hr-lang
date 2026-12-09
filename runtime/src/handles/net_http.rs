//! TCP socket, HTTP request, and `AcceptPair`/`EntryPair` handle helpers.

use std::{
    ffi::CString,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::raw::c_char,
    sync::Mutex,
};

use super::{get, register, with_object_or, NativeObject};

/// Maximum bytes allocated in a single `read_stream` / `read_stream_bytes` call (16 MiB).
const MAX_TCP_RECV_BYTES: usize = 16 * 1024 * 1024;
/// Stack-buffer threshold for small TCP reads (4 KiB).
const SMALL_TCP_RECV_BYTES: usize = 4096;

/// Bind a `TcpListener` to `addr`, register it, return the handle ID.
pub fn bind_listener(addr: &str) -> std::io::Result<i64> {
    let listener = TcpListener::bind(addr)?;
    Ok(register(NativeObject::TcpListener(listener)))
}

/// Connect to a remote address, register the resulting stream, return `stream_handle`.
pub fn connect_to(addr: &str) -> Result<i64, String> {
    let stream = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    Ok(register(NativeObject::TcpStream(Mutex::new(stream))))
}

/// Accept one connection on `listener_id`, register the resulting stream,
/// return `(stream_handle, peer_addr_string)`.
pub fn accept_on(listener_id: i64) -> Result<(i64, String), String> {
    let obj = get(listener_id).ok_or("invalid listener handle")?;
    match obj.as_ref() {
        NativeObject::TcpListener(l) => {
            let (stream, addr) = l.accept().map_err(|e| e.to_string())?;
            let stream_id = register(NativeObject::TcpStream(Mutex::new(stream)));
            Ok((stream_id, addr.to_string()))
        }
        _ => Err("handle is not a TcpListener".into()),
    }
}

/// Read up to `n` raw bytes from a stream handle (capped at `MAX_TCP_RECV_BYTES`).
pub fn read_stream_bytes(handle_id: i64, n: usize) -> Result<Vec<u8>, String> {
    let capped = n.min(MAX_TCP_RECV_BYTES);
    let obj = get(handle_id).ok_or("invalid stream handle")?;
    match obj.as_ref() {
        NativeObject::TcpStream(mtx) => {
            let mut stream = mtx.lock().map_err(|e| e.to_string())?;
            if capped <= SMALL_TCP_RECV_BYTES {
                let mut buf = [0u8; SMALL_TCP_RECV_BYTES];
                let bytes_read = stream.read(&mut buf[..capped]).map_err(|e| e.to_string())?;
                Ok(buf[..bytes_read].to_vec())
            } else {
                let mut buf = vec![0u8; capped];
                let bytes_read = stream.read(&mut buf).map_err(|e| e.to_string())?;
                buf.truncate(bytes_read);
                Ok(buf)
            }
        }
        _ => Err("handle is not a TcpStream".into()),
    }
}

/// Read up to `n` bytes from a stream handle, returning a UTF-8 string.
pub fn read_stream(handle_id: i64, n: usize) -> Result<String, String> {
    let bytes = read_stream_bytes(handle_id, n)?;
    match String::from_utf8(bytes) {
        Ok(s) => Ok(s),
        Err(err) => Ok(String::from_utf8_lossy(err.as_bytes()).into_owned()),
    }
}

/// Read all available data (up to 4 KiB) from a stream handle.
pub fn read_stream_all(handle_id: i64) -> Result<String, String> {
    read_stream(handle_id, SMALL_TCP_RECV_BYTES)
}

/// Write raw `data` bytes to a stream handle.
pub fn write_stream_bytes(handle_id: i64, data: &[u8]) -> Result<(), String> {
    let obj = get(handle_id).ok_or("invalid stream handle")?;
    match obj.as_ref() {
        NativeObject::TcpStream(mtx) => {
            let mut stream = mtx.lock().map_err(|e| e.to_string())?;
            stream.write_all(data).map_err(|e| e.to_string())?;
            stream.flush().map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Err("handle is not a TcpStream".into()),
    }
}

/// Write `data` to a stream handle.
pub fn write_stream(handle_id: i64, data: &str) -> Result<(), String> {
    write_stream_bytes(handle_id, data.as_bytes())
}

/// Get a field from an `HttpRequest` handle as a freshly owned `CString::into_raw()` duplicated
/// before releasing the shard lock.
pub fn http_req_field(handle: i64, field: &str) -> *mut c_char {
    with_object_or(handle, std::ptr::null_mut(), |obj| match obj {
        NativeObject::HttpRequest(req) => match field {
            "method" => req.method.clone().into_raw(),
            "path" => req.path.clone().into_raw(),
            "version" => req.version.clone().into_raw(),
            "body" => req.body.clone().into_raw(),
            _ => std::ptr::null_mut(),
        },
        _ => std::ptr::null_mut(),
    })
}

/// Get a header value from an `HttpRequest` handle as a freshly owned `CString::into_raw()`
/// duplicated while holding `headers_cache.lock()`.
pub fn http_req_header(handle: i64, key: &str) -> *mut c_char {
    let obj = match get(handle) {
        Some(o) => o,
        None => return std::ptr::null_mut(),
    };

    match obj.as_ref() {
        NativeObject::HttpRequest(req) => {
            let key_lower = key.to_lowercase();

            if let Some(cs) = crate::lock_recover(&req.headers_cache).get(&key_lower) {
                return cs.clone().into_raw();
            }

            let mut found_val = None;
            for line in req.raw_headers.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case(&key_lower) {
                        found_val = Some(v.trim().to_string());
                        break;
                    }
                }
            }

            if let Some(val) = found_val {
                match CString::new(val) {
                    Ok(cs) => {
                        let mut cache = crate::lock_recover(&req.headers_cache);
                        let entry = cache.entry(key_lower).or_insert(cs);
                        return entry.clone().into_raw();
                    }
                    Err(err) => {
                        eprintln!(
                            "[HR-Runtime] http_req_header skipped value with interior NUL at {}",
                            err.nul_position()
                        );
                    }
                }
            }

            std::ptr::null_mut()
        }
        _ => std::ptr::null_mut(),
    }
}

/// Register an accept pair `(stream_handle, addr)` and return a handle.
pub fn register_accept_pair(stream_handle: i64, addr: &str) -> i64 {
    let addr_cs = crate::cstring_from_str(addr);
    register(NativeObject::AcceptPair {
        stream_handle,
        addr: addr_cs,
    })
}

/// Get a field from an `AcceptPair` or `EntryPair` by integer index.
/// For `AcceptPair`: index 0 = `stream_handle`, index 1 = owned duplicated `addr` `CString`.
/// For `EntryPair`: index 0 = key word/borrowed `CString`, index 1 = value word/borrowed `CString`.
pub fn accept_pair_get(handle: i64, index: i64) -> i64 {
    with_object_or(handle, 0, |obj| match obj {
        NativeObject::AcceptPair {
            stream_handle,
            addr,
        } => match index {
            0 => *stream_handle,
            1 => addr.clone().into_raw() as usize as i64,
            _ => 0,
        },
        NativeObject::EntryPair { key, val } => match index {
            0 => key.as_i64(),
            1 => val.as_i64(),
            _ => 0,
        },
        _ => 0,
    })
}
