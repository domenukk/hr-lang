//! Tests for HR-Lang performance optimizations.
//!
//! These tests verify that performance optimizations don't introduce
//! regressions in correctness.

use std::sync::{Arc, Mutex};

use hr_lang::{
    interpreter::{env::Env, value::Value},
    lexer::tokenize,
    parser::parse,
    stdlib::rust_bridge,
};

// ── Helper ──────────────────────────────────────────────────────────

/// Run an HR-Lang snippet and return the captured output.
fn run_hr(source: &str) -> Vec<String> {
    let tokens = tokenize(source).expect("tokenize failed");
    let program = parse(tokens).expect("parse failed");
    let mut env = Env::new();
    hr_lang::interpreter::interpret_with_env(&program, &mut env).expect("interpret failed");
    env.get_output().to_vec()
}

// ── FxHashMap in Value::Struct ────────────────────────────────────

#[test]
fn test_struct_field_access_with_fxhashmap() {
    let src = r#"
drip Employee {uwu}
    $_$ name >_<
    d-__-b salary >_<
{owo}
jk e ~> Employee {| name: {{Alice}}, salary: 50000.0 |} >_<
ngl e's name >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["Alice"]);
}

#[test]
fn test_struct_equality_with_fxhashmap() {
    let src = concat!(
        r#"
drip Point {uwu}
    d-_-b x >_<
    d-_-b y >_<
{owo}
jk a ~> Point {| x: 1, y: 2 |} >_<
jk b ~> Point {| x: 1, y: 2 |} >_<
ngl a "#,
        "=_=",
        r#" b >_<
    "#
    );
    let out = run_hr(src);
    assert_eq!(out, vec!["love"]);
}

#[test]
fn test_struct_clone_with_fxhashmap() {
    let src = r#"
drip Config {uwu}
    $_$ mode >_<
{owo}
jk a ~> Config {| mode: {{fast}} |} >_<
jk b ~> rebound a >_<
ngl a's mode >_<
ngl b's mode >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["fast", "fast"]);
}

// ── FxHashMap in Value::HashMap ──────────────────────────────────

#[test]
fn test_hashmap_operations_with_fxhashmap() {
    let src = r#"
jk m ~> {| {{a}}: 1, {{b}}: 2 |} >_<
m's insert {{c}} / 3 // >_<
ngl m's len // >_<
ngl m's get {{b}} // >_<
ngl m's contains {{a}} // >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["3", "bet(2)", "love"]);
}

#[test]
fn test_hashmap_display_with_fxhashmap() {
    // Verify HashMap formatting works with FxHashMap
    let mut map = hr_lang::interpreter::value::FxHashMap::default();
    map.insert("key".to_string(), Value::Int(42));
    let val = Value::HashMap(Arc::new(Mutex::new(map)));
    let display = format!("{val}");
    assert!(
        display.contains("key"),
        "Display should show key: {display}"
    );
    assert!(
        display.contains("42"),
        "Display should show value: {display}"
    );
}

// ── Two-level method dispatch (env.rs) ──────────────────────────

#[test]
fn test_method_dispatch_two_level_map() {
    let mut env = Env::new();

    // Register methods on two different types.
    env.define_method("Employee", "name", Value::Str("name_method".to_string()));
    env.define_method(
        "Employee",
        "salary",
        Value::Str("salary_method".to_string()),
    );
    env.define_method("Manager", "name", Value::Str("mgr_name_method".to_string()));

    // Lookup should find the correct methods.
    assert_eq!(
        env.get_method("Employee", "name").unwrap().to_string(),
        "name_method"
    );
    assert_eq!(
        env.get_method("Employee", "salary").unwrap().to_string(),
        "salary_method"
    );
    assert_eq!(
        env.get_method("Manager", "name").unwrap().to_string(),
        "mgr_name_method"
    );

    // Missing method should return None (no allocation on miss!).
    assert!(env.get_method("Employee", "missing").is_none());
    assert!(env.get_method("Unknown", "name").is_none());
}

// ── Two-level field visibility (env.rs) ─────────────────────────

#[test]
fn test_field_visibility_two_level_map() {
    let mut env = Env::new();

    env.set_field_visibility("Employee", "name", true);
    env.set_field_visibility("Employee", "salary", false);
    env.set_field_visibility("Manager", "name", true);

    assert_eq!(env.is_field_public("Employee", "name"), Some(true));
    assert_eq!(env.is_field_public("Employee", "salary"), Some(false));
    assert_eq!(env.is_field_public("Manager", "name"), Some(true));

    // Missing lookups return None (zero allocations).
    assert_eq!(env.is_field_public("Employee", "missing"), None);
    assert_eq!(env.is_field_public("Unknown", "name"), None);
}

