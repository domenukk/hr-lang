//! Static MIR analyses for the CIT Cranelift backend:
//! - interprocedural `fn_can_trap` fixpoint,
//! - address-taken local detection,
//! - alias-region safety (`Deref` / indexed `Ref` scan),
//! - canonical boolean rvalue detection,
//! - tail-call continuation detection,
//! - value-semantics-safe string append peephole plan.

use std::collections::BTreeSet;

use rustc_hash::FxHashMap;

use super::{PSEUDO_GLOBAL_GET_PREFIX, PSEUDO_GLOBAL_SET_PREFIX, PSEUDO_READ_LINE};
use crate::{
    ast::{types::HrType, BinOp, UnaryOp},
    mir::{
        BlockId, LocalId, MirConst, MirFunction, MirOperand, MirOverflowMode, MirPlace, MirProgram,
        MirProjection, MirRvalue, MirStmt, MirTerminator, MIR_FN_ARRAY_CLONE, MIR_FN_ARRAY_POP,
        MIR_FN_ARRAY_PUSH,
    },
};

fn operand_can_trap(op: &MirOperand) -> bool {
    match op {
        MirOperand::Copy(p) | MirOperand::Move(p) => !p.projections.is_empty(),
        MirOperand::Const(MirConst::FnRef(_)) => true,
        MirOperand::Const(_) => false,
    }
}

fn builtin_can_trap(fname: &str, overflow_mode: MirOverflowMode) -> Option<bool> {
    if fname.starts_with(PSEUDO_GLOBAL_GET_PREFIX) || fname.starts_with(PSEUDO_GLOBAL_SET_PREFIX) {
        return Some(false);
    }
    match fname {
        PSEUDO_READ_LINE | "hr_str_concat" => Some(true),
        n if n == MIR_FN_ARRAY_CLONE || n == MIR_FN_ARRAY_PUSH || n == MIR_FN_ARRAY_POP => {
            Some(true)
        }
        "hr_str_len" | "_len" | "hr_str_eq" | "math::min" | "math::max" | "math::sqrt"
        | "math::floor" | "math::ceil" => Some(false),
        "math::abs" => Some(overflow_mode == MirOverflowMode::Checked),
        "math::pow" => Some(true),
        _ => None,
    }
}

