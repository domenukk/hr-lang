//! Typed CFG MIR optimization passes (bounded fixpoint loop):
//! 1. Exact bitset CFG dominator analysis (`#![no_std]` + `alloc`).
//! 2. Dominance-guarded single-definition constant & scalar copy propagation, pure constant
//!    folding (width/signedness-aware, shifts, bools, finite floats), sound algebraic identities,
//!    and wrapping-mode power-of-2 strength reduction.
//! 3. Pure-assignment dead-code elimination (preserving drops, calls, MMIO, and trapping ops).
//! 4. Constant `SwitchInt` folding into unconditional `Goto`.
//! 5. Jump-to-jump trampoline threading.
//! 6. Unreachable basic block pruning with contiguous `BlockId` remapping.
//! 7. Single-predecessor basic-block fusion.

use alloc::{vec, vec::Vec};

use super::{
    opt_fold::{
        eliminate_local_cse, fold_binary_const, fold_unary_const, is_scalar_copy_ty,
        rvalue_is_pure_for_dce, simplify_binary_algebraic,
    },
    opt_inline::{inline_small_pure_functions_pass, optimize_self_recursion, MAX_INLINE_PASSES},
    BasicBlock, BlockId, LocalId, MirConst, MirFunction, MirOperand, MirOverflowMode, MirPlace,
    MirProgram, MirProjection, MirRvalue, MirStmt, MirTerminator,
};
use crate::ast::types::HrType;

const MAX_OPT_ROUNDS: usize = 4;
const MAX_TRAMPOLINE_HOPS: usize = 16;
const WORD_BITS: usize = 64;

fn run_scalar_opt_fixpoint(func: &mut MirFunction, mode: MirOverflowMode) {
    for _ in 0..MAX_OPT_ROUNDS {
        let mut changed = false;
        changed |= propagate_and_fold_constants(func, mode);
        changed |= eliminate_local_cse(func, mode);
        changed |= eliminate_dead_pure_assigns(func, mode);
        changed |= simplify_constant_switches(func);
        changed |= thread_empty_gotos(func);
        changed |= prune_unreachable_blocks(func);
        if fuse_single_pred_blocks(func) {
            changed = true;
            changed |= prune_unreachable_blocks(func);
        }
        if !changed {
            break;
        }
    }
}

/// Optimizes every function in `program` in place via a bounded fixpoint loop, including
/// compact pure-function inlining, wrapping-mode self-TCO / associative accumulator recursion,
/// dominance-guarded constant/copy propagation, per-block local CSE, and CFG simplification.
pub fn optimize_mir_program(program: &mut MirProgram) {
    let mode = program.overflow_mode;
    for func in &mut program.functions {
        run_scalar_opt_fixpoint(func, mode);
    }

    let mut growth_per_caller = vec![0usize; program.functions.len()];
    let mut block_growth_per_caller = vec![0usize; program.functions.len()];
    for _ in 0..MAX_INLINE_PASSES {
        if !inline_small_pure_functions_pass(
            program,
            &mut growth_per_caller,
            &mut block_growth_per_caller,
        ) {
            break;
        }
        for func in &mut program.functions {
            run_scalar_opt_fixpoint(func, mode);
        }
    }

    for func in &mut program.functions {
        if optimize_self_recursion(func, mode) {
            run_scalar_opt_fixpoint(func, mode);
        }
        compact_unused_locals(func);
    }
}

struct CfgDomInfo {
    n: usize,
    words: usize,
    reachable: Vec<bool>,
    dom_bits: Vec<u64>,
}