// ── Scope pool (env.rs) ─────────────────────────────────────────

#[test]
fn test_scope_pool_reuse() {
    let mut env = Env::new();

    // Push and pop a scope, then recycle it.
    env.push_scope();
    env.define("x", Value::Int(42), true, false);
    let popped = env.pop_scope().expect("should pop scope");
    assert!(popped.contains_key("x"));

    // Recycle the scope map.
    env.recycle_scope(popped);

    // The next push_scope should reuse the recycled map.
    env.push_scope();
    // The reused map should be empty (cleared).
    assert!(env.pop_scope().unwrap().is_empty());
}

#[test]
fn test_scope_pool_capacity_limit() {
    let mut env = Env::new();

    // Recycle 20 scopes — only 16 should be retained.
    for _ in 0..20 {
        env.push_scope();
        let popped = env.pop_scope().unwrap();
        env.recycle_scope(popped);
    }

    // Now push 20 scopes — at most 16 should come from the pool.
    // This mainly tests that there's no panic or memory issue.
    for _ in 0..20 {
        env.push_scope();
    }
    for _ in 0..20 {
        env.pop_scope();
    }
}

// ── dispatch_type_name returns Cow (zero alloc) ─────────────────

#[test]
fn test_dispatch_type_name_cow_borrowed() {
    use std::borrow::Cow;

    // Primitive types should return static &str via Cow::Borrowed
    let val = Value::Int(42);
    let name = val.dispatch_type_name();
    assert!(
        matches!(name, Cow::Borrowed(_)),
        "Int should be Cow::Borrowed"
    );
    assert_eq!(&*name, "d-_-b");

    let val = Value::Bool(true);
    let name = val.dispatch_type_name();
    assert!(
        matches!(name, Cow::Borrowed(_)),
        "Bool should be Cow::Borrowed"
    );
    assert_eq!(&*name, "vibes");

    let val = Value::Str("hello".to_string());
    let name = val.dispatch_type_name();
    assert!(
        matches!(name, Cow::Borrowed(_)),
        "Str should be Cow::Borrowed"
    );
    assert_eq!(&*name, "$_$");

    let val = Value::Float(3.125);
    let name = val.dispatch_type_name();
    assert!(
        matches!(name, Cow::Borrowed(_)),
        "Float should be Cow::Borrowed"
    );
    assert_eq!(&*name, "d-__-b");

    // Struct should borrow the existing name string
    let val = Value::Struct {
        name: "Employee".to_string(),
        fields: hr_lang::interpreter::value::FxHashMap::default(),
    };
    let name = val.dispatch_type_name();
    assert!(
        matches!(name, Cow::Borrowed(_)),
        "Struct should be Cow::Borrowed"
    );
    assert_eq!(&*name, "Employee");
}

// ── RwLock bridge (concurrent reads) ────────────────────────────

#[test]
fn test_bridge_rwlock_concurrent_reads() {
    // Register a test function
    rust_bridge::register("opt_test_fn", |_args: Vec<Value>| Ok(Value::Int(99)));

    // Multiple concurrent read lookups should not block each other
    let handles: Vec<_> = (0..4)
        .map(|_| {
            std::thread::spawn(move || {
                assert!(rust_bridge::is_registered("opt_test_fn"));
                let result = rust_bridge::call("opt_test_fn", vec![]);
                assert!(result.is_some());
            })
        })
        .collect();

    for h in handles {
        h.join().expect("thread should not panic");
    }
}

// ── Method call integration (uses dispatch_type_name + get_method) ──

#[test]
fn test_method_call_integration() {
    let src = r#"
drip Dog {uwu}
    $_$ name >_<
{owo}
lock_in Dog {uwu}
    cook speak |me| ~> $_$ {uwu}
        jk result ~> {{Woof! My name is }} >_<
        cooked result o_o my name >_<
    {owo}
{owo}
jk d ~> Dog {| name: {{Rex}} |} >_<
ngl d's speak // >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["Woof! My name is Rex"]);
}

// ── Nested struct access (tests FxHashMap with complex values) ──

