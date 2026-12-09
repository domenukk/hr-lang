# libhr_common

Zero-dependency `#![no_std]` library defining the shared syscall ABI, physical memory layout, IPC/capability constants, and low-level primitives for [HR-OS](https://github.com/domenukk/hr-os) (`hr_wasm`, bare-metal runtimes) and host tooling.

## Modules

| File | Description |
|------|-------------|
| `src/kernel_layout.rs` | Single Source of Truth for physical kernel table addresses (`[8 MiB .. 26 MiB)`), buddy pool, Ring-3 / `EL0t` layout, capability/port struct offsets, and `CPU_SEC_*` attestation flags (`0x3FF`). |
| `src/syscall.rs`, `src/vmo.rs`, `src/ioring.rs` | Canonical syscall numbers, VMO permission/loan descriptors, and lockless `io_uring` SQE/CQE layouts. |
| `src/mem.rs`, `src/str.rs`, `src/http.rs` | Freestanding byte/memory helpers, bounded C-string routines, and HTTP header/request utilities. |

## Usage

Disable default features (`std`) when linking into `#![no_std]` bare-metal crates:

```toml
[dependencies]
libhr_common = { version = "0.1.0", default-features = false }
```

```bash
cargo test -p libhr_common -- --test-threads=2
```

## License

Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE).
