//! Fling query helpers and branch ownership merging for [`ConsentEnv`].

use alloc::{string::String, vec::Vec};

use super::env::{BorrowPath, ConsentEnv, FlingInfo, FlingKind, OwnershipState};

impl ConsentEnv {
    /// Checks if a variable has any active (non-expired) jk flings at the given line.
    pub fn has_jk_fling_at(&self, name: &str, current_line: usize) -> Option<&FlingInfo> {
        self.active_flings(name)
            .into_iter()
            .find(|f| f.kind == FlingKind::Jk && !Self::is_fling_expired(f, current_line))
    }

    /// Checks if a variable has any active jk flings (ignoring NLL).
    pub fn has_jk_fling(&self, name: &str) -> Option<&FlingInfo> {
        self.active_flings(name)
            .into_iter()
            .find(|f| f.kind == FlingKind::Jk)
    }

    /// Checks if a variable has any active (non-expired) fr flings at the given line.
    pub fn has_fr_flings_at(&self, name: &str, current_line: usize) -> bool {
        self.active_flings(name)
            .into_iter()
            .any(|f| f.kind == FlingKind::Fr && !Self::is_fling_expired(f, current_line))
    }

    /// Checks if a variable has any active fr flings (ignoring NLL).
    pub fn has_fr_flings(&self, name: &str) -> bool {
        self.active_flings(name)
            .into_iter()
            .any(|f| f.kind == FlingKind::Fr)
    }

    /// Returns the count of active (non-expired) fr flings for a variable at the given line.
    pub fn fr_fling_count_at(&self, name: &str, current_line: usize) -> usize {
        self.active_flings(name)
            .into_iter()
            .filter(|f| f.kind == FlingKind::Fr && !Self::is_fling_expired(f, current_line))
            .count()
    }

    /// Returns the count of active fr flings for a variable.
    pub fn fr_fling_count(&self, name: &str) -> usize {
        self.active_flings(name)
            .into_iter()
            .filter(|f| f.kind == FlingKind::Fr)
            .count()
    }

    /// Returns active (non-expired) flings at the given line.
    pub fn active_flings_at(&self, name: &str, current_line: usize) -> Vec<&FlingInfo> {
        self.active_flings(name)
            .into_iter()
            .filter(|f| !Self::is_fling_expired(f, current_line))
            .collect()
    }

    /// Returns the list of flings that have expired at the given line.
    pub fn expired_flings_at(&self, name: &str, current_line: usize) -> Vec<&FlingInfo> {
        self.active_flings(name)
            .into_iter()
            .filter(|f| Self::is_fling_expired(f, current_line))
            .collect()
    }