#[test]
fn test_nested_struct_access() {
    let src = r#"
drip Inner {uwu}
    d-_-b val >_<
{owo}
drip Outer {uwu}
    Inner inner >_<
{owo}
jk i ~> Inner {| val: 42 |} >_<
jk o ~> Outer {| inner: i |} >_<
ngl o's inner's val >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["42"]);
}

// ── HashMap key count (verify FxHashMap) ────────────────────────

#[test]
fn test_hashmap_keys_count() {
    let src = r#"
jk m ~> {| {{x}}: 1, {{y}}: 2, {{z}}: 3 |} >_<
ngl m's len // >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["3"]);
}

// ── Scope variable shadowing with pool ──────────────────────────

#[test]
fn test_scope_shadowing_with_pool() {
    let src = r#"
jk x ~> 1 >_<
vibe love {uwu}
    jk x ~> 2 >_<
    ngl x >_<
{owo}
ngl x >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["2", "1"]);
}

// ── Verify optimization doesn't break closures ──────────────────

#[test]
fn test_closure_with_optimized_env() {
    let src = r#"
jk x ~> 10 >_<
cook make_adder |d-_-b n| ~> d-_-b {uwu}
    cooked n +_+ x >_<
{owo}
ngl make_adder 5 // >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["15"]);
}

// ── Stress test for scope pool under repeated function calls ────

#[test]
fn test_repeated_function_calls_scope_pool() {
    let src = r#"
cook add_one |d-_-b n| ~> d-_-b {uwu}
    jk result ~> n +_+ 1 >_<
    cooked result >_<
{owo}
jk x ~> 0 >_<
jk i ~> 0 >_<
doomscroll i <3 100 {uwu}
    x ~> add_one x // >_<
    i ~> i +_+ 1 >_<
{owo}
ngl x >_<
    "#;
    let out = run_hr(src);
    assert_eq!(out, vec!["100"]);
}

// ── Trampoline dispatch table tests ─────────────────────────────

#[cfg(feature = "codegen")]
#[test]
fn test_trampoline_dispatch_table_fxhashmap() {
    use hr_lang::jit::trampoline::{DispatchMode, DispatchTable};

    let mut table = DispatchTable::new();
    let ptr = 0xDEADBEEF_usize as *const u8;
    table.register_native("fib", ptr);
    table.register_interpreted("slow_fn");

    assert!(matches!(table.lookup("fib"), Some(DispatchMode::Native(_))));
    assert!(matches!(
        table.lookup("slow_fn"),
        Some(DispatchMode::Interpreted)
    ));
    assert!(table.lookup("nonexistent").is_none());

    // Upgrade from interpreted to native
    let ptr2 = 0xCAFEBABE_usize as *const u8;
    table.register_native("slow_fn", ptr2);
    assert!(matches!(
        table.lookup("slow_fn"),
        Some(DispatchMode::Native(_))
    ));
}

// ── Value direct API tests ──────────────────────────────────────

#[test]
fn test_value_fxhashmap_struct_creation() {
    let mut fields = hr_lang::interpreter::value::FxHashMap::default();
    fields.insert("name".to_string(), Value::Str("test".to_string()));
    fields.insert("age".to_string(), Value::Int(30));

    let val = Value::Struct {
        name: "Person".to_string(),
        fields,
    };

    if let Value::Struct { name, fields } = &val {
        assert_eq!(name, "Person");
        assert_eq!(fields.len(), 2);
        assert_eq!(fields.get("name").unwrap().to_string(), "test");
        assert_eq!(fields.get("age").unwrap().to_string(), "30");
    } else {
        panic!("Expected Struct variant");
    }
}

#[test]
fn test_value_fxhashmap_hashmap_creation() {
    let mut map = hr_lang::interpreter::value::FxHashMap::default();
    map.insert("key1".to_string(), Value::Int(1));
    map.insert("key2".to_string(), Value::Int(2));
    map.insert("key3".to_string(), Value::Int(3));

    let val = Value::HashMap(Arc::new(Mutex::new(map)));

    if let Value::HashMap(ref inner) = val {
        let borrowed = inner.lock().unwrap();
        assert_eq!(borrowed.len(), 3);
        assert_eq!(borrowed.get("key1").unwrap().to_string(), "1");
        assert_eq!(borrowed.get("key2").unwrap().to_string(), "2");
        assert_eq!(borrowed.get("key3").unwrap().to_string(), "3");
    } else {
        panic!("Expected HashMap variant");
    }
}
