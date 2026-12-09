//! HR-OS WebAssembly JIT Compiler and WASI Runtime
//!
//! Translates WebAssembly modules to native machine code via Cranelift,
//! and provides WASI host function implementations backed by HR-OS
//! platform primitives.
//!
//! # Build Modes
//!
//! - **Kernel-space** (default): Links against `runtime_nostd` for direct
//!   hardware access. WASM runs in Ring 0 with kernel privileges.
//!
//! - **Userspace** (`--features userspace`): Uses syscalls for all I/O.
//!   WASM runs in Ring 3 as a normal process, sharing the same
//!   infrastructure as HR-lang binaries.
//!
//! # Architecture
//!
//! ```text
//! ┌─────────────┐     ┌──────────────┐     ┌───────────────┐
//! │  .wasm file  │ ──▶ │  translate.rs │ ──▶ │ Cranelift IR  │
//! └─────────────┘     │ (wasmparser)  │     │  → native x86 │
//!                      └──────────────┘     └───────────────┘
//!                             │                      │
//!                     ┌──────────────┐       ┌──────────────┐
//!                     │   wasi.rs     │ ◀──  │  runtime.rs   │
//!                     │ host functions│       │ load + exec   │
//!                     └──────────────┘       └──────────────┘
//!                             │
//!                     ┌──────────────┐
//!                     │  platform    │  ← selected at compile time:
//!                     │              │     kernel: extern "C" FFI
//!                     │              │     user:   inline syscalls
//!                     └──────────────┘
//! ```

#![no_std]

extern crate alloc;

// Platform backend: kernel-space (extern "C" FFI) or userspace (syscalls)
pub mod platform;

// Userspace allocator (brk-based, with working free; also compiled under `test` for unit tests)
#[cfg(any(feature = "userspace", test))]
pub mod alloc_user;

mod jit_buffer;
pub mod runtime;
pub mod translate;
pub mod wasi;
pub mod wasi_p3;