/// Computes the exact interprocedural fixpoint of which MIR functions can write a non-zero
/// `CitTrapStatus` into `CitVmCtx::status`, letting direct callers elide post-call trap checks
/// for provably trap-free callees (e.g., wrapping-mode `fib`).
pub(crate) fn compute_fn_can_trap(
    mir: &MirProgram,
    fn_indices: &FxHashMap<String, u32>,
    slob_exempt_fns: &BTreeSet<String>,
) -> Vec<bool> {
    let fn_count = mir.functions.len();
    let mut can_trap = vec![false; fn_count];
    let mut call_edges: Vec<Vec<usize>> = vec![Vec::new(); fn_count];

    if mir.overflow_mode == MirOverflowMode::Checked {
        // Every function checks `call_depth >= max_call_depth` in its prologue in Checked mode.
        can_trap.fill(true);
        return can_trap;
    }

    for (fn_idx, func) in mir.functions.iter().enumerate() {
        let mut traps = func.slob_limit.is_some() && !slob_exempt_fns.contains(&func.name);
        let edges = &mut call_edges[fn_idx];

        for bb in &func.blocks {
            for stmt in &bb.stmts {
                match stmt {
                    MirStmt::StorageLive(_)
                    | MirStmt::StorageDead(_)
                    | MirStmt::Nop
                    | MirStmt::SlobStep { .. } => {}
                    MirStmt::MemWriteU16 { .. } => {
                        traps = true;
                    }
                    MirStmt::Print { operand, .. } => {
                        if operand_can_trap(operand) {
                            traps = true;
                        }
                    }
                    MirStmt::Drop { drop_fn, .. } => {
                        if let Some(&callee_idx) = fn_indices.get(drop_fn) {
                            edges.push(callee_idx as usize);
                        }
                    }
                    MirStmt::Assign { place, rvalue } => {
                        if !place.projections.is_empty() {
                            traps = true;
                        }
                        match rvalue {
                            MirRvalue::Use(op) | MirRvalue::Len(op) => {
                                if operand_can_trap(op) {
                                    traps = true;
                                }
                            }
                            MirRvalue::UnaryOp { operand, .. } => {
                                if operand_can_trap(operand) {
                                    traps = true;
                                }
                            }
                            MirRvalue::BinaryOp { op, lhs, rhs, .. } => {
                                if matches!(
                                    op,
                                    BinOp::Div | BinOp::Mod | BinOp::Pow | BinOp::Concat
                                ) || operand_can_trap(lhs)
                                    || operand_can_trap(rhs)
                                {
                                    traps = true;
                                }
                            }
                            MirRvalue::Cast {
                                operand,
                                from_ty,
                                to_ty,
                            } => {
                                if (*to_ty == HrType::Str && *from_ty != HrType::Str)
                                    || operand_can_trap(operand)
                                {
                                    traps = true;
                                }
                            }
                            MirRvalue::Ref { place: rp, .. } => {
                                if !rp.projections.is_empty() {
                                    traps = true;
                                }
                            }
                            MirRvalue::Discriminant(_)
                            | MirRvalue::Aggregate { .. }
                            | MirRvalue::MemReadU16(_) => {
                                traps = true;
                            }
                        }
                    }
                }
            }

            match &bb.terminator {
                MirTerminator::Goto(_) | MirTerminator::Return => {}
                MirTerminator::Unreachable => {
                    traps = true;
                }
                MirTerminator::SwitchInt { discr, .. } => {
                    if operand_can_trap(discr) {
                        traps = true;
                    }
                }
                MirTerminator::Call {
                    callee,
                    args,
                    dest,
                    is_indirect,
                    ..
                } => {
                    if *is_indirect
                        || !dest.projections.is_empty()
                        || args.iter().any(operand_can_trap)
                    {
                        traps = true;
                    } else if let MirOperand::Const(MirConst::FnRef(fname)) = callee {
                        if let Some(bt) = builtin_can_trap(fname, mir.overflow_mode) {
                            traps |= bt;
                        } else if let Some(&callee_idx) = fn_indices.get(fname) {
                            edges.push(callee_idx as usize);
                        } else {
                            traps = true;
                        }
                    } else {
                        traps = true;
                    }
                }
            }
        }
        can_trap[fn_idx] = traps;
    }

    let mut changed = true;
    while changed {
        changed = false;
        for (caller_idx, edges) in call_edges.iter().enumerate() {
            if can_trap[caller_idx] {
                continue;
            }
            if edges.iter().any(|&callee_idx| can_trap[callee_idx]) {
                can_trap[caller_idx] = true;
                changed = true;
            }
        }
    }
    can_trap
}

/// Identifies locals whose stack address is taken via `MirRvalue::Ref`.
pub(super) fn collect_addr_taken_locals(func: &MirFunction) -> Vec<bool> {
    let mut addr_taken = vec![false; func.locals.len()];
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            if let MirStmt::Assign {
                rvalue: MirRvalue::Ref { place, .. },
                ..
            } = stmt
            {
                if place.projections.is_empty() && place.local.0 < addr_taken.len() {
                    addr_taken[place.local.0] = true;
                }
            }
        }
    }
    addr_taken
}

fn place_has_deref(place: &MirPlace) -> bool {
    place
        .projections
        .iter()
        .any(|p| matches!(p, MirProjection::Deref))
}

fn operand_has_deref(op: &MirOperand) -> bool {
    match op {
        MirOperand::Copy(p) | MirOperand::Move(p) => place_has_deref(p),
        MirOperand::Const(_) => false,
    }
}

