//! Log operations module — `extern "C"` wrappers for HR-Lang `log::*` functions.

use std::{
    os::raw::c_char,
    sync::atomic::{AtomicU8, Ordering},
};

use crate::from_c_str;

/// Log levels, ordered by severity.
const LEVEL_DEBUG: u8 = 0;
const LEVEL_INFO: u8 = 1;
const LEVEL_WARN: u8 = 2;
const LEVEL_ERROR: u8 = 3;

/// Global minimum log level (default: INFO).
static MIN_LEVEL: AtomicU8 = AtomicU8::new(LEVEL_INFO);

fn current_timestamp() -> String {
    let duration = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d,
        Err(err) => {
            eprintln!("[HR-Runtime] system clock precedes UNIX_EPOCH: {err}");
            std::time::Duration::ZERO
        }
    };
    let secs = duration.as_secs();
    let millis = duration.subsec_millis();
    format!("{secs}.{millis:03}")
}

fn emit_log(msg: &str, level: u8, label: &str, emoji: &str) {
    if level >= MIN_LEVEL.load(Ordering::Relaxed) {
        let timestamp = current_timestamp();
        eprintln!("[{timestamp}] {emoji} {label}: {msg}");
    }
}

/// `log::debug(msg)` — emit a DEBUG-level log message to stderr.
///
/// # Safety
/// `msg` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_log_debug(msg: *const c_char) {
    let m = unsafe { from_c_str(msg) };
    emit_log(m, LEVEL_DEBUG, "DEBUG", "🐛");
}

/// `log::info(msg)` — emit an INFO-level log message to stderr.
///
/// # Safety
/// `msg` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_log_info(msg: *const c_char) {
    let m = unsafe { from_c_str(msg) };
    emit_log(m, LEVEL_INFO, "INFO", "ℹ️");
}

/// `log::warn(msg)` — emit a WARN-level log message to stderr.
///
/// # Safety
/// `msg` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_log_warn(msg: *const c_char) {
    let m = unsafe { from_c_str(msg) };
    emit_log(m, LEVEL_WARN, "WARN", "⚠️");
}

/// `log::error(msg)` — emit an ERROR-level log message to stderr.
///
/// # Safety
/// `msg` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_log_error(msg: *const c_char) {
    let m = unsafe { from_c_str(msg) };
    emit_log(m, LEVEL_ERROR, "ERROR", "🚨");
}

/// `log::set_level(level_str)` — set the minimum log level.
/// Valid values: `"debug"`, `"info"`, `"warn"`, `"error"`.
///
/// # Safety
/// `level` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_log_set_level(level: *const c_char) {
    let level_str = unsafe { from_c_str(level) };
    let level_val = match level_str.to_lowercase().as_str() {
        "debug" => LEVEL_DEBUG,
        "info" => LEVEL_INFO,
        "warn" => LEVEL_WARN,
        "error" => LEVEL_ERROR,
        _ => return, // Unknown level — silently ignore
    };
    MIN_LEVEL.store(level_val, Ordering::Relaxed);
}
