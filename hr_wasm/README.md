# hr_wasm

`#![no_std]` WebAssembly validator, Cranelift `x86_64` / `AArch64` JIT compiler, and capability-sandboxed WASI Preview 1 / Preview 3 host runtime for [HR-OS](https://github.com/domenukk/hr-os) and POSIX userspace.

## Layout

| Path | Description |
|------|-------------|
| `src/translate/` | `wasmparser` validator and Cranelift IR translator (control flow, tables, bulk memory, SIMD, libcalls, and exceptions) |
| `src/runtime.rs`, `src/jit_buffer.rs`, `src/platform/` | Linear memory guard bounds, executable code buffers, trap recovery (`wasm_setjmp`), and bare-metal kernel (`kernel.rs`) vs syscall-based userspace (`user.rs`, `--features userspace`) backends |
| `src/wasi/`, `src/wasi_p3/` | Capability-checked (`caps.rs`) WASI Preview 1 (`fd_*`, `path_*`, `sock_*`, `clock_*`, `proc_exit`) and WASI Preview 3 async stream, filesystem, clock, random, template, socket, and HTTP adapters |
| `tests/` | End-to-end WASI HTTP/1.1 loopback (`wasi_loopback_e2e.rs`) and Cranelift translation test suites |

## Build and Test

Install the `wasm32-wasip1` target (`rustup target add wasm32-wasip1`) before rebuilding the WASI fixture binaries:

```bash
(cd wasm_test_bin && cargo build --release --target wasm32-wasip1)
(cd wasm_webserver && cargo build --release --target wasm32-wasip1)
cargo test --manifest-path hr_wasm/Cargo.toml -- --test-threads=2
cargo check --manifest-path hr_wasm/Cargo.toml --features userspace
```

## License

Dual-licensed under [`LICENSE-MIT`](../LICENSE-MIT) or [`LICENSE-APACHE`](../LICENSE-APACHE).
