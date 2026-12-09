//! Rust embedding API for HR-Lang: value conversions ([`HrValue`], [`IntoHr`], [`FromHr`]),
//! stateful execution engine ([`HrEngine`]), and callable function handles ([`HrFunction`]).
//!
//! # Example
//!
//! ```rust
//! use hr_embed::HrEngine;
//!
//! let mut engine = HrEngine::new();
//! engine.bind("bonus", 12i64);
//! let total: i64 = engine
//!     .run_and_get("fr d-_-b total ~> 30 +_+ bonus >_<", "total")
//!     .expect("HR execution failed");
//! assert_eq!(total, 42);
//! ```

mod engine;
mod function;
mod value;

pub use engine::HrEngine;
pub use function::HrFunction;
pub use value::{FromHr, HrEmbedError, HrValue, IntoHr};
