//! Time operations module — `extern "C"` wrappers for HR-Lang `time::*` functions.

/// `time::now()` → milliseconds since UNIX epoch.
#[no_mangle]
pub extern "C" fn hr_time_now() -> i64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(err) => {
            eprintln!("[HR-Runtime] hr_time_now clock error: {err}");
            0
        }
    }
}

/// `time::elapsed(start_ms)` → milliseconds elapsed since `start_ms`.
#[no_mangle]
pub extern "C" fn hr_time_elapsed(start_ms: i64) -> i64 {
    hr_time_now() - start_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_time_now_is_positive() {
        let now = hr_time_now();
        assert!(now > 0, "time::now should return a positive timestamp");
    }

    #[test]
    fn test_time_elapsed() {
        let start = hr_time_now();
        std::thread::sleep(std::time::Duration::from_millis(10));
        let elapsed = hr_time_elapsed(start);
        assert!(
            elapsed >= 5,
            "elapsed should be at least ~10ms, got {elapsed}"
        );
    }
}