    /// Checks if a borrow path has any active jk fling that conflicts.
    pub fn has_conflicting_jk_fling(&self, path: &BorrowPath) -> Option<&FlingInfo> {
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path) {
                if let Some(jk) = flings.iter().find(|f| f.kind == FlingKind::Jk) {
                    return Some(jk);
                }
            }
        }
        None
    }

    /// NLL-aware: checks if a borrow path has any non-expired jk fling that conflicts.
    pub fn has_conflicting_jk_fling_at(
        &self,
        path: &BorrowPath,
        current_line: usize,
    ) -> Option<&FlingInfo> {
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path) {
                if let Some(jk) = flings
                    .iter()
                    .find(|f| f.kind == FlingKind::Jk && !Self::is_fling_expired(f, current_line))
                {
                    return Some(jk);
                }
            }
        }
        None
    }

    /// Checks if a borrow path has any active fr flings that conflict.
    pub fn has_conflicting_fr_flings(&self, path: &BorrowPath) -> bool {
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path) && flings.iter().any(|f| f.kind == FlingKind::Fr)
            {
                return true;
            }
        }
        false
    }

    /// NLL-aware: checks if a borrow path has any non-expired fr flings that conflict.
    pub fn has_conflicting_fr_flings_at(&self, path: &BorrowPath, current_line: usize) -> bool {
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path)
                && flings
                    .iter()
                    .any(|f| f.kind == FlingKind::Fr && !Self::is_fling_expired(f, current_line))
            {
                return true;
            }
        }
        false
    }

    /// Returns the count of active fr flings that conflict with a borrow path.
    pub fn conflicting_fr_fling_count(&self, path: &BorrowPath) -> usize {
        let mut count = 0;
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path) {
                count += flings.iter().filter(|f| f.kind == FlingKind::Fr).count();
            }
        }
        count
    }

    /// NLL-aware: returns the count of non-expired fr flings that conflict.
    pub fn conflicting_fr_fling_count_at(&self, path: &BorrowPath, current_line: usize) -> usize {
        let mut count = 0;
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path) {
                count += flings
                    .iter()
                    .filter(|f| f.kind == FlingKind::Fr && !Self::is_fling_expired(f, current_line))
                    .count();
            }
        }
        count
    }

    /// Returns all active flings that conflict with the given path.
    pub fn conflicting_flings(&self, path: &BorrowPath) -> Vec<&FlingInfo> {
        let mut result = Vec::new();
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path) {
                result.extend(flings.iter());
            }
        }
        result
    }

    /// NLL-aware: returns all non-expired flings that conflict with the given path.
    pub fn conflicting_flings_at(&self, path: &BorrowPath, current_line: usize) -> Vec<&FlingInfo> {
        let mut result = Vec::new();
        for (existing_path, flings) in &self.flings {
            if path.conflicts_with(existing_path) {
                result.extend(
                    flings
                        .iter()
                        .filter(|f| !Self::is_fling_expired(f, current_line)),
                );
            }
        }
        result
    }

    /// Returns true if the variable is currently in the Ghosted state.
    pub fn is_ghosted(&self, name: &str) -> bool {
        self.lookup(name)
            .is_some_and(|info| info.state == OwnershipState::Ghosted)
    }

    /// Returns true if the variable was defined in the current (innermost) scope.
    pub fn is_local_to_current_scope(&self, name: &str) -> bool {
        self.scopes
            .last()
            .is_some_and(|scope| scope.contains_key(name))
    }

    /// Merges ownership states from multiple sibling execution branches.
    pub fn merge_branches(&mut self, branches: Vec<ConsentEnv>) -> Vec<String> {
        if branches.is_empty() {
            return Vec::new();
        }

        let mut conditionally_ghosted = Vec::new();
        let num_scopes = self.scopes.len();
        for scope_idx in 0..num_scopes {
            for (key, self_info) in &mut self.scopes[scope_idx] {
                let mut any_seen = false;
                let mut all_owned = true;
                let mut all_ghosted = true;
                let mut all_borrowed = true;
                let mut ghosted_line = None;
                let mut ghosted_to = None;
                let mut any_once_cl = false;

                for branch in &branches {
                    if let Some(info) = branch.scopes[scope_idx].get(key) {
                        any_seen = true;
                        all_owned &= info.state == OwnershipState::Owned;
                        all_ghosted &= info.state == OwnershipState::Ghosted;
                        all_borrowed &= info.state == OwnershipState::Borrowed;
                        any_once_cl |= info.is_single_use_closure;
                        if (info.state == OwnershipState::Ghosted
                            || info.state == OwnershipState::ConditionallyGhosted)
                            && ghosted_line.is_none()
                        {
                            ghosted_line = info.ghosted_line;
                            ghosted_to = info.ghosted_to.clone();
                        }
                    }
                }

                let merged_state = if !any_seen || all_owned {
                    OwnershipState::Owned
                } else if all_ghosted {
                    OwnershipState::Ghosted
                } else if all_borrowed {
                    OwnershipState::Borrowed
                } else {
                    OwnershipState::ConditionallyGhosted
                };

                if merged_state == OwnershipState::ConditionallyGhosted
                    && !matches!(
                        ghosted_to.as_deref(),
                        Some("<wrap>" | "<struct>" | "<yeet>" | "<closure>" | "<branch_val>")
                    )
                {
                    conditionally_ghosted.push(key.clone());
                }

                self_info.state = merged_state;
                self_info.is_single_use_closure |= any_once_cl;
                if self_info.state != OwnershipState::Owned {
                    self_info.ghosted_line = ghosted_line;
                    self_info.ghosted_to = ghosted_to;
                } else {
                    self_info.ghosted_line = None;
                    self_info.ghosted_to = None;
                }
            }
        }
        self.merge_branch_escape_state(&branches);
        conditionally_ghosted
    }
}
