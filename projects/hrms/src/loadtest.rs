//! 🔥 HRMS Load Tester
//!
//! Drives HTTP traffic against a running HRMS server to generate load
//! for profiling with `perf record` / `flamegraph`.
//!
//! Usage:
//!   `cargo run -p hrms --profile profiling --bin hrms-loadtest -- [OPTIONS]`
//!
//! Options:
//!   --host HOST       Server host (default: 127.0.0.1)
//!   --port PORT       Server port (default: 3000)
//!   --threads N       Concurrent threads (default: 4)
//!   --requests N      Total requests per thread (default: 5000)
//!   --seed-employees  Seed N employees via POST before load test (default: 50)

use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Barrier,
    },
    time::{Duration, Instant},
};

/// Parsed CLI configuration for the load test.
struct Config {
    host: String,
    port: u16,
    threads: usize,
    requests_per_thread: usize,
    seed_employees: usize,
}

fn parse_flag_value<T: std::str::FromStr>(args: &[String], idx: usize, flag: &str) -> T
where
    T::Err: std::fmt::Display,
{
    let Some(raw) = args.get(idx) else {
        eprintln!("Missing value for {flag}");
        print_usage();
        std::process::exit(1);
    };
    match raw.parse::<T>() {
        Ok(val) => val,
        Err(err) => {
            eprintln!("Invalid value '{raw}' for {flag}: {err}");
            print_usage();
            std::process::exit(1);
        }
    }
}

impl Config {
    fn parse() -> Self {
        let args: Vec<String> = std::env::args().collect();
        let mut cfg = Config {
            host: "127.0.0.1".to_string(),
            port: 3000,
            threads: 4,
            requests_per_thread: 5000,
            seed_employees: 50,
        };
        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--host" => {
                    i += 1;
                    let Some(host) = args.get(i) else {
                        eprintln!("Missing value for --host");
                        print_usage();
                        std::process::exit(1);
                    };
                    cfg.host = host.clone();
                }
                "--port" => {
                    i += 1;
                    cfg.port = parse_flag_value(&args, i, "--port");
                }
                "--threads" => {
                    i += 1;
                    cfg.threads = parse_flag_value(&args, i, "--threads");
                }
                "--requests" => {
                    i += 1;
                    cfg.requests_per_thread = parse_flag_value(&args, i, "--requests");
                }
                "--seed-employees" => {
                    i += 1;
                    cfg.seed_employees = parse_flag_value(&args, i, "--seed-employees");
                }
                "--help" | "-h" => {
                    print_usage();
                    std::process::exit(0);
                }
                _ => {
                    eprintln!("Unknown arg: {}", args[i]);
                    print_usage();
                    std::process::exit(1);
                }
            }
            i += 1;
        }
        cfg
    }

    fn addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

fn print_usage() {
    println!("🔥 HRMS Load Tester");
    println!("Usage: hrms-loadtest [OPTIONS]");
    println!();
    println!("Options:");
    println!("  --host HOST            Server host (default: 127.0.0.1)");
    println!("  --port PORT            Server port (default: 3000)");
    println!("  --threads N            Concurrent threads (default: 4)");
    println!("  --requests N           Requests per thread (default: 5000)");
    println!("  --seed-employees N     Seed N employees first (default: 50)");
}

/// Sends a raw HTTP request and reads the response status line.
fn http_request(addr: &str, request: &str) -> Result<u16, String> {
    let mut stream = TcpStream::connect(addr).map_err(|e| format!("connect: {e}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| format!("set timeout: {e}"))?;
    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("write: {e}"))?;
    stream.flush().map_err(|e| format!("flush: {e}"))?;

    let mut buf = [0u8; 4096];
    let n = stream.read(&mut buf).map_err(|e| format!("read: {e}"))?;
    let response = String::from_utf8_lossy(&buf[..n]);

    // Parse status code from "HTTP/1.1 200 OK"
    let status_token = response
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| format!("bad response: {}", &response[..response.len().min(80)]))?;
    status_token
        .parse::<u16>()
        .map_err(|err| format!("invalid HTTP status '{}': {}", status_token, err))
}

