//! Shared helpers for stdlib modules — argument extraction and error creation.

use crate::{
    error::{ErrorKind, HrError, HrResult},
    interpreter::value::Value,
    span::Span,
};

/// Extracts the argument at `idx`, returning a stdlib error on missing.
pub fn require_arg(args: &[Value], idx: usize, span: Span) -> HrResult<&Value> {
    args.get(idx).ok_or_else(|| {
        vec![stdlib_err(
            format!("💥 Missing argument at position {idx}. 🎯"),
            span,
        )]
    })
}

/// Extracts a string argument at `idx`.
pub fn require_str(args: &[Value], idx: usize, span: Span) -> HrResult<String> {
    match args.get(idx) {
        Some(Value::Str(s)) => Ok(s.clone()),
        _ => Err(vec![stdlib_err(
            format!("💥 Expected $_$ at position {idx}. 🧵"),
            span,
        )]),
    }
}

/// Extracts an integer argument at `idx`.
pub fn require_int(args: &[Value], idx: usize, span: Span) -> HrResult<i64> {
    match args.get(idx) {
        Some(Value::Int(n)) => Ok(*n),
        _ => Err(vec![stdlib_err(
            format!("💥 Expected d-_-b at position {idx}. 🔢"),
            span,
        )]),
    }
}

/// Extracts a native handle argument at `idx`.
pub fn require_handle(args: &[Value], idx: usize, span: Span) -> HrResult<i64> {
    match args.get(idx) {
        Some(Value::NativeHandle(id)) => Ok(*id),
        _ => Err(vec![stdlib_err(
            format!("💥 Expected native_handle at position {idx}. 🔌"),
            span,
        )]),
    }
}

/// Extracts an int-or-float argument at `idx`.
pub fn require_int_or_float(args: &[Value], idx: usize, span: Span) -> HrResult<Value> {
    let v = require_arg(args, idx, span)?;
    match v {
        Value::Int(_) | Value::Float(_) => Ok(v.clone()),
        _ => Err(vec![stdlib_err(
            format!("💥 Expected number at position {idx}. 🧮"),
            span,
        )]),
    }
}

/// Creates a stdlib runtime error.
pub fn stdlib_err(msg: impl Into<String>, span: Span) -> HrError {
    HrError::new(ErrorKind::Runtime, msg, Some(span))
}
