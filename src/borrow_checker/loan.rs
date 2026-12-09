use rustc_hash::FxHashMap as HashMap;

use crate::{
    borrow_checker::cfg::{ControlFlowGraph, PointId},
    span::Span,
};

/// Efficient BitSet for liveness and loan range tracking across CFG points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitSet {
    words: Vec<u64>,
    len: usize,
}

impl BitSet {
    pub fn new(len: usize) -> Self {
        let num_words = len.div_ceil(64);
        Self {
            words: vec![0; num_words],
            len,
        }
    }

    pub fn set(&mut self, index: usize) {
        if index < self.len {
            self.words[index / 64] |= 1 << (index % 64);
        }
    }

    pub fn clear_bit(&mut self, index: usize) {
        if index < self.len {
            self.words[index / 64] &= !(1 << (index % 64));
        }
    }

    pub fn contains(&self, index: usize) -> bool {
        if index < self.len {
            (self.words[index / 64] & (1 << (index % 64))) != 0
        } else {
            false
        }
    }

    pub fn union_with(&mut self, other: &BitSet) -> bool {
        let mut changed = false;
        for (w1, w2) in self.words.iter_mut().zip(other.words.iter()) {
            let old = *w1;
            *w1 |= *w2;
            if *w1 != old {
                changed = true;
            }
        }
        changed
    }

    /// Sets `self = gen | (live_out & !kill)` and returns `true` if any bit changed.
    #[inline]
    pub fn set_gen_or_out_minus_kill(
        &mut self,
        gen: &BitSet,
        live_out: &BitSet,
        kill: &BitSet,
    ) -> bool {
        let mut changed = false;
        for i in 0..self.words.len() {
            let next = gen.words[i] | (live_out.words[i] & !kill.words[i]);
            if self.words[i] != next {
                self.words[i] = next;
                changed = true;
            }
        }
        changed
    }

    /// Unions `a & b` into `self`.
    #[inline]
    pub fn union_intersection(&mut self, a: &BitSet, b: &BitSet) {
        for ((dst, wa), wb) in self
            .words
            .iter_mut()
            .zip(a.words.iter())
            .zip(b.words.iter())
        {
            *dst |= *wa & *wb;
        }
    }

    pub fn clear_all(&mut self) {
        self.words.fill(0);
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|w| *w == 0)
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn iter(&self) -> BitSetIter<'_> {
        BitSetIter {
            set: self,
            current_index: 0,
        }
    }
}

pub struct BitSetIter<'a> {
    set: &'a BitSet,
    current_index: usize,
}

impl<'a> Iterator for BitSetIter<'a> {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        while self.current_index < self.set.len {
            let word_idx = self.current_index / 64;
            let bit_offset = self.current_index % 64;
            let masked = self.set.words[word_idx] >> bit_offset;
            if masked != 0 {
                let tz = masked.trailing_zeros() as usize;
                let idx = self.current_index + tz;
                if idx < self.set.len {
                    self.current_index = idx + 1;
                    return Some(idx);
                }
                self.current_index = self.set.len;
                return None;
            }
            self.current_index = (word_idx + 1) * 64;
        }
        None
    }
}

pub type LoanId = usize;

use crate::borrow_checker::cfg::Place;

/// Representation of an active loan of a variable.
#[derive(Debug, Clone)]
pub struct Loan {
    pub id: LoanId,
    pub origin_place: Place,
    pub is_mutable: bool,
    pub span: Span,
    pub active_points: BitSet,
    pub assigned_to_var: Option<String>,
    pub parent_loan: Option<LoanId>,
}

/// Table tracking all instantiated loans and their lifetime regions.
#[derive(Debug, Clone, Default)]
pub struct LoanTable {
    pub loans: Vec<Loan>,
}

impl LoanTable {
    pub fn new() -> Self {
        Self { loans: Vec::new() }
    }

    pub fn register_loan(&mut self, loan: Loan) -> LoanId {
        let id = loan.id;
        self.loans.push(loan);
        id
    }

    pub fn get(&self, id: LoanId) -> Option<&Loan> {
        self.loans.iter().find(|l| l.id == id)
    }

