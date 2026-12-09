# hr-nginx

HTTP/1.1 web server written in [HR-Lang](../../README.md) (`server.hr`).

## Layout

| Path | Description |
|------|-------------|
| `server.hr` | HTTP/1.1 request parser, router, static file handler, rate limiter, and JSON API |
| `server.conf` | Default host, port, document root, and rate-limit configuration |
| `www/` | Static HTML and CSS assets |

## Usage

```bash
# Type-check and consent-check
cargo run --release -- check projects/hr-nginx/server.hr

# Run in the interpreter
cargo run --release -- run projects/hr-nginx/server.hr

# Compile to a native binary (LLVM 18 -O3)
cargo run --release --features codegen -- build projects/hr-nginx/server.hr -o /tmp/hr-nginx
```

## License

Dual-licensed under [`LICENSE-MIT`](../../LICENSE-MIT) or [`LICENSE-APACHE`](../../LICENSE-APACHE).