/// Seeds the server with test employees via POST requests.
fn seed_employees(addr: &str, count: usize) {
    println!("🌱 Seeding {} employees...", count);
    let departments = ["Engineering", "HR", "Finance", "Marketing", "Operations"];
    let roles = ["Engineer", "Manager", "Analyst", "Director", "Coordinator"];
    let mut success = 0u32;
    let mut fail = 0u32;

    for i in 0..count {
        let dept = departments[i % departments.len()];
        let role = roles[i % roles.len()];
        let salary = 60000.0 + (i as f64) * 1000.0;
        let body = format!(
            r#"{{"name":"LoadTest Employee {}","role":"{}","department":"{}","salary":{}}}"#,
            i, role, dept, salary
        );
        let request = format!(
            "POST /api/employees HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        match http_request(addr, &request) {
            Ok(201) => success += 1,
            Ok(code) => {
                eprintln!("  ⚠️  Seed #{}: unexpected status {}", i, code);
                fail += 1;
            }
            Err(e) => {
                eprintln!("  ❌ Seed #{}: {}", i, e);
                fail += 1;
            }
        }
    }
    println!("  ✅ Seeded: {} ok, {} failed\n", success, fail);
}

/// The endpoints we cycle through during the load test.
const ENDPOINTS: &[(&str, &str)] = &[
    ("GET", "/"),
    ("GET", "/api/employees"),
    ("GET", "/api/departments"),
    ("GET", "/api/payroll"),
];

fn main() {
    let cfg = Config::parse();
    let addr = cfg.addr();

    println!("🔥 HRMS Load Tester");
    println!("═══════════════════════════════════════");
    println!("  Target:    {}", addr);
    println!("  Threads:   {}", cfg.threads);
    println!(
        "  Requests:  {} per thread ({} total)",
        cfg.requests_per_thread,
        cfg.threads * cfg.requests_per_thread
    );
    println!();

    // Quick connectivity check
    let check_req = "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    match http_request(&addr, check_req) {
        Ok(200) => println!("✅ Server is reachable\n"),
        Ok(code) => println!("⚠️  Server responded with {} (continuing anyway)\n", code),
        Err(e) => {
            eprintln!("❌ Cannot reach server at {}: {}", addr, e);
            eprintln!("   Start the server first: cargo run -p hrms --profile profiling -- serve --port {}", cfg.port);
            std::process::exit(1);
        }
    }

    // Seed employees
    if cfg.seed_employees > 0 {
        seed_employees(&addr, cfg.seed_employees);
    }

    // Run load test
    let total_ok = Arc::new(AtomicU64::new(0));
    let total_err = Arc::new(AtomicU64::new(0));
    let total_latency_us = Arc::new(AtomicU64::new(0));
    let barrier = Arc::new(Barrier::new(cfg.threads + 1));

    let mut handles = Vec::new();
    for tid in 0..cfg.threads {
        let addr = addr.clone();
        let ok = Arc::clone(&total_ok);
        let err = Arc::clone(&total_err);
        let lat = Arc::clone(&total_latency_us);
        let bar = Arc::clone(&barrier);
        let n = cfg.requests_per_thread;

        handles.push(std::thread::spawn(move || {
            bar.wait(); // synchronize start
            for i in 0..n {
                let (method, path) = ENDPOINTS[i % ENDPOINTS.len()];
                let req = format!(
                    "{} {} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                    method, path
                );
                let start = Instant::now();
                match http_request(&addr, &req) {
                    Ok(_) => {
                        ok.fetch_add(1, Ordering::Relaxed);
                        lat.fetch_add(start.elapsed().as_micros() as u64, Ordering::Relaxed);
                    }
                    Err(e) => {
                        err.fetch_add(1, Ordering::Relaxed);
                        if i < 3 {
                            eprintln!("  [T{}] Error: {}", tid, e);
                        }
                    }
                }
            }
        }));
    }

    println!("🚀 Starting load test...");
    let wall_start = Instant::now();
    barrier.wait(); // release all threads

    for h in handles {
        h.join().expect("thread panicked");
    }
    let wall_elapsed = wall_start.elapsed();

    let ok = total_ok.load(Ordering::Relaxed);
    let err = total_err.load(Ordering::Relaxed);
    let lat_us = total_latency_us.load(Ordering::Relaxed);
    let total = ok + err;
    let rps = if wall_elapsed.as_secs_f64() > 0.0 {
        total as f64 / wall_elapsed.as_secs_f64()
    } else {
        0.0
    };
    let mut avg_latency_us = 0u64;
    if let Some(avg) = lat_us.checked_div(ok) {
        avg_latency_us = avg;
    }

    println!();
    println!("📊 Results");
    println!("═══════════════════════════════════════");
    println!("  Total requests:  {}", total);
    println!("  Successful:      {}", ok);
    println!("  Failed:          {}", err);
    println!("  Wall time:       {:.2}s", wall_elapsed.as_secs_f64());
    println!("  Throughput:      {:.1} req/s", rps);
    println!(
        "  Avg latency:     {}µs ({:.2}ms)",
        avg_latency_us,
        avg_latency_us as f64 / 1000.0
    );
    println!();
}
