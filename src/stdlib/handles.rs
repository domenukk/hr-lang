//! Thread-safe global registry for native OS objects (sockets, etc.).
//!
//! The HR-Lang interpreter uses `Rc<RefCell<>>` which is not `Send`/`Sync`.
//! We store heavyweight OS resources here, indexed by `i64` IDs that map
//! to `Value::NativeHandle`.

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex, OnceLock,
    },
};

/// Wrapper around the OS objects we manage.
pub enum NativeObject {
    TcpListener(TcpListener),
    /// `Mutex` allows concurrent read/write from different handles.
    TcpStream(Mutex<TcpStream>),
    /// A plain string stored in the handle registry.
    PlainString(String),
    /// An advisory file lock held via flock(2). Dropping releases the lock.
    FlockHandle(std::fs::File),
}

/// Monotonically increasing handle counter.
static NEXT_ID: AtomicI64 = AtomicI64::new(1);

/// The global registry itself, lazily initialised on first access.
static REGISTRY: OnceLock<Mutex<HashMap<i64, Arc<NativeObject>>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<i64, Arc<NativeObject>>> {
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Inserts `obj` into the registry and returns its unique handle ID.
pub fn register(obj: NativeObject) -> i64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    registry()
        .lock()
        .unwrap_or_else(|e| {
            eprintln!("💥 Handle registry mutex poisoned during register: {e}");
            e.into_inner()
        })
        .insert(id, Arc::new(obj));
    id
}

/// Retrieves a reference-counted handle without removing it.
pub fn get(id: i64) -> Option<Arc<NativeObject>> {
    registry()
        .lock()
        .unwrap_or_else(|e| {
            eprintln!("💥 Handle registry mutex poisoned during get: {e}");
            e.into_inner()
        })
        .get(&id)
        .cloned()
}

/// Removes and returns the object, effectively closing it.
pub fn remove(id: i64) -> Option<Arc<NativeObject>> {
    registry()
        .lock()
        .unwrap_or_else(|e| {
            eprintln!("💥 Handle registry mutex poisoned during remove: {e}");
            e.into_inner()
        })
        .remove(&id)
}

// ── Convenience helpers for net:: functions ──────────────────────

/// Bind a `TcpListener` to `addr`, register it, return the handle ID.
pub fn bind_listener(addr: &str) -> std::io::Result<i64> {
    let listener = TcpListener::bind(addr)?;
    Ok(register(NativeObject::TcpListener(listener)))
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

/// Maximum bytes allocated in a single `read_stream` call (16 MiB).
const MAX_TCP_RECV_BYTES: usize = 16 * 1024 * 1024;
/// Stack-buffer threshold for small TCP reads (4 KiB).
const SMALL_TCP_RECV_BYTES: usize = 4096;

/// Read up to `n` bytes from a stream handle (capped at `MAX_TCP_RECV_BYTES`), returning a UTF-8 string.
pub fn read_stream(handle_id: i64, n: usize) -> Result<String, String> {
    let capped = n.min(MAX_TCP_RECV_BYTES);
    let obj = get(handle_id).ok_or("invalid stream handle")?;
    match obj.as_ref() {
        NativeObject::TcpStream(mtx) => {
            let mut stream = mtx.lock().map_err(|e| e.to_string())?;
            if capped <= SMALL_TCP_RECV_BYTES {
                let mut buf = [0u8; SMALL_TCP_RECV_BYTES];
                let bytes_read = stream.read(&mut buf[..capped]).map_err(|e| e.to_string())?;
                Ok(String::from_utf8_lossy(&buf[..bytes_read]).into_owned())
            } else {
                let mut buf = vec![0u8; capped];
                let bytes_read = stream.read(&mut buf).map_err(|e| e.to_string())?;
                buf.truncate(bytes_read);
                Ok(String::from_utf8_lossy(&buf).into_owned())
            }
        }
        _ => Err("handle is not a TcpStream".into()),
    }
}

/// Read all available data (up to 64 KiB) from a stream handle.
pub fn read_stream_all(handle_id: i64) -> Result<String, String> {
    read_stream(handle_id, 65_536)
}

/// Write `data` to a stream handle.
pub fn write_stream(handle_id: i64, data: &str) -> Result<(), String> {
    let obj = get(handle_id).ok_or("invalid stream handle")?;
    match obj.as_ref() {
        NativeObject::TcpStream(mtx) => {
            let mut stream = mtx.lock().map_err(|e| e.to_string())?;
            stream
                .write_all(data.as_bytes())
                .map_err(|e| e.to_string())?;
            stream.flush().map_err(|e| e.to_string())?;
            Ok(())
        }
        _ => Err("handle is not a TcpStream".into()),
    }
}

/// Connect to `addr` as a TCP client, register the resulting stream,
/// return the handle ID.
pub fn connect_stream(addr: &str) -> std::io::Result<i64> {
    let stream = TcpStream::connect(addr)?;
    Ok(register(NativeObject::TcpStream(Mutex::new(stream))))
}

/// Register a plain string in the handle registry, returning the handle ID.
pub fn register_string(s: String) -> i64 {
    register(NativeObject::PlainString(s))
}

/// Get a plain string from the handle registry by handle ID.
pub fn get_string(id: i64) -> Option<String> {
    let obj = get(id)?;
    match obj.as_ref() {
        NativeObject::PlainString(s) => Some(s.clone()),
        _ => None,
    }
}

// ── File lock helpers ───────────────────────────────────────────

/// Release a file lock by removing it from the registry.
/// The Drop impl on File will close the fd, which releases the flock.
/// Returns true on success, false if handle not found or not a FlockHandle.
pub fn release_flock(handle: i64) -> bool {
    match remove(handle) {
        Some(obj) => {
            // On Unix, explicitly unlock before closing
            #[cfg(unix)]
            if let NativeObject::FlockHandle(ref file) = *obj {
                use std::os::unix::io::AsRawFd;
                unsafe {
                    libc::flock(file.as_raw_fd(), libc::LOCK_UN);
                }
            }
            // File is dropped here, closing the fd
            true
        }
        None => false,
    }
}

impl Drop for NativeObject {
    fn drop(&mut self) {
        if let NativeObject::TcpStream(mtx) = self {
            let stream = match mtx.get_mut() {
                Ok(stream) => stream,
                Err(poisoned) => poisoned.into_inner(),
            };
            if let Err(err) = stream.shutdown(std::net::Shutdown::Both) {
                if !matches!(
                    err.kind(),
                    std::io::ErrorKind::NotConnected | std::io::ErrorKind::BrokenPipe
                ) {
                    eprintln!("warning: TcpStream shutdown during drop failed: {err}");
                }
            }
        }
    }
}