impl CfgDomInfo {
    fn compute(func: &MirFunction) -> Self {
        let n = func.blocks.len();
        let words = n.div_ceil(WORD_BITS).max(1);
        let mut reachable = vec![false; n];
        let mut postorder = Vec::with_capacity(n);

        if n > 0 {
            // Iterative postorder DFS from entry BlockId(0) (no recursion stack overflow).
            let mut stack: Vec<(usize, bool)> = vec![(0, false)];
            while let Some((u, expanded)) = stack.pop() {
                if u >= n {
                    continue;
                }
                if expanded {
                    postorder.push(u);
                    continue;
                }
                if reachable[u] {
                    continue;
                }
                reachable[u] = true;
                stack.push((u, true));
                push_block_succs(&func.blocks[u].terminator, |succ| {
                    if succ.0 < n && !reachable[succ.0] {
                        stack.push((succ.0, false));
                    }
                });
            }
        }
        postorder.reverse();
        let rpo = postorder;

        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &u in &rpo {
            push_block_succs(&func.blocks[u].terminator, |succ| {
                if succ.0 < n {
                    preds[succ.0].push(u);
                }
            });
        }

        let mut dom_bits = vec![0u64; n * words];
        if n > 0 {
            let tail_rem = n % WORD_BITS;
            let last_word_mask = if tail_rem == 0 {
                u64::MAX
            } else {
                (1u64 << tail_rem) - 1
            };
            dom_bits[0] = 1u64;
            for &b in &rpo {
                if b == 0 {
                    continue;
                }
                let base = b * words;
                for (w, slot) in dom_bits[base..base + words].iter_mut().enumerate() {
                    *slot = if w + 1 == words {
                        last_word_mask
                    } else {
                        u64::MAX
                    };
                }
            }

            let mut scratch = vec![0u64; words];
            let mut changed = true;
            while changed {
                changed = false;
                for &b in &rpo {
                    if b == 0 || preds[b].is_empty() {
                        continue;
                    }
                    let first_p = preds[b][0];
                    let p0_base = first_p * words;
                    scratch.copy_from_slice(&dom_bits[p0_base..p0_base + words]);
                    for &p in preds[b].iter().skip(1) {
                        let p_base = p * words;
                        for (dst, &src) in scratch.iter_mut().zip(&dom_bits[p_base..p_base + words])
                        {
                            *dst &= src;
                        }
                    }
                    scratch[b / WORD_BITS] |= 1u64 << (b % WORD_BITS);
                    let b_base = b * words;
                    if dom_bits[b_base..b_base + words] != scratch[..] {
                        dom_bits[b_base..b_base + words].copy_from_slice(&scratch);
                        changed = true;
                    }
                }
            }
        }

        Self {
            n,
            words,
            reachable,
            dom_bits,
        }
    }

    #[inline]
    fn dominates(&self, def_bb: usize, use_bb: usize) -> bool {
        if def_bb >= self.n || use_bb >= self.n {
            return false;
        }
        if !self.reachable[def_bb] || !self.reachable[use_bb] {
            return false;
        }
        let word = self.dom_bits[use_bb * self.words + (def_bb / WORD_BITS)];
        ((word >> (def_bb % WORD_BITS)) & 1) != 0
    }

    #[inline]
    fn strictly_dominates_point(
        &self,
        def_bb: usize,
        def_stmt: usize,
        use_bb: usize,
        use_stmt: usize,
    ) -> bool {
        if def_bb == use_bb {
            def_bb < self.n && self.reachable[def_bb] && def_stmt < use_stmt
        } else {
            self.dominates(def_bb, use_bb)
        }
    }
}

fn push_block_succs(term: &MirTerminator, mut f: impl FnMut(BlockId)) {
    match term {
        MirTerminator::Goto(t) | MirTerminator::Call { target: t, .. } => f(*t),
        MirTerminator::SwitchInt {
            targets, otherwise, ..
        } => {
            for (_, t) in targets {
                f(*t);
            }
            f(*otherwise);
        }
        MirTerminator::Return | MirTerminator::Unreachable => {}
    }
}

#[derive(Clone, Copy)]
struct DefSite {
    bb: usize,
    stmt: usize,
}

struct ConstDef {
    site: DefSite,
    value: MirConst,
}

#[derive(Clone, Copy)]
struct CopyDef {
    site: DefSite,
    src: LocalId,
}

struct LocalAnalysis {
    writes: Vec<u32>,
    addr_taken: Vec<bool>,
    single_def_site: Vec<Option<DefSite>>,
}