    pub fn loans_for_var(&self, origin_var: &str) -> Vec<&Loan> {
        self.loans
            .iter()
            .filter(|l| l.origin_place.root_name() == origin_var)
            .collect()
    }

    pub fn active_loans_at_point(&self, point: PointId) -> Vec<&Loan> {
        self.loans
            .iter()
            .filter(|l| l.active_points.contains(point.0))
            .collect()
    }
}

/// BitSet-based Liveness Analysis calculating Non-Lexical Lifetimes (NLL).
#[derive(Debug, Clone)]
pub struct LivenessAnalysis {
    pub total_points: usize,
    /// Maps variable name -> BitSet of PointIds where the variable is live.
    pub var_live_points: HashMap<String, BitSet>,
}

impl LivenessAnalysis {
    /// Computes variable liveness across all points in the CFG using dense bitset backward dataflow.
    pub fn compute(cfg: &ControlFlowGraph) -> Self {
        let total_points = cfg.total_points;
        let mut var_to_idx: HashMap<&str, usize> = HashMap::default();
        let mut idx_to_name: Vec<&str> = Vec::new();

        for block in &cfg.blocks {
            for inst in &block.instructions {
                if let Some(v) = inst.kind.def_var() {
                    if !var_to_idx.contains_key(v) {
                        let idx = idx_to_name.len();
                        var_to_idx.insert(v, idx);
                        idx_to_name.push(v);
                    }
                }
                if let Some(v) = inst.kind.used_root_var() {
                    if !var_to_idx.contains_key(v) {
                        let idx = idx_to_name.len();
                        var_to_idx.insert(v, idx);
                        idx_to_name.push(v);
                    }
                }
            }
        }

        let num_vars = idx_to_name.len();
        if num_vars == 0 {
            return Self {
                total_points,
                var_live_points: HashMap::default(),
            };
        }

        let num_blocks = cfg.blocks.len();
        let mut block_gen: Vec<BitSet> = Vec::with_capacity(num_blocks);
        let mut block_kill: Vec<BitSet> = Vec::with_capacity(num_blocks);

        for block in &cfg.blocks {
            let mut gen = BitSet::new(num_vars);
            let mut kill = BitSet::new(num_vars);
            for inst in block.instructions.iter().rev() {
                if let Some(v) = inst.kind.def_var() {
                    if let Some(&v_idx) = var_to_idx.get(v) {
                        gen.clear_bit(v_idx);
                        kill.set(v_idx);
                    }
                }
                if let Some(v) = inst.kind.used_root_var() {
                    if let Some(&v_idx) = var_to_idx.get(v) {
                        kill.clear_bit(v_idx);
                        gen.set(v_idx);
                    }
                }
            }
            block_gen.push(gen);
            block_kill.push(kill);
        }

        let mut live_in: Vec<BitSet> = (0..num_blocks).map(|_| BitSet::new(num_vars)).collect();
        let mut live_out: Vec<BitSet> = (0..num_blocks).map(|_| BitSet::new(num_vars)).collect();
        let mut scratch_out = BitSet::new(num_vars);

        let mut changed = true;
        while changed {
            changed = false;
            for b_idx in (0..num_blocks).rev() {
                scratch_out.clear_all();
                for &(succ_id, _) in &cfg.blocks[b_idx].successors {
                    if succ_id.0 < num_blocks {
                        scratch_out.union_with(&live_in[succ_id.0]);
                    }
                }
                if live_out[b_idx] != scratch_out {
                    live_out[b_idx].words.copy_from_slice(&scratch_out.words);
                    changed = true;
                }
                if live_in[b_idx].set_gen_or_out_minus_kill(
                    &block_gen[b_idx],
                    &live_out[b_idx],
                    &block_kill[b_idx],
                ) {
                    changed = true;
                }
            }
        }

        let mut live_points_by_var: Vec<BitSet> =
            (0..num_vars).map(|_| BitSet::new(total_points)).collect();
        let mut cur_live = BitSet::new(num_vars);

        for (b_idx, block) in cfg.blocks.iter().enumerate() {
            cur_live.words.copy_from_slice(&live_out[b_idx].words);
            for inst in block.instructions.iter().rev() {
                let point_id = inst.point.0;
                for v_idx in cur_live.iter() {
                    live_points_by_var[v_idx].set(point_id);
                }
                if let Some(v) = inst.kind.def_var() {
                    if let Some(&v_idx) = var_to_idx.get(v) {
                        cur_live.clear_bit(v_idx);
                    }
                }
                if let Some(v) = inst.kind.used_root_var() {
                    if let Some(&v_idx) = var_to_idx.get(v) {
                        cur_live.set(v_idx);
                        live_points_by_var[v_idx].set(point_id);
                    }
                }
            }
        }

        let mut var_live_points: HashMap<String, BitSet> =
            HashMap::with_capacity_and_hasher(num_vars, Default::default());
        for (name, pts) in idx_to_name.into_iter().zip(live_points_by_var) {
            var_live_points.insert(name.to_string(), pts);
        }

        Self {
            total_points,
            var_live_points,
        }
    }