/// Returns `true` when `func` contains any `MirProjection::Deref` or any `MirRvalue::Ref` taking
/// an address through `MirProjection::Index` (in which case array header and element accesses stay
/// in Cranelift's default conservative alias region).
pub(super) fn func_has_deref_or_indexed_ref(func: &MirFunction) -> bool {
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            match stmt {
                MirStmt::Assign { place, rvalue } => {
                    if place_has_deref(place) {
                        return true;
                    }
                    match rvalue {
                        MirRvalue::Ref { place: rp, .. } => {
                            if rp.projections.iter().any(|p| {
                                matches!(p, MirProjection::Deref | MirProjection::Index(_))
                            }) {
                                return true;
                            }
                        }
                        MirRvalue::Use(op)
                        | MirRvalue::UnaryOp { operand: op, .. }
                        | MirRvalue::Cast { operand: op, .. }
                        | MirRvalue::Len(op)
                        | MirRvalue::Discriminant(op)
                        | MirRvalue::MemReadU16(op) => {
                            if operand_has_deref(op) {
                                return true;
                            }
                        }
                        MirRvalue::BinaryOp { lhs, rhs, .. } => {
                            if operand_has_deref(lhs) || operand_has_deref(rhs) {
                                return true;
                            }
                        }
                        MirRvalue::Aggregate { operands, .. } => {
                            if operands.iter().any(operand_has_deref) {
                                return true;
                            }
                        }
                    }
                }
                MirStmt::Print { operand, .. } => {
                    if operand_has_deref(operand) {
                        return true;
                    }
                }
                MirStmt::MemWriteU16 { addr, value } => {
                    if operand_has_deref(addr) || operand_has_deref(value) {
                        return true;
                    }
                }
                MirStmt::StorageLive(_)
                | MirStmt::StorageDead(_)
                | MirStmt::Drop { .. }
                | MirStmt::SlobStep { .. }
                | MirStmt::Nop => {}
            }
        }
        match &bb.terminator {
            MirTerminator::SwitchInt { discr, .. } => {
                if operand_has_deref(discr) {
                    return true;
                }
            }
            MirTerminator::Call {
                callee, args, dest, ..
            } => {
                if place_has_deref(dest)
                    || operand_has_deref(callee)
                    || args.iter().any(operand_has_deref)
                {
                    return true;
                }
            }
            MirTerminator::Goto(_) | MirTerminator::Return | MirTerminator::Unreachable => {}
        }
    }
    false
}

/// Returns `true` when `rv` already emits a canonical `0`/`1` `i64` value so storing into a
/// `HrType::Bool` local does not need a redundant `icmp_imm_s(NotEqual, 0); uextend`.
pub(super) fn rvalue_is_canonical_bool(rv: &MirRvalue) -> bool {
    match rv {
        MirRvalue::Use(MirOperand::Const(MirConst::Bool(_))) => true,
        MirRvalue::UnaryOp {
            op: UnaryOp::Not, ..
        } => true,
        MirRvalue::BinaryOp { op, .. } => matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge
        ),
        MirRvalue::Cast {
            to_ty: HrType::Bool,
            ..
        } => true,
        _ => false,
    }
}

/// Returns `true` when `target` is a pure tail-return continuation block that immediately returns
/// the result written to `dest` with zero `Drop`s, prints, or side effects.
pub(super) fn is_tail_return_target(func: &MirFunction, dest: &MirPlace, target: BlockId) -> bool {
    if !dest.projections.is_empty() {
        return false;
    }
    let Some(cont) = func.blocks.get(target.0) else {
        return false;
    };
    if !matches!(cont.terminator, MirTerminator::Return) {
        return false;
    }
    if dest.local == LocalId(0) {
        return cont.stmts.iter().all(|stmt| {
            matches!(
                stmt,
                MirStmt::StorageLive(_) | MirStmt::StorageDead(_) | MirStmt::Nop
            )
        });
    }
    // Check that `_0` and `dest` share identical types so no implicit bool coercion is skipped.
    let ret_ty = func.locals.first().map(|l| &l.ty);
    let dest_ty = func.locals.get(dest.local.0).map(|l| &l.ty);
    if ret_ty != dest_ty {
        return false;
    }
    let mut copied_to_ret = false;
    for stmt in &cont.stmts {
        match stmt {
            MirStmt::StorageLive(_) | MirStmt::StorageDead(_) | MirStmt::Nop => {}
            MirStmt::Assign {
                place,
                rvalue: MirRvalue::Use(MirOperand::Copy(src) | MirOperand::Move(src)),
            } if !copied_to_ret
                && place.projections.is_empty()
                && place.local == LocalId(0)
                && src.projections.is_empty()
                && src.local == dest.local =>
            {
                copied_to_ret = true;
            }
            _ => return false,
        }
    }
    copied_to_ret
}

/// Fused in-place string append match at a specific `(bb_idx, start_stmt_idx)`.
pub(super) struct StrAppendAction {
    pub(super) target: LocalId,
    /// Statement indices within the basic block containing the `BinaryOp(Concat, _, rhs)` steps.
    pub(super) concat_stmts: Vec<usize>,
    /// Inclusive final statement index consumed by this fused append (`end_stmt >= start_stmt`).
    pub(super) end_stmt: usize,
}

/// Per-function plan for amortized O(1) `cit_rt_str_append` lowering and escape freezing.
pub(super) struct StrAppendPlan {
    append_locals: Vec<bool>,
    actions: FxHashMap<(usize, usize), StrAppendAction>,
}

