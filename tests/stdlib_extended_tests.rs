//! Additional stdlib tests: math, str, fmt, hr, time, and process modules.

use hr_lang::{
    interpreter::{env::Env, interpret_with_env, value::Value},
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

// ══════════════════════════════════════════════════════════════════
// Math module: abs
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_math_abs_positive_int() {
    let result = call_stdlib("math", "abs", &[Value::Int(42)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(42)));
}

#[test]
fn test_math_abs_negative_int() {
    let result = call_stdlib("math", "abs", &[Value::Int(-42)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(42)));
}

#[test]
fn test_math_abs_zero() {
    let result = call_stdlib("math", "abs", &[Value::Int(0)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(0)));
}

#[test]
fn test_math_abs_positive_float() {
    let result = call_stdlib("math", "abs", &[Value::Float(3.15)], dummy()).unwrap();
    if let Value::Float(f) = result {
        assert!((f - 3.15).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_abs_negative_float() {
    let result = call_stdlib("math", "abs", &[Value::Float(-2.5)], dummy()).unwrap();
    if let Value::Float(f) = result {
        assert!((f - 2.5).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_abs_wrong_type() {
    let result = call_stdlib("math", "abs", &[Value::Str("nope".into())], dummy());
    assert!(result.is_err(), "abs on string should error");
}

// ══════════════════════════════════════════════════════════════════
// Math module: min/max
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_math_min_int() {
    let result = call_stdlib("math", "min", &[Value::Int(3), Value::Int(7)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(3)));
}

#[test]
fn test_math_max_int() {
    let result = call_stdlib("math", "max", &[Value::Int(3), Value::Int(7)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(7)));
}

#[test]
fn test_math_min_float() {
    let result = call_stdlib(
        "math",
        "min",
        &[Value::Float(1.5), Value::Float(2.5)],
        dummy(),
    )
    .unwrap();
    if let Value::Float(f) = result {
        assert!((f - 1.5).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_max_float() {
    let result = call_stdlib(
        "math",
        "max",
        &[Value::Float(1.5), Value::Float(2.5)],
        dummy(),
    )
    .unwrap();
    if let Value::Float(f) = result {
        assert!((f - 2.5).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_min_mismatched_types() {
    let result = call_stdlib("math", "min", &[Value::Int(1), Value::Float(2.0)], dummy());
    assert!(result.is_err(), "min with mismatched types should error");
}

#[test]
fn test_math_max_mismatched_types() {
    let result = call_stdlib("math", "max", &[Value::Int(1), Value::Float(2.0)], dummy());
    assert!(result.is_err(), "max with mismatched types should error");
}

// ══════════════════════════════════════════════════════════════════
// Math module: sqrt
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_math_sqrt_perfect_square() {
    let result = call_stdlib("math", "sqrt", &[Value::Int(16)], dummy()).unwrap();
    if let Value::Float(f) = result {
        assert!((f - 4.0).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_sqrt_float() {
    let result = call_stdlib("math", "sqrt", &[Value::Float(2.0)], dummy()).unwrap();
    if let Value::Float(f) = result {
        assert!((f - std::f64::consts::SQRT_2).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_sqrt_wrong_type() {
    let result = call_stdlib("math", "sqrt", &[Value::Str("nah".into())], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Math module: pow
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_math_pow_int() {
    let result = call_stdlib("math", "pow", &[Value::Int(2), Value::Int(10)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(1024)));
}

#[test]
fn test_math_pow_float() {
    let result = call_stdlib(
        "math",
        "pow",
        &[Value::Float(2.0), Value::Float(0.5)],
        dummy(),
    )
    .unwrap();
    if let Value::Float(f) = result {
        assert!((f - std::f64::consts::SQRT_2).abs() < 0.001);
    } else {
        panic!("Expected Float");
    }
}

#[test]
fn test_math_pow_mismatched_types() {
    // pow accepts mixed types: Int base with Float exponent → Float result
    let result = call_stdlib("math", "pow", &[Value::Int(2), Value::Float(3.0)], dummy()).unwrap();
    if let Value::Float(f) = result {
        assert!((f - 8.0).abs() < 0.001, "2^3.0 should be 8.0, got {f}");
    } else {
        panic!("Expected Float from mixed-type pow, got {result:?}");
    }
}

// ══════════════════════════════════════════════════════════════════
// Math module: floor/ceil
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_math_floor_float() {
    let result = call_stdlib("math", "floor", &[Value::Float(3.7)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(3)));
}

#[test]
fn test_math_floor_negative() {
    let result = call_stdlib("math", "floor", &[Value::Float(-2.3)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(-3)));
}

#[test]
fn test_math_floor_int_passthrough() {
    let result = call_stdlib("math", "floor", &[Value::Int(5)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(5)));
}

#[test]
fn test_math_ceil_float() {
    let result = call_stdlib("math", "ceil", &[Value::Float(3.1)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(4)));
}

#[test]
fn test_math_ceil_negative() {
    let result = call_stdlib("math", "ceil", &[Value::Float(-2.7)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(-2)));
}

#[test]
fn test_math_ceil_int_passthrough() {
    let result = call_stdlib("math", "ceil", &[Value::Int(5)], dummy()).unwrap();
    assert!(matches!(result, Value::Int(5)));
}

#[test]
fn test_math_floor_wrong_type() {
    let result = call_stdlib("math", "floor", &[Value::Bool(true)], dummy());
    assert!(result.is_err());
}

#[test]
fn test_math_ceil_wrong_type() {
    let result = call_stdlib("math", "ceil", &[Value::Bool(false)], dummy());
    assert!(result.is_err());
}

#[test]
fn test_math_unknown_function() {
    let result = call_stdlib("math", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Str module
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_stdlib_str_len() {
    let result = call_stdlib("str", "len", &[Value::Str("hello".into())], dummy()).unwrap();
    assert!(matches!(result, Value::Int(5)));
}

#[test]
fn test_str_len_empty() {
    let result = call_stdlib("str", "len", &[Value::Str(String::new())], dummy()).unwrap();
    assert!(matches!(result, Value::Int(0)));
}

#[test]
fn test_stdlib_str_trim() {
    let result = call_stdlib("str", "trim", &[Value::Str("  hello  ".into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_trim_already_trimmed() {
    let result = call_stdlib("str", "trim", &[Value::Str("hello".into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_stdlib_str_split() {
    let result = call_stdlib(
        "str",
        "split",
        &[Value::Str("a,b,c".into()), Value::Str(",".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Array(arr) = result {
        let arr = arr.lock().unwrap();
        assert_eq!(arr.len(), 3);
    } else {
        panic!("Expected Array");
    }
}

#[test]
fn test_str_split_no_delimiter() {
    let result = call_stdlib(
        "str",
        "split",
        &[Value::Str("hello".into()), Value::Str(",".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Array(arr) = result {
        let arr = arr.lock().unwrap();
        assert_eq!(arr.len(), 1);
    } else {
        panic!("Expected Array");
    }
}

#[test]
fn test_str_contains_true() {
    let result = call_stdlib(
        "str",
        "contains",
        &[Value::Str("hello world".into()), Value::Str("world".into())],
        dummy(),
    )
    .unwrap();
    assert!(matches!(result, Value::Bool(true)));
}

#[test]
fn test_str_contains_false() {
    let result = call_stdlib(
        "str",
        "contains",
        &[Value::Str("hello world".into()), Value::Str("xyz".into())],
        dummy(),
    )
    .unwrap();
    assert!(matches!(result, Value::Bool(false)));
}

#[test]
fn test_stdlib_str_replace() {
    let result = call_stdlib(
        "str",
        "replace",
        &[
            Value::Str("hello world".into()),
            Value::Str("world".into()),
            Value::Str("HR".into()),
        ],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello HR");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_to_upper() {
    let result = call_stdlib("str", "to_upper", &[Value::Str("hello".into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "HELLO");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_to_lower() {
    let result = call_stdlib("str", "to_lower", &[Value::Str("HELLO".into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_str_unknown_function() {
    let result = call_stdlib("str", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Fmt module
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_fmt_format_no_placeholders() {
    let result = call_stdlib("fmt", "format", &[Value::Str("hello".into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_fmt_format_one_placeholder() {
    let result = call_stdlib(
        "fmt",
        "format",
        &[Value::Str("hello {}".into()), Value::Str("world".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello world");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_fmt_format_multiple_placeholders() {
    let result = call_stdlib(
        "fmt",
        "format",
        &[
            Value::Str("{} + {} = {}".into()),
            Value::Int(1),
            Value::Int(2),
            Value::Int(3),
        ],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "1 + 2 = 3");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_fmt_format_extra_args_ignored() {
    let result = call_stdlib(
        "fmt",
        "format",
        &[Value::Str("hello".into()), Value::Int(42)],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "hello");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_fmt_format_no_args_errors() {
    let result = call_stdlib("fmt", "format", &[], dummy());
    assert!(result.is_err(), "fmt's format with no args should error");
}

#[test]
fn test_fmt_format_non_string_template_errors() {
    let result = call_stdlib("fmt", "format", &[Value::Int(42)], dummy());
    assert!(
        result.is_err(),
        "fmt's format with non-string template should error"
    );
}

#[test]
fn test_fmt_unknown_function() {
    let result = call_stdlib("fmt", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// HR module
// ══════════════════════════════════════════════════════════════════
#[test]
fn test_hr_performance_review_int_negative() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(-5)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("CRITICAL"), "Negative should be CRITICAL: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_int_zero() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(0)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("UNSATISFACTORY"),
            "Zero should be UNSATISFACTORY: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_int_low() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(5)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("NEEDS IMPROVEMENT"),
            "Low should be NEEDS IMPROVEMENT: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_int_meets() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(30)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("MEETS EXPECTATIONS"),
            "Mid should be MEETS EXPECTATIONS: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_int_exceeds() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(75)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("EXCEEDS EXPECTATIONS"),
            "High should be EXCEEDS: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_int_outstanding() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(95)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("OUTSTANDING"), "95 should be OUTSTANDING: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_int_off_charts() {
    let result = call_stdlib("hr", "performance_review", &[Value::Int(200)], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert!(
            s.contains("OFF THE CHARTS"),
            ">100 should be OFF THE CHARTS: {s}"
        );
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_empty_string() {
    let result = call_stdlib(
        "hr",
        "performance_review",
        &[Value::Str(String::new())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("Empty string"), "Empty string review: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_single_word_string() {
    let result = call_stdlib(
        "hr",
        "performance_review",
        &[Value::Str("hello".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("Single word"), "Single word review: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_performance_review_multi_word_string() {
    let result = call_stdlib(
        "hr",
        "performance_review",
        &[Value::Str("hello world foo".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("3-word"), "Multi-word review: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_hr_unknown_function() {
    let result = call_stdlib("hr", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Time module
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_time_now_returns_positive_int() {
    let result = call_stdlib("time", "now", &[], dummy()).unwrap();
    if let Value::Int(ms) = result {
        assert!(ms > 0, "time's now should return positive timestamp");
    } else {
        panic!("Expected Int");
    }
}

#[test]
fn test_stdlib_time_elapsed() {
    let start = call_stdlib("time", "now", &[], dummy()).unwrap();
    if let Value::Int(start_ms) = start {
        let elapsed = call_stdlib("time", "elapsed", &[Value::Int(start_ms)], dummy()).unwrap();
        if let Value::Int(ms) = elapsed {
            assert!(ms >= 0, "Elapsed should be non-negative: {ms}");
        } else {
            panic!("Expected Int");
        }
    } else {
        panic!("Expected Int from time's now");
    }
}

#[test]
fn test_time_elapsed_bad_arg() {
    let result = call_stdlib("time", "elapsed", &[Value::Str("bad".into())], dummy());
    assert!(result.is_err());
}

#[test]
fn test_time_unknown_function() {
    let result = call_stdlib("time", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Process module
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_process_command_echo() {
    let result = call_stdlib(
        "process",
        "command",
        &[Value::Str("echo".into()), Value::Str("hello".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert!(s.contains("hello"), "echo output should contain hello: {s}");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_process_command_nonexistent() {
    let result = call_stdlib(
        "process",
        "command",
        &[Value::Str(
            "nonexistent_command_that_doesnt_exist_12345".into(),
        )],
        dummy(),
    );
    assert!(result.is_err(), "Running nonexistent command should error");
}

#[test]
fn test_process_unknown_function() {
    let result = call_stdlib("process", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// IO module: additional tests
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_io_read_file_and_write_file() {
    let path = "/tmp/hr_lang_stdlib2_test_rw.txt";
    // Write
    call_stdlib(
        "fax",
        "write_file",
        &[Value::Str(path.into()), Value::Str("test content".into())],
        dummy(),
    )
    .unwrap();
    // Read back
    let result = call_stdlib("fax", "read_file", &[Value::Str(path.into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "test content");
    } else {
        panic!("Expected Str");
    }
    // Cleanup
    std::fs::remove_file(path).expect("cleanup temp file");
}

#[test]
fn test_io_read_file_nonexistent() {
    let result = call_stdlib(
        "fax",
        "read_file",
        &[Value::Str("/tmp/hr_lang_nonexistent_file_99999.txt".into())],
        dummy(),
    );
    assert!(result.is_err());
}

#[test]
fn test_io_create_dir_and_list_dir() {
    let dir = "/tmp/hr_lang_stdlib2_test_dir";
    if std::path::Path::new(dir).exists() {
        std::fs::remove_dir_all(dir).expect("clean stale temp dir");
    }
    // Create dir
    call_stdlib("fax", "create_dir", &[Value::Str(dir.into())], dummy()).unwrap();
    // Write a file in it
    let file_path = format!("{dir}/test.txt");
    std::fs::write(&file_path, "x").expect("write file");
    // List dir
    let result = call_stdlib("fax", "list_dir", &[Value::Str(dir.into())], dummy()).unwrap();
    if let Value::Array(arr) = result {
        let arr = arr.lock().unwrap();
        assert_eq!(arr.len(), 1);
    } else {
        panic!("Expected Array");
    }
    // Cleanup
    std::fs::remove_dir_all(dir).expect("cleanup temp dir");
}

#[test]
fn test_io_remove_file() {
    let path = "/tmp/hr_lang_stdlib2_test_remove.txt";
    std::fs::write(path, "temp").expect("write");
    call_stdlib("fax", "remove_file", &[Value::Str(path.into())], dummy()).unwrap();
    assert!(
        !std::path::Path::new(path).exists(),
        "File should be removed"
    );
}

#[test]
fn test_io_env_var_existing() {
    // PATH should always exist
    let result = call_stdlib("fax", "env_var", &[Value::Str("PATH".into())], dummy()).unwrap();
    assert!(
        matches!(result, Value::Option(Some(_))),
        "PATH env var should exist"
    );
}

#[test]
fn test_io_env_var_nonexistent() {
    let result = call_stdlib(
        "fax",
        "env_var",
        &[Value::Str("HR_LANG_NONEXISTENT_VAR_99999".into())],
        dummy(),
    )
    .unwrap();
    assert!(
        matches!(result, Value::Option(None)),
        "Nonexistent env var should be None"
    );
}

#[test]
fn test_io_mime_type_jpeg() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("photo.jpeg".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "image/jpeg");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_mime_type_jpg() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("photo.jpg".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "image/jpeg");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_mime_type_gif() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("anim.gif".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "image/gif");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_mime_type_pdf() {
    let result = call_stdlib("fax", "mime_type", &[Value::Str("doc.pdf".into())], dummy()).unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "application/pdf");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_mime_type_zip() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("archive.zip".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "application/zip");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_mime_type_ico() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("icon.ico".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "image/x-icon");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_mime_type_wasm() {
    let result = call_stdlib(
        "fax",
        "mime_type",
        &[Value::Str("app.wasm".into())],
        dummy(),
    )
    .unwrap();
    if let Value::Str(s) = result {
        assert_eq!(s, "application/wasm");
    } else {
        panic!("Expected Str");
    }
}

#[test]
fn test_io_unknown_function() {
    let result = call_stdlib("fax", "nonexistent", &[], dummy());
    assert!(result.is_err());
}

// ══════════════════════════════════════════════════════════════════
// Thread module: negative sleep
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_thread_sleep_negative_ms() {
    let result = call_stdlib("thread", "sleep", &[Value::Int(-1)], dummy());
    assert!(result.is_err(), "Negative sleep should error");
}

// ══════════════════════════════════════════════════════════════════
// Integration: math via HR-Lang source
// ══════════════════════════════════════════════════════════════════

#[test]
fn test_integration_math_abs() {
    let out = run_ok("jk n ~> 0 -_- 42 >_< ngl math's abs n // >_<");
    assert_eq!(out, vec!["42"]);
}

#[test]
fn test_integration_math_min() {
    let out = run_ok("ngl math's min 3 / 7 // >_<");
    assert_eq!(out, vec!["3"]);
}

#[test]
fn test_integration_math_max() {
    let out = run_ok("ngl math's max 3 / 7 // >_<");
    assert_eq!(out, vec!["7"]);
}

#[test]
fn test_integration_math_floor() {
    let out = run_ok("ngl math's floor 3.7 // >_<");
    assert_eq!(out, vec!["3"]);
}

#[test]
fn test_integration_math_ceil() {
    let out = run_ok("ngl math's ceil 3.1 // >_<");
    assert_eq!(out, vec!["4"]);
}

#[test]
fn test_integration_str_len() {
    let out = run_ok(r#"ngl str's len {{hello}} // >_<"#);
    assert_eq!(out, vec!["5"]);
}

#[test]
fn test_integration_str_trim() {
    let out = run_ok(r#"ngl str's trim {{  hi  }} // >_<"#);
    assert_eq!(out, vec!["hi"]);
}

#[test]
fn test_integration_str_to_upper() {
    let out = run_ok(r#"ngl str's to_upper {{hello}} // >_<"#);
    assert_eq!(out, vec!["HELLO"]);
}

#[test]
fn test_integration_str_to_lower() {
    let out = run_ok(r#"ngl str's to_lower {{HELLO}} // >_<"#);
    assert_eq!(out, vec!["hello"]);
}

#[test]
fn test_integration_str_contains() {
    let out = run_ok(r#"ngl str's contains {{hello world}} / {{world}} // >_<"#);
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_integration_str_replace() {
    let out = run_ok(r#"ngl str's replace {{hello world}} / {{world}} / {{HR}} // >_<"#);
    assert_eq!(out, vec!["hello HR"]);
}

#[test]
fn test_stdlib_ext_integration_fmt_format() {
    let out = run_ok(
        r#"
        jk tmpl ~> str's trim {{ {} + {} = {} }} // >_<
        ngl fmt's format tmpl / 1 / 2 / 3 // >_<
        "#,
    );
    assert_eq!(out, vec!["1 + 2 = 3"]);
}

#[test]
fn test_integration_hr_complaint() {
    let out = run_ok(r#"ngl hr's complaint {{bad code}} // >_<"#);
    assert!(
        out[0].contains("HR Complaint"),
        "Should contain HR Complaint: {}",
        out[0]
    );
}
