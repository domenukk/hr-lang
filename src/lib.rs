//! HR-Lang compiler, static analyzer, interpreter, multi-backend code generator,
//! and interactive theorem prover.
//!
//! # Compiler Pipeline
//!
//! ```rust
//! use hr_lang::{borrow_checker, consent, interpreter, lexer, parser, types};
//!
//! let src = "cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}\nngl (add 20 / 22 //) >_<";
//! let tokens = lexer::tokenize(src).expect("lex failed");
//! let program = parser::parse(tokens).expect("parse failed");
//! types::check(&program).expect("type check failed");
//! consent::check_consent(&program).expect("consent check failed");
//! borrow_checker::check_program(&program).expect("borrow check failed");
//! let mut env = interpreter::env::Env::new();
//! interpreter::interpret_with_env(&program, &mut env).expect("eval failed");
//! assert_eq!(env.get_output(), &["42"]);
//! ```

extern crate alloc;
pub(crate) use ::colored;
pub(crate) use ::rustc_hash;

pub mod ast;
pub mod borrow_checker;
pub mod cli;
#[cfg(feature = "codegen")]
pub mod codegen;
pub mod consent;
pub mod error;
pub mod formatter;
pub mod gcc;
pub mod hookups;
pub mod interpreter;
pub mod itp;
#[cfg(any(feature = "codegen", feature = "cit-jit"))]
pub mod jit;
pub mod lexer;
pub mod linter;
#[cfg(feature = "lsp")]
pub mod lsp;
pub mod middle;
pub mod mir;
pub mod optimizer;
pub mod parser;
pub mod resolver;
pub mod span;
pub mod stdlib;
pub mod types;
pub mod wasm_codegen;

/// Re-exported compile-time template validation macros (`--features templates-macros`).
#[cfg(feature = "templates-macros")]
pub use md_tmpl_macros;
