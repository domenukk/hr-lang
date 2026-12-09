# hr-codegen-cl

`#![no_std]` Cranelift code generation backend for [HR-Lang](../README.md).

## Overview

`hr-codegen-cl` lowers statically checked HR-Lang ASTs from [`hr-frontend`](../hr-frontend/README.md) (`default-features = false`) directly into native `x86_64` and `AArch64` machine code via `cranelift-codegen` without requiring LLVM or `std`. Use it for lightweight embeddable JIT compilation or bare-metal in-kernel code generation in [HR-OS](https://github.com/domenukk/hr-os).

## Modules

| Path | Description |
|------|-------------|
| `src/lib.rs`, `src/desugar.rs` | Compiler entry point, target ISA setup, and AST preparation |
| `src/stmt.rs`, `src/expr_jit.rs`, `src/expr_helpers.rs` | Statement and expression lowering to Cranelift IR |
| `src/jit_abi.rs`, `src/jit_runtime.rs` | Native calling-convention signatures and freestanding runtime helpers |

## Build and Test

```bash
cargo test --manifest-path hr-codegen-cl/Cargo.toml -- --test-threads=2
```

## License

Dual-licensed under [`LICENSE-MIT`](../LICENSE-MIT) or [`LICENSE-APACHE`](../LICENSE-APACHE).
