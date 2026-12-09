//! Platform abstraction layer for HR-OS (`hr_wasm`).
//!
//! Dispatches at compile time between:
//! - Kernel-space (`not(feature = "userspace")`): `extern "C"` FFI resolved against `runtime_nostd`.
//! - Userspace (`feature = "userspace"`): inline `syscall` instructions on `x86_64` / `aarch64`.

#[cfg(not(all(feature = "userspace", target_os = "none")))]
mod kernel;
#[cfg(not(all(feature = "userspace", target_os = "none")))]
pub use kernel::*;

#[cfg(all(feature = "userspace", target_os = "none"))]
mod user;
#[cfg(all(feature = "userspace", target_os = "none"))]
pub use user::*;

#[cfg(all(feature = "userspace", not(target_os = "none")))]
pub mod user;
