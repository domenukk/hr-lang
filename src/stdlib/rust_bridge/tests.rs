use super::*;

#[test]
fn test_builtin_rust_add_integers() {
    let result = builtin_rust_add(vec![Value::Int(10), Value::Int(32)]);
    assert_eq!(result.unwrap().to_string(), "42");
}

#[test]
fn test_builtin_rust_add_floats() {
    let result = builtin_rust_add(vec![Value::Float(1.5), Value::Float(2.5)]);
    assert_eq!(result.unwrap().to_string(), "4");
}

#[test]
fn test_builtin_rust_add_type_mismatch() {
    let result = builtin_rust_add(vec![Value::Int(1), Value::Str("nope".into())]);
    assert!(result.is_err());
}

#[test]
fn test_builtin_rust_add_wrong_arity() {
    let result = builtin_rust_add(vec![Value::Int(1)]);
    assert!(result.is_err());
}

#[test]
fn test_builtin_rust_upper() {
    let result = builtin_rust_upper(vec![Value::Str("hello world".into())]);
    assert_eq!(result.unwrap().to_string(), "HELLO WORLD");
}

#[test]
fn test_builtin_rust_upper_wrong_type() {
    let result = builtin_rust_upper(vec![Value::Int(42)]);
    assert!(result.is_err());
}

#[test]
fn test_builtin_rust_is_positive_true() {
    let result = builtin_rust_is_positive(vec![Value::Int(42)]);
    match result.unwrap() {
        Value::Bool(b) => assert!(b),
        other => unreachable!("Expected Bool, got {other}"),
    }
}

#[test]
fn test_builtin_rust_is_positive_false() {
    let result = builtin_rust_is_positive(vec![Value::Int(-5)]);
    match result.unwrap() {
        Value::Bool(b) => assert!(!b),
        other => unreachable!("Expected Bool, got {other}"),
    }
}

#[test]
fn test_builtin_rust_is_positive_zero() {
    let result = builtin_rust_is_positive(vec![Value::Int(0)]);
    match result.unwrap() {
        Value::Bool(b) => assert!(!b),
        other => unreachable!("Expected Bool, got {other}"),
    }
}

#[test]
fn test_register_and_call() {
    register("test_bridge_fn", |args| {
        let sum: i64 = args
            .iter()
            .map(|v| match v {
                Value::Int(n) => *n,
                _ => 0,
            })
            .sum();
        Ok(Value::Int(sum))
    });
    let result = call(
        "test_bridge_fn",
        vec![Value::Int(1), Value::Int(2), Value::Int(3)],
    );
    assert!(result.is_some());
    assert_eq!(result.unwrap().unwrap().to_string(), "6");
}

#[test]
fn test_call_unknown_returns_none() {
    let result = call("zzz_nonexistent_bridge_fn", vec![]);
    assert!(result.is_none());
}

#[test]
fn test_is_registered() {
    // "rust_add" is registered as a builtin
    assert!(is_registered("rust_add"));
    assert!(!is_registered("zzz_nonexistent"));
}

#[test]
fn test_list_functions_includes_builtins() {
    let fns = list_functions();
    assert!(fns.iter().any(|i| i == "rust_add"));
    assert!(fns.iter().any(|i| i == "rust_upper"));
    assert!(fns.iter().any(|i| i == "rust_is_positive"));
    // Verify memory builtins are registered
    assert!(fns.iter().any(|i| i == "hr_memory_write_u32"));
    assert!(fns.iter().any(|i| i == "hr_memory_read_u32"));
    assert!(fns.iter().any(|i| i == "hr_memory_write_u64"));
    assert!(fns.iter().any(|i| i == "hr_memory_read_u64"));
    assert!(fns.iter().any(|i| i == "hr_set_gs_base"));
    assert!(fns.iter().any(|i| i == "hr_read_gs_offset_u64"));
    assert!(fns.iter().any(|i| i == "hr_write_gs_offset_u64"));
}

/// Lock to serialize memory tests that share the global SIM_MEMORY.
static MEM_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn test_memory_u8_round_trip() {
    let _lock = MEM_TEST_LOCK.lock().unwrap();
    clear_simulated_memory();
    builtin_hr_memory_write_u8(vec![Value::Int(100), Value::Int(42)]).unwrap();
    let result = builtin_hr_memory_read_u8(vec![Value::Int(100)]);
    assert_eq!(result.unwrap().to_string(), "42");
}

#[test]
fn test_memory_u32_round_trip() {
    let _lock = MEM_TEST_LOCK.lock().unwrap();
    clear_simulated_memory();
    builtin_hr_memory_write_u32(vec![Value::Int(200), Value::Int(0xDEADBEEF)]).unwrap();
    let result = builtin_hr_memory_read_u32(vec![Value::Int(200)]);
    assert_eq!(result.unwrap().to_string(), "3735928559");
}

#[test]
fn test_gs_offset_u64_round_trip() {
    let _lock = MEM_TEST_LOCK.lock().unwrap();
    clear_simulated_memory();
    builtin_hr_set_gs_base(vec![Value::Int(0x380000)]).unwrap();
    builtin_hr_write_gs_offset_u64(vec![Value::Int(8), Value::Int(12345)]).unwrap();
    let result = builtin_hr_read_gs_offset_u64(vec![Value::Int(8)]);
    assert_eq!(result.unwrap().to_string(), "12345");
}
