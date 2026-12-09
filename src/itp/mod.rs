//! Interactive Theorem Prover (ITP) for HR-Lang and HR-OS.
//!
//! Provides a sound, constructive, interactive proof engine with goal tracking,
//! tactic dispatch, and proof certificate verification — without any external SMT solvers.

pub mod ast;
pub mod goal;
pub mod kernel;
pub mod session;
pub mod tactic;
pub mod theorems;

use alloc::{string::String, vec::Vec};

pub use ast::*;
pub use goal::*;
pub use kernel::*;
pub use session::*;
pub use tactic::*;
pub use theorems::*;

/// Summary report of verified theorems.
#[derive(Debug, Clone)]
pub struct VerificationReport {
    pub total_theorems: usize,
    pub passed_theorems: usize,
    pub results: Vec<TheoremResult>,
}

/// Result of verifying an individual theorem.
#[derive(Debug, Clone)]
pub struct TheoremResult {
    pub name: String,
    pub description: String,
    pub status: TheoremStatus,
}

/// Status of a theorem verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TheoremStatus {
    Verified { certificate_steps: usize },
    Failed(String),
}

/// Runs full interactive verification on all ARM Nested Virtualization Shadow Page Table theorems.
pub fn verify_shadow_page_tables() -> Result<VerificationReport, String> {
    let mut results = Vec::new();
    let theorems = verify_all_shadow_theorems()?;
    let total = theorems.len();

    for thm in theorems {
        results.push(TheoremResult {
            name: thm.name,
            description: thm.description,
            status: TheoremStatus::Verified {
                certificate_steps: thm.certificate.steps.len(),
            },
        });
    }

    Ok(VerificationReport {
        total_theorems: total,
        passed_theorems: results
            .iter()
            .filter(|r| matches!(r.status, TheoremStatus::Verified { .. }))
            .count(),
        results,
    })
}
