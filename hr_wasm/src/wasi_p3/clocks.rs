//! `wasi:clocks@0.3.0` — Monotonic and system clocks.
//!
//! All functions are synchronous. The `wait-until` and `wait-for` functions
//! are declared as `async func` in the WIT spec, but we implement them as
//! blocking busy-waits since HR-OS doesn't have a timer interrupt-based
//! sleep mechanism for wasm guests yet.

use super::Duration;
use crate::platform;

// `wasi:clocks/types@0.3.0`
// Duration is just u64 nanoseconds (re-exported from mod.rs).

/// A monotonic clock mark (nanoseconds since boot).
pub type Mark = u64;

/// `wasi:clocks/monotonic-clock@0.3.0`
pub mod monotonic {
    use super::*;

    /// `now() -> mark`
    pub fn now() -> Mark {
        platform::clock_monotonic_ns()
    }

    /// `get-resolution() -> duration`
    /// Returns the clock resolution in nanoseconds.
    /// TSC-based: ~1ns on modern CPUs, but we report 1000ns conservatively.
    pub fn get_resolution() -> Duration {
        1000 // 1 microsecond resolution
    }

    /// `wait-until(when: mark)` — async in P3, blocking here.
    /// Busy-waits until the monotonic clock reaches `when`.
    pub fn wait_until(when: Mark) {
        while now() < when {
            // Yield hint to CPU
            #[cfg(target_arch = "x86_64")]
            unsafe {
                core::arch::asm!("pause", options(nomem, nostack));
            }
            #[cfg(target_arch = "aarch64")]
            unsafe {
                core::arch::asm!("yield", options(nomem, nostack));
            }
        }
    }
}

/// `wasi:clocks/system-clock@0.3.0`
pub mod system {
    use super::*;

    /// System clock instant: seconds + nanoseconds since Unix epoch.
    #[derive(Debug, Clone, Copy)]
    pub struct Instant {
        pub seconds: i64,
        pub nanoseconds: u32,
    }

    /// `now() -> instant`
    /// Since HR-OS has no RTC, we report monotonic time as a proxy.
    pub fn now() -> Instant {
        let ns = platform::clock_monotonic_ns();
        Instant {
            seconds: (ns / 1_000_000_000) as i64,
            nanoseconds: (ns % 1_000_000_000) as u32,
        }
    }

    /// `get-resolution() -> duration`
    pub fn get_resolution() -> Duration {
        1000 // 1 microsecond
    }
}

/// `wasi:clocks/timezone@0.3.0` — @unstable
///
/// Timezone support for WASI clocks. HR-OS has no timezone database
/// and operates exclusively in UTC.
pub mod timezone {
    use alloc::string::String;

    use super::*;

    /// `iana-id() -> option<string>`
    /// Returns None — HR-OS has no timezone database.
    pub fn iana_id() -> Option<String> {
        None
    }

    /// `utc-offset(when: instant) -> option<s64>`
    /// Returns None — HR-OS operates in UTC with no offset information.
    pub fn utc_offset(_when: system::Instant) -> Option<i64> {
        None
    }

