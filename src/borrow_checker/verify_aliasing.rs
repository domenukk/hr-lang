//! Verification Rule 1: Aliasing XOR Mutability invariant enforcement across NLL loans.

use alloc::{format, vec::Vec};

use super::{
    cfg::{InstructionKind, PointId},
    loan::Loan,
    place::Place,
    BorrowChecker, MSG_BORROWED_MOVE_HINT, MSG_BORROWED_MUTATION_HINT, MSG_EXCLUSIVE_JK_HINT,
    MSG_IMMUTABLE_BORROW_HINT, MSG_IMMUTABLE_UPGRADE_HINT,
};
use crate::{
    error::{ErrorKind, HrError},
    rustc_hash::FxHashSet as HashSet,
    span::Span,
};

impl<'a> BorrowChecker<'a> {
    /// Verification Rule 1: Aliasing XOR Mutability Invariant at all CFG points.
    /// Single-Writer / Multiple-Readers rule enforcement across Non-Lexical Lifetimes.
    pub(crate) fn verify_aliasing_invariants(&mut self) {
        let has_loans = !self.loan_table.loans.is_empty();
        if !has_loans {
            // Fast path when no loans exist: only projected assignments (e.g. `*(h.shared) = v`)
            // can cross an immutable `fr` reference stored inside a struct or tuple field.
            for block in &self.cfg.blocks {
                for inst in &block.instructions {
                    if let InstructionKind::Assign {
                        target,
                        is_decl: false,
                    }
                    | InstructionKind::MutateInPlace { target } = &inst.kind
                    {
                        if !target.projections.is_empty() && self.place_crosses_fr_ref(target) {
                            self.errors.push(
                                HrError::new(
                                    ErrorKind::Consent,
                                    format!(
                                        "🚫 Mutation Error: Cannot mutate '{target}' through an fr (immutable) reference '{}'",
                                        target.root_name()
                                    ),
                                    Some(inst.span),
                                )
                                .with_hint(MSG_IMMUTABLE_UPGRADE_HINT),
                            );
                        }
                    }
                }
            }
            return;
        }

        let mut reported_dangling_loans: HashSet<usize> = HashSet::default();
        let mut new_dangling_errors: Vec<HrError> = Vec::new();
        for block in &self.cfg.blocks {
            for (inst_idx, inst) in block.instructions.iter().enumerate() {
                let point = inst.point;

                match &inst.kind {
                    InstructionKind::Borrow {
                        loan_id,
                        target,
                        is_mutable,
                    } => {
                        let effective_target = self
                            .loan_table
                            .loans
                            .iter()
                            .find(|l| l.id == *loan_id)
                            .map(|l| &l.origin_place)
                            .unwrap_or_else(|| target);

                        let mut first_conflict: Option<&Loan> = None;
                        let mut any_mut_conflict: Option<&Loan> = None;
                        for l in &self.loan_table.loans {
                            if !l.active_points.contains(point.0)
                                || l.id == *loan_id
                                || self.is_ancestor_loan(l.id, *loan_id)
                            {
                                continue;
                            }
                            if self.places_conflict_with_aliases(&l.origin_place, effective_target)
                                || self.places_conflict_with_aliases(&l.origin_place, target)
                            {
                                if first_conflict.is_none() {
                                    first_conflict = Some(l);
                                }
                                if l.is_mutable && any_mut_conflict.is_none() {
                                    any_mut_conflict = Some(l);
                                }
                            }
                        }

                        if *is_mutable {
                            if let Some(conflicting) = first_conflict {
                                let message = if any_mut_conflict.is_some() {
                                    format!(
                                        "🚫 Aliasing Violation: Cannot borrow '{target}' as jk (mutable) more than once at a time (conflicts with '{}')",
                                        conflicting.origin_place
                                    )
                                } else {
                                    format!(
                                        "🚫 Aliasing Violation: Cannot borrow '{target}' as jk (mutable) because '{}' is already borrowed as fr (immutable)",
                                        conflicting.origin_place
                                    )
                                };
                                self.errors.push(
                                    HrError::new(ErrorKind::Consent, message, Some(inst.span))
                                        .with_hint(MSG_EXCLUSIVE_JK_HINT),
                                );
                            }
                        } else if let Some(mut_loan) = any_mut_conflict {
                            self.errors.push(
                                HrError::new(
                                    ErrorKind::Consent,
                                    format!(
                                        "🚫 Aliasing Violation: Cannot borrow '{target}' as fr (immutable) because '{}' is already borrowed as jk (mutable)",
                                        mut_loan.origin_place
                                    ),
                                    Some(inst.span),
                                )
                                .with_hint(MSG_IMMUTABLE_BORROW_HINT),
                            );
                        }
                    }
                    InstructionKind::Assign { target, is_decl } => {
                        if !is_decl {
                            let errs = self.collect_mutation_loan_errors(target, point, inst.span);
                            self.errors.extend(errs);
                        }
                    }
                    InstructionKind::MutateInPlace { target } => {
                        let errs = self.collect_mutation_loan_errors(target, point, inst.span);
                        self.errors.extend(errs);
                    }
                    InstructionKind::Move(var) => {
                        let place = Place::from_var(var);
                        if let Some(conflicting) = self.loan_table.loans.iter().find(|l| {
                            l.active_points.contains(point.0)
                                && self.places_conflict_with_aliases(&l.origin_place, &place)
                        }) {
                            self.errors.push(
                                HrError::new(
                                    ErrorKind::Consent,
                                    format!(
                                        "🚫 Move Error: Cannot move '{var}' because '{}' is currently borrowed",
                                        conflicting.origin_place
                                    ),
                                    Some(inst.span),
                                )
                                .with_hint(MSG_BORROWED_MOVE_HINT),
                            );
                        }
                    }
                    InstructionKind::Use(place) => {
                        if let Some(conflicting) = self.loan_table.loans.iter().find(|l| {
                            l.is_mutable
                                && l.active_points.contains(point.0)
                                && self.places_conflict_with_aliases(&l.origin_place, place)
                        }) {
                            self.errors.push(
                                HrError::new(
                                    ErrorKind::Consent,
                                    format!(
                                        "🚫 Aliasing Violation: Cannot use '{place}' while '{}' is borrowed (jk loan active)",
                                        conflicting.origin_place
                                    ),
                                    Some(inst.span),
                                )
                                .with_hint(MSG_EXCLUSIVE_JK_HINT),
                            );
                        }
                    }
                    InstructionKind::StorageDead(var) if !var.is_empty() => {
                        self.check_storage_dead_loans(
                            block.id,
                            inst_idx,
                            point,
                            var,
                            &mut reported_dangling_loans,
                            &mut new_dangling_errors,
                        );
                    }
                    _ => {}
                }
            }
        }
        self.errors.extend(new_dangling_errors);
    }

    fn collect_mutation_loan_errors(
        &self,
        target: &Place,
        point: PointId,
        span: Span,
    ) -> Vec<HrError> {
        let mut errs = Vec::new();
        if self.place_crosses_fr_ref(target) {
            errs.push(
                HrError::new(
                    ErrorKind::Consent,
                    format!(
                        "🚫 Mutation Error: Cannot mutate '{target}' through an fr (immutable) reference '{}'",
                        target.root_name()
                    ),
                    Some(span),
                )
                .with_hint(MSG_IMMUTABLE_UPGRADE_HINT),
            );
        }

        if let Some(conflicting) = self.loan_table.loans.iter().find(|l| {
            l.active_points.contains(point.0)
                && self.places_conflict_with_aliases(&l.origin_place, target)
        }) {
            let loan_kind = if conflicting.is_mutable { "jk" } else { "fr" };
            errs.push(
                HrError::new(
                    ErrorKind::Consent,
                    format!(
                        "🚫 Mutation Error: Cannot mutate '{target}' while '{}' is borrowed ({loan_kind} loan active)",
                        conflicting.origin_place
                    ),
                    Some(span),
                )
                .with_hint(MSG_BORROWED_MUTATION_HINT),
            );
        }
        errs
    }
}
