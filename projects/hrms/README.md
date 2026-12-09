# hrms

Rust CLI and HTTP management service embedding [HR-Lang](../../README.md) (`src/hr_files/*.hr`) for employee validation, department rules, permissions, onboarding, analytics, and payroll calculations.

## Layout

| Path | Description |
|------|-------------|
| `src/main.rs`, `src/cli_mode.rs`, `src/web_server.rs` | CLI entry point (`cli`, `serve`, `help`), interactive shell, and HTTP server |
| `src/hr_engine.rs`, `src/hr_files/*.hr` | Rust-to-HR-Lang evaluation bridge and domain scripts |
| `src/models.rs`, `src/persistence.rs`, `src/audit.rs` | Typed state models, persistence layer, and audit log |
| `src/loadtest.rs` | Concurrent HTTP load-testing binary (`hrms-loadtest`) |

## Usage

```bash
# Interactive CLI
cargo run -p hrms --bin hrms -- cli

# HTTP server (default port 3000)
cargo run -p hrms --bin hrms -- serve --port 3000

# Run tests and optional load-test driver
cargo test -p hrms -- --test-threads=2
cargo run --release -p hrms --bin hrms-loadtest
```

## License

Dual-licensed under [`LICENSE-MIT`](../../LICENSE-MIT) or [`LICENSE-APACHE`](../../LICENSE-APACHE).
