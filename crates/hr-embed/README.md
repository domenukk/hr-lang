# hr-embed & hr-macros

Rust embedding engine (`hr-embed`) and compile-time procedural macros (`hr-macros`) for [HR-Lang](https://github.com/domenukk/hr-lang).

## Components

| Crate | Exports | Description |
|-------|---------|-------------|
| `hr-embed` | `HrEngine`, `HrFunction`, `HrValue`, `IntoHr`, `FromHr`, `HrEmbedError` | Bind Rust values into HR scope, register Rust callbacks (`register_fn`), run statically verified `.hr` code in the interpreter or LLVM JIT (`--features codegen`), and extract typed results. |
| `hr-macros` | `hr!`, `hr_eval!`, `hr_fn!` | Lex and parse inline HR-Lang blocks at compile time and emit `HrEngine` / `HrFunction` calls. |

## Usage

```toml
[dependencies]
hr-embed = "0.1.0"
hr-macros = "0.1.0"
```

```bash
cargo test -p hr-embed -p hr-macros -- --test-threads=2
cargo test -p hr-embed --features codegen -- --test-threads=2
(cd examples/embed-demo && cargo run)
```

## License

Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE).