    /// Computes the Non-Lexical Lifetime (NLL) active points for a loan.
    /// Uses forward CFG reachability from borrow_point intersected with variable liveness
    /// so loop-carried loans survive back-edges without contaminating dead scopes prior to the borrow.
    pub fn compute_loan_active_points(
        &self,
        cfg: &ControlFlowGraph,
        borrow_point: PointId,
        ref_var: Option<&str>,
    ) -> BitSet {
        let mut active = BitSet::new(self.total_points);
        active.set(borrow_point.0);

        let reachable_opt =
            self.compute_reachable_points_from(cfg, borrow_point, ref_var, &mut active);

        if let Some(r_var) = ref_var {
            if let Some(live_set) = self.var_live_points.get(r_var) {
                if let Some(ref reachable_points) = reachable_opt {
                    active.union_intersection(live_set, reachable_points);
                } else {
                    active.union_with(live_set);
                }
            }
        } else if borrow_point.0 + 1 < self.total_points {
            active.set(borrow_point.0 + 1);
        }

        active
    }

    /// Computes CFG points reachable forward from `borrow_point`, and if `ref_var` is defined
    /// later in the same basic block (e.g. `fr tup ~> (&jk x, 1, &jk x)`), marks the evaluation
    /// points up to `Assign(r_var)` as active on the expression stack.
    pub fn compute_reachable_points_from(
        &self,
        cfg: &ControlFlowGraph,
        borrow_point: PointId,
        ref_var: Option<&str>,
        active: &mut BitSet,
    ) -> Option<BitSet> {
        let mut borrow_block_idx = None;
        let mut borrow_inst_idx = None;

        'find_block: for (b_idx, block) in cfg.blocks.iter().enumerate() {
            for (i_idx, inst) in block.instructions.iter().enumerate() {
                if inst.point == borrow_point {
                    borrow_block_idx = Some(b_idx);
                    borrow_inst_idx = Some(i_idx);
                    break 'find_block;
                }
            }
        }

        let (b_idx, i_idx) = (borrow_block_idx?, borrow_inst_idx?);
        let mut def_point: Option<PointId> = None;
        if let Some(r_var) = ref_var {
            let block_insts = &cfg.blocks[b_idx].instructions[i_idx..];
            if let Some(def_rel_idx) = block_insts.iter().position(|inst| match &inst.kind {
                crate::borrow_checker::cfg::InstructionKind::Assign { target, .. } => {
                    target.root_name() == r_var
                }
                _ => false,
            }) {
                def_point = Some(block_insts[def_rel_idx].point);
                for inst in &block_insts[..=def_rel_idx] {
                    active.set(inst.point.0);
                }
            } else {
                // Cross-block tail expression (e.g. `IfExpr` / `MatchExpr` flowing into join block `Assign(r_var)`).
                let tail_all_meta = block_insts[1..].iter().all(|inst| {
                    matches!(
                        inst.kind,
                        crate::borrow_checker::cfg::InstructionKind::Nop
                            | crate::borrow_checker::cfg::InstructionKind::StorageDead(_)
                    )
                });
                if tail_all_meta {
                    def_point =
                        Self::mark_join_block_assign(cfg, b_idx, block_insts, r_var, active);
                }
            }
        }

