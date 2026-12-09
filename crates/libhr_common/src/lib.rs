//! libhr_common: Shared common definitions, constants, and utilities for HR-OS.

#![cfg_attr(any(not(feature = "std"), target_os = "none"), no_std)]

extern crate alloc;

pub mod gpu;
pub mod http;
pub mod ioring;
pub mod kernel_layout;
pub mod mem;
pub mod str;
pub mod syscall;
pub mod vmo;

pub use gpu::*;
pub use http::*;
pub use ioring::*;
pub use kernel_layout::*;
pub use mem::*;
pub use str::*;
pub use syscall::*;
pub use vmo::*;

#[cfg(test)]
mod tests;
