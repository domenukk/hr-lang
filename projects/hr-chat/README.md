# hr-chat

Rust HTTP and WebSocket chat server with room logic, moderation filters, and message formatting scripted in [HR-Lang](../../README.md) (`hr/*.hr`).

## Layout

| Path | Description |
|------|-------------|
| `src/main.rs` | CLI entry point (`serve`, `help`) |
| `src/server/` | TCP listener, HTTP route handlers, and WebSocket loop |
| `src/websocket.rs` | WebSocket handshake and frame codec |
| `src/router.rs` | Route table and request dispatch |
| `src/auth.rs` | Bearer token generation and validation |
| `src/models.rs` | Room, user, message, and notification types |
| `src/hr_engine.rs` | Rust-to-HR-Lang interpreter bridge |
| `src/persistence.rs` | JSON state persistence |
| `hr/*.hr` | HR-Lang chat scripts |

## Usage

```bash
cargo run -p hr-chat -- serve --port 8080
cargo test -p hr-chat -- --test-threads=2
```

## License

Dual-licensed under [`LICENSE-MIT`](../../LICENSE-MIT) or [`LICENSE-APACHE`](../../LICENSE-APACHE).
