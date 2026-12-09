//! Verification Rule 2: Ownership state dataflow and use-after-move / uninitialized-use checks.

use alloc::{format, vec, vec::Vec};

use super::{cfg::InstructionKind, BorrowChecker, VariableOwnershipState};
use crate::{
    error::{ErrorKind, HrError},
    rustc_hash::FxHashMap as HashMap,
};

impl<'a> BorrowChecker<'a> {
    /// Verification Rule 2: Ownership States & Use-After-Move Detection.
    /// Tracks variable initialization, moves, and re-assignments across branches using dense `VarId` indexing.
    pub(crate) fn verify_ownership_and_moves(&mut self) {
        self.verify_assignment_mutability();
        let num_blocks = self.cfg.blocks.len();
        if num_blocks == 0 {
            return;
        }

        // Fast path: if no instruction moves a non-`PlotArmor` variable and every `VarDecl` is
        // immediately followed by its own `Assign` in the same block, all declared variables are
        // `Owned` at declaration and never become `Moved` or `Uninitialized` on any path.
        let mut needs_dataflow = false;
        'scan: for block in &self.cfg.blocks {
            let insts = &block.instructions;
            for (idx, inst) in insts.iter().enumerate() {
                match &inst.kind {
                    InstructionKind::Move(var) => {
                        if !self.is_copy_var_name(var.as_str()) {
                            needs_dataflow = true;
                            break 'scan;
                        }
                    }
                    InstructionKind::VarDecl { var, .. } => {
                        let next_inits_same =
                            insts.get(idx + 1).is_some_and(|next| match &next.kind {
                                InstructionKind::Assign { target, .. } => {
                                    target.is_root() && target.root_name() == var.as_str()
                                }
                                _ => false,
                            });
                        if !next_inits_same {
                            needs_dataflow = true;
                            break 'scan;
                        }
                    }
                    _ => {}
                }
            }
        }
        if !needs_dataflow {
            return;
        }

        let mut var_to_idx: HashMap<&str, usize> = HashMap::default();
        let mut is_copy_var: Vec<bool> = Vec::new();

        for param in self.func_params {
            let name = param.name.as_str();
            if !var_to_idx.contains_key(name) {
                let idx = is_copy_var.len();
                var_to_idx.insert(name, idx);
                is_copy_var.push(self.is_copy_var_name(name));
            }
        }

        for block in &self.cfg.blocks {
            for inst in &block.instructions {
                let var_opt = match &inst.kind {
                    InstructionKind::VarDecl { var, .. } | InstructionKind::Move(var) => {
                        Some(var.as_str())
                    }
                    InstructionKind::Assign { target, .. }
                    | InstructionKind::MutateInPlace { target }
                    | InstructionKind::Use(target)
                    | InstructionKind::Borrow { target, .. } => Some(target.root_name()),
                    _ => None,
                };
                if let Some(v) = var_opt {
                    if !var_to_idx.contains_key(v) {
                        let idx = is_copy_var.len();
                        var_to_idx.insert(v, idx);
                        is_copy_var.push(self.is_copy_var_name(v));
                    }
                }
            }
        }

        let num_vars = is_copy_var.len();
        if num_vars == 0 {
            return;
        }

        let mut block_entry_states: Vec<Option<VariableOwnershipState>> =
            vec![None; num_blocks * num_vars];
        let mut block_exit_states: Vec<Option<VariableOwnershipState>> =
            vec![None; num_blocks * num_vars];
        let mut visited = vec![false; num_blocks];
        let mut entry_buf: Vec<Option<VariableOwnershipState>> = vec![None; num_vars];
        let mut curr_buf: Vec<Option<VariableOwnershipState>> = vec![None; num_vars];
        let mut param_entry_template: Vec<Option<VariableOwnershipState>> = vec![None; num_vars];

        for param in self.func_params {
            if let Some(&v_idx) = var_to_idx.get(param.name.as_str()) {
                param_entry_template[v_idx] = Some(VariableOwnershipState::Owned);
            }
        }
        block_entry_states[..num_vars].copy_from_slice(&param_entry_template);