impl StrAppendPlan {
    #[inline]
    pub(super) fn is_append_local(&self, local: LocalId) -> bool {
        self.append_locals.get(local.0).copied() == Some(true)
    }

    #[inline]
    pub(super) fn action_at(&self, bb_idx: usize, stmt_idx: usize) -> Option<&StrAppendAction> {
        self.actions.get(&(bb_idx, stmt_idx))
    }
}

fn bare_local_operand(op: &MirOperand) -> Option<LocalId> {
    match op {
        MirOperand::Copy(p) | MirOperand::Move(p) if p.projections.is_empty() => Some(p.local),
        _ => None,
    }
}

fn operand_mentions_local(op: &MirOperand, target: LocalId) -> bool {
    match op {
        MirOperand::Copy(p) | MirOperand::Move(p) => {
            p.local == target
                || p.projections
                    .iter()
                    .any(|pr| matches!(pr, MirProjection::Index(idx) if *idx == target))
        }
        MirOperand::Const(_) => false,
    }
}

fn count_place_reads(place: &MirPlace, is_write_lhs: bool, reads: &mut [usize]) {
    if (!is_write_lhs || !place.projections.is_empty()) && place.local.0 < reads.len() {
        reads[place.local.0] += 1;
    }
    for proj in &place.projections {
        if let MirProjection::Index(idx) = proj {
            if idx.0 < reads.len() {
                reads[idx.0] += 1;
            }
        }
    }
}

fn count_operand_reads(op: &MirOperand, reads: &mut [usize]) {
    if let MirOperand::Copy(p) | MirOperand::Move(p) = op {
        count_place_reads(p, false, reads);
    }
}

fn collect_local_read_write_counts(func: &MirFunction) -> (Vec<usize>, Vec<usize>) {
    let n = func.locals.len();
    let mut reads = vec![0usize; n];
    let mut writes = vec![0usize; n];
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            match stmt {
                MirStmt::Assign { place, rvalue } => {
                    if place.projections.is_empty() && place.local.0 < writes.len() {
                        writes[place.local.0] += 1;
                    }
                    count_place_reads(place, true, &mut reads);
                    match rvalue {
                        MirRvalue::Use(op)
                        | MirRvalue::UnaryOp { operand: op, .. }
                        | MirRvalue::Cast { operand: op, .. }
                        | MirRvalue::Len(op)
                        | MirRvalue::Discriminant(op)
                        | MirRvalue::MemReadU16(op) => count_operand_reads(op, &mut reads),
                        MirRvalue::BinaryOp { lhs, rhs, .. } => {
                            count_operand_reads(lhs, &mut reads);
                            count_operand_reads(rhs, &mut reads);
                        }
                        MirRvalue::Ref { place: rp, .. } => {
                            count_place_reads(rp, false, &mut reads);
                        }
                        MirRvalue::Aggregate { operands, .. } => {
                            for op in operands {
                                count_operand_reads(op, &mut reads);
                            }
                        }
                    }
                }
                MirStmt::Drop { local, .. } => {
                    if local.0 < reads.len() {
                        reads[local.0] += 1;
                    }
                }
                MirStmt::Print { operand, .. } => count_operand_reads(operand, &mut reads),
                MirStmt::MemWriteU16 { addr, value } => {
                    count_operand_reads(addr, &mut reads);
                    count_operand_reads(value, &mut reads);
                }
                MirStmt::StorageLive(_)
                | MirStmt::StorageDead(_)
                | MirStmt::SlobStep { .. }
                | MirStmt::Nop => {}
            }
        }
        match &bb.terminator {
            MirTerminator::SwitchInt { discr, .. } => count_operand_reads(discr, &mut reads),
            MirTerminator::Call {
                callee, args, dest, ..
            } => {
                count_operand_reads(callee, &mut reads);
                for arg in args {
                    count_operand_reads(arg, &mut reads);
                }
                if dest.projections.is_empty() && dest.local.0 < writes.len() {
                    writes[dest.local.0] += 1;
                }
                count_place_reads(dest, true, &mut reads);
            }
            MirTerminator::Return => {
                if !reads.is_empty() {
                    reads[0] += 1;
                }
            }
            MirTerminator::Goto(_) | MirTerminator::Unreachable => {}
        }
    }
    (reads, writes)
}

