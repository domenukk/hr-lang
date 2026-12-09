# hr-frontend

`#![no_std]`-compatible frontend, formatter, and WebAssembly compiler for [HR-Lang](../README.md).

## Overview

`hr-frontend` packages the complete HR-Lang static pipeline—lexer, parser, desugarer, type checker, consent checker, CFG non-lexical lifetime borrow checker, AST optimizer, source formatter, and WebAssembly bytecode emitter—with zero host OS dependencies. Use it as a `#![no_std]` Rust library (`default-features = false`, e.g. with [`hr-codegen-cl`](../hr-codegen-cl/README.md)) or compile it to `wasm32-unknown-unknown` (`hr_frontend.wasm`) for browser playgrounds and in-OS compilation (`HR-Code 6.0`).

## Prerequisites

- Stable Rust toolchain (`1.87+`, plus `rustup target add wasm32-unknown-unknown` when building `hr_frontend.wasm`).
- `node` (Node.js 18+) on `PATH` for the end-to-end WebAssembly execution unit tests (no LLVM or `libgccjit` required).

## Build and Test

```bash
# Run host unit tests
cargo test --manifest-path hr-frontend/Cargo.toml -- --test-threads=2

# Compile to a standalone WebAssembly module
cargo rustc --lib --crate-type cdylib \
  --manifest-path hr-frontend/Cargo.toml \
  --target wasm32-unknown-unknown --release
```

## Exported WebAssembly C ABI

- `hr_wasm_alloc(size: usize) -> *mut u8` / `hr_wasm_free()`: Allocate and reset the linear-memory input buffer.
- `hr_wasm_compile_source(src_ptr: *const u8, src_len: usize) -> u32`: Run full static checking, optimization, and Wasm code generation (`1` on success, `0` on error).
- `hr_wasm_format_source(src_ptr: *const u8, src_len: usize) -> u32`: Format HR-Lang source code in memory (`1` on success, `0` on syntax error).
- `hr_wasm_get_output_ptr() -> *const u8` / `hr_wasm_get_output_len() -> usize`: Read emitted `.wasm` bytes or formatted UTF-8 source text.
- `hr_wasm_get_report_ptr() -> *const u8` / `hr_wasm_get_report_len() -> usize`: Read the structured UTF-8 JSON compilation and diagnostic report.

## License

Dual-licensed under [`LICENSE-MIT`](../LICENSE-MIT) or [`LICENSE-APACHE`](../LICENSE-APACHE).
