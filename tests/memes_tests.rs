//! Tests for M3 Memes & Features: HR stdlib, easter egg errors, error formatting.
//!
//! Covers:
//! - hr::mandatory_fun() — motivational quotes
//! - hr::performance_review(value) — value rating with HR feedback
//! - hr::complaint(msg) — filing workplace grievances
//! - Easter egg error messages (division by zero, stack overflow, etc.)
//! - Colorized error display formatting
//! - Error department attribution

use hr_lang::{
    error::{ErrorKind, HrError},
    interpreter::{env::Env, interpret, interpret_with_env, value::Value},
    lexer::tokenize,
    parser::parse,
    span::Span,
    stdlib::call_stdlib,
};

/// Dummy span for direct stdlib calls.
fn dummy() -> Span {
    Span::new(1, 1, 0, 0)
}

/// Run an HR-Lang program through the full pipeline, return captured output.
fn run_ok(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

/// Run an HR-Lang program expecting a runtime error, return the error messages.
fn run_err_messages(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let errs = interpret(&program).unwrap_err();
    errs.iter().map(|e| format!("{e}")).collect()
}

// ══════════════════════════════════════════════════════════════════
// HR Module: mandatory_fun
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_hr_mandatory_fun_returns_string() {
    let result = call_stdlib("hr", "mandatory_fun", &[], dummy()).unwrap();
    match result {
        Value::Str(s) => {
            assert!(
                !s.is_empty(),
                "mandatory_fun should return non-empty string"
            );
            // Should be one of the known quotes
            assert!(
                s.contains("team")
                    || s.contains("Synergy")
                    || s.contains("code")
                    || s.contains("circle")
                    || s.contains("Failure")
                    || s.contains("box")
                    || s.contains("potential")
                    || s.contains("page")
                    || s.contains("Innovation")
                    || s.contains("dream")
                    || s.contains("Q7")
                    || s.contains("gift"),
                "Should be a known motivational quote, got: {s}"
            );
        }
        other => panic!("Expected Str, got {other:?}"),
    }
}

#[test]
fn test_hr_mandatory_fun_via_interpreter() {
    let src = r#"ngl hr's mandatory_fun // >_<"#;
    let out = run_ok(src);
    assert_eq!(out.len(), 1, "Should output one quote");
    assert!(!out[0].is_empty(), "Quote should not be empty");
}

// ══════════════════════════════════════════════════════════════════
// HR Module: performance_review
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_hr_performance_review_zero() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(0)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("UNSATISFACTORY"),
            "Zero should be unsatisfactory: {s}"
        );
        assert!(
            s.contains("Performance Improvement Plan"),
            "Should mention PIP: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_negative() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(-5)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("CRITICAL"), "Negative should be critical: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_perfect() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(100)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("OUTSTANDING"), "100 should be outstanding: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_string() {
    let result = call_stdlib(
        "hr",
        "performance_review",
        &[Value::Str("hello world".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("2-word string"), "Should count words: {s}");
        assert!(s.contains("standups"), "Should mention standups: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_bool_true() {
    let result = call_stdlib("hr", "performance_review", &[Value::Bool(true)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("yes-person"), "True should be yes-person: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_bool_false() {
    let result = call_stdlib("hr", "performance_review", &[Value::Bool(false)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("disconnected VPN"),
            "False should mention VPN: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_void() {
    let result = call_stdlib("hr", "performance_review", &[Value::Void], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("Schrodinger"),
            "Void should mention Schrodinger: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_via_interpreter() {
    let src = r#"ngl hr's performance_review 42 // >_<"#;
    let out = run_ok(src);
    assert!(
        out[0].contains("MEETS EXPECTATIONS"),
        "42 should meet expectations: {}",
        out[0]
    );
}

// ══════════════════════════════════════════════════════════════════
// HR Module: complaint
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_hr_complaint_returns_case_number() {
    let result = call_stdlib(
        "hr",
        "complaint",
        &[Value::Str("My code won't compile".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("HR Complaint #"),
            "Should contain case number: {s}"
        );
        assert!(
            s.contains("My code won't compile"),
            "Should contain the complaint: {s}"
        );
        assert!(
            s.contains("4-6 business centuries"),
            "Should mention review timeline: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_complaint_deterministic_case_number() {
    // Same complaint should always produce the same case number
    let r1 = call_stdlib("hr", "complaint", &[Value::Str("test".into())], dummy()).unwrap();
    let r2 = call_stdlib("hr", "complaint", &[Value::Str("test".into())], dummy()).unwrap();
    assert_eq!(
        format!("{r1}"),
        format!("{r2}"),
        "Same complaint should produce same case number"
    );
}

#[test]
fn test_hr_complaint_via_interpreter() {
    let src = r#"ngl hr's complaint {{The coffee machine is broken}} // >_<"#;
    let out = run_ok(src);
    assert!(
        out[0].contains("Complaint"),
        "Should file a complaint: {}",
        out[0]
    );
}

#[test]
fn test_hr_unknown_function_error() {
    let result = call_stdlib("hr", "nonexistent", &[], dummy());
    assert!(result.is_err(), "Unknown hr function should error");
}

// ══════════════════════════════════════════════════════════════════
// Easter Eggs: Division by Zero
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_easter_egg_division_by_zero_message() {
    let msgs = run_err_messages("ngl 1 /_/ 0 >_<");
    assert!(!msgs.is_empty(), "Should produce error");
    let msg = &msgs[0];
    assert!(
        msg.contains("filing for dissolution"),
        "Division by zero should have HR dissolution easter egg: {msg}"
    );
}

#[test]
fn test_easter_egg_float_division_by_zero() {
    let msgs = run_err_messages("ngl 1.0 /_/ 0.0 >_<");
    assert!(!msgs.is_empty(), "Should produce error");
    let msg = &msgs[0];
    assert!(
        msg.contains("singularity") && msg.contains("break room"),
        "Float div by zero should mention singularity: {msg}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Easter Eggs: Stack Overflow / Recursion Message
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_easter_egg_exponent_too_large_recursion_of_bureaucracy() {
    // The "maximum meetings within meetings" message
    let msgs = run_err_messages(&format!("ngl 2 ^_^ {} >_<", u32::MAX as i64 + 1));
    assert!(!msgs.is_empty(), "Should produce error");
    let msg = &msgs[0];
    assert!(
        msg.contains("recursion of bureaucracy"),
        "Exponent too large should mention recursion of bureaucracy: {msg}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Easter Eggs: Function Not Found
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_easter_egg_function_not_found_laid_off() {
    let msgs = run_err_messages("nonexistent_func // >_<");
    assert!(!msgs.is_empty(), "Should produce error");
    let msg = &msgs[0];
    assert!(
        msg.contains("laid off"),
        "Function not found should ask about layoffs: {msg}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Easter Eggs: Pattern Match Failure
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_easter_egg_no_match_resume() {
    let src = r#"
        fr d-_-b x ~> 42 >_<
        vibe_check x {uwu}
            |> 1 => ngl {{one}} >_< xD
        {owo}
    "#;
    let msgs = run_err_messages(src);
    assert!(!msgs.is_empty(), "Should produce error");
    let msg = &msgs[0];
    assert!(
        msg.contains("resume"),
        "Match failure should suggest updating resume: {msg}"
    );
}

// ══════════════════════════════════════════════════════════════════
// Error Formatting: HR Departments
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_error_displays_hr_department() {
    let err = HrError::new(
        ErrorKind::Runtime,
        "test error message",
        Some(Span::new(1, 1, 0, 0)),
    );
    let display = format!("{err}");
    assert!(
        display.contains("Filed by"),
        "Error should show HR department: {display}"
    );
}

#[test]
fn test_error_kind_has_department() {
    assert_eq!(
        ErrorKind::Lex.hr_department(),
        "Bureau of Unreadable Nonsense"
    );
    assert_eq!(
        ErrorKind::Parse.hr_department(),
        "Dept. of 'Did You Even Try?'"
    );
    assert_eq!(
        ErrorKind::Type.hr_department(),
        "The Vibes Verification Squad"
    );
    assert_eq!(
        ErrorKind::Consent.hr_department(),
        "Consent & Boundaries Division (they're tired)"
    );
    assert_eq!(
        ErrorKind::Runtime.hr_department(),
        "Dept. of 'It Worked On My Machine'"
    );
    assert_eq!(ErrorKind::Io.hr_department(), "Ghost Protocol Affairs");
}

#[test]
fn test_error_vibe_check_is_hr_complaint() {
    // All vibe checks should now read as HR complaints
    for kind in &[
        ErrorKind::Lex,
        ErrorKind::Parse,
        ErrorKind::Type,
        ErrorKind::Consent,
        ErrorKind::Runtime,
        ErrorKind::Io,
    ] {
        let vibe = kind.vibe_check();
        assert!(
            vibe.contains("Complaint"),
            "Vibe check for {:?} should be an HR complaint, got: {vibe}",
            kind
        );
    }
}

// ══════════════════════════════════════════════════════════════════
// Integration: HR stdlib via full HR-Lang pipeline
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_hr_performance_review_negative() {
    // In HR-Lang, negative numbers are produced via subtraction from zero
    let src = r#"ngl hr's performance_review 0 -_- 10 // >_<"#;
    let out = run_ok(src);
    assert!(
        out[0].contains("CRITICAL"),
        "Negative should be critical: {}",
        out[0]
    );
}

#[test]
fn test_integration_hr_performance_review_exceeds() {
    let src = r#"ngl hr's performance_review 75 // >_<"#;
    let out = run_ok(src);
    assert!(
        out[0].contains("EXCEEDS"),
        "75 should exceed expectations: {}",
        out[0]
    );
}

// ══════════════════════════════════════════════════════════════════
// Easter Eggs: Arg Count Mismatch
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_easter_egg_wrong_arg_count_uninvited_guests() {
    let src = "cook f |d-_-b a| {uwu} {owo} f 1 / 2 / 3 // >_<";
    let msgs = run_err_messages(src);
    assert!(!msgs.is_empty(), "Should produce error");
    let msg = &msgs[0];
    assert!(
        msg.contains("uninvited guests") || msg.contains("1-on-1"),
        "Wrong arg count should mention uninvited guests: {msg}"
    );
}
