//! 📊 In-process benchmarks for HRMS web server handlers.
//!
//! Measures the core handler logic without network overhead.
//! Run with: cargo bench -p hrms

use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use hrms::{
    models::HrmsState,
    web_server::{http_response, parse_request, route_request},
};

const WARMUP_ITERS: usize = 100;
const BENCH_ITERS: usize = 10_000;

/// Populate state with N employees for realistic benchmarks.
fn make_state(n_employees: usize) -> Arc<Mutex<HrmsState>> {
    let mut state = HrmsState::new();
    let departments = ["Engineering", "HR", "Finance", "Marketing", "Operations"];
    let roles = ["Engineer", "Manager", "Analyst", "Director", "Coordinator"];
    for i in 0..n_employees {
        state
            .add_employee(
                format!("Bench Employee {}", i),
                roles[i % roles.len()].to_string(),
                departments[i % departments.len()].to_string(),
                60000.0 + (i as f64) * 500.0,
            )
            .expect("seed benchmark employee");
    }
    Arc::new(Mutex::new(state))
}

/// Run a closure for warmup + timed iterations and print results.
fn bench<R>(name: &str, mut f: impl FnMut() -> R) {
    for _ in 0..WARMUP_ITERS {
        std::hint::black_box(f());
    }

    let start = Instant::now();
    for _ in 0..BENCH_ITERS {
        std::hint::black_box(f());
    }
    let elapsed = start.elapsed();
    let per_iter_ns = elapsed.as_nanos() as f64 / BENCH_ITERS as f64;

    println!(
        "  {:<35} {:>10.0} ns/iter  ({:>8.1} µs/iter, {:>8.1} ops/s)",
        name,
        per_iter_ns,
        per_iter_ns / 1000.0,
        1_000_000_000.0 / per_iter_ns,
    );
}

fn main() {
    println!("📊 HRMS Web Server Benchmarks");
    println!("═══════════════════════════════════════");
    println!(
        "  Warmup: {} iters, Bench: {} iters\n",
        WARMUP_ITERS, BENCH_ITERS
    );

    // -- Small state (empty) --
    println!("  [Empty state - 0 employees]");
    let state_empty = make_state(0);
    bench("GET / (dashboard, empty)", || {
        route_request("GET", "/", "", &state_empty)
    });
    bench("GET /api/employees (empty)", || {
        route_request("GET", "/api/employees", "", &state_empty)
    });
    bench("GET /api/departments (empty)", || {
        route_request("GET", "/api/departments", "", &state_empty)
    });
    bench("GET /api/payroll (empty)", || {
        route_request("GET", "/api/payroll", "", &state_empty)
    });
    bench("404 handler", || {
        route_request("GET", "/nonexistent", "", &state_empty)
    });

    println!();

    // -- Medium state (100 employees) --
    println!("  [Medium state - 100 employees]");
    let state_100 = make_state(100);
    bench("GET / (dashboard, 100 emp)", || {
        route_request("GET", "/", "", &state_100)
    });
    bench("GET /api/employees (100 emp)", || {
        route_request("GET", "/api/employees", "", &state_100)
    });
    bench("GET /api/payroll (100 emp)", || {
        route_request("GET", "/api/payroll", "", &state_100)
    });

    println!();

    // -- Large state (1000 employees) --
    println!("  [Large state - 1000 employees]");
    let state_1k = make_state(1000);
    bench("GET / (dashboard, 1000 emp)", || {
        route_request("GET", "/", "", &state_1k)
    });
    bench("GET /api/employees (1000 emp)", || {
        route_request("GET", "/api/employees", "", &state_1k)
    });
    bench("GET /api/payroll (1000 emp)", || {
        route_request("GET", "/api/payroll", "", &state_1k)
    });

    println!();

    // -- POST handler --
    println!("  [POST /api/employees]");
    let state_post = make_state(0);
    let body =
        r#"{"name":"Bench Hire","role":"Engineer","department":"Engineering","salary":90000.0}"#;
    bench("POST /api/employees (add)", || {
        route_request("POST", "/api/employees", body, &state_post)
    });

    println!();

    // -- HTTP parsing --
    println!("  [HTTP parsing]");
    let raw_get =
        "GET /api/employees HTTP/1.1\r\nHost: localhost\r\nAccept: application/json\r\n\r\n";
    bench("parse_request (GET)", || parse_request(raw_get));
    let raw_post = "POST /api/employees HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 80\r\n\r\n{\"name\":\"X\",\"role\":\"Y\",\"department\":\"Engineering\",\"salary\":50000}";
    bench("parse_request (POST w/ body)", || parse_request(raw_post));

    println!();

    // -- Response construction --
    println!("  [Response construction]");
    let big_body = "x".repeat(10_000);
    bench("http_response (small body)", || {
        http_response(200, "text/html", "Hello, HR!")
    });
    bench("http_response (10KB body)", || {
        http_response(200, "application/json", &big_body)
    });

    println!("\n✅ Benchmarks complete.");
}
