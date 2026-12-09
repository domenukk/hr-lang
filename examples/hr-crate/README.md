# hr-crate

Example Rust crate demonstrating compile-time [HR-Lang](../../README.md) `.hr` validation in [`build.rs`](build.rs) and generated Rust bindings.

## How It Works

During `cargo build`, [`build.rs`](build.rs):

1. Scans `src/hr_files/` for `.hr` scripts.
2. Runs the HR-Lang lexer and parser on each file and fails the build on syntax errors.
3. Emits `hr_bindings.rs` in `OUT_DIR` defining `pub fn hr_run_<name>() -> Result<Vec<String>, String>`.

## Usage

```bash
cd examples/hr-crate
cargo test -- --test-threads=2
```

## License

Dual-licensed under [`LICENSE-MIT`](../../LICENSE-MIT) or [`LICENSE-APACHE`](../../LICENSE-APACHE).
