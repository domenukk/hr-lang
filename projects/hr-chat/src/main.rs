//! 🏢 HR-Chat — Real-time Corporate Chat Platform
//!
//! Entry point for the HR-Chat application.
//! Supports HTTP server mode with WebSocket real-time messaging.

use hr_chat::{models::ChatState, server};

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.len() < 2 {
        print_usage();
        return;
    }

    match args[1].as_str() {
        "serve" => {
            let port = parse_port(&args);
            let state = ChatState::new();
            server::start_server(port, state);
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
                            "⚠️ Invalid port '{}' ({}), using default 8080",
                            port_str, err
                        );
                        return 8080;
                    }
                }
            }
        }
    }
    8080
}

fn print_usage() {
    println!("🏢 HR-Chat — Real-time Corporate Chat Platform");
    println!("═══════════════════════════════════════════════");
    println!();
    println!("Usage:");
    println!("  cargo run -- serve                Start server (port 8080)");
    println!("  cargo run -- serve --port 3000    Start server on custom port");
    println!("  cargo run -- help                 Show this help message");
    println!();
    println!("API Endpoints:");
    println!("  GET  /              Web chat client");
    println!("  GET  /api/rooms     List all rooms");
    println!("  GET  /api/users     List all users");
    println!("  POST /api/register  Register a new user");
    println!("  POST /api/send      Send a message");
    println!("  WS   /ws            WebSocket endpoint");
    println!();
    println!("Powered by HR-Lang 👔");
}
