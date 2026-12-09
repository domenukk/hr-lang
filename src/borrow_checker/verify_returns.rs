//! Return lifetime, block-scope `StorageDead` escape, and linear capability checks for [`BorrowChecker`].

use alloc::collections::VecDeque;

use super::{cfg::EdgeKind, *};

const MSG_BLOCK_SCOPE_LIFETIME_HINT: &str =
    "Borrowed local value is dropped when its block ends while the reference may still be read afterward";

fn resolve_cfg_mut_holders(
    start: &Place,
    loans: &[Loan],
    loan_holders: &HashMap<usize, HashSet<String>>,
    loan_assigned_places: &HashMap<usize, Place>,
    ptr_aliases: &HashMap<String, HashSet<String>>,
    out_param_names: &HashSet<String>,
    skip_loan_ids: &[usize],
) -> Vec<Place> {
    let mut stack = vec![start.clone()];
    let mut visited: HashSet<Place> = HashSet::default();
    let mut out: Vec<Place> = Vec::new();

    while let Some(cur) = stack.pop() {
        if cur.root.is_empty() || !visited.insert(cur.clone()) {
            continue;
        }
        let Some(d_idx) = cur.projections.iter().position(|p| *p == Projection::Deref) else {
            if !out.contains(&cur) {
                out.push(cur);
            }
            continue;
        };
        if out_param_names.contains(cur.root_name()) && !out.contains(&cur) {
            out.push(cur.clone());
        }
        let prefix = &cur.projections[..d_idx];
        let suffix = &cur.projections[d_idx + 1..];
        let mut expanded = false;

        for l in loans {
            if !l.is_mutable
                || l.origin_place.root.is_empty()
                || skip_loan_ids.contains(&l.id)
                || !loan_holders
                    .get(&l.id)
                    .is_some_and(|hs| hs.contains(cur.root_name()))
            {
                continue;
            }
            let holder_proj = loan_assigned_places
                .get(&l.id)
                .map_or(&[][..], |hp| hp.projections.as_slice());
            if holder_proj.contains(&Projection::Deref) {
                continue;
            }
            if !prefix.is_empty()
                && !projections_conflict(cur.root_name(), prefix, cur.root_name(), holder_proj)
            {
                continue;
            }
            let mut next = l.origin_place.clone();
            next.projections.extend(suffix.iter().cloned());
            if !visited.contains(&next) {
                stack.push(next);
            }
            expanded = true;
        }

        if let Some(parents) = ptr_aliases.get(cur.root_name()) {
            for ap in parents {
                let next = Place {
                    root: ap.clone(),
                    projections: cur.projections.clone(),
                };
                if !visited.contains(&next) {
                    stack.push(next);
                }
                expanded = true;
            }
        }

        if !expanded && !out.contains(&cur) {
            out.push(cur);
        }
    }

    out
}

