# Third-Party Notices

First-party code in this repository is dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE). Third-party notices for bare-metal HR-OS and its Servo integration are maintained in [github.com/domenukk/hr-os](https://github.com/domenukk/hr-os).

## Vendored In-Tree Crates & Offline Shims

The `#![no_std]` Cranelift crates and standalone `hr-gcc` toolchain include adaptations or minimal offline shims of the following open-source projects under their respective upstream licenses:

| Path | Upstream Project | License & Notice Files |
|------|------------------|------------------------|
| [`cranelift-control-nostd/`](cranelift-control-nostd/), [`cranelift-frontend-nostd/`](cranelift-frontend-nostd/) | Bytecode Alliance Wasmtime / Cranelift | `Apache-2.0 WITH LLVM-exception` ([`cranelift-control-nostd/LICENSE`](cranelift-control-nostd/LICENSE), [`cranelift-frontend-nostd/LICENSE`](cranelift-frontend-nostd/LICENSE)) |
| [`crates/hr-gcc/deps/colored/`](crates/hr-gcc/deps/colored/) | `colored` compatible clean-room offline ANSI terminal styling shim | `MIT OR Apache-2.0` ([`crates/hr-gcc/deps/colored/Cargo.toml`](crates/hr-gcc/deps/colored/Cargo.toml)) |
| [`crates/hr-gcc/deps/rustc-hash/`](crates/hr-gcc/deps/rustc-hash/) | `rustc-hash` compatible offline `FxHasher` implementation | `Apache-2.0 OR MIT` ([`crates/hr-gcc/deps/rustc-hash/Cargo.toml`](crates/hr-gcc/deps/rustc-hash/Cargo.toml)) |

## `#![no_std]` & Compiler Crate Dependencies

The `#![no_std]` and standalone toolchain crates ([`hr_wasm/`](hr_wasm/), [`hr-codegen-cl/`](hr-codegen-cl/), [`hr-frontend/`](hr-frontend/), [`runtime/`](runtime/), [`fuzz/`](fuzz/)) link the following upstream Rust crates:

| Crate | Purpose in HR-Lang | License |
|-------|--------------------|---------|
| `cranelift-codegen`, `wasmparser`, `target-lexicon` | `#![no_std]` WebAssembly validation and native `x86_64`/`AArch64` JIT code generation (`hr_wasm/`, `hr-codegen-cl/`) | `Apache-2.0 WITH LLVM-exception` |
| `md-tmpl` | `#![no_std]` typed frontmatter Markdown template engine (`hr_wasm/`, `hr-lang`, `runtime/`) | `MIT OR Apache-2.0` |
| `inkwell` / LLVM 18 (optional `--features codegen`) | Native LLVM 18 JIT and AOT compilation (`hr-lang`) | `Apache-2.0 WITH LLVM-exception` |
| `libafl`, `libafl_bolts` | Coverage-guided grammar and binary fuzzing (`fuzz/`) | `MIT OR Apache-2.0` |
| `hashbrown` | `#![no_std]` SwissTable hash maps (transitive via Cranelift / `wasmparser` in `hr_wasm/`, `hr-codegen-cl/`) | `MIT OR Apache-2.0` |
| `spin` | `#![no_std]` spin-based synchronization primitives (transitive in `hr_wasm/`) | `MIT` |
