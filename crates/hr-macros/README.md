# hr-macros

Procedural macros (`hr!`, `hr_eval!`, `hr_fn!`) for embedding compile-time validated [HR-Lang](https://github.com/domenukk/hr-lang) code inside Rust crates alongside [`hr-embed`](https://docs.rs/hr-embed).

## Usage

```toml
[dependencies]
hr-embed = "0.1.0"
hr-macros = "0.1.0"
```

```bash
cargo test -p hr-macros -- --test-threads=2
```

## License

Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE).
