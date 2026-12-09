use std::time::SystemTime;

fn main() {
    println!("=== HR-OS WASM Test Binary ===");

    // Test 1: Args
    let args: Vec<String> = std::env::args().collect();
    println!("[OK] args count: {}", args.len());

    // Test 2: Clock
    let now = SystemTime::now();
    println!("[OK] clock works: {:?}", now);

    // Test 3: Arithmetic
    let result = fibonacci(10);
    assert_eq!(result, 55, "fibonacci(10) should be 55");
    println!("[OK] fibonacci(10) = {}", result);

    // Test 4: String operations
    let runtime_label = "WASM";
    let os_label = "HR-OS";
    let greeting = format!("Hello from {runtime_label}, running on {os_label}!");
    assert!(!greeting.is_empty());
    println!("[OK] string formatting works: {}", greeting);

    // Test 5: Vec operations (heap allocation)
    let mut v: Vec<i32> = Vec::new();
    for i in 0..100 {
        v.push(i * i);
    }
    assert_eq!(v[10], 100);
    println!("[OK] heap allocation: vec[10] = {}", v[10]);

    // Test 6: Memory layout
    let boxed = Box::new(42u64);
    println!("[OK] box allocation works: {}", *boxed);

    println!("=== All {} tests passed ===", 6);
    std::process::exit(0);
}

fn fibonacci(n: u32) -> u64 {
    if n <= 1 {
        return n as u64;
    }
    let mut a: u64 = 0;
    let mut b: u64 = 1;
    for _ in 2..=n {
        let c = a + b;
        a = b;
        b = c;
    }
    b
}
