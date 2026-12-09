//! Crate binding modules for HR-Lang hookups.
//!
//! Each submodule wraps an external Rust crate and registers its functions
//! with the `HookupRegistry`. To add a new crate binding:
//!
//! 1. Create `src/hookups/crates/your_crate.rs`
//! 2. Implement `pub fn register(registry: &mut HookupRegistry)`
//! 3. Add `mod your_crate;` here and call it from `register_all()`
//! 4. Add the crate to `Cargo.toml`
//! 5. Add a `[flings.your_crate]` entry in `hookups.toml`

pub mod md_tmpl;
pub mod regex_binding;

use super::HookupRegistry;

/// Registers all available crate bindings into the hookup registry.
pub fn register_all(registry: &mut HookupRegistry) {
    regex_binding::register(registry);
    md_tmpl::register(registry);
}
