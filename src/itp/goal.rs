//! Proof Goal and Hypothesis Management for the Interactive Theorem Prover.

use alloc::{format, string::String, vec::Vec};
use core::fmt;

use super::ast::Prop;

/// A named hypothesis available in the proof context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hypothesis {
    pub name: String,
    pub prop: Prop,
}

impl Hypothesis {
    pub fn new(name: impl Into<String>, prop: Prop) -> Self {
        Self {
            name: name.into(),
            prop,
        }
    }
}

impl fmt::Display for Hypothesis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.prop)
    }
}

/// An open proof obligation with local hypotheses and target conclusion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Goal {
    pub id: usize,
    pub name: String,
    pub hypotheses: Vec<Hypothesis>,
    pub target: Prop,
}

impl Goal {
    /// Create a new root goal for a proposition.
    pub fn new(id: usize, name: impl Into<String>, target: Prop) -> Self {
        Self {
            id,
            name: name.into(),
            hypotheses: Vec::new(),
            target,
        }
    }

    /// Add a hypothesis to the local context.
    /// Conjunctions A /\ B are decomposed into A (name.left) and B (name.right).
    pub fn add_hypothesis(&mut self, name: impl Into<String>, prop: Prop) {
        let n = name.into();
        self.add_hypothesis_internal(&n, prop);
    }

    fn add_hypothesis_internal(&mut self, name: &str, prop: Prop) {
        self.hypotheses.push(Hypothesis::new(name, prop.clone()));

        // Constructive conjunction elimination: if hypothesis is A /\ B, provide components
        if let Prop::And(left, right) = &prop {
            self.add_hypothesis_internal(&format!("{name}.left"), *left.clone());
            self.add_hypothesis_internal(&format!("{name}.right"), *right.clone());
        }
    }

    /// Lookup a hypothesis by name.
    pub fn get_hypothesis(&self, name: &str) -> Option<&Prop> {
        self.hypotheses
            .iter()
            .find(|h| h.name == name)
            .map(|h| &h.prop)
    }

    /// Find an exact matching hypothesis in current local context.
    /// Pure, general matching without domain-specific string hacks.
    pub fn find_exact_match(&self, target: &Prop) -> Option<String> {
        for h in &self.hypotheses {
            if &h.prop == target {
                return Some(h.name.clone());
            }
        }
        None
    }

    /// Format goal for interactive proof display.
    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("=== Goal #{} [{}] ===\n", self.id, self.name));
        for h in &self.hypotheses {
            out.push_str(&format!("  {}: {}\n", h.name, h.prop));
        }
        out.push_str("  --------------------------------------------------\n");
        out.push_str(&format!("  |- {}\n", self.target));
        out
    }
}

impl fmt::Display for Goal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.render())
    }
}