impl<'a> BorrowChecker<'a> {
    pub(crate) fn find_assigned_ref_var(
        &self,
        block_id: BasicBlockId,
        borrow_point: PointId,
    ) -> Option<String> {
        let is_ref = |var: &str| {
            self.cfg
                .var_types
                .get(var)
                .is_none_or(|t| self.cfg.type_can_hold_borrows(t))
        };

        let block = &self.cfg.blocks[block_id.0];
        let mut found_borrow = false;

        for inst in &block.instructions {
            if inst.point == borrow_point {
                found_borrow = true;
                continue;
            }
            if found_borrow {
                match &inst.kind {
                    InstructionKind::Nop | InstructionKind::StorageDead(_) => continue,
                    InstructionKind::VarDecl { var, .. } if is_ref(var) => {
                        return Some(var.clone());
                    }
                    InstructionKind::VarDecl { .. } => return None,
                    InstructionKind::Assign { target, .. } if is_ref(target.root_name()) => {
                        return Some(target.root.clone());
                    }
                    InstructionKind::Assign { .. } => return None,
                    _ => return None,
                }
            }
        }

        if found_borrow {
            let mut queue = VecDeque::new();
            let mut visited = HashSet::default();
            visited.insert(block_id);

            for &(succ, edge_kind) in &block.successors {
                if edge_kind != EdgeKind::LoopHead
                    && edge_kind != EdgeKind::Return
                    && visited.insert(succ)
                {
                    queue.push_back(succ);
                }
            }

            while let Some(succ_id) = queue.pop_front() {
                if succ_id.0 >= self.cfg.blocks.len() {
                    continue;
                }
                let succ_block = &self.cfg.blocks[succ_id.0];
                let mut all_nops = true;
                for inst in &succ_block.instructions {
                    match &inst.kind {
                        InstructionKind::Nop | InstructionKind::StorageDead(_) => continue,
                        InstructionKind::VarDecl { var, .. } if is_ref(var) => {
                            return Some(var.clone());
                        }
                        InstructionKind::VarDecl { .. } => return None,
                        InstructionKind::Assign { target, .. } if is_ref(target.root_name()) => {
                            return Some(target.root.clone());
                        }
                        InstructionKind::Assign { .. } => return None,
                        _ => {
                            all_nops = false;
                            break;
                        }
                    }
                }
                if all_nops {
                    for &(next_succ, edge_kind) in &succ_block.successors {
                        if edge_kind != EdgeKind::LoopHead
                            && edge_kind != EdgeKind::Return
                            && visited.insert(next_succ)
                        {
                            queue.push_back(next_succ);
                        }
                    }
                }
            }
        }

        None
    }

