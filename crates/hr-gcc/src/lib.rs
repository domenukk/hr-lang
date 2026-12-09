//! Standalone zero-dependency HR-Lang frontend and `libgccjit` native / Motorola 68000 compiler.

extern crate alloc;
pub(crate) use ::colored;
pub(crate) use ::rustc_hash;

pub mod ast;
pub mod borrow_checker;
pub mod consent;
pub mod error;
pub mod formatter;
pub mod gcc;
pub mod lexer;
pub mod middle;
pub mod mir;
pub mod optimizer;
pub mod parser;
pub mod resolver;
pub mod span;
pub mod types;
