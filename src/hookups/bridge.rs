//! Bridge utilities for hookup crate bindings.
//!
//! Provides:
//! - A type-erased handle store for crate-managed objects (regex, HTTP clients, etc.)
//! - Value extraction helpers that produce HR-Lang-flavored error messages.

use std::{
    any::Any,
    collections::HashMap,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex, OnceLock,
    },
};

use crate::{
    error::{ErrorKind, HrError, HrResult},
    interpreter::value::Value,
    span::Span,
};

// ── Type-erased handle store ────────────────────────────────────
//
// VibeCheck crate bindings can store arbitrary Rust objects here.
// Handle IDs start at 1_000_000 to avoid collisions with the stdlib
// handle registry (which starts at 1).

/// Monotonically increasing handle counter, offset from stdlib handles.
static NEXT_ID: AtomicI64 = AtomicI64::new(1_000_000);

/// The global handle store.
static STORE: OnceLock<Mutex<HashMap<i64, Arc<dyn Any + Send + Sync>>>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<i64, Arc<dyn Any + Send + Sync>>> {
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Stores an object and returns its unique handle ID.
pub fn store_object<T: Any + Send + Sync + 'static>(obj: T) -> i64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    store()
        .lock()
        .unwrap_or_else(|e| {
            eprintln!("💥 VibeCheck handle store mutex poisoned during store: {e}");
            e.into_inner()
        })
        .insert(id, Arc::new(obj));
    id
}

/// Retrieves a handle, downcasting to the expected type.
/// Returns `None` if the handle doesn't exist or the type doesn't match.
pub fn get_object<T: Any + Send + Sync + 'static>(id: i64) -> Option<Arc<T>> {
    let guard = store().lock().unwrap_or_else(|e| {
        eprintln!("💥 VibeCheck handle store mutex poisoned during get: {e}");
        e.into_inner()
    });
    let any_arc = guard.get(&id)?.clone();
    if !(*any_arc).is::<T>() {
        return None;
    }
    match any_arc.downcast::<T>() {
        Ok(typed) => Some(typed),
        Err(_mismatch) => unreachable!("checked Any::is::<T>() before downcast"),
    }
}

/// Removes a handle from the store. Returns true if it existed.
pub fn remove_object(id: i64) -> bool {
    store()
        .lock()
        .unwrap_or_else(|e| {
            eprintln!("💥 VibeCheck handle store mutex poisoned during remove: {e}");
            e.into_inner()
        })
        .remove(&id)
        .is_some()
}

// ── Value extraction helpers ────────────────────────────────────

/// Extracts a `String` from args at the given index.
pub fn require_str(args: &[Value], idx: usize, span: Span) -> HrResult<String> {
    match args.get(idx) {
        Some(Value::Str(s)) => Ok(s.clone()),
        _ => Err(vec![hookup_err(
            format!("💥 Expected $_$ at position {idx}. VibeCheck needs text! 🧵"),
            span,
        )]),
    }
}

/// Extracts an `i64` from args at the given index.
pub fn require_int(args: &[Value], idx: usize, span: Span) -> HrResult<i64> {
    match args.get(idx) {
        Some(Value::Int(n)) => Ok(*n),
        _ => Err(vec![hookup_err(
            format!("💥 Expected d-_-b at position {idx}. VibeCheck needs a number! 🔢"),
            span,
        )]),
    }
}

/// Extracts a `NativeHandle` ID from args at the given index.
pub fn require_handle(args: &[Value], idx: usize, span: Span) -> HrResult<i64> {
    match args.get(idx) {
        Some(Value::NativeHandle(id)) => Ok(*id),
        _ => Err(vec![hookup_err(
            format!("💥 Expected native handle at position {idx}. 🔌"),
            span,
        )]),
    }
}

/// Extracts a `bool` from args at the given index.
pub fn require_bool(args: &[Value], idx: usize, span: Span) -> HrResult<bool> {
    match args.get(idx) {
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(vec![hookup_err(
            format!("💥 Expected vibes at position {idx}. 🎭"),
            span,
        )]),
    }
}

/// Extracts a `String` from either a `Str` or converts to string.
pub fn coerce_to_string(val: &Value) -> String {
    format!("{val}")
}

/// Creates a runtime error for hookup functions.
pub fn hookup_err(msg: impl Into<String>, span: Span) -> HrError {
    HrError::new(ErrorKind::Runtime, msg, Some(span))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_and_retrieve() {
        let id = store_object(42_i32);
        assert!(id >= 1_000_000);
        let retrieved = get_object::<i32>(id);
        assert_eq!(*retrieved.unwrap(), 42);
    }

    #[test]
    fn test_type_mismatch_returns_none() {
        let id = store_object(String::from("hello"));
        let wrong_type = get_object::<i32>(id);
        assert!(wrong_type.is_none());
        // Cleanup
        remove_object(id);
    }

    #[test]
    fn test_remove_handle() {
        let id = store_object(99_u64);
        assert!(remove_object(id));
        assert!(!remove_object(id)); // Already removed
        assert!(get_object::<u64>(id).is_none());
    }
}