    /// Transitively resolves `&jk` pointer chains (including multi-hop `**pp`, reborrows
    /// `&jk (*p)`, call out-params, method receivers, and `yeet` targets) and propagates stored
    /// loans' active points and return aliases to all ultimate holder places.
    pub(crate) fn link_deref_ref_write_aliases(
        &mut self,
        direct_ref_copies: &[(PointId, PointId, String, String)],
    ) {
        if self.cfg.mut_sink_writes.is_empty() {
            return;
        }
        let Some(liveness) = self.liveness.clone() else {
            return;
        };
        let out_param_names: HashSet<String> = self
            .cfg
            .ref_out_params
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
        let ptr_aliases = self.ref_aliases.clone();
        let mut loan_holders: HashMap<usize, HashSet<String>> = HashMap::default();
        for l in &self.loan_table.loans {
            if let Some(ref av) = l.assigned_to_var {
                loan_holders.entry(l.id).or_default().insert(av.clone());
            }
        }
        let loan_id_to_idx: HashMap<usize, usize> = self
            .loan_table
            .loans
            .iter()
            .enumerate()
            .map(|(idx, l)| (l.id, idx))
            .collect();

        let writes = self.cfg.mut_sink_writes.clone();
        let mut changed = true;
        let mut guard = 0usize;
        while changed && guard < 16 {
            changed = false;
            guard += 1;
            for w in &writes {
                let holders = resolve_cfg_mut_holders(
                    &w.sink_place,
                    &self.loan_table.loans,
                    &loan_holders,
                    &self.cfg.loan_assigned_places,
                    &ptr_aliases,
                    &out_param_names,
                    &w.loan_ids,
                );
                if holders.is_empty() {
                    continue;
                }

                let mut src_vars: HashSet<String> = HashSet::default();
                let mut stack: Vec<String> = Vec::new();
                for src in &w.sources {
                    match src {
                        super::cfg::SinkSource::Var(v) => stack.push(v.clone()),
                        super::cfg::SinkSource::Pointee(p) => {
                            for resolved in resolve_cfg_mut_holders(
                                p,
                                &self.loan_table.loans,
                                &loan_holders,
                                &self.cfg.loan_assigned_places,
                                &ptr_aliases,
                                &out_param_names,
                                &w.loan_ids,
                            ) {
                                if !resolved.projections.contains(&Projection::Deref) {
                                    stack.push(resolved.root);
                                }
                            }
                        }
                    }
                }
                while let Some(sv) = stack.pop() {
                    if sv.is_empty() || !src_vars.insert(sv.clone()) {
                        continue;
                    }
                    if let Some(nexts) = self.ref_aliases.get(&sv) {
                        for n in nexts {
                            if !src_vars.contains(n) {
                                stack.push(n.clone());
                            }
                        }
                    }
                    if let Some(nexts) = self.stored_ref_sources.get(&sv) {
                        for n in nexts {
                            if !src_vars.contains(n) {
                                stack.push(n.clone());
                            }
                        }
                    }
                }

                let mut affected_loans: Vec<usize> = w.loan_ids.clone();
                for l in &self.loan_table.loans {
                    if affected_loans.contains(&l.id) {
                        continue;
                    }
                    let held_by_src = loan_holders
                        .get(&l.id)
                        .is_some_and(|hs| hs.iter().any(|h| src_vars.contains(h)));
                    if held_by_src {
                        affected_loans.push(l.id);
                    }
                }

                for hp in &holders {
                    let hp_root = hp.root_name();
                    if !hp.projections.contains(&Projection::Deref) {
                        let stored_set =
                            self.stored_ref_sources.entry(hp.root.clone()).or_default();
                        for sv in &src_vars {
                            if sv != hp_root && stored_set.insert(sv.clone()) {
                                changed = true;
                            }
                        }
                    }
                    let mut dummy = loan::BitSet::new(liveness.total_points);
                    let kill_root = hp.is_root().then_some(hp_root);
                    let reachable = liveness
                        .compute_reachable_points_from(&self.cfg, w.point, kill_root, &mut dummy);
                    let hp_live = liveness.var_live_points.get(hp_root);

                    for &lid in &affected_loans {
                        let Some(&l_idx) = loan_id_to_idx.get(&lid) else {
                            continue;
                        };
                        if self.loan_table.loans[l_idx].origin_place.root_name() == hp_root {
                            continue;
                        }
                        if !hp.projections.contains(&Projection::Deref)
                            && loan_holders.entry(lid).or_default().insert(hp.root.clone())
                        {
                            changed = true;
                        }
                        let loan = &mut self.loan_table.loans[l_idx];
                        if w.loan_ids.contains(&lid) && loan.assigned_to_var.is_none() {
                            loan.assigned_to_var = Some(hp.root.clone());
                        }
                        if w.loan_ids.contains(&lid)
                            && !hp.is_root()
                            && !hp.projections.contains(&Projection::Deref)
                        {
                            self.cfg
                                .loan_assigned_places
                                .entry(lid)
                                .or_insert_with(|| hp.clone());
                        }
                        if let Some(live_pts) = hp_live {
                            if let Some(ref reach_pts) = reachable {
                                loan.active_points.union_intersection(live_pts, reach_pts);
                            } else {
                                loan.active_points.union_with(live_pts);
                            }
                        }
                    }
                }
            }
            for (use_pt, assign_pt, dst, src) in direct_ref_copies {
                if dst == src {
                    continue;
                }
                let dst_live = liveness.var_live_points.get(dst.as_str());
                let mut dummy = loan::BitSet::new(liveness.total_points);
                let reachable = liveness.compute_reachable_points_from(
                    &self.cfg,
                    *assign_pt,
                    Some(dst.as_str()),
                    &mut dummy,
                );
                for l in &mut self.loan_table.loans {
                    if l.origin_place.root_name() == dst.as_str() {
                        continue;
                    }
                    let src_holds = loan_holders
                        .get(&l.id)
                        .is_some_and(|hs| hs.contains(src.as_str()));
                    if src_holds && l.active_points.contains(use_pt.0) {
                        if loan_holders.entry(l.id).or_default().insert(dst.clone()) {
                            changed = true;
                        }
                        if self
                            .stored_ref_sources
                            .entry(dst.clone())
                            .or_default()
                            .insert(src.clone())
                        {
                            changed = true;
                        }
                        if let Some(prev_srcs) = self.stored_ref_sources.get(src).cloned() {
                            let entry = self.stored_ref_sources.entry(dst.clone()).or_default();
                            for ps in prev_srcs {
                                if ps != *dst && entry.insert(ps) {
                                    changed = true;
                                }
                            }
                        }
                        if let Some(live_pts) = dst_live {
                            if let Some(ref reach_pts) = reachable {
                                l.active_points.union_intersection(live_pts, reach_pts);
                            } else {
                                l.active_points.union_with(live_pts);
                            }
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn check_storage_dead_loans(
        &self,
        block_id: BasicBlockId,
        inst_idx: usize,
        point: PointId,
        var: &str,
        reported: &mut HashSet<usize>,
        out_errors: &mut Vec<HrError>,
    ) {
        let Some(&dead_decl_pt) = self.cfg.storage_dead_decl_points.get(&point) else {
            return;
        };
        for loan in &self.loan_table.loans {
            if self.cfg.loan_origin_decl_points.get(&loan.id) != Some(&dead_decl_pt)
                || reported.contains(&loan.id)
            {
                continue;
            }
            let escapes_dead = loan.active_points.contains(point.0)
                || self.is_loan_active_after_storage_dead(block_id, inst_idx, loan);
            if !escapes_dead {
                continue;
            }
            if let Some(assigned_place) = self.cfg.loan_assigned_places.get(&loan.id) {
                if !assigned_place.is_root()
                    && !self.is_projected_place_read_after(block_id, inst_idx, assigned_place)
                {
                    continue;
                }
            }
            reported.insert(loan.id);
            const TEMPORARY_HOLDER_LABEL: &str = "<temporary>";
            let holder = match loan.assigned_to_var.as_deref() {
                Some(name) => name,
                None => TEMPORARY_HOLDER_LABEL,
            };
            out_errors.push(
                HrError::new(
                    ErrorKind::Consent,
                    format!(
                        "🚫 Dangling Reference: '{var}' does not live long enough (borrowed reference in '{holder}' outlives its block scope)"
                    ),
                    Some(loan.span),
                )
                .with_hint(MSG_BLOCK_SCOPE_LIFETIME_HINT),
            );
        }
    }

    fn is_loan_active_after_storage_dead(
        &self,
        start_block: BasicBlockId,
        start_inst_idx: usize,
        loan: &Loan,
    ) -> bool {
        let num_blocks = self.cfg.blocks.len();
        let mut visited = vec![false; num_blocks];
        let mut queue = VecDeque::new();
        let is_reborrow_site = |kind: &InstructionKind| matches!(kind, InstructionKind::Borrow { loan_id, .. } if *loan_id == loan.id);

        let mut stopped = false;
        for inst in &self.cfg.blocks[start_block.0].instructions[start_inst_idx + 1..] {
            if is_reborrow_site(&inst.kind) {
                stopped = true;
                break;
            }
            if loan.active_points.contains(inst.point.0) {
                return true;
            }
        }
        if !stopped {
            for &(succ, _) in &self.cfg.blocks[start_block.0].successors {
                if succ.0 < num_blocks && !visited[succ.0] {
                    visited[succ.0] = true;
                    queue.push_back(succ);
                }
            }
        }
        while let Some(curr) = queue.pop_front() {
            let mut blk_stopped = false;
            for inst in &self.cfg.blocks[curr.0].instructions {
                if is_reborrow_site(&inst.kind) {
                    blk_stopped = true;
                    break;
                }
                if loan.active_points.contains(inst.point.0) {
                    return true;
                }
            }
            if !blk_stopped {
                for &(succ, _) in &self.cfg.blocks[curr.0].successors {
                    if succ.0 < num_blocks && !visited[succ.0] {
                        visited[succ.0] = true;
                        queue.push_back(succ);
                    }
                }
            }
        }
        false
    }

    fn place_overwrites(write_target: &Place, held_place: &Place) -> bool {
        if write_target.root != held_place.root
            || write_target.projections.len() > held_place.projections.len()
            || write_target.projections.contains(&Projection::MapEntry)
        {
            return false;
        }
        if write_target.projections.len() < held_place.projections.len()
            && matches!(
                held_place.projections[write_target.projections.len()],
                Projection::Index(_)
            )
        {
            return false;
        }
        write_target
            .projections
            .iter()
            .zip(held_place.projections.iter())
            .all(|(a, b)| a == b)
    }

    fn is_projected_place_read_after(
        &self,
        start_block: BasicBlockId,
        start_inst_idx: usize,
        held_place: &Place,
    ) -> bool {
        let place_reads =
            |access: &Place| -> bool { self.places_conflict_with_aliases(held_place, access) };
        let inst_reads = |kind: &InstructionKind| -> bool {
            match kind {
                InstructionKind::Use(p)
                | InstructionKind::MutateInPlace { target: p }
                | InstructionKind::Borrow { target: p, .. }
                | InstructionKind::ReturnBorrow { target: p } => place_reads(p),
                InstructionKind::Move(v) | InstructionKind::Return(Some(v)) => {
                    self.roots_may_alias(held_place.root_name(), v)
                }
                _ => false,
            }
        };

        let num_blocks = self.cfg.blocks.len();
        let mut visited = vec![false; num_blocks];
        let mut queue = VecDeque::new();

        let mut killed = false;
        for inst in &self.cfg.blocks[start_block.0].instructions[start_inst_idx + 1..] {
            if inst_reads(&inst.kind) {
                return true;
            }
            if let InstructionKind::Assign { target, .. } = &inst.kind {
                if Self::place_overwrites(target, held_place) {
                    killed = true;
                    break;
                }
            }
        }
        if !killed {
            for &(succ, _) in &self.cfg.blocks[start_block.0].successors {
                if succ.0 < num_blocks && !visited[succ.0] {
                    visited[succ.0] = true;
                    queue.push_back(succ);
                }
            }
        }

        while let Some(curr) = queue.pop_front() {
            let mut blk_killed = false;
            for inst in &self.cfg.blocks[curr.0].instructions {
                if inst_reads(&inst.kind) {
                    return true;
                }
                if let InstructionKind::Assign { target, .. } = &inst.kind {
                    if Self::place_overwrites(target, held_place) {
                        blk_killed = true;
                        break;
                    }
                }
            }
            if !blk_killed {
                for &(succ, _) in &self.cfg.blocks[curr.0].successors {
                    if succ.0 < num_blocks && !visited[succ.0] {
                        visited[succ.0] = true;
                        queue.push_back(succ);
                    }
                }
            }
        }
        false
    }

    /// Verification Rule 3: Return Lifetime Invariants.
    /// Prevents returning references to local variables (which would dangle on stack frame deallocation).
    pub(crate) fn verify_return_lifetimes(&mut self) {
        if !self.cfg.has_return_borrow
            && self.loan_table.loans.is_empty()
            && self.ref_aliases.is_empty()
            && !self
                .cfg
                .var_types
                .values()
                .any(|t| self.cfg.type_can_hold_borrows(t))
        {
            return;
        }
        let has_ref_return_inst = self.cfg.blocks.iter().any(|b| {
            b.instructions.iter().any(|inst| match &inst.kind {
                InstructionKind::ReturnBorrow { .. } => true,
                InstructionKind::Return(Some(ret_var)) => {
                    !self.loan_table.loans.is_empty()
                        || self
                            .cfg
                            .var_types
                            .get(ret_var)
                            .is_some_and(|t| self.cfg.type_can_hold_borrows(t))
                }
                _ => false,
            })
        });
        if !has_ref_return_inst {
            return;
        }

        let ref_param_names: HashSet<&str> = self
            .func_params
            .iter()
            .filter(|p| {
                crate::consent::env::ConsentEnv::type_has_reference(&p.ty)
                    || self.type_has_reference(&p.ty)
            })
            .map(|p| p.name.as_str())
            .collect();

        for block in &self.cfg.blocks {
            for inst in &block.instructions {
                match &inst.kind {
                    InstructionKind::ReturnBorrow { target } => {
                        let mut is_safe =
                            self.place_originates_from_ref_param(target, &ref_param_names);

                        if !is_safe && !target.is_root() {
                            let root_name = target.root_name();
                            let mut possible_loan_vars = vec![root_name.to_string()];
                            if let Some(sources) = self.ref_aliases.get(root_name) {
                                possible_loan_vars.extend(sources.iter().cloned());
                            }

                            let mut saw_loan = false;
                            let mut all_loans_safe = true;
                            'outer_loan: for loan_var in &possible_loan_vars {
                                for loan in self.loan_table.loans.iter().filter(|l| {
                                    l.assigned_to_var.as_deref() == Some(loan_var.as_str())
                                }) {
                                    saw_loan = true;
                                    let root_places = self.resolve_all_root_origins(loan);
                                    let loan_safe = !root_places.is_empty()
                                        && root_places.iter().all(|rp| {
                                            self.place_originates_from_ref_param(
                                                rp,
                                                &ref_param_names,
                                            )
                                        });
                                    if !loan_safe {
                                        all_loans_safe = false;
                                        break 'outer_loan;
                                    }
                                }
                            }
                            if saw_loan && all_loans_safe {
                                is_safe = self.ref_aliases.get(root_name).is_none_or(|sources| {
                                    sources.iter().all(|s| {
                                        ref_param_names.contains(s.as_str())
                                            || self.loan_table.loans.iter().any(|l| {
                                                l.assigned_to_var.as_deref() == Some(s.as_str())
                                            })
                                    })
                                });
                            }
                        }

                        if !is_safe {
                            self.errors.push(
                                HrError::new(
                                    ErrorKind::Consent,
                                    format!(
                                        "🚫 Dangling Reference: Cannot return reference to local variable or by-value parameter '{target}' which will be dropped at end of function"
                                    ),
                                    Some(inst.span),
                                )
                                .with_hint(MSG_LOCAL_LIFETIME_HINT),
                            );
                        }
                    }
                    InstructionKind::Return(Some(ret_var)) => {
                        let mut has_loan = false;
                        let mut new_errors = Vec::new();
                        for loan in &self.loan_table.loans {
                            let matches_var = loan.assigned_to_var.as_deref()
                                == Some(ret_var.as_str())
                                || self.ref_aliases.get(ret_var).is_some_and(|sources| {
                                    loan.assigned_to_var
                                        .as_deref()
                                        .is_some_and(|v| sources.contains(v))
                                })
                                || self.stored_ref_sources.get(ret_var).is_some_and(|sources| {
                                    loan.assigned_to_var
                                        .as_deref()
                                        .is_some_and(|v| sources.contains(v))
                                });
                            if matches_var {
                                has_loan = true;
                                for root_place in self.resolve_all_root_origins(loan) {
                                    let origin_is_safe = self.place_originates_from_ref_param(
                                        root_place,
                                        &ref_param_names,
                                    );
                                    if !origin_is_safe {
                                        new_errors.push(
                                            HrError::new(
                                                ErrorKind::Consent,
                                                format!(
                                                    "🚫 Dangling Reference: Cannot return reference '{ret_var}' borrowing local variable or by-value parameter '{}' which will be dropped at end of function",
                                                    root_place
                                                ),
                                                Some(inst.span),
                                            )
                                            .with_hint(MSG_LOCAL_LIFETIME_HINT),
                                        );
                                    }
                                }
                            }
                        }
                        self.errors.extend(new_errors);

                        if has_loan {
                            if let Some(sources) = self.ref_aliases.get(ret_var) {
                                for src in sources {
                                    if ref_param_names.contains(src.as_str()) {
                                        continue;
                                    }
                                    let src_has_loan = self.loan_table.loans.iter().any(|l| {
                                        l.assigned_to_var.as_deref() == Some(src.as_str())
                                    });
                                    let src_is_ref = self.cfg.var_types.get(src).is_some_and(|t| {
                                        crate::consent::env::ConsentEnv::type_has_reference(t)
                                            || self.type_has_reference(t)
                                    });
                                    if !src_has_loan && src_is_ref {
                                        self.errors.push(
                                            HrError::new(
                                                ErrorKind::Consent,
                                                format!(
                                                    "🚫 Dangling Reference: Cannot return reference '{ret_var}' aliasing local '{src}' which will be dropped at end of function"
                                                ),
                                                Some(inst.span),
                                            )
                                            .with_hint(MSG_LOCAL_LIFETIME_HINT),
                                        );
                                    }
                                }
                            }
                        } else if !ref_param_names.contains(ret_var.as_str()) {
                            let is_ref = self.cfg.var_types.get(ret_var).is_some_and(|t| {
                                crate::consent::env::ConsentEnv::type_has_reference(t)
                                    || self.type_has_reference(t)
                            });
                            if is_ref {
                                let origin_is_safe =
                                    self.ref_aliases.get(ret_var).is_some_and(|sources| {
                                        !sources.is_empty()
                                            && sources
                                                .iter()
                                                .all(|s| ref_param_names.contains(s.as_str()))
                                    });
                                if !origin_is_safe {
                                    self.errors.push(
                                        HrError::new(
                                            ErrorKind::Consent,
                                            format!(
                                                "🚫 Dangling Reference: Cannot return reference '{ret_var}' borrowing local variable or by-value parameter which will be dropped at end of function"
                                            ),
                                            Some(inst.span),
                                        )
                                        .with_hint(MSG_LOCAL_LIFETIME_HINT),
                                    );
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Verifies via forward path-sensitive must-consume dataflow that linear capability types
    /// (`LinearCap`, `LinearToken`, `MustUseCap`, `CapToken`) are explicitly consumed (moved or
    /// returned) along every feasible control-flow path before function exit or reassignment.
    pub(crate) fn verify_linear_types(&mut self) {
        if !self.cfg.has_linear_vars {
            return;
        }
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum LinearState {
            Unborn,
            Unconsumed,
            Consumed,
        }

        fn is_linear_type(cfg: &ControlFlowGraph, ty: &HrType) -> Option<String> {
            match cfg.resolve_type(ty) {
                HrType::Named(name) if ControlFlowGraph::is_linear_type_name(&name) => Some(name),
                _ => None,
            }
        }

        let mut linear_vars: Vec<(&str, String)> = self
            .cfg
            .var_types
            .iter()
            .filter_map(|(v, ty)| is_linear_type(&self.cfg, ty).map(|tn| (v.as_str(), tn)))
            .collect();
        if linear_vars.is_empty() {
            return;
        }
        linear_vars.sort_unstable_by_key(|(v, _)| *v);

        let num_lin = linear_vars.len();
        let num_blocks = self.cfg.blocks.len();
        let var_to_idx: HashMap<&str, usize> = linear_vars
            .iter()
            .enumerate()
            .map(|(i, (v, _))| (*v, i))
            .collect();

        let mut entry_states = vec![LinearState::Unborn; num_blocks * num_lin];
        let mut exit_states = vec![LinearState::Unborn; num_blocks * num_lin];
        let mut visited = vec![false; num_blocks];
        let mut entry_buf = vec![LinearState::Unborn; num_lin];
        let mut curr_buf = vec![LinearState::Unborn; num_lin];

        let mut changed = true;
        while changed {
            changed = false;
            for block in &self.cfg.blocks {
                let b_id = block.id.0;
                let base = b_id * num_lin;
                if b_id == self.cfg.entry.0 {
                    entry_buf.fill(LinearState::Unborn);
                } else {
                    if !block.predecessors.iter().any(|&(p, _)| visited[p.0]) {
                        continue;
                    }
                    for (idx, dst) in entry_buf.iter_mut().enumerate() {
                        let mut merged = LinearState::Unborn;
                        for &(p, _) in &block.predecessors {
                            if !visited[p.0] {
                                continue;
                            }
                            match exit_states[p.0 * num_lin + idx] {
                                LinearState::Unconsumed => {
                                    merged = LinearState::Unconsumed;
                                    break;
                                }
                                LinearState::Consumed if merged == LinearState::Unborn => {
                                    merged = LinearState::Consumed;
                                }
                                _ => {}
                            }
                        }
                        *dst = merged;
                    }
                }

                curr_buf.copy_from_slice(&entry_buf);
                for inst in &block.instructions {
                    match &inst.kind {
                        InstructionKind::Assign { target, .. } if target.is_root() => {
                            if let Some(&idx) = var_to_idx.get(target.root_name()) {
                                curr_buf[idx] = LinearState::Unconsumed;
                            }
                        }
                        InstructionKind::Move(var) | InstructionKind::Return(Some(var)) => {
                            if let Some(&idx) = var_to_idx.get(var.as_str()) {
                                curr_buf[idx] = LinearState::Consumed;
                            }
                        }
                        _ => {}
                    }
                }

                if !visited[b_id]
                    || entry_states[base..base + num_lin] != entry_buf[..]
                    || exit_states[base..base + num_lin] != curr_buf[..]
                {
                    entry_states[base..base + num_lin].copy_from_slice(&entry_buf);
                    exit_states[base..base + num_lin].copy_from_slice(&curr_buf);
                    visited[b_id] = true;
                    changed = true;
                }
            }
        }

        let mut overwritten = vec![false; num_lin];
        for block in &self.cfg.blocks {
            let b_id = block.id.0;
            if !visited[b_id] {
                continue;
            }
            let base = b_id * num_lin;
            curr_buf.copy_from_slice(&entry_states[base..base + num_lin]);
            for inst in &block.instructions {
                match &inst.kind {
                    InstructionKind::Assign { target, is_decl } if target.is_root() => {
                        if let Some(&idx) = var_to_idx.get(target.root_name()) {
                            if !is_decl && curr_buf[idx] == LinearState::Unconsumed {
                                overwritten[idx] = true;
                            }
                            curr_buf[idx] = LinearState::Unconsumed;
                        }
                    }
                    InstructionKind::Move(var) | InstructionKind::Return(Some(var)) => {
                        if let Some(&idx) = var_to_idx.get(var.as_str()) {
                            curr_buf[idx] = LinearState::Consumed;
                        }
                    }
                    _ => {}
                }
            }
        }

        let exit_id = self.cfg.exit.0;
        let exit_base = exit_id * num_lin;
        for (idx, (var_name, ty_name)) in linear_vars.iter().enumerate() {
            let var_name = *var_name;
            let leaked_at_exit =
                visited[exit_id] && entry_states[exit_base + idx] == LinearState::Unconsumed;
            let never_consumed_in_loop = !visited[exit_id]
                && (0..num_blocks).any(|b| {
                    visited[b] && exit_states[b * num_lin + idx] == LinearState::Unconsumed
                })
                && !(0..num_blocks)
                    .any(|b| visited[b] && exit_states[b * num_lin + idx] == LinearState::Consumed);
            let unreached_decl = (!visited[exit_id]
                || (entry_states[exit_base + idx] == LinearState::Unborn
                    && !(0..num_blocks).any(|b| {
                        visited[b] && exit_states[b * num_lin + idx] != LinearState::Unborn
                    })))
                && !self.cfg.blocks.iter().any(|b| {
                    b.instructions.iter().any(|i| {
                        matches!(
                            &i.kind,
                            InstructionKind::Move(v) | InstructionKind::Return(Some(v))
                                if v == var_name
                        )
                    })
                });
            if leaked_at_exit || overwritten[idx] || never_consumed_in_loop || unreached_decl {
                self.errors.push(
                    HrError::new(
                        ErrorKind::Consent,
                        format!(
                            "🚫 Unconsumed Linear Capability: Linear variable '{var_name}' of type '{ty_name}' must be explicitly consumed (moved or returned) along all control-flow paths before function exit"
                        ),
                        Some(self.func_span),
                    )
                    .with_hint("Linear capability tokens cannot be implicitly dropped; pass to a consumer or return by value on every branch"),
                );
            }
        }
    }
}