/// Scans `func` for self-concat patterns (`s = Concat(s, rhs)` and MIR's lowered temp form
/// `_t1 = Concat(s, r1); ...; s = Use(_tk)`) on non-address-taken locals (`s != _0`).
///
/// Any local included in [`StrAppendPlan::is_append_local`] has its `CitStrHdr::cap` cleared to `0`
/// at every escaping read (`Use`, `Aggregate`, `Cast -> Str`, `Call` arg, `Drop`), preserving
/// exact immutable value semantics even when aliased (e.g. `fr snap ~> s; s ~> s o_o {{x}}`).
pub(super) fn analyze_str_appends(func: &MirFunction, addr_taken: &[bool]) -> StrAppendPlan {
    let mut append_locals = vec![false; func.locals.len()];
    let mut actions = FxHashMap::default();
    let (reads, writes) = collect_local_read_write_counts(func);

    let is_single_use_temp = |loc: LocalId, target: LocalId| -> bool {
        loc != LocalId(0)
            && loc != target
            && loc.0 < addr_taken.len()
            && !addr_taken[loc.0]
            && reads[loc.0] == 1
            && writes[loc.0] == 1
    };

    for (bb_idx, bb) in func.blocks.iter().enumerate() {
        let stmts = &bb.stmts;
        let mut i = 0usize;
        while i < stmts.len() {
            if let MirStmt::Assign {
                place,
                rvalue:
                    MirRvalue::BinaryOp {
                        op: BinOp::Concat,
                        lhs,
                        ..
                    },
            } = &stmts[i]
            {
                if place.projections.is_empty() {
                    if let Some(lhs_loc) = bare_local_operand(lhs) {
                        if lhs_loc != LocalId(0)
                            && lhs_loc.0 < addr_taken.len()
                            && !addr_taken[lhs_loc.0]
                        {
                            // Pattern 1: direct `s = Concat(s, rhs)`.
                            if place.local == lhs_loc {
                                append_locals[lhs_loc.0] = true;
                                actions.insert(
                                    (bb_idx, i),
                                    StrAppendAction {
                                        target: lhs_loc,
                                        concat_stmts: vec![i],
                                        end_stmt: i,
                                    },
                                );
                                i += 1;
                                continue;
                            }
                            // Pattern 2: lowered temp chain `_t1 = Concat(s, r1); ...; s = Use(_tk)`.
                            let first_tmp = place.local;
                            if is_single_use_temp(first_tmp, lhs_loc) {
                                let mut cur_tmp = first_tmp;
                                let mut concat_stmts = vec![i];
                                let mut j = i + 1;
                                let mut matched_end = None;
                                while j < stmts.len() {
                                    match &stmts[j] {
                                        MirStmt::Nop | MirStmt::StorageLive(_) => {
                                            j += 1;
                                        }
                                        MirStmt::StorageDead(dead)
                                            if *dead != cur_tmp && *dead != lhs_loc =>
                                        {
                                            j += 1;
                                        }
                                        MirStmt::Assign {
                                            place: pk,
                                            rvalue:
                                                MirRvalue::BinaryOp {
                                                    op: BinOp::Concat,
                                                    lhs: lhsk,
                                                    rhs: rhsk,
                                                    ..
                                                },
                                        } if pk.projections.is_empty()
                                            && bare_local_operand(lhsk) == Some(cur_tmp)
                                            && is_single_use_temp(pk.local, lhs_loc)
                                            && !operand_mentions_local(rhsk, lhs_loc) =>
                                        {
                                            concat_stmts.push(j);
                                            cur_tmp = pk.local;
                                            j += 1;
                                        }
                                        MirStmt::Assign {
                                            place: p_final,
                                            rvalue: MirRvalue::Use(use_op),
                                        } if p_final.projections.is_empty()
                                            && p_final.local == lhs_loc
                                            && bare_local_operand(use_op) == Some(cur_tmp) =>
                                        {
                                            matched_end = Some(j);
                                            break;
                                        }
                                        _ => break,
                                    }
                                }
                                if let Some(end_stmt) = matched_end {
                                    append_locals[lhs_loc.0] = true;
                                    actions.insert(
                                        (bb_idx, i),
                                        StrAppendAction {
                                            target: lhs_loc,
                                            concat_stmts,
                                            end_stmt,
                                        },
                                    );
                                    i = end_stmt + 1;
                                    continue;
                                }
                            }
                        }
                    }
                }
            }
            i += 1;
        }
    }

    StrAppendPlan {
        append_locals,
        actions,
    }
}