    /// `to-debug-string() -> string`
    /// Returns a human-readable debug string for the current timezone.
    pub fn to_debug_string() -> String {
        String::from("UTC")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monotonic_resolution_is_microsecond() {
        let res = monotonic::get_resolution();
        assert_eq!(res, 1000);
    }

    #[test]
    fn test_system_resolution_is_microsecond() {
        let res = system::get_resolution();
        assert_eq!(res, 1000);
    }

    #[test]
    fn test_monotonic_now_returns_nonzero() {
        let now_ns = monotonic::now();
        // Test stub returns 1_000_000, so verify non-zero
        assert!(now_ns > 0);
    }

    #[test]
    fn test_system_now_has_valid_nanoseconds() {
        let instant = system::now();
        // Nanoseconds field must be < 1 billion
        assert!(instant.nanoseconds < 1_000_000_000);
    }

    #[test]
    fn test_system_now_seconds_non_negative() {
        let instant = system::now();
        assert!(instant.seconds >= 0);
    }

    #[test]
    fn test_timezone_iana_id_returns_none() {
        assert!(timezone::iana_id().is_none());
    }

    #[test]
    fn test_timezone_utc_offset_returns_none() {
        let instant = system::now();
        assert!(timezone::utc_offset(instant).is_none());
    }

    #[test]
    fn test_timezone_debug_string_is_utc() {
        assert_eq!(timezone::to_debug_string(), "UTC");
    }

    #[test]
    fn test_system_instant_debug_format() {
        let instant = system::Instant {
            seconds: 100,
            nanoseconds: 500,
        };
        let debug_str = alloc::format!("{:?}", instant);
        assert!(debug_str.contains("100"));
        assert!(debug_str.contains("500"));
    }

    // ── Resolution values for different clock types ─────────────────────

    #[test]
    fn test_monotonic_and_system_resolution_match() {
        // Both clocks report the same conservative 1µs resolution.
        let mono_res = monotonic::get_resolution();
        let sys_res = system::get_resolution();
        assert_eq!(mono_res, sys_res);
    }

    #[test]
    fn test_resolution_is_sub_millisecond() {
        // Resolution (1000ns = 1µs) should be less than 1ms (1_000_000ns).
        let res = monotonic::get_resolution();
        assert!(res < 1_000_000, "resolution should be sub-millisecond");
    }

    #[test]
    fn test_resolution_is_positive() {
        assert!(monotonic::get_resolution() > 0);
        assert!(system::get_resolution() > 0);
    }

    // ── Duration arithmetic ─────────────────────────────────────────────

    #[test]
    fn test_duration_addition() {
        let one_sec: Duration = 1_000_000_000;
        let half_sec: Duration = 500_000_000;
        let total = one_sec + half_sec;
        assert_eq!(total, 1_500_000_000);
    }

    #[test]
    fn test_duration_subtraction() {
        let two_sec: Duration = 2_000_000_000;
        let one_sec: Duration = 1_000_000_000;
        let diff = two_sec - one_sec;
        assert_eq!(diff, 1_000_000_000);
    }

    #[test]
    fn test_duration_multiplication() {
        let one_ms: Duration = 1_000_000;
        let hundred_ms = one_ms * 100;
        assert_eq!(hundred_ms, 100_000_000);
    }

    #[test]
    fn test_duration_zero() {
        let zero: Duration = 0;
        assert_eq!(zero + 42, 42);
        assert_eq!(zero * 1000, 0);
    }

    #[test]
    fn test_duration_nanosecond_to_second_conversion() {
        let one_second_ns: Duration = 1_000_000_000;
        let seconds = one_second_ns / 1_000_000_000;
        assert_eq!(seconds, 1);
    }

    #[test]
    fn test_duration_max_value() {
        let max: Duration = u64::MAX;
        // Should not panic or overflow on creation
        assert_eq!(max, u64::MAX);
    }

    // ── System Instant construction ─────────────────────────────────────

    #[test]
    fn test_system_instant_zero_values() {
        let instant = system::Instant {
            seconds: 0,
            nanoseconds: 0,
        };
        assert_eq!(instant.seconds, 0);
        assert_eq!(instant.nanoseconds, 0);
    }

    #[test]
    fn test_system_instant_max_nanoseconds() {
        let instant = system::Instant {
            seconds: 1,
            nanoseconds: 999_999_999,
        };
        assert_eq!(instant.nanoseconds, 999_999_999);
        assert!(instant.nanoseconds < 1_000_000_000);
    }

    #[test]
    fn test_system_instant_clone() {
        let instant = system::Instant {
            seconds: 42,
            nanoseconds: 123,
        };
        let cloned = instant;
        assert_eq!(cloned.seconds, 42);
        assert_eq!(cloned.nanoseconds, 123);
    }

    #[test]
    fn test_monotonic_mark_is_nanoseconds() {
        let mark: super::Mark = 5_000_000_000; // 5 seconds
        let seconds = mark / 1_000_000_000;
        assert_eq!(seconds, 5);
    }
}