impl LocalAnalysis {
    fn compute(func: &MirFunction) -> Self {
        let len = func.locals.len();
        let mut writes = vec![0u32; len];
        let mut addr_taken = vec![false; len];
        let mut single_def_site: Vec<Option<DefSite>> = vec![None; len];

        for w in writes.iter_mut().skip(1).take(func.param_count) {
            *w = 1; // Implicit entry write for parameters.
        }

        for (bb_idx, bb) in func.blocks.iter().enumerate() {
            for (stmt_idx, stmt) in bb.stmts.iter().enumerate() {
                if let MirStmt::Assign { place, rvalue } = stmt {
                    if place.local.0 < len {
                        if place.projections.is_empty() {
                            writes[place.local.0] = writes[place.local.0].saturating_add(1);
                            if writes[place.local.0] == 1 {
                                single_def_site[place.local.0] = Some(DefSite {
                                    bb: bb_idx,
                                    stmt: stmt_idx,
                                });
                            } else {
                                single_def_site[place.local.0] = None;
                            }
                        } else {
                            writes[place.local.0] = writes[place.local.0].saturating_add(2);
                            single_def_site[place.local.0] = None;
                        }
                    }
                    if let MirRvalue::Ref {
                        mutable,
                        place: rplace,
                    } = rvalue
                    {
                        if rplace.local.0 < len {
                            addr_taken[rplace.local.0] = true;
                            if *mutable {
                                writes[rplace.local.0] = writes[rplace.local.0].saturating_add(2);
                                single_def_site[rplace.local.0] = None;
                            }
                        }
                    }
                }
            }
            if let MirTerminator::Call { dest, .. } = &bb.terminator {
                if dest.local.0 < len {
                    if dest.projections.is_empty() {
                        writes[dest.local.0] = writes[dest.local.0].saturating_add(1);
                        if writes[dest.local.0] == 1 {
                            single_def_site[dest.local.0] = Some(DefSite {
                                bb: bb_idx,
                                stmt: usize::MAX,
                            });
                        } else {
                            single_def_site[dest.local.0] = None;
                        }
                    } else {
                        writes[dest.local.0] = writes[dest.local.0].saturating_add(2);
                        single_def_site[dest.local.0] = None;
                    }
                }
            }
        }

        Self {
            writes,
            addr_taken,
            single_def_site,
        }
    }
}

struct DomSubCtx<'a> {
    const_defs: &'a [Option<ConstDef>],
    copy_defs: &'a [Option<CopyDef>],
    doms: &'a CfgDomInfo,
}

fn subst_place_indices(
    place: &mut MirPlace,
    use_bb: usize,
    use_stmt: usize,
    sub: &DomSubCtx<'_>,
) -> bool {
    let mut changed = false;
    for proj in &mut place.projections {
        if let MirProjection::Index(idx_loc) = proj {
            if let Some(cdef) = sub.copy_defs.get(idx_loc.0).and_then(Option::as_ref) {
                if sub
                    .doms
                    .strictly_dominates_point(cdef.site.bb, cdef.site.stmt, use_bb, use_stmt)
                {
                    *idx_loc = cdef.src;
                    changed = true;
                }
            }
        }
    }
    changed
}

fn subst_operand_dom(
    op: &mut MirOperand,
    use_bb: usize,
    use_stmt: usize,
    sub: &DomSubCtx<'_>,
) -> bool {
    let mut changed = false;
    if let MirOperand::Copy(p) | MirOperand::Move(p) = op {
        changed |= subst_place_indices(p, use_bb, use_stmt, sub);
        if p.projections.is_empty() {
            if let Some(cdef) = sub.const_defs.get(p.local.0).and_then(Option::as_ref) {
                if sub
                    .doms
                    .strictly_dominates_point(cdef.site.bb, cdef.site.stmt, use_bb, use_stmt)
                {
                    *op = MirOperand::Const(cdef.value.clone());
                    return true;
                }
            }
            if let Some(cdef) = sub.copy_defs.get(p.local.0).and_then(Option::as_ref) {
                if sub
                    .doms
                    .strictly_dominates_point(cdef.site.bb, cdef.site.stmt, use_bb, use_stmt)
                {
                    p.local = cdef.src;
                    return true;
                }
            }
        }
    }
    changed
}

