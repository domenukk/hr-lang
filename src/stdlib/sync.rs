//! `sync::` stdlib module — cross-process synchronization primitives.
//!
//! Provides file locking, atomic file I/O, and in-process mutexes
//! for HR-Lang programs running in the interpreter.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Condvar, Mutex, OnceLock,
    },
};

type BlockingMutex = Arc<(Mutex<bool>, Condvar)>;

static NEXT_MUTEX_ID: AtomicI64 = AtomicI64::new(1);
static MUTEX_TABLE: OnceLock<Mutex<HashMap<i64, BlockingMutex>>> = OnceLock::new();

fn mutex_table() -> &'static Mutex<HashMap<i64, BlockingMutex>> {
    MUTEX_TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lookup_mutex(args: &[Value], span: Span) -> HrResult<BlockingMutex> {
    match args.first() {
        Some(Value::Int(id)) => mutex_table()
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or_else(|| {
                vec![sync_err(
                    format!(
                        "💥 sync: invalid mutex handle {id}. Use sync's mutex_new // first! 🔐"
                    ),
                    span,
                )]
            }),
        _ => Err(vec![sync_err(
            "💥 sync mutex operation expects a mutex handle (d-_-b) from sync's mutex_new // 🔐",
            span,
        )]),
    }
}

use crate::{
    error::{ErrorKind, HrError},
    interpreter::value::Value,
    span::Span,
};

type HrResult<T> = Result<T, Vec<HrError>>;

fn sync_err(msg: impl Into<String>, span: Span) -> HrError {
    HrError::new(ErrorKind::Runtime, msg, Some(span))
}

fn require_str(args: &[Value], idx: usize, span: Span) -> HrResult<String> {
    match args.get(idx) {
        Some(Value::Str(s)) => Ok(s.clone()),
        Some(other) => Err(vec![sync_err(
            format!(
                "💥 sync expected $_$ at position {idx}, got {}. 🔒",
                other.type_name()
            ),
            span,
        )]),
        None => Err(vec![sync_err(
            format!("💥 sync missing argument at position {idx}. 🔒"),
            span,
        )]),
    }
}

fn require_int(args: &[Value], idx: usize, span: Span) -> HrResult<i64> {
    match args.get(idx) {
        Some(Value::Int(n)) => Ok(*n),
        Some(other) => Err(vec![sync_err(
            format!(
                "💥 sync expected d-_-b at position {idx}, got {}. 🔒",
                other.type_name()
            ),
            span,
        )]),
        None => Err(vec![sync_err(
            format!("💥 sync missing argument at position {idx}. 🔒"),
            span,
        )]),
    }
}

