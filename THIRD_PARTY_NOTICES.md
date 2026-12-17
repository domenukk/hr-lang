# Third-Party Notices

First-party code in this repository is dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE). Third-party notices for bare-metal HR-OS and its Servo integration are maintained in [github.com/domenukk/hr-os](https://github.com/domenukk/hr-os).

All Rust crate dependencies resolve directly from upstream `crates.io` with zero vendored third-party crates or `[patch]` overrides.

## Key Upstream Crate Dependencies

| Crate | Purpose in HR-Lang | License |
|-------|--------------------|---------|
| `cit` | Pure-Rust W^X / CFI Tier-1 JIT execution runtime (optional `--features cit-jit`) | `MIT OR Apache-2.0` |
| `cranelift-codegen`, `cranelift-frontend`, `cranelift-control`, `wasmparser`, `target-lexicon` | `#![no_std]` WebAssembly validation and native `x86_64`/`AArch64` JIT code generation (`hr_wasm/`, `hr-codegen-cl/`, `--features cit-jit`) | `Apache-2.0 WITH LLVM-exception` |
| `md-tmpl` | `#![no_std]` typed frontmatter Markdown template engine (`hr_wasm/`, `hr-lang`, `runtime/`) | `MIT OR Apache-2.0` |
| `inkwell` / LLVM 21 (optional `--features codegen`) | Native LLVM 21 JIT and AOT compilation (`hr-lang`) | `Apache-2.0 WITH LLVM-exception` |
| `rustc-hash`, `colored` | Fast deterministic hashing (`FxHasher`) and terminal diagnostic colors | `MIT OR Apache-2.0` |
| `libafl`, `libafl_bolts` | Coverage-guided grammar and binary fuzzing (`fuzz/`) | `MIT OR Apache-2.0` |
| `hashbrown` | `#![no_std]` SwissTable hash maps (transitive via Cranelift / `wasmparser` / `cit`) | `MIT OR Apache-2.0` |
| `spin` | `#![no_std]` spin-based synchronization primitives (transitive in `hr_wasm/`) | `MIT` |