fn propagate_and_fold_constants(func: &mut MirFunction, mode: MirOverflowMode) -> bool {
    let doms = CfgDomInfo::compute(func);
    let analysis = LocalAnalysis::compute(func);
    let n_locals = func.locals.len();

    let mut const_defs: Vec<Option<ConstDef>> = (0..n_locals).map(|_| None).collect();
    let mut copy_defs: Vec<Option<CopyDef>> = vec![None; n_locals];

    for (bb_idx, bb) in func.blocks.iter().enumerate() {
        if !doms.reachable[bb_idx] {
            continue;
        }
        for (stmt_idx, stmt) in bb.stmts.iter().enumerate() {
            let MirStmt::Assign { place, rvalue } = stmt else {
                continue;
            };
            if !place.projections.is_empty()
                || place.local.0 <= func.param_count
                || analysis.writes.get(place.local.0).copied() != Some(1)
                || analysis.addr_taken.get(place.local.0).copied() == Some(true)
            {
                continue;
            }
            match rvalue {
                MirRvalue::Use(MirOperand::Const(c)) if !matches!(c, MirConst::Str(_)) => {
                    if let Some(slot) = const_defs.get_mut(place.local.0) {
                        *slot = Some(ConstDef {
                            site: DefSite {
                                bb: bb_idx,
                                stmt: stmt_idx,
                            },
                            value: c.clone(),
                        });
                    }
                }
                MirRvalue::Use(MirOperand::Copy(src) | MirOperand::Move(src))
                    if src.projections.is_empty()
                        && src.local != place.local
                        && src.local.0 != 0
                        && analysis
                            .writes
                            .get(src.local.0)
                            .copied()
                            .is_some_and(|w| w <= 1)
                        && analysis.addr_taken.get(src.local.0).copied() == Some(false) =>
                {
                    let dst_meta = &func.locals[place.local.0];
                    let src_meta = &func.locals[src.local.0];
                    let types_ok = dst_meta.drop_fn.is_none()
                        && src_meta.drop_fn.is_none()
                        && is_scalar_copy_ty(&dst_meta.ty)
                        && dst_meta.ty == src_meta.ty;
                    let src_dominates_dst = if src.local.0 <= func.param_count {
                        true
                    } else if let Some(s_site) =
                        analysis.single_def_site.get(src.local.0).copied().flatten()
                    {
                        doms.strictly_dominates_point(s_site.bb, s_site.stmt, bb_idx, stmt_idx)
                    } else {
                        false
                    };
                    if types_ok && src_dominates_dst {
                        if let Some(slot) = copy_defs.get_mut(place.local.0) {
                            *slot = Some(CopyDef {
                                site: DefSite {
                                    bb: bb_idx,
                                    stmt: stmt_idx,
                                },
                                src: src.local,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let mut changed = false;
    for (bb_idx, bb) in func.blocks.iter_mut().enumerate() {
        if !doms.reachable[bb_idx] {
            continue;
        }
        for (stmt_idx, stmt) in bb.stmts.iter_mut().enumerate() {
            let sub = DomSubCtx {
                const_defs: &const_defs,
                copy_defs: &copy_defs,
                doms: &doms,
            };
            match stmt {
                MirStmt::Assign { place, rvalue } => {
                    changed |= subst_place_indices(place, bb_idx, stmt_idx, &sub);
                    match rvalue {
                        MirRvalue::Use(op) => {
                            changed |= subst_operand_dom(op, bb_idx, stmt_idx, &sub);
                        }
                        MirRvalue::UnaryOp { op, operand, .. } => {
                            changed |= subst_operand_dom(operand, bb_idx, stmt_idx, &sub);
                            if let MirOperand::Const(c) = operand {
                                if let Some(folded) = fold_unary_const(*op, c, mode) {
                                    *rvalue = MirRvalue::Use(MirOperand::Const(folded));
                                    changed = true;
                                }
                            }
                        }
                        MirRvalue::BinaryOp { op, lhs, rhs, ty } => {
                            changed |= subst_operand_dom(lhs, bb_idx, stmt_idx, &sub);
                            changed |= subst_operand_dom(rhs, bb_idx, stmt_idx, &sub);
                            if let (MirOperand::Const(lc), MirOperand::Const(rc)) =
                                (lhs as &MirOperand, rhs as &MirOperand)
                            {
                                if let Some(folded) = fold_binary_const(*op, lc, rc, mode) {
                                    *rvalue = MirRvalue::Use(MirOperand::Const(folded));
                                    changed = true;
                                }
                            } else if let Some(simplified) =
                                simplify_binary_algebraic(*op, lhs, rhs, ty, mode)
                            {
                                *rvalue = simplified;
                                changed = true;
                            }
                        }
                        MirRvalue::Cast { operand, to_ty, .. } => {
                            changed |= subst_operand_dom(operand, bb_idx, stmt_idx, &sub);
                            if let (MirOperand::Const(MirConst::Int(v)), HrType::SizedInt(kind)) =
                                (operand, to_ty)
                            {
                                *rvalue = MirRvalue::Use(MirOperand::Const(MirConst::SizedInt {
                                    bits: kind.normalize_bits(*v as u64),
                                    kind: *kind,
                                }));
                                changed = true;
                            }
                        }
                        MirRvalue::Aggregate { operands, .. } => {
                            for op in operands {
                                changed |= subst_operand_dom(op, bb_idx, stmt_idx, &sub);
                            }
                        }
                        MirRvalue::Len(op)
                        | MirRvalue::Discriminant(op)
                        | MirRvalue::MemReadU16(op) => {
                            changed |= subst_operand_dom(op, bb_idx, stmt_idx, &sub);
                        }
                        MirRvalue::Ref { place: rplace, .. } => {
                            changed |= subst_place_indices(rplace, bb_idx, stmt_idx, &sub);
                        }
                    }
                    if place.projections.is_empty()
                        && place.local.0 > func.param_count
                        && analysis.writes.get(place.local.0).copied() == Some(1)
                        && analysis.addr_taken.get(place.local.0).copied() == Some(false)
                    {
                        if let MirRvalue::Use(MirOperand::Const(c)) = rvalue {
                            if !matches!(c, MirConst::Str(_)) {
                                if let Some(slot) = const_defs.get_mut(place.local.0) {
                                    *slot = Some(ConstDef {
                                        site: DefSite {
                                            bb: bb_idx,
                                            stmt: stmt_idx,
                                        },
                                        value: c.clone(),
                                    });
                                }
                                if let Some(slot) = copy_defs.get_mut(place.local.0) {
                                    *slot = None;
                                }
                            }
                        }
                    }
                }
                MirStmt::Print { operand, .. } => {
                    changed |= subst_operand_dom(operand, bb_idx, stmt_idx, &sub);
                }
                MirStmt::MemWriteU16 { addr, value } => {
                    changed |= subst_operand_dom(addr, bb_idx, stmt_idx, &sub);
                    changed |= subst_operand_dom(value, bb_idx, stmt_idx, &sub);
                }
                MirStmt::StorageLive(_)
                | MirStmt::StorageDead(_)
                | MirStmt::Drop { .. }
                | MirStmt::SlobStep { .. }
                | MirStmt::Nop => {}
            }
        }
        let sub = DomSubCtx {
            const_defs: &const_defs,
            copy_defs: &copy_defs,
            doms: &doms,
        };
        match &mut bb.terminator {
            MirTerminator::SwitchInt { discr, .. } => {
                changed |= subst_operand_dom(discr, bb_idx, usize::MAX, &sub);
            }
            MirTerminator::Call {
                callee,
                args,
                dest,
                is_indirect,
                ..
            } => {
                if *is_indirect {
                    changed |= subst_operand_dom(callee, bb_idx, usize::MAX, &sub);
                }
                for arg in args {
                    changed |= subst_operand_dom(arg, bb_idx, usize::MAX, &sub);
                }
                changed |= subst_place_indices(dest, bb_idx, usize::MAX, &sub);
            }
            MirTerminator::Goto(_) | MirTerminator::Return | MirTerminator::Unreachable => {}
        }
    }
    changed
}

fn mark_place_reads(place: &MirPlace, is_write_lhs: bool, read_locals: &mut [bool]) {
    if (!is_write_lhs || !place.projections.is_empty()) && place.local.0 < read_locals.len() {
        read_locals[place.local.0] = true;
    }
    for proj in &place.projections {
        if let MirProjection::Index(idx_loc) = proj {
            if idx_loc.0 < read_locals.len() {
                read_locals[idx_loc.0] = true;
            }
        }
    }
}

fn mark_operand_reads(op: &MirOperand, read_locals: &mut [bool]) {
    if let MirOperand::Copy(p) | MirOperand::Move(p) = op {
        mark_place_reads(p, false, read_locals);
    }
}

fn eliminate_dead_pure_assigns(func: &mut MirFunction, mode: MirOverflowMode) -> bool {
    let n_locals = func.locals.len();
    let mut read_locals = vec![false; n_locals];
    if n_locals > 0 {
        read_locals[0] = true; // Return slot `_0` is live at `Return`.
    }
    let mut addr_taken = vec![false; n_locals];

    for bb in &func.blocks {
        for stmt in &bb.stmts {
            match stmt {
                MirStmt::Assign { place, rvalue } => {
                    mark_place_reads(place, true, &mut read_locals);
                    match rvalue {
                        MirRvalue::Use(op)
                        | MirRvalue::UnaryOp { operand: op, .. }
                        | MirRvalue::Cast { operand: op, .. }
                        | MirRvalue::Len(op)
                        | MirRvalue::Discriminant(op)
                        | MirRvalue::MemReadU16(op) => mark_operand_reads(op, &mut read_locals),
                        MirRvalue::BinaryOp { lhs, rhs, .. } => {
                            mark_operand_reads(lhs, &mut read_locals);
                            mark_operand_reads(rhs, &mut read_locals);
                        }
                        MirRvalue::Aggregate { operands, .. } => {
                            for op in operands {
                                mark_operand_reads(op, &mut read_locals);
                            }
                        }
                        MirRvalue::Ref { place: rplace, .. } => {
                            if rplace.local.0 < n_locals {
                                addr_taken[rplace.local.0] = true;
                            }
                            mark_place_reads(rplace, false, &mut read_locals);
                        }
                    }
                }
                MirStmt::Drop { local, .. } => {
                    if local.0 < n_locals {
                        read_locals[local.0] = true;
                    }
                }
                MirStmt::Print { operand, .. } => mark_operand_reads(operand, &mut read_locals),
                MirStmt::MemWriteU16 { addr, value } => {
                    mark_operand_reads(addr, &mut read_locals);
                    mark_operand_reads(value, &mut read_locals);
                }
                MirStmt::StorageLive(_)
                | MirStmt::StorageDead(_)
                | MirStmt::SlobStep { .. }
                | MirStmt::Nop => {}
            }
        }
        match &bb.terminator {
            MirTerminator::SwitchInt { discr, .. } => mark_operand_reads(discr, &mut read_locals),
            MirTerminator::Call {
                callee, args, dest, ..
            } => {
                mark_operand_reads(callee, &mut read_locals);
                for arg in args {
                    mark_operand_reads(arg, &mut read_locals);
                }
                mark_place_reads(dest, true, &mut read_locals);
            }
            MirTerminator::Goto(_) | MirTerminator::Return | MirTerminator::Unreachable => {}
        }
    }

    let mut changed = false;
    for bb in &mut func.blocks {
        let before = bb.stmts.len();
        bb.stmts.retain(|stmt| {
            let MirStmt::Assign { place, rvalue } = stmt else {
                return true;
            };
            if !place.projections.is_empty() || place.local.0 == 0 || place.local.0 >= n_locals {
                return true;
            }
            if read_locals[place.local.0]
                || addr_taken[place.local.0]
                || func.locals[place.local.0].drop_fn.is_some()
            {
                return true;
            }
            !rvalue_is_pure_for_dce(rvalue, mode)
        });
        if bb.stmts.len() != before {
            changed = true;
        }
    }
    changed
}

fn simplify_constant_switches(func: &mut MirFunction) -> bool {
    let mut changed = false;
    for bb in &mut func.blocks {
        let replacement = match &bb.terminator {
            MirTerminator::SwitchInt {
                discr: MirOperand::Const(c),
                targets,
                otherwise,
            } => {
                let discr_val = match c {
                    MirConst::Int(v) => Some(*v),
                    MirConst::SizedInt { bits, .. } => Some(*bits as i64),
                    MirConst::Bool(b) => Some(i64::from(*b)),
                    MirConst::Char(ch) => Some(*ch as i64),
                    _ => None,
                };
                discr_val.map(|dv| {
                    let chosen = match targets
                        .iter()
                        .find_map(|(val, tgt)| (*val == dv).then_some(*tgt))
                    {
                        Some(tgt) => tgt,
                        None => *otherwise,
                    };
                    MirTerminator::Goto(chosen)
                })
            }
            _ => None,
        };
        if let Some(new_term) = replacement {
            bb.terminator = new_term;
            changed = true;
        }
    }
    changed
}

fn thread_empty_gotos(func: &mut MirFunction) -> bool {
    let forwarding: Vec<Option<BlockId>> = func
        .blocks
        .iter()
        .map(|bb| {
            let empty = bb.stmts.iter().all(|s| {
                matches!(
                    s,
                    MirStmt::Nop | MirStmt::StorageLive(_) | MirStmt::StorageDead(_)
                )
            });
            if empty {
                if let MirTerminator::Goto(next) = bb.terminator {
                    if next != bb.id {
                        return Some(next);
                    }
                }
            }
            None
        })
        .collect();

    let resolve = |mut target: BlockId| -> BlockId {
        for _ in 0..MAX_TRAMPOLINE_HOPS {
            if let Some(next) = forwarding.get(target.0).and_then(|o| *o) {
                if next == target {
                    break;
                }
                target = next;
            } else {
                break;
            }
        }
        target
    };

    let mut changed = false;
    for bb in &mut func.blocks {
        match &mut bb.terminator {
            MirTerminator::Goto(t) => {
                let next = resolve(*t);
                if next != *t {
                    *t = next;
                    changed = true;
                }
            }
            MirTerminator::SwitchInt {
                targets, otherwise, ..
            } => {
                for (_, t) in targets {
                    let next = resolve(*t);
                    if next != *t {
                        *t = next;
                        changed = true;
                    }
                }
                let next = resolve(*otherwise);
                if next != *otherwise {
                    *otherwise = next;
                    changed = true;
                }
            }
            MirTerminator::Call { target, .. } => {
                let next = resolve(*target);
                if next != *target {
                    *target = next;
                    changed = true;
                }
            }
            MirTerminator::Return | MirTerminator::Unreachable => {}
        }
    }
    changed
}

fn fuse_single_pred_blocks(func: &mut MirFunction) -> bool {
    let n = func.blocks.len();
    if n <= 1 {
        return false;
    }
    let mut pred_count = vec![0u32; n];
    for bb in &func.blocks {
        push_block_succs(&bb.terminator, |succ| {
            if succ.0 < n {
                pred_count[succ.0] = pred_count[succ.0].saturating_add(1);
            }
        });
    }

    let mut merged = vec![false; n];
    let mut changed = false;
    for bb_a in 0..n {
        if merged[bb_a] {
            continue;
        }
        while let MirTerminator::Goto(bb_b) = func.blocks[bb_a].terminator {
            if bb_b == BlockId(0)
                || bb_b.0 == bb_a
                || bb_b.0 >= n
                || merged[bb_b.0]
                || pred_count[bb_b.0] != 1
            {
                break;
            }
            let mut tail_stmts = core::mem::take(&mut func.blocks[bb_b.0].stmts);
            let tail_term = core::mem::replace(
                &mut func.blocks[bb_b.0].terminator,
                MirTerminator::Unreachable,
            );
            func.blocks[bb_a].stmts.append(&mut tail_stmts);
            func.blocks[bb_a].terminator = tail_term;
            merged[bb_b.0] = true;
            pred_count[bb_b.0] = 0;
            changed = true;
        }
    }
    changed
}

fn prune_unreachable_blocks(func: &mut MirFunction) -> bool {
    let n = func.blocks.len();
    if n <= 1 {
        return false;
    }
    let mut visited = vec![false; n];
    let mut stack = vec![BlockId(0)];
    while let Some(id) = stack.pop() {
        if id.0 >= n || visited[id.0] {
            continue;
        }
        visited[id.0] = true;
        push_block_succs(&func.blocks[id.0].terminator, |succ| stack.push(succ));
    }
    if visited.iter().all(|&v| v) {
        return false;
    }
    let mut remap = vec![BlockId(0); n];
    let mut next_id = 0usize;
    for (old, &is_live) in visited.iter().enumerate() {
        if is_live {
            remap[old] = BlockId(next_id);
            next_id += 1;
        }
    }
    let old_blocks = core::mem::take(&mut func.blocks);
    let mut new_blocks: Vec<BasicBlock> = Vec::with_capacity(next_id);
    for (old_idx, mut bb) in old_blocks.into_iter().enumerate() {
        if !visited[old_idx] {
            continue;
        }
        bb.id = remap[old_idx];
        match &mut bb.terminator {
            MirTerminator::Goto(t) | MirTerminator::Call { target: t, .. } => *t = remap[t.0],
            MirTerminator::SwitchInt {
                targets, otherwise, ..
            } => {
                for (_, t) in targets {
                    *t = remap[t.0];
                }
                *otherwise = remap[otherwise.0];
            }
            MirTerminator::Return | MirTerminator::Unreachable => {}
        }
        new_blocks.push(bb);
    }
    func.blocks = new_blocks;
    true
}

fn mark_place_used(place: &MirPlace, used: &mut [bool]) {
    if place.local.0 < used.len() {
        used[place.local.0] = true;
    }
    for proj in &place.projections {
        if let MirProjection::Index(idx_loc) = proj {
            if idx_loc.0 < used.len() {
                used[idx_loc.0] = true;
            }
        }
    }
}

fn mark_operand_used(op: &MirOperand, used: &mut [bool]) {
    if let MirOperand::Copy(p) | MirOperand::Move(p) = op {
        mark_place_used(p, used);
    }
}

fn remap_place_in_place(place: &mut MirPlace, remap: &[LocalId]) {
    place.local = remap[place.local.0];
    for proj in &mut place.projections {
        if let MirProjection::Index(idx_loc) = proj {
            *idx_loc = remap[idx_loc.0];
        }
    }
}

fn remap_operand_in_place(op: &mut MirOperand, remap: &[LocalId]) {
    if let MirOperand::Copy(p) | MirOperand::Move(p) = op {
        remap_place_in_place(p, remap);
    }
}

fn compact_unused_locals(func: &mut MirFunction) {
    let n = func.locals.len();
    let keep_prefix = (func.param_count + 1).min(n);
    if n <= keep_prefix {
        return;
    }
    let mut used = vec![false; n];
    for (idx, loc) in func.locals.iter().enumerate() {
        if idx < keep_prefix || loc.drop_fn.is_some() {
            used[idx] = true;
        }
    }
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            match stmt {
                MirStmt::Assign { place, rvalue } => {
                    mark_place_used(place, &mut used);
                    match rvalue {
                        MirRvalue::Use(op)
                        | MirRvalue::UnaryOp { operand: op, .. }
                        | MirRvalue::Cast { operand: op, .. }
                        | MirRvalue::Len(op)
                        | MirRvalue::Discriminant(op)
                        | MirRvalue::MemReadU16(op) => mark_operand_used(op, &mut used),
                        MirRvalue::BinaryOp { lhs, rhs, .. } => {
                            mark_operand_used(lhs, &mut used);
                            mark_operand_used(rhs, &mut used);
                        }
                        MirRvalue::Ref { place: rplace, .. } => mark_place_used(rplace, &mut used),
                        MirRvalue::Aggregate { operands, .. } => {
                            for op in operands {
                                mark_operand_used(op, &mut used);
                            }
                        }
                    }
                }
                MirStmt::Drop { local, .. } => {
                    if local.0 < n {
                        used[local.0] = true;
                    }
                }
                MirStmt::Print { operand, .. } => mark_operand_used(operand, &mut used),
                MirStmt::MemWriteU16 { addr, value } => {
                    mark_operand_used(addr, &mut used);
                    mark_operand_used(value, &mut used);
                }
                MirStmt::StorageLive(_)
                | MirStmt::StorageDead(_)
                | MirStmt::SlobStep { .. }
                | MirStmt::Nop => {}
            }
        }
        match &bb.terminator {
            MirTerminator::SwitchInt { discr, .. } => mark_operand_used(discr, &mut used),
            MirTerminator::Call {
                callee, args, dest, ..
            } => {
                mark_operand_used(callee, &mut used);
                for arg in args {
                    mark_operand_used(arg, &mut used);
                }
                mark_place_used(dest, &mut used);
            }
            MirTerminator::Goto(_) | MirTerminator::Return | MirTerminator::Unreachable => {}
        }
    }

    for bb in &mut func.blocks {
        bb.stmts.retain(|stmt| match stmt {
            MirStmt::Nop => false,
            MirStmt::StorageLive(l) | MirStmt::StorageDead(l) => l.0 < n && used[l.0],
            _ => true,
        });
    }

    if used.iter().all(|&u| u) {
        return;
    }

    let mut remap = vec![LocalId(0); n];
    let old_locals = core::mem::take(&mut func.locals);
    let mut new_locals = Vec::with_capacity(old_locals.len());
    for (old_idx, mut loc) in old_locals.into_iter().enumerate() {
        if used[old_idx] {
            let new_id = LocalId(new_locals.len());
            remap[old_idx] = new_id;
            loc.id = new_id;
            new_locals.push(loc);
        }
    }
    func.locals = new_locals;

    for bb in &mut func.blocks {
        for stmt in &mut bb.stmts {
            match stmt {
                MirStmt::StorageLive(l) | MirStmt::StorageDead(l) => *l = remap[l.0],
                MirStmt::Assign { place, rvalue } => {
                    remap_place_in_place(place, &remap);
                    match rvalue {
                        MirRvalue::Use(op)
                        | MirRvalue::UnaryOp { operand: op, .. }
                        | MirRvalue::Cast { operand: op, .. }
                        | MirRvalue::Len(op)
                        | MirRvalue::Discriminant(op)
                        | MirRvalue::MemReadU16(op) => remap_operand_in_place(op, &remap),
                        MirRvalue::BinaryOp { lhs, rhs, .. } => {
                            remap_operand_in_place(lhs, &remap);
                            remap_operand_in_place(rhs, &remap);
                        }
                        MirRvalue::Ref { place: rplace, .. } => {
                            remap_place_in_place(rplace, &remap);
                        }
                        MirRvalue::Aggregate { operands, .. } => {
                            for op in operands {
                                remap_operand_in_place(op, &remap);
                            }
                        }
                    }
                }
                MirStmt::Drop { local, .. } => *local = remap[local.0],
                MirStmt::Print { operand, .. } => remap_operand_in_place(operand, &remap),
                MirStmt::MemWriteU16 { addr, value } => {
                    remap_operand_in_place(addr, &remap);
                    remap_operand_in_place(value, &remap);
                }
                MirStmt::SlobStep { .. } | MirStmt::Nop => {}
            }
        }
        match &mut bb.terminator {
            MirTerminator::SwitchInt { discr, .. } => remap_operand_in_place(discr, &remap),
            MirTerminator::Call {
                callee, args, dest, ..
            } => {
                remap_operand_in_place(callee, &remap);
                for arg in args {
                    remap_operand_in_place(arg, &remap);
                }
                remap_place_in_place(dest, &remap);
            }
            MirTerminator::Goto(_) | MirTerminator::Return | MirTerminator::Unreachable => {}
        }
    }
}
