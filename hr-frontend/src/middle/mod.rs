//! Minimal middle-end subset (`OwnershipState`, `has_plot_armor`, `PARAM_SELF`,
//! `stan_pattern_matches`, and template/return-type desugaring) shared by `types`,
//! `consent`, and `borrow_checker` inside `hr-frontend` (`wasm32` and host targets).

pub mod desugar;

pub use desugar::{
    desugar_templates_and_normalize_types, infer_program_tagged_return_types,
    infer_tagged_return_type, lower_destructure_stmt, parse_template_interpolation_parts_with_span,
};

use crate::ast::types::HrType;

/// Self parameter identifier.
pub const PARAM_SELF: &str = "self";

/// Ownership state tracked by the static consent analyzer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnershipState {
    Owned,
    Ghosted,
    ConditionallyGhosted,
    Borrowed,
}

/// Returns true if `ty` has `PlotArmor` (`Copy` semantics).
pub fn has_plot_armor(ty: &HrType) -> bool {
    match ty {
        HrType::Int | HrType::Float | HrType::Bool | HrType::Char | HrType::Ref(..) => true,
        HrType::Tuple(elems) => elems.iter().all(has_plot_armor),
        _ => false,
    }
}

/// Checks if a `stan` target pattern matches a function name (`"*"`, `"prefix_*"`, or exact).
pub fn stan_pattern_matches(pattern: &str, name: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return name.starts_with(prefix);
    }
    pattern == name
}
