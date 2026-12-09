//! Milestone 1 Adversarial Stress Tests: Regex Runtime Cache Concurrency & Correctness
//!
//! Stress-tests the thread-safe regex cache in :
//! - Multi-threaded cache read hit contention
//! - Multi-threaded concurrent cache insertion (write contention)
//! - Concurrent invalid syntax fuzzing (error handling without panic)
//! - Mixed concurrent API diversity (vibes_with, makeover, full_makeover, mega_sus, break_up, ayo)
//! - Differential oracle verification against stdlib regex::Regex
//! - Edge case and extreme payload resilience (empty patterns, unicode, large payloads)

#![cfg(feature = "codegen")]

use std::{
    ffi::CString,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
};

#[repr(C)]
pub struct JitResult {
    pub tag: i64,
    pub payload: i64,
}

extern "C" {
    pub fn hr_rx_vibes_with(pattern: *const std::ffi::c_char, text: *const std::ffi::c_char)
        -> i64;
    pub fn hr_rx_mega_sus(pattern: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i64;
    pub fn hr_rx_makeover(
        pattern: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
        replacement: *const std::ffi::c_char,
    ) -> *mut std::ffi::c_char;
    pub fn hr_rx_full_makeover(
        pattern: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
        replacement: *const std::ffi::c_char,
    ) -> *mut std::ffi::c_char;
    pub fn hr_rx_break_up(pattern: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i64;
    pub fn hr_rx_ayo(pattern: *const std::ffi::c_char) -> JitResult;
}

fn ensure_codegen_linked() {
    let ctx = inkwell::context::Context::create();
    let _cg = hr_lang::codegen::Codegen::new(&ctx, "m1_stress_module", true);
}

#[test]
fn test_01_regex_cache_concurrent_same_pattern_stress() {
    ensure_codegen_linked();
    const NUM_THREADS: usize = 32;
    const ITERS_PER_THREAD: usize = 500;

    let success_count = Arc::new(AtomicUsize::new(0));
    let failure_flag = Arc::new(AtomicBool::new(false));

    let mut handles = Vec::with_capacity(NUM_THREADS);

    for _ in 0..NUM_THREADS {
        let sc = Arc::clone(&success_count);
        let ff = Arc::clone(&failure_flag);

        handles.push(thread::spawn(move || {
            let pat = CString::new(r"^[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}$").unwrap();
            let valid_email = CString::new("user.name+tag@example.co.uk").unwrap();
            let invalid_email = CString::new("not an email address").unwrap();

            for _ in 0..ITERS_PER_THREAD {
                let r1 = unsafe { hr_rx_vibes_with(pat.as_ptr(), valid_email.as_ptr()) };
                let r2 = unsafe { hr_rx_vibes_with(pat.as_ptr(), invalid_email.as_ptr()) };

                if r1 != 1 || r2 != 0 {
                    ff.store(true, Ordering::SeqCst);
                } else {
                    sc.fetch_add(2, Ordering::Relaxed);
                }
            }
        }));
    }

    for h in handles {
        h.join()
            .expect("Thread panicked during concurrent regex cache test");
    }

    assert!(
        !failure_flag.load(Ordering::SeqCst),
        "Concurrent same-pattern matches produced wrong results!"
    );
    assert_eq!(
        success_count.load(Ordering::SeqCst),
        NUM_THREADS * ITERS_PER_THREAD * 2,
        "Not all iterations completed successfully!"
    );
}

#[test]
fn test_02_regex_cache_concurrent_distinct_patterns_stress() {
    ensure_codegen_linked();
    const NUM_THREADS: usize = 16;
    const PATTERNS_PER_THREAD: usize = 100;

    let total_matches = Arc::new(AtomicUsize::new(0));
    let failure_flag = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::with_capacity(NUM_THREADS);

    for t_idx in 0..NUM_THREADS {
        let tm = Arc::clone(&total_matches);
        let ff = Arc::clone(&failure_flag);

        handles.push(thread::spawn(move || {
            for p_idx in 0..PATTERNS_PER_THREAD {
                let pat_str = format!(r"^pattern_{}_{}_[0-9]+$", t_idx, p_idx);
                let matching_txt = format!("pattern_{}_{}_12345", t_idx, p_idx);
                let non_matching_txt = format!("pattern_{}_{}_abcde", t_idx, p_idx);

                let pat_c = CString::new(pat_str.as_str()).unwrap();
                let match_c = CString::new(matching_txt.as_str()).unwrap();
                let non_match_c = CString::new(non_matching_txt.as_str()).unwrap();

                let r_match = unsafe { hr_rx_vibes_with(pat_c.as_ptr(), match_c.as_ptr()) };
                let r_non_match = unsafe { hr_rx_vibes_with(pat_c.as_ptr(), non_match_c.as_ptr()) };

                // Differential check against stdlib regex::Regex
                let oracle_re = regex::Regex::new(&pat_str).unwrap();
                let oracle_match = if oracle_re.is_match(&matching_txt) {
                    1
                } else {
                    0
                };
                let oracle_non_match = if oracle_re.is_match(&non_matching_txt) {
                    1
                } else {
                    0
                };

                if r_match != oracle_match || r_non_match != oracle_non_match {
                    ff.store(true, Ordering::SeqCst);
                } else {
                    tm.fetch_add(1, Ordering::Relaxed);
                }
            }
        }));
    }

    for h in handles {
        h.join()
            .expect("Thread panicked during distinct pattern concurrent insertion");
    }

    assert!(
        !failure_flag.load(Ordering::SeqCst),
        "Differential mismatch detected on distinct patterns!"
    );
    assert_eq!(
        total_matches.load(Ordering::SeqCst),
        NUM_THREADS * PATTERNS_PER_THREAD
    );
}

#[test]
fn test_03_regex_cache_concurrent_invalid_syntax_fuzzing() {
    ensure_codegen_linked();
    const NUM_THREADS: usize = 16;
    const ITERS: usize = 200;

    let invalid_patterns = vec![
        "[a-z",
        "(?=incomplete",
        "*leading_star",
        "+leading_plus",
        "?leading_question",
        "(unclosed_group",
        "\\",
        "a{5,2}",
        "[\\p{InvalidClass}]",
        "(?<=",
    ];

    let mut handles = Vec::with_capacity(NUM_THREADS);

    for _ in 0..NUM_THREADS {
        let pats = invalid_patterns.clone();
        handles.push(thread::spawn(move || {
            let sample_txt = CString::new("sample text to match against").unwrap();

            for _ in 0..ITERS {
                for bad_pat in &pats {
                    let pat_c = CString::new(*bad_pat).unwrap();

                    // Must return 0 (no match) and NEVER panic
                    let r = unsafe { hr_rx_vibes_with(pat_c.as_ptr(), sample_txt.as_ptr()) };
                    assert_eq!(r, 0, "Invalid regex must return 0");

                    // hr_rx_ayo must report tag: 0 (error) and not crash
                    let ayo_res = unsafe { hr_rx_ayo(pat_c.as_ptr()) };
                    assert_eq!(
                        ayo_res.tag, 0,
                        "Invalid regex must produce tag 0 from hr_rx_ayo"
                    );

                    // Free payload CString
                    if ayo_res.payload != 0 {
                        unsafe {
                            drop(CString::from_raw(ayo_res.payload as *mut std::ffi::c_char));
                        }
                    }
                }
            }
        }));
    }

    for h in handles {
        h.join()
            .expect("Thread panicked during invalid regex syntax fuzzing!");
    }
}

#[test]
fn test_04_regex_cache_concurrent_operations_diversity() {
    ensure_codegen_linked();
    const OPS_PER_THREAD: usize = 300;

    let mut handles = Vec::new();

    // Group 1: hr_rx_vibes_with
    handles.push(thread::spawn(move || {
        let pat = CString::new(r"foo\d+").unwrap();
        let txt1 = CString::new("foo123").unwrap();
        let txt2 = CString::new("bar123").unwrap();
        for _ in 0..OPS_PER_THREAD {
            assert_eq!(unsafe { hr_rx_vibes_with(pat.as_ptr(), txt1.as_ptr()) }, 1);
            assert_eq!(unsafe { hr_rx_vibes_with(pat.as_ptr(), txt2.as_ptr()) }, 0);
        }
    }));

    // Group 2: hr_rx_makeover
    handles.push(thread::spawn(move || {
        let pat = CString::new(r"bad").unwrap();
        let txt = CString::new("bad word and bad habit").unwrap();
        let rep = CString::new("good").unwrap();
        for _ in 0..OPS_PER_THREAD {
            let res_ptr = unsafe { hr_rx_makeover(pat.as_ptr(), txt.as_ptr(), rep.as_ptr()) };
            assert!(!res_ptr.is_null());
            let res_cs = unsafe { CString::from_raw(res_ptr) };
            assert_eq!(res_cs.to_str().unwrap(), "good word and bad habit");
        }
    }));

    // Group 3: hr_rx_full_makeover
    handles.push(thread::spawn(move || {
        let pat = CString::new(r"bad").unwrap();
        let txt = CString::new("bad word and bad habit").unwrap();
        let rep = CString::new("good").unwrap();
        for _ in 0..OPS_PER_THREAD {
            let res_ptr = unsafe { hr_rx_full_makeover(pat.as_ptr(), txt.as_ptr(), rep.as_ptr()) };
            assert!(!res_ptr.is_null());
            let res_cs = unsafe { CString::from_raw(res_ptr) };
            assert_eq!(res_cs.to_str().unwrap(), "good word and good habit");
        }
    }));

    // Group 4: hr_rx_mega_sus
    handles.push(thread::spawn(move || {
        let pat = CString::new(r"\d+").unwrap();
        let txt = CString::new("item1 42 item2 999").unwrap();
        for _ in 0..OPS_PER_THREAD {
            let handle = unsafe { hr_rx_mega_sus(pat.as_ptr(), txt.as_ptr()) };
            assert!(handle >= 1_000_000);
        }
    }));

    // Group 5: hr_rx_break_up
    handles.push(thread::spawn(move || {
        let pat = CString::new(r",\s*").unwrap();
        let txt = CString::new("apple, banana, cherry, date").unwrap();
        for _ in 0..OPS_PER_THREAD {
            let handle = unsafe { hr_rx_break_up(pat.as_ptr(), txt.as_ptr()) };
            assert!(handle >= 1_000_000);
        }
    }));

    // Group 6: hr_rx_ayo
    handles.push(thread::spawn(move || {
        let valid_pat = CString::new(r"^valid\s+regex$").unwrap();
        for _ in 0..OPS_PER_THREAD {
            let res = unsafe { hr_rx_ayo(valid_pat.as_ptr()) };
            assert_eq!(res.tag, 1);
            assert!(res.payload >= 1_000_000);
            hr_runtime::hr_array_free(res.payload);
        }
    }));

    for h in handles {
        h.join().expect("API diversity thread failed!");
    }
}

#[test]
fn test_05_regex_cache_extreme_payloads() {
    ensure_codegen_linked();

    // 1. Empty pattern and text
    let empty_c = CString::new("").unwrap();
    let res = unsafe { hr_rx_vibes_with(empty_c.as_ptr(), empty_c.as_ptr()) };
    assert_eq!(res, 1, "Empty pattern matches empty string");

    // 2. Large text payload (100,000 bytes)
    let large_txt = "a".repeat(100_000) + "target" + &"b".repeat(100_000);
    let large_txt_c = CString::new(large_txt).unwrap();
    let pat_c = CString::new("target").unwrap();
    let res_large = unsafe { hr_rx_vibes_with(pat_c.as_ptr(), large_txt_c.as_ptr()) };
    assert_eq!(res_large, 1);

    // 3. Unicode and Emoji patterns
    let uni_pat = CString::new(r"^[🦀🚀🔥]+$").unwrap();
    let uni_txt_match = CString::new("🦀🚀🔥").unwrap();
    let uni_txt_mismatch = CString::new("🦀🚀🔥❌").unwrap();
    assert_eq!(
        unsafe { hr_rx_vibes_with(uni_pat.as_ptr(), uni_txt_match.as_ptr()) },
        1
    );
    assert_eq!(
        unsafe { hr_rx_vibes_with(uni_pat.as_ptr(), uni_txt_mismatch.as_ptr()) },
        0
    );

    // 4. Null pointer guards
    assert_eq!(
        unsafe { hr_rx_vibes_with(std::ptr::null(), empty_c.as_ptr()) },
        1
    );
    assert_eq!(
        unsafe { hr_rx_vibes_with(empty_c.as_ptr(), std::ptr::null()) },
        1
    );
}
