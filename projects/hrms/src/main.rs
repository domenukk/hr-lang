//! 🏢 HRMS — HR Management System
//!
//! Entry point for the HRMS application.
//! Supports CLI mode and HTTP server mode.

use hrms::{cli_mode, models::HrmsState, web_server};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 2 {
        print_usage();
        return;
    }

    match args[1].as_str() {
        "cli" => {
            cli_mode::run_cli();
        }
        "serve" => {
            let port = parse_port(&args);
            let state = HrmsState::new();
            web_server::start_server(port, state);
        }
        "help" | "--help" | "-h" => {
            print_usage();
        }
        other => {
            eprintln!("❌ HR Policy Violation: Unknown mode '{}'\n", other);
            print_usage();
        }
    }
}

/// Parses the --port flag from command-line arguments.
fn parse_port(args: &[String]) -> u16 {
    for (i, arg) in args.iter().enumerate() {
        if arg == "--port" {
            if let Some(port_str) = args.get(i + 1) {
                match port_str.parse::<u16>() {
                    Ok(port) => return port,
                    Err(err) => {
                        eprintln!(
                            "⚠️ Invalid port '{}' ({}), using default 3000",
                            port_str, err
                        );
                        return 3000;
                    }
                }
            }
        }
    }
    3000
}

fn print_usage() {
    println!("🏢 HRMS — HR Management System");
    println!("═══════════════════════════════════════");
    println!();
    println!("Usage:");
    println!("  cargo run -- cli                  Start interactive CLI mode");
    println!("  cargo run -- serve                Start HTTP server (port 3000)");
    println!("  cargo run -- serve --port 8080    Start HTTP server on custom port");
    println!("  cargo run -- help                 Show this help message");
    println!();
    println!("Powered by HR-Lang 👔");
}
