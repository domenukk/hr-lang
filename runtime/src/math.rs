//! Math module — `extern "C"` wrappers for HR-Lang `math::*` functions.
//!
//! Each function has `_int` and `_float` variants since C has no overloading.
//! The codegen picks the correct variant based on the argument type.

/// `math::abs` for integers (wrapping at `i64::MIN` instead of panicking).
#[no_mangle]
pub extern "C" fn hr_math_abs_int(x: i64) -> i64 {
    x.wrapping_abs()
}

/// `math::abs` for floats.
#[no_mangle]
pub extern "C" fn hr_math_abs_float(x: f64) -> f64 {
    x.abs()
}

/// `math::min` for integers.
#[no_mangle]
pub extern "C" fn hr_math_min_int(a: i64, b: i64) -> i64 {
    a.min(b)
}

/// `math::min` for floats.
#[no_mangle]
pub extern "C" fn hr_math_min_float(a: f64, b: f64) -> f64 {
    a.min(b)
}

/// `math::max` for integers.
#[no_mangle]
pub extern "C" fn hr_math_max_int(a: i64, b: i64) -> i64 {
    a.max(b)
}

/// `math::max` for floats.
#[no_mangle]
pub extern "C" fn hr_math_max_float(a: f64, b: f64) -> f64 {
    a.max(b)
}

/// `math::sqrt` for integers — returns float.
#[no_mangle]
pub extern "C" fn hr_math_sqrt_int(x: i64) -> f64 {
    (x as f64).sqrt()
}

/// `math::sqrt` for floats.
#[no_mangle]
pub extern "C" fn hr_math_sqrt_float(x: f64) -> f64 {
    x.sqrt()
}

/// `math::pow` for integers (negative exponent -> 0, wrapping on 64-bit overflow).
#[no_mangle]
pub extern "C" fn hr_math_pow_int(base: i64, exp: i64) -> i64 {
    if exp < 0 {
        return 0;
    }
    match u32::try_from(exp) {
        Ok(e32) => return base.wrapping_pow(e32),
        Err(err) => {
            debug_assert!(
                exp > i64::from(u32::MAX),
                "unexpected u32::try_from failure for non-negative exp {exp}: {err}"
            );
        }
    }
    let mut acc: i64 = 1;
    let mut b = base;
    let mut e = exp as u64;
    while e > 0 {
        if (e & 1) != 0 {
            acc = acc.wrapping_mul(b);
        }
        b = b.wrapping_mul(b);
        e >>= 1;
    }
    acc
}

/// `math::pow` for floats.
#[no_mangle]
pub extern "C" fn hr_math_pow_float(base: f64, exp: f64) -> f64 {
    base.powf(exp)
}

/// `math::floor` — always returns i64.
#[no_mangle]
pub extern "C" fn hr_math_floor(x: f64) -> i64 {
    x.floor() as i64
}

