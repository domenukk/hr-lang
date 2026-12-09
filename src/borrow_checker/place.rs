use alloc::string::String;
use core::fmt;

use crate::ast::{types::HrType, Param, Stmt};

/// Zero-clone view over either a contiguous `&[Stmt]` body or gathered `&[&Stmt]` top-level statements.
#[derive(Clone, Copy)]
pub(crate) enum BodyRef<'a> {
    Slice(&'a [Stmt]),
    Refs(&'a [&'a Stmt]),
}

impl<'a> BodyRef<'a> {
    #[inline]
    pub(crate) fn len(self) -> usize {
        match self {
            Self::Slice(s) => s.len(),
            Self::Refs(r) => r.len(),
        }
    }
}

/// Borrowed function signature and body components for zero-clone CFG construction.
#[derive(Clone, Copy)]
pub(crate) struct CfgFnParts<'a> {
    pub(crate) params: &'a [Param],
    pub(crate) return_type: Option<&'a HrType>,
    pub(crate) fn_type_params: &'a [String],
    pub(crate) body: BodyRef<'a>,
}

/// A projection onto a sub-place (field access, constant index/tuple element, map entry, or dereference).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Projection {
    /// Field of a struct, record, or possessive tuple index: `place.field`
    Field(String),
    /// Constant non-negative index into a tuple or array: `place[index]` (`place@0`)
    Index(i64),
    /// Wildcard HashMap entry projection (`m@k`): conflicts with EVERY key/entry on `m`
    /// while remaining disjoint from sibling struct fields (e.g., `s.map[*]` vs `s.other`).
    MapEntry,
    /// Dereference of a reference: `*place`
    Deref,
}

impl Projection {
    /// Returns true if two projection segments refer to the exact same sub-element step,
    /// including canonical equivalence between tuple `@0` (`Index(0)`) and `'s 0` (`Field("0")`),
    /// and wildcard conflict between any `MapEntry` and `Index`.
    pub fn same_step(&self, other: &Self) -> bool {
        if self == other {
            return true;
        }
        match (self, other) {
            (Projection::Index(idx), Projection::Field(field))
            | (Projection::Field(field), Projection::Index(idx)) => {
                *idx >= 0
                    && match field.parse::<i64>() {
                        Ok(parsed) => parsed == *idx,
                        Err(_non_numeric) => false,
                    }
            }
            (Projection::MapEntry, Projection::Index(_))
            | (Projection::Index(_), Projection::MapEntry) => true,
            _ => false,
        }
    }
}

/// Shared Single Source of Truth conflict logic for projected paths across
/// `borrow_checker::Place` and `consent::BorrowPath`.
pub(crate) fn projections_conflict(
    root_a: &str,
    projs_a: &[Projection],
    root_b: &str,
    projs_b: &[Projection],
) -> bool {
    if root_a != root_b {
        return false;
    }

    // Empty root names (anonymous temporaries) never conflict.
    if root_a.is_empty() || root_b.is_empty() {
        return false;
    }

    if projs_a.is_empty() || projs_b.is_empty() {
        return true;
    }

    for (p1, p2) in projs_a.iter().zip(projs_b.iter()) {
        if !p1.same_step(p2) {
            if matches!(
                (p1, p2),
                (
                    Projection::Deref,
                    Projection::Field(_) | Projection::Index(_) | Projection::MapEntry
                ) | (
                    Projection::Field(_) | Projection::Index(_) | Projection::MapEntry,
                    Projection::Deref
                )
            ) {
                return true;
            }
            return false;
        }
    }

    true
}

/// Shared Single Source of Truth display formatting for projected paths.
pub(crate) fn fmt_projected_path(
    root: &str,
    projections: &[Projection],
    f: &mut fmt::Formatter<'_>,
) -> fmt::Result {
    write!(f, "{root}")?;
    for proj in projections {
        match proj {
            Projection::Field(field) => write!(f, ".{field}")?,
            Projection::Index(idx) => write!(f, "[{idx}]")?,
            Projection::MapEntry => write!(f, "[*]")?,
            Projection::Deref => write!(f, ".*")?,
        }
    }
    Ok(())
}