        // =========================================================================
        // PHASE 1: Fixed-Point Dataflow Convergence (Zero heap allocations in loop)
        // =========================================================================
        let mut changed = true;
        while changed {
            changed = false;

            for block in &self.cfg.blocks {
                let b_id = block.id.0;
                let base_off = b_id * num_vars;

                if b_id == 0 {
                    entry_buf.copy_from_slice(&param_entry_template);
                } else {
                    let has_visited_pred = block.predecessors.iter().any(|&(p, _)| visited[p.0]);
                    if !has_visited_pred {
                        entry_buf
                            .copy_from_slice(&block_entry_states[base_off..base_off + num_vars]);
                    } else {
                        for (v_idx, dst) in entry_buf.iter_mut().enumerate() {
                            let mut first_moved: Option<VariableOwnershipState> = None;
                            let mut any_uninit = false;
                            let mut any_seen = false;
                            let mut all_owned = true;
                            for &(p, _) in &block.predecessors {
                                if !visited[p.0] {
                                    continue;
                                }
                                if let Some(st) = block_exit_states[p.0 * num_vars + v_idx] {
                                    any_seen = true;
                                    match st {
                                        VariableOwnershipState::Moved { .. } => {
                                            if first_moved.is_none() {
                                                first_moved = Some(st);
                                            }
                                            all_owned = false;
                                        }
                                        VariableOwnershipState::Uninitialized => {
                                            any_uninit = true;
                                            all_owned = false;
                                        }
                                        VariableOwnershipState::Owned => {}
                                    }
                                }
                            }
                            *dst = if let Some(moved_st) = first_moved {
                                Some(moved_st)
                            } else if any_uninit {
                                Some(VariableOwnershipState::Uninitialized)
                            } else if any_seen && all_owned {
                                Some(VariableOwnershipState::Owned)
                            } else {
                                None
                            };
                        }
                    }
                }

                curr_buf.copy_from_slice(&entry_buf);
                for inst in &block.instructions {
                    match &inst.kind {
                        InstructionKind::VarDecl { var, .. } => {
                            if let Some(&v_idx) = var_to_idx.get(var.as_str()) {
                                curr_buf[v_idx] = Some(VariableOwnershipState::Uninitialized);
                            }
                        }
                        InstructionKind::Assign { target, .. } if target.is_root() => {
                            if let Some(&v_idx) = var_to_idx.get(target.root_name()) {
                                curr_buf[v_idx] = Some(VariableOwnershipState::Owned);
                            }
                        }
                        InstructionKind::Move(var) => {
                            if let Some(&v_idx) = var_to_idx.get(var.as_str()) {
                                if !is_copy_var[v_idx] {
                                    curr_buf[v_idx] = Some(VariableOwnershipState::Moved {
                                        at_span: inst.span,
                                        at_point: inst.point,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }

                if !visited[b_id]
                    || block_entry_states[base_off..base_off + num_vars] != entry_buf[..]
                    || block_exit_states[base_off..base_off + num_vars] != curr_buf[..]
                {
                    block_entry_states[base_off..base_off + num_vars].copy_from_slice(&entry_buf);
                    block_exit_states[base_off..base_off + num_vars].copy_from_slice(&curr_buf);
                    visited[b_id] = true;
                    changed = true;
                }
            }
        }

        // =========================================================================
        // PHASE 2: Single-Pass Invariant Verification & Diagnostic Emission
        // =========================================================================
        for block in &self.cfg.blocks {
            let b_id = block.id.0;
            let base_off = b_id * num_vars;
            curr_buf.copy_from_slice(&block_entry_states[base_off..base_off + num_vars]);

            for inst in &block.instructions {
                match &inst.kind {
                    InstructionKind::VarDecl { var, .. } => {
                        if let Some(&v_idx) = var_to_idx.get(var.as_str()) {
                            curr_buf[v_idx] = Some(VariableOwnershipState::Uninitialized);
                        }
                    }
                    InstructionKind::Assign { target, .. } => {
                        let Some(&v_idx) = var_to_idx.get(target.root_name()) else {
                            continue;
                        };
                        if target.is_root() {
                            curr_buf[v_idx] = Some(VariableOwnershipState::Owned);
                        } else {
                            match curr_buf[v_idx] {
                                Some(VariableOwnershipState::Moved { at_span, .. }) => {
                                    self.errors.push(
                                        HrError::new(
                                            ErrorKind::Consent,
                                            format!(
                                                "🚫 Use After Move: Cannot assign to field of moved variable '{}'",
                                                target.root
                                            ),
                                            Some(inst.span),
                                        )
                                        .with_hint(format!(
                                            "Variable '{}' was moved earlier at line {}",
                                            target.root,
                                            at_span.line
                                        )),
                                    );
                                }
                                Some(VariableOwnershipState::Uninitialized) => {
                                    self.errors.push(
                                        HrError::new(
                                            ErrorKind::Consent,
                                            format!(
                                                "🚫 Uninitialized Variable: Cannot assign to field of uninitialized variable '{}'",
                                                target.root
                                            ),
                                            Some(inst.span),
                                        ),
                                    );
                                }
                                _ => {}
                            }
                        }
                    }
                    InstructionKind::Move(var) => {
                        let Some(&v_idx) = var_to_idx.get(var.as_str()) else {
                            continue;
                        };
                        if !is_copy_var[v_idx] {
                            match curr_buf[v_idx] {
                                Some(VariableOwnershipState::Moved { at_span, .. }) => {
                                    self.errors.push(
                                        HrError::new(
                                            ErrorKind::Consent,
                                            format!(
                                                "🚫 Use After Move: Variable '{var}' used after being moved"
                                            ),
                                            Some(inst.span),
                                        )
                                        .with_hint(format!(
                                            "Variable '{var}' was moved earlier at line {}",
                                            at_span.line
                                        )),
                                    );
                                }
                                Some(VariableOwnershipState::Uninitialized) => {
                                    self.errors.push(
                                        HrError::new(
                                            ErrorKind::Consent,
                                            format!(
                                                "🚫 Uninitialized Variable: Variable '{var}' used before initialization"
                                            ),
                                            Some(inst.span),
                                        ),
                                    );
                                }
                                _ => {
                                    curr_buf[v_idx] = Some(VariableOwnershipState::Moved {
                                        at_span: inst.span,
                                        at_point: inst.point,
                                    });
                                }
                            }
                        }
                    }
                    InstructionKind::Use(place)
                    | InstructionKind::MutateInPlace { target: place } => {
                        let Some(&v_idx) = var_to_idx.get(place.root_name()) else {
                            continue;
                        };
                        match curr_buf[v_idx] {
                            Some(VariableOwnershipState::Moved { at_span, .. }) => {
                                self.errors.push(
                                    HrError::new(
                                        ErrorKind::Consent,
                                        format!(
                                            "🚫 Use After Move: Variable '{}' used after being moved",
                                            place.root_name()
                                        ),
                                        Some(inst.span),
                                    )
                                    .with_hint(format!(
                                        "Variable '{}' was moved earlier at line {}",
                                        place.root_name(),
                                        at_span.line
                                    )),
                                );
                            }
                            Some(VariableOwnershipState::Uninitialized) => {
                                self.errors.push(
                                    HrError::new(
                                        ErrorKind::Consent,
                                        format!(
                                            "🚫 Uninitialized Variable: Variable '{}' used before initialization",
                                            place.root_name()
                                        ),
                                        Some(inst.span),
                                    ),
                                );
                            }
                            _ => {}
                        }
                    }
                    InstructionKind::Borrow { target, .. } => {
                        let Some(&v_idx) = var_to_idx.get(target.root_name()) else {
                            continue;
                        };
                        match curr_buf[v_idx] {
                            Some(VariableOwnershipState::Moved { at_span, .. }) => {
                                self.errors.push(
                                    HrError::new(
                                        ErrorKind::Consent,
                                        format!(
                                            "🚫 Use After Move: Cannot borrow moved variable '{}'",
                                            target.root_name()
                                        ),
                                        Some(inst.span),
                                    )
                                    .with_hint(format!(
                                        "Variable '{}' was moved earlier at line {}",
                                        target.root_name(),
                                        at_span.line
                                    )),
                                );
                            }
                            Some(VariableOwnershipState::Uninitialized) => {
                                self.errors.push(
                                    HrError::new(
                                        ErrorKind::Consent,
                                        format!(
                                            "🚫 Uninitialized Variable: Cannot borrow uninitialized variable '{}'",
                                            target.root_name()
                                        ),
                                        Some(inst.span),
                                    ),
                                );
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