/// Dispatch for `sync::*` functions.
pub(crate) fn call_sync(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "flock" => {
            let path = require_str(args, 0, span)?;
            // Open/create the lock file and acquire an exclusive lock
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .map_err(|e| vec![sync_err(format!("💥 sync::flock open error: {e}. 🔒"), span)])?;

            #[cfg(unix)]
            {
                use std::os::unix::io::AsRawFd;
                let fd = file.as_raw_fd();
                let ret = unsafe { libc::flock(fd, libc::LOCK_EX) };
                if ret != 0 {
                    return Err(vec![sync_err(
                        format!("💥 sync::flock error: {}. 🔒", std::io::Error::last_os_error()),
                        span,
                    )]);
                }
                // Store the File so it doesn't get dropped (which would release the lock)
                let handle = crate::stdlib::handles::register(
                    crate::stdlib::handles::NativeObject::FlockHandle(file),
                );
                Ok(Value::Int(handle))
            }

            #[cfg(not(unix))]
            {
                drop(file);
                Err(vec![sync_err("💥 sync::flock not supported on this platform. 🔒", span)])
            }
        }

        "flock_try" => {
            let path = require_str(args, 0, span)?;
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .map_err(|e| vec![sync_err(format!("💥 sync::flock_try open error: {e}. 🔒"), span)])?;

            #[cfg(unix)]
            {
                use std::os::unix::io::AsRawFd;
                let fd = file.as_raw_fd();
                let ret = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
                if ret != 0 {
                    let err = std::io::Error::last_os_error();
                    if err.kind() == std::io::ErrorKind::WouldBlock {
                        // Lock held by another process — return None
                        return Ok(Value::Option(None));
                    }
                    return Err(vec![sync_err(
                        format!("💥 sync::flock_try error: {err}. 🔒"),
                        span,
                    )]);
                }
                let handle = crate::stdlib::handles::register(
                    crate::stdlib::handles::NativeObject::FlockHandle(file),
                );
                Ok(Value::Option(Some(Box::new(Value::Int(handle)))))
            }

            #[cfg(not(unix))]
            {
                drop(file);
                Err(vec![sync_err("💥 sync::flock_try not supported on this platform. 🔒", span)])
            }
        }

        "funlock" => {
            let handle = require_int(args, 0, span)?;
            let released = crate::stdlib::handles::release_flock(handle);
            if released {
                Ok(Value::Void)
            } else {
                Err(vec![sync_err(
                    "💥 sync::funlock: invalid lock handle. This lock doesn't exist! 🔓",
                    span,
                )])
            }
        }

        "atomic_write" => {
            let path = require_str(args, 0, span)?;
            let content = require_str(args, 1, span)?;
            hr_runtime::sync_ops::atomic_write_bytes(&path, content.as_bytes()).map_err(|e| {
                vec![sync_err(format!("💥 sync::atomic_write failed: {e}. 💾"), span)]
            })?;
            Ok(Value::Void)
        }

        "atomic_read" => {
            let path = require_str(args, 0, span)?;
            let content = std::fs::read_to_string(&path).map_err(|e| {
                vec![sync_err(format!("💥 sync::atomic_read failed: {e}. 📖"), span)]
            })?;
            Ok(Value::Str(content))
        }

        "mutex_new" => {
            let id = NEXT_MUTEX_ID.fetch_add(1, Ordering::Relaxed);
            let pair = Arc::new((Mutex::new(false), Condvar::new()));
            mutex_table().lock().unwrap().insert(id, pair);
            Ok(Value::Int(id))
        }

        "mutex_lock" => {
            let mtx = lookup_mutex(args, span)?;
            let (lock, cvar) = &*mtx;
            let mut guard = lock.lock().unwrap();
            while *guard {
                guard = cvar.wait(guard).unwrap();
            }
            *guard = true;
            Ok(Value::Void)
        }

        "mutex_try_lock" => {
            let mtx = lookup_mutex(args, span)?;
            let (lock, _) = &*mtx;
            let mut guard = lock.lock().unwrap();
            if *guard {
                Ok(Value::Bool(false))
            } else {
                *guard = true;
                Ok(Value::Bool(true))
            }
        }

        "mutex_unlock" => {
            let mtx = lookup_mutex(args, span)?;
            let (lock, cvar) = &*mtx;
            let mut guard = lock.lock().unwrap();
            *guard = false;
            cvar.notify_one();
            Ok(Value::Void)
        }

        "mutex_is_locked" => {
            let mtx = lookup_mutex(args, span)?;
            let (lock, _) = &*mtx;
            let guard = lock.lock().unwrap();
            Ok(Value::Bool(*guard))
        }

        _ => Err(vec![sync_err(
            format!("💥 Unknown sync function '{func}'. Have you tried turning the lock off and on again? 🔒"),
            span,
        )]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_span() -> Span {
        Span::new(0, 0, 0, 0)
    }

    #[test]
    fn test_mutex_lifecycle() {
        let new_result = call_sync("mutex_new", &[], test_span());
        assert!(new_result.is_ok());
        let mutex = new_result.unwrap();

        // Check it's unlocked
        let is_locked =
            call_sync("mutex_is_locked", std::slice::from_ref(&mutex), test_span()).unwrap();
        assert!(is_locked.is_equal(&Value::Bool(false)));

        // Lock it
        let lock_result = call_sync("mutex_lock", std::slice::from_ref(&mutex), test_span());
        assert!(lock_result.is_ok());

        // Check it's locked
        let is_locked =
            call_sync("mutex_is_locked", std::slice::from_ref(&mutex), test_span()).unwrap();
        assert!(is_locked.is_equal(&Value::Bool(true)));

        // Unlock it
        let unlock_result = call_sync("mutex_unlock", std::slice::from_ref(&mutex), test_span());
        assert!(unlock_result.is_ok());

        // Check it's unlocked again
        let is_locked = call_sync("mutex_is_locked", &[mutex], test_span()).unwrap();
        assert!(is_locked.is_equal(&Value::Bool(false)));
    }

    #[test]
    fn test_atomic_write_and_read() {
        let path = "/tmp/hr_sync_stdlib_test.txt".to_string();
        let content = "test content from sync stdlib".to_string();

        let write_result = call_sync(
            "atomic_write",
            &[Value::Str(path.clone()), Value::Str(content.clone())],
            test_span(),
        );
        assert!(write_result.is_ok());

        let read_result = call_sync("atomic_read", &[Value::Str(path.clone())], test_span());
        assert!(read_result.is_ok());
        assert!(read_result.unwrap().is_equal(&Value::Str(content)));

        std::fs::remove_file(&path).expect("cleanup atomic_write test file");
    }

    #[test]
    fn test_unknown_sync_function() {
        let result = call_sync("nonexistent", &[], test_span());
        assert!(result.is_err());
    }
}