/// `math::ceil` — always returns i64.
#[no_mangle]
pub extern "C" fn hr_math_ceil(x: f64) -> i64 {
    x.ceil() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_abs_int() {
        assert_eq!(hr_math_abs_int(-42), 42);
        assert_eq!(hr_math_abs_int(42), 42);
        assert_eq!(hr_math_abs_int(0), 0);
        assert_eq!(hr_math_abs_int(i64::MIN), i64::MIN);
        assert_eq!(hr_math_abs_int(i64::MAX), i64::MAX);
    }

    #[test]
    fn test_h3_float_to_str_and_l2_str_ops_32bit_safe_bounds() {
        use std::ffi::{CStr, CString};

        let fmt_c = |val: f64| -> String {
            let p = crate::hr_float_to_str(val);
            assert!(!p.is_null());
            let s = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_string();
            unsafe { crate::hr_str_free(p) };
            s
        };
        let explicit = [
            0.0,
            -0.0,
            1.0,
            -1.0,
            0.1,
            0.2,
            0.3,
            0.1 + 0.2,
            -0.3,
            f64::NAN,
            -f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::MAX,
            f64::MIN,
            f64::MIN_POSITIVE,
            f64::from_bits(1),
            1e10 + 0.18,
            99_999_999_999.18,
            -99_999_999_999.18,
            99_999_999_999.062_5,
            99_999_999_999.999_9,
            100_000_000_000.0,
            100_000_000_000.18,
            549_755_813_888.18,
            600_000_000_000.18,
            700_000_000_000.12,
            700_000_000_000.120_1,
            800_000_000_000.3,
            899_999_999_999.987_6,
            9_007_199_254_740_991.0,
            9_007_199_254_740_992.0,
            -9_007_199_254_740_992.0,
        ];
        let mut checked = 0usize;
        let mut assert_exact = |v: f64| {
            assert_eq!(
                fmt_c(v),
                format!("{v}"),
                "mismatch for {v:?} (bits={:#x})",
                v.to_bits()
            );
            checked += 1;
        };
        for v in explicit {
            assert_exact(v);
            if v.is_finite() {
                assert_exact(f64::from_bits(v.to_bits().wrapping_add(1)));
                assert_exact(f64::from_bits(v.to_bits().wrapping_sub(1)));
            }
        }
        let bases = [
            0.0,
            1.0,
            1e5,
            1e9,
            1e10,
            99_999_999_999.0,
            100_000_000_000.0,
            549_755_813_888.0,
            700_000_000_000.0,
            899_999_999_999.0,
        ];
        for &b in &bases {
            for k in 0..500u64 {
                let v = b + ((k * 37) % 10_000) as f64 / 10_000.0;
                assert_exact(v);
                assert_exact(-v);
            }
        }
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        for _ in 0..5_000 {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            assert_exact(f64::from_bits(z ^ (z >> 31)));
        }
        assert!(checked >= 15_000);

        let utf8 = CString::new("héllo🦀world").unwrap();
        let huge = i64::from(u32::MAX) + 1;
        unsafe {
            let full = crate::str_ops::hr_str_slice(utf8.as_ptr(), 0, huge);
            assert_eq!(CStr::from_ptr(full).to_str().unwrap(), "héllo🦀world");
            crate::hr_str_free(full);

            let empty = crate::str_ops::hr_str_slice(utf8.as_ptr(), huge, huge + 5);
            assert_eq!(CStr::from_ptr(empty).to_str().unwrap(), "");
            crate::hr_str_free(empty);

            assert_eq!(crate::str_ops::hr_str_char_code_at(utf8.as_ptr(), huge), 0);
            assert_eq!(
                crate::str_ops::hr_str_char_code_at(utf8.as_ptr(), i64::MAX),
                0
            );
            assert_eq!(crate::str_ops::hr_str_char_code_at(utf8.as_ptr(), -1), 0);
            assert_eq!(
                crate::str_ops::hr_str_char_code_at(utf8.as_ptr(), 5),
                '🦀' as i64
            );
        }
    }

    #[test]
    fn test_abs_float() {
        assert!((hr_math_abs_float(-3.25) - 3.25).abs() < f64::EPSILON);
        assert!((hr_math_abs_float(3.25) - 3.25).abs() < f64::EPSILON);
    }

    #[test]
    fn test_min_max_int() {
        assert_eq!(hr_math_min_int(1, 2), 1);
        assert_eq!(hr_math_max_int(1, 2), 2);
    }

    #[test]
    fn test_min_max_float() {
        assert!((hr_math_min_float(1.5, 2.5) - 1.5).abs() < f64::EPSILON);
        assert!((hr_math_max_float(1.5, 2.5) - 2.5).abs() < f64::EPSILON);
    }

    #[test]
    fn test_sqrt() {
        assert!((hr_math_sqrt_int(9) - 3.0).abs() < f64::EPSILON);
        assert!((hr_math_sqrt_float(9.0) - 3.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_pow() {
        assert_eq!(hr_math_pow_int(2, 10), 1024);
        assert!((hr_math_pow_float(2.0, 3.0) - 8.0).abs() < f64::EPSILON);
    }

    #[test]
    fn test_floor_ceil() {
        assert_eq!(hr_math_floor(3.7), 3);
        assert_eq!(hr_math_floor(-3.7), -4);
        assert_eq!(hr_math_ceil(3.2), 4);
        assert_eq!(hr_math_ceil(-3.2), -3);
    }
}