/// A place in memory representing a root variable and an optional sequence of projections.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    /// Name of the base / root variable.
    pub root: String,
    /// Projections applied to the base variable (empty for root variable itself).
    pub projections: Vec<Projection>,
}

impl Place {
    /// Creates a place referring directly to a root variable.
    pub fn from_var(var: impl Into<String>) -> Self {
        Self {
            root: var.into(),
            projections: Vec::new(),
        }
    }

    /// Creates a place with a single field projection on a root variable.
    pub fn from_field(root: impl Into<String>, field: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            projections: vec![Projection::Field(field.into())],
        }
    }

    /// Creates a place with a single constant index projection on a root variable.
    pub fn from_index(root: impl Into<String>, index: i64) -> Self {
        Self {
            root: root.into(),
            projections: vec![Projection::Index(index)],
        }
    }

    /// Appends a field projection.
    pub fn project_field(mut self, field: impl Into<String>) -> Self {
        self.projections.push(Projection::Field(field.into()));
        self
    }

    /// Appends a constant index projection.
    pub fn project_index(mut self, index: i64) -> Self {
        self.projections.push(Projection::Index(index));
        self
    }

    /// Appends a wildcard HashMap entry projection.
    pub fn project_map_entry(mut self) -> Self {
        self.projections.push(Projection::MapEntry);
        self
    }

    /// Appends a dereference projection.
    pub fn project_deref(mut self) -> Self {
        self.projections.push(Projection::Deref);
        self
    }

    /// Returns the root variable name.
    pub fn root_name(&self) -> &str {
        &self.root
    }

    /// Returns true if this place refers directly to the root variable (no projections).
    pub fn is_root(&self) -> bool {
        self.projections.is_empty()
    }

    /// Returns true if any projection along this place dereferences a reference.
    pub fn has_deref(&self) -> bool {
        self.projections
            .iter()
            .any(|p| matches!(p, Projection::Deref))
    }

    /// Determines if two places conflict (alias or overlap in memory).
    ///
    /// - Different root variables never conflict: `a.x` and `b.x` -> false
    /// - Disjoint field/tuple projections never conflict: `p.x` and `p.y`, `t[0]` and `t[1]` -> false
    /// - Canonical tuple element projections unify: `t[0]` and `t.0` -> true
    /// - A place and its prefix ancestor always conflict: `u.profile` and `u.profile.address.city` -> true
    pub fn conflicts_with(&self, other: &Self) -> bool {
        projections_conflict(
            &self.root,
            &self.projections,
            &other.root,
            &other.projections,
        )
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt_projected_path(&self.root, &self.projections, f)
    }
}

impl From<String> for Place {
    fn from(var: String) -> Self {
        Place::from_var(var)
    }
}

impl From<&str> for Place {
    fn from(var: &str) -> Self {
        Place::from_var(var)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deep_nested_projections_disjoint_vs_prefix() {
        let city = Place::from_var("user")
            .project_field("profile")
            .project_field("address")
            .project_field("city");
        let zip = Place::from_var("user")
            .project_field("profile")
            .project_field("address")
            .project_field("zip");
        let profile = Place::from_field("user", "profile");

        assert!(!city.conflicts_with(&zip));
        assert!(city.conflicts_with(&profile));
        assert!(profile.conflicts_with(&city));
        assert_eq!(format!("{city}"), "user.profile.address.city");
    }

    #[test]
    fn test_tuple_index_and_possessive_numeric_field_equivalence() {
        let idx0 = Place::from_index("tup", 0);
        let idx1 = Place::from_index("tup", 1);
        let fld0 = Place::from_field("tup", "0");
        let fld1 = Place::from_field("tup", "1");

        assert!(!idx0.conflicts_with(&idx1));
        assert!(idx0.conflicts_with(&fld0));
        assert!(!idx0.conflicts_with(&fld1));
        assert_eq!(format!("{idx0}"), "tup[0]");
    }
}
