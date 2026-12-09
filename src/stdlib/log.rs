//! The `log` stdlib module – timestamped logging to stderr.

use std::sync::atomic::{AtomicU8, Ordering};

use super::helpers::stdlib_err as log_err;
use crate::{error::HrResult, interpreter::value::Value, span::Span};

/// Log levels, ordered by severity.
const LEVEL_DEBUG: u8 = 0;
const LEVEL_INFO: u8 = 1;
const LEVEL_WARN: u8 = 2;
const LEVEL_ERROR: u8 = 3;

/// Global minimum log level (default: INFO).
static MIN_LEVEL: AtomicU8 = AtomicU8::new(LEVEL_INFO);

pub fn call_log(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "debug" => emit_log(args, span, LEVEL_DEBUG, "DEBUG", "🐛"),
        "info" => emit_log(args, span, LEVEL_INFO, "INFO", "ℹ️"),
        "warn" => emit_log(args, span, LEVEL_WARN, "WARN", "⚠️"),
        "error" => emit_log(args, span, LEVEL_ERROR, "ERROR", "🚨"),
        "set_level" => log_set_level(args, span),
        _ => Err(vec![log_err(
            format!("💥 Unknown log function '{func}'. Try debug/info/warn/error! 📋"),
            span,
        )]),
    }
}

fn emit_log(args: &[Value], span: Span, level: u8, label: &str, emoji: &str) -> HrResult<Value> {
    if level < MIN_LEVEL.load(Ordering::Relaxed) {
        return Ok(Value::Void);
    }
    let msg = require_str(args, 0, span)?;
    let timestamp = current_timestamp();
    eprintln!("[{timestamp}] {emoji} {label}: {msg}");
    Ok(Value::Void)
}

/// `log::set_level(level_string)` – set the minimum log level.
/// Valid values: `"debug"`, `"info"`, `"warn"`, `"error"`.
fn log_set_level(args: &[Value], span: Span) -> HrResult<Value> {
    let level_str = require_str(args, 0, span)?;
    let level = match level_str.to_lowercase().as_str() {
        "debug" => LEVEL_DEBUG,
        "info" => LEVEL_INFO,
        "warn" => LEVEL_WARN,
        "error" => LEVEL_ERROR,
        other => {
            return Err(vec![log_err(
                format!("💥 Unknown log level '{other}'. Use debug/info/warn/error. 📋"),
                span,
            )])
        }
    };
    MIN_LEVEL.store(level, Ordering::Relaxed);
    Ok(Value::Void)
}

// ── Helpers ─────────────────────────────────────────────────────

fn current_timestamp() -> String {
    let duration = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d,
        Err(err) => {
            eprintln!("warning: system clock precedes UNIX_EPOCH: {err}");
            std::time::Duration::ZERO
        }
    };
    let secs = duration.as_secs();
    let millis = duration.subsec_millis();
    format!("{secs}.{millis:03}")
}

/// Log-specific: auto-formats non-string values as a convenience.
fn require_str(args: &[Value], idx: usize, span: Span) -> HrResult<String> {
    match args.get(idx) {
        Some(Value::Str(s)) => Ok(s.clone()),
        // Convenience: auto-format non-string values.
        Some(v) => Ok(format!("{v}")),
        None => Err(vec![log_err(
            format!("💥 Missing argument at position {idx}. 📋"),
            span,
        )]),
    }
}