        let kills_holder = |inst: &crate::borrow_checker::cfg::Instruction| -> bool {
            let Some(r_var) = ref_var else {
                return false;
            };
            if inst.point == borrow_point || Some(inst.point) == def_point {
                return false;
            }
            matches!(
                &inst.kind,
                crate::borrow_checker::cfg::InstructionKind::Assign {
                    target,
                    is_decl: false,
                } if target.is_root() && target.root_name() == r_var
            )
        };

        let num_blocks = cfg.blocks.len();
        let mut reachable_points = BitSet::new(self.total_points);
        let mut visited_entry = vec![false; num_blocks];
        let mut queue = alloc::collections::VecDeque::new();

        let mut start_killed = false;
        for inst in &cfg.blocks[b_idx].instructions[i_idx + 1..] {
            if kills_holder(inst) {
                start_killed = true;
                break;
            }
            reachable_points.set(inst.point.0);
        }

        if !start_killed {
            for &(succ_id, _) in &cfg.blocks[b_idx].successors {
                if succ_id.0 < num_blocks && !visited_entry[succ_id.0] {
                    visited_entry[succ_id.0] = true;
                    queue.push_back(succ_id);
                }
            }
        }

        while let Some(curr_id) = queue.pop_front() {
            if curr_id.0 >= num_blocks {
                continue;
            }
            let mut block_killed = false;
            for inst in &cfg.blocks[curr_id.0].instructions {
                if kills_holder(inst) {
                    block_killed = true;
                    break;
                }
                reachable_points.set(inst.point.0);
            }
            if !block_killed {
                for &(succ_id, _) in &cfg.blocks[curr_id.0].successors {
                    if succ_id.0 < num_blocks && !visited_entry[succ_id.0] {
                        visited_entry[succ_id.0] = true;
                        queue.push_back(succ_id);
                    }
                }
            }
        }

        Some(reachable_points)
    }

    fn mark_join_block_assign(
        cfg: &ControlFlowGraph,
        borrow_block_idx: usize,
        tail_insts: &[crate::borrow_checker::cfg::Instruction],
        r_var: &str,
        active: &mut BitSet,
    ) -> Option<PointId> {
        use crate::borrow_checker::cfg::{EdgeKind, InstructionKind};
        let num_blocks = cfg.blocks.len();
        let mut visited = vec![false; num_blocks];
        visited[borrow_block_idx] = true;
        let mut stack: Vec<(usize, Vec<usize>)> = Vec::new();
        let base_pts: Vec<usize> = tail_insts.iter().map(|ti| ti.point.0).collect();

        for &(succ_id, edge) in &cfg.blocks[borrow_block_idx].successors {
            if !matches!(edge, EdgeKind::LoopHead | EdgeKind::Return)
                && succ_id.0 < num_blocks
                && !visited[succ_id.0]
            {
                visited[succ_id.0] = true;
                stack.push((succ_id.0, base_pts.clone()));
            }
        }

        while let Some((blk_idx, mut path_pts)) = stack.pop() {
            let succ_insts = &cfg.blocks[blk_idx].instructions;
            let mut meta_only = true;
            for inst in succ_insts {
                match &inst.kind {
                    InstructionKind::Nop | InstructionKind::StorageDead(_) => {
                        path_pts.push(inst.point.0);
                    }
                    InstructionKind::VarDecl { var, .. } if var == r_var => {
                        path_pts.push(inst.point.0);
                    }
                    InstructionKind::Assign { target, .. } if target.root_name() == r_var => {
                        path_pts.push(inst.point.0);
                        for pt in path_pts {
                            active.set(pt);
                        }
                        return Some(inst.point);
                    }
                    _ => {
                        meta_only = false;
                        break;
                    }
                }
            }
            if meta_only {
                for &(next_id, edge) in &cfg.blocks[blk_idx].successors {
                    if !matches!(edge, EdgeKind::LoopHead | EdgeKind::Return)
                        && next_id.0 < num_blocks
                        && !visited[next_id.0]
                    {
                        visited[next_id.0] = true;
                        stack.push((next_id.0, path_pts.clone()));
                    }
                }
            }
        }
        None
    }
}
