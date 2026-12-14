//! Interprocedural small pure-function inlining, self-tail-call loop lowering (TCO),
//! and associative accumulator recursion elimination (`#![no_std]` + `alloc`).
//!
//! Runs inside [`crate::mir::opt::optimize_mir_program`] while preserving all structural and
//! semantic invariants verified by [`crate::mir::verify::verify_mir_program`]:
//! - Self-TCO and associative accumulator rewrites run strictly in [`MirOverflowMode::Wrapping`]
//!   on functions with `slob_limit.is_none()`, zero `MirStmt::Drop`s, and zero address-taken locals,
//!   preserving checked overflow/shift/recursion-depth traps and deterministic `Crashout` drop order.
//! - Small pure-function inlining targets compact, acyclic, scalar leaf helpers (`<= 16` MIR
//!   statements, `<= 6` blocks, including single-branch `iabs`/`is_eq`/`safe_div`) under strict
//!   per-caller statement (`<= 72`) and CFG block (`<= 24`) growth budgets.

use alloc::{collections::BTreeMap, string::String, vec::Vec};

use super::{
    opt_fold::{is_scalar_copy_ty, operand_is_pure},
    BasicBlock, BlockId, LocalId, MirConst, MirFunction, MirLocal, MirOperand, MirOverflowMode,
    MirPlace, MirProgram, MirProjection, MirRvalue, MirStmt, MirTerminator,
};
use crate::ast::{types::HrType, BinOp};

const MAX_INLINE_STMTS: usize = 16;
const MAX_INLINE_BLOCKS: usize = 6;
const MAX_INLINE_GROWTH_PER_CALLER: usize = 72;
const MAX_INLINE_BLOCK_GROWTH_PER_CALLER: usize = 24;
pub(super) const MAX_INLINE_PASSES: usize = 3;
const MAX_TRAMPOLINE_HOPS: usize = 16;
const SYNTHETIC_FN_PREFIX: &str = "__hr_";

#[derive(Clone, Copy, PartialEq, Eq)]
enum AssocAccumOp {
    Add,
    Mul,
    BitXor,
    BitOr,
    BitAnd,
}

impl AssocAccumOp {
    fn from_binop(op: BinOp) -> Option<Self> {
        match op {
            BinOp::Add => Some(Self::Add),
            BinOp::Mul => Some(Self::Mul),
            BinOp::BitXor => Some(Self::BitXor),
            BinOp::BitOr => Some(Self::BitOr),
            BinOp::BitAnd => Some(Self::BitAnd),
            _ => None,
        }
    }

    const fn to_binop(self) -> BinOp {
        match self {
            Self::Add => BinOp::Add,
            Self::Mul => BinOp::Mul,
            Self::BitXor => BinOp::BitXor,
            Self::BitOr => BinOp::BitOr,
            Self::BitAnd => BinOp::BitAnd,
        }
    }

    const fn identity_i64(self) -> i64 {
        match self {
            Self::Add | Self::BitXor | Self::BitOr => 0,
            Self::Mul => 1,
            Self::BitAnd => -1,
        }
    }
}

struct AssocCallMatch {
    op: AssocAccumOp,
    other_operand: MirOperand,
}

struct AssocCandidate {
    bb_idx: usize,
    matched: AssocCallMatch,
}

enum SelfCallSiteKind {
    PureTail,
    AssocAccum { other_operand: MirOperand },
}

struct SelfCallSite {
    bb_idx: usize,
    kind: SelfCallSiteKind,
}

struct InlineCandidate {
    func: MirFunction,
    stmt_count: usize,
}

#[inline]
fn is_ignorable_stmt(stmt: &MirStmt) -> bool {
    matches!(
        stmt,
        MirStmt::Nop | MirStmt::StorageLive(_) | MirStmt::StorageDead(_)
    )
}

fn has_drops_or_addr_taken(func: &MirFunction) -> bool {
    if func.locals.iter().any(|l| l.drop_fn.is_some()) {
        return true;
    }
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            match stmt {
                MirStmt::Drop { .. } => return true,
                MirStmt::Assign {
                    rvalue: MirRvalue::Ref { .. },
                    ..
                } => return true,
                _ => {}
            }
        }
    }
    false
}

fn resolve_empty_goto_target(func: &MirFunction, mut cur: BlockId) -> Option<usize> {
    for _ in 0..MAX_TRAMPOLINE_HOPS {
        let bb = func.blocks.get(cur.0)?;
        if bb.stmts.iter().all(is_ignorable_stmt) {
            if let MirTerminator::Goto(next) = bb.terminator {
                if next != cur {
                    cur = next;
                    continue;
                }
            }
        }
        return Some(cur.0);
    }
    (cur.0 < func.blocks.len()).then_some(cur.0)
}

fn is_bare_local_op(op: &MirOperand, expected: LocalId) -> bool {
    matches!(
        op,
        MirOperand::Copy(p) | MirOperand::Move(p) if p.projections.is_empty() && p.local == expected
    )
}

fn is_pure_tail_continuation(func: &MirFunction, target: BlockId, call_dest: LocalId) -> bool {
    let Some(ret_idx) = resolve_empty_goto_target(func, target) else {
        return false;
    };
    let bb = &func.blocks[ret_idx];
    if !matches!(bb.terminator, MirTerminator::Return) {
        return false;
    }
    let mut active = bb.stmts.iter().filter(|s| !is_ignorable_stmt(s));
    let Some(first) = active.next() else {
        return call_dest == LocalId(0) || func.ret_ty == HrType::Void;
    };
    if active.next().is_some() {
        return false;
    }
    matches!(
        first,
        MirStmt::Assign {
            place,
            rvalue: MirRvalue::Use(op),
        } if place.projections.is_empty()
            && place.local == LocalId(0)
            && is_bare_local_op(op, call_dest)
    )
}

fn normalize_scalar_operand(op: &MirOperand) -> MirOperand {
    match op {
        MirOperand::Move(place) => MirOperand::Copy(place.clone()),
        other => other.clone(),
    }
}

fn is_valid_accum_other(
    func: &MirFunction,
    op: &MirOperand,
    call_dest: LocalId,
    effective_dest: LocalId,
) -> bool {
    match op {
        MirOperand::Const(MirConst::Int(_)) => true,
        MirOperand::Copy(p) | MirOperand::Move(p) => {
            p.projections.is_empty()
                && p.local != call_dest
                && p.local != effective_dest
                && p.local != LocalId(0)
                && func
                    .locals
                    .get(p.local.0)
                    .is_some_and(|l| l.ty == HrType::Int)
        }
        MirOperand::Const(_) => false,
    }
}

fn match_assoc_continuation(
    func: &MirFunction,
    target: BlockId,
    call_dest: LocalId,
) -> Option<AssocCallMatch> {
    let ret_idx = resolve_empty_goto_target(func, target)?;
    let bb = &func.blocks[ret_idx];
    if !matches!(bb.terminator, MirTerminator::Return) {
        return None;
    }
    let mut active: Vec<&MirStmt> = Vec::new();
    for stmt in &bb.stmts {
        if !is_ignorable_stmt(stmt) {
            if active.len() >= 3 {
                return None;
            }
            active.push(stmt);
        }
    }
    if active.is_empty() {
        return None;
    }

    let mut effective_dest = call_dest;
    let mut cursor = 0usize;
    if active.len() >= 2 {
        if let MirStmt::Assign {
            place,
            rvalue: MirRvalue::Use(op),
        } = active[0]
        {
            if place.projections.is_empty()
                && place.local != LocalId(0)
                && is_bare_local_op(op, call_dest)
            {
                effective_dest = place.local;
                cursor = 1;
            }
        }
    }

    let rem = &active[cursor..];
    let (bin_op, lhs, rhs, ty) = match rem {
        [MirStmt::Assign {
            place,
            rvalue: MirRvalue::BinaryOp { op, lhs, rhs, ty },
        }] if place.projections.is_empty() && place.local == LocalId(0) => (*op, lhs, rhs, ty),
        [MirStmt::Assign {
            place: tmp_place,
            rvalue: MirRvalue::BinaryOp { op, lhs, rhs, ty },
        }, MirStmt::Assign {
            place: ret_place,
            rvalue: MirRvalue::Use(ret_op),
        }] if tmp_place.projections.is_empty()
            && tmp_place.local != LocalId(0)
            && ret_place.projections.is_empty()
            && ret_place.local == LocalId(0)
            && is_bare_local_op(ret_op, tmp_place.local) =>
        {
            (*op, lhs, rhs, ty)
        }
        _ => return None,
    };

    if *ty != HrType::Int {
        return None;
    }
    let assoc_op = AssocAccumOp::from_binop(bin_op)?;

    let other_operand = if is_bare_local_op(lhs, effective_dest)
        && is_valid_accum_other(func, rhs, call_dest, effective_dest)
    {
        normalize_scalar_operand(rhs)
    } else if is_bare_local_op(rhs, effective_dest)
        && is_valid_accum_other(func, lhs, call_dest, effective_dest)
    {
        normalize_scalar_operand(lhs)
    } else {
        return None;
    };

    Some(AssocCallMatch {
        op: assoc_op,
        other_operand,
    })
}

fn shift_block_ids(func: &mut MirFunction, delta: usize) {
    for bb in &mut func.blocks {
        bb.id = BlockId(bb.id.0 + delta);
        match &mut bb.terminator {
            MirTerminator::Goto(t) | MirTerminator::Call { target: t, .. } => {
                *t = BlockId(t.0 + delta);
            }
            MirTerminator::SwitchInt {
                targets, otherwise, ..
            } => {
                for (_, t) in targets {
                    *t = BlockId(t.0 + delta);
                }
                *otherwise = BlockId(otherwise.0 + delta);
            }
            MirTerminator::Return | MirTerminator::Unreachable => {}
        }
    }
}

fn alloc_fresh_local(func: &mut MirFunction, ty: HrType) -> LocalId {
    let id = LocalId(func.locals.len());
    func.locals.push(MirLocal {
        id,
        ty,
        mutable: true,
        name: None,
        drop_fn: None,
    });
    id
}

fn emit_param_loop_back_updates(
    bb_stmts: &mut Vec<MirStmt>,
    args: Vec<MirOperand>,
    stage_locals: &[LocalId],
) {
    if args.len() == 1 {
        if let Some(arg0) = args.into_iter().next() {
            bb_stmts.push(MirStmt::Assign {
                place: MirPlace::local(LocalId(1)),
                rvalue: MirRvalue::Use(arg0),
            });
        }
        return;
    }
    for (idx, arg) in args.into_iter().enumerate() {
        bb_stmts.push(MirStmt::Assign {
            place: MirPlace::local(stage_locals[idx]),
            rvalue: MirRvalue::Use(arg),
        });
    }
    for (idx, &stage_loc) in stage_locals.iter().enumerate() {
        bb_stmts.push(MirStmt::Assign {
            place: MirPlace::local(LocalId(1 + idx)),
            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(stage_loc))),
        });
    }
}

/// Converts self-tail calls and associative accumulator self-recursion into explicit MIR loops.
///
/// Strictly gated on [`MirOverflowMode::Wrapping`], `slob_limit.is_none()`, zero `MirStmt::Drop`s,
/// and zero address-taken locals.
pub(super) fn optimize_self_recursion(func: &mut MirFunction, mode: MirOverflowMode) -> bool {
    if mode != MirOverflowMode::Wrapping
        || func.slob_limit.is_some()
        || func.blocks.is_empty()
        || func.locals.len() < func.param_count + 1
        || has_drops_or_addr_taken(func)
    {
        return false;
    }

    let allow_assoc =
        func.ret_ty == HrType::Int && func.locals.first().is_some_and(|l| l.ty == HrType::Int);

    let mut pure_tail_sites: Vec<usize> = Vec::new();
    let mut assoc_candidates: Vec<AssocCandidate> = Vec::new();

    for (bb_idx, bb) in func.blocks.iter().enumerate() {
        let MirTerminator::Call {
            callee: MirOperand::Const(MirConst::FnRef(callee_name)),
            args,
            dest,
            target,
            is_indirect: false,
        } = &bb.terminator
        else {
            continue;
        };
        if callee_name != &func.name
            || args.len() != func.param_count
            || !dest.projections.is_empty()
        {
            continue;
        }
        if is_pure_tail_continuation(func, *target, dest.local) {
            pure_tail_sites.push(bb_idx);
        } else if allow_assoc {
            if let Some(matched) = match_assoc_continuation(func, *target, dest.local) {
                assoc_candidates.push(AssocCandidate { bb_idx, matched });
            }
        }
    }

    if pure_tail_sites.is_empty() && assoc_candidates.is_empty() {
        return false;
    }

    let chosen_assoc_op = assoc_candidates.first().map(|cand| cand.matched.op);
    let mut sites: Vec<SelfCallSite> = Vec::new();
    for bb_idx in pure_tail_sites {
        sites.push(SelfCallSite {
            bb_idx,
            kind: SelfCallSiteKind::PureTail,
        });
    }
    if let Some(op) = chosen_assoc_op {
        for cand in assoc_candidates {
            if cand.matched.op == op {
                sites.push(SelfCallSite {
                    bb_idx: cand.bb_idx,
                    kind: SelfCallSiteKind::AssocAccum {
                        other_operand: cand.matched.other_operand,
                    },
                });
            }
        }
    }

    if sites.is_empty() {
        return false;
    }

    let acc_local = chosen_assoc_op.map(|_| alloc_fresh_local(func, HrType::Int));
    let mut stage_locals = Vec::new();
    if func.param_count > 1 {
        stage_locals.reserve(func.param_count);
        for p_idx in 1..=func.param_count {
            let p_ty = func.locals[p_idx].ty.clone();
            stage_locals.push(alloc_fresh_local(func, p_ty));
        }
    }
    for p_idx in 1..=func.param_count {
        func.locals[p_idx].mutable = true;
    }

    shift_block_ids(func, 1);
    let mut preheader_stmts = Vec::new();
    if let (Some(op), Some(acc)) = (chosen_assoc_op, acc_local) {
        preheader_stmts.push(MirStmt::Assign {
            place: MirPlace::local(acc),
            rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Int(op.identity_i64()))),
        });
    }
    func.blocks.insert(
        0,
        BasicBlock {
            id: BlockId(0),
            stmts: preheader_stmts,
            terminator: MirTerminator::Goto(BlockId(1)),
        },
    );

    if let (Some(op), Some(acc)) = (chosen_assoc_op, acc_local) {
        for bb in func.blocks.iter_mut().skip(1) {
            if matches!(bb.terminator, MirTerminator::Return) {
                bb.stmts.push(MirStmt::Assign {
                    place: MirPlace::local(LocalId(0)),
                    rvalue: MirRvalue::BinaryOp {
                        op: op.to_binop(),
                        lhs: MirOperand::Copy(MirPlace::local(acc)),
                        rhs: MirOperand::Copy(MirPlace::local(LocalId(0))),
                        ty: HrType::Int,
                    },
                });
            }
        }
    }

    for site in sites {
        let bb = &mut func.blocks[site.bb_idx + 1];
        let old_term = core::mem::replace(&mut bb.terminator, MirTerminator::Goto(BlockId(1)));
        let MirTerminator::Call { args, .. } = old_term else {
            bb.terminator = old_term;
            continue;
        };
        if let (SelfCallSiteKind::AssocAccum { other_operand }, Some(op), Some(acc)) =
            (site.kind, chosen_assoc_op, acc_local)
        {
            bb.stmts.push(MirStmt::Assign {
                place: MirPlace::local(acc),
                rvalue: MirRvalue::BinaryOp {
                    op: op.to_binop(),
                    lhs: MirOperand::Copy(MirPlace::local(acc)),
                    rhs: other_operand,
                    ty: HrType::Int,
                },
            });
        }
        emit_param_loop_back_updates(&mut bb.stmts, args, &stage_locals);
    }

    true
}

fn rvalue_is_inline_pure(rv: &MirRvalue) -> bool {
    match rv {
        MirRvalue::Use(op) => {
            operand_is_pure(op)
                && !matches!(op, MirOperand::Const(MirConst::Str(_) | MirConst::FnRef(_)))
        }
        MirRvalue::UnaryOp { operand, .. } => operand_is_pure(operand),
        MirRvalue::BinaryOp { op, lhs, rhs, ty } => {
            *op != BinOp::Concat
                && *ty != HrType::Str
                && operand_is_pure(lhs)
                && operand_is_pure(rhs)
        }
        MirRvalue::Cast {
            operand,
            from_ty,
            to_ty,
        } => operand_is_pure(operand) && is_scalar_copy_ty(from_ty) && is_scalar_copy_ty(to_ty),
        MirRvalue::Ref { .. }
        | MirRvalue::Len(_)
        | MirRvalue::Discriminant(_)
        | MirRvalue::Aggregate { .. }
        | MirRvalue::MemReadU16(_) => false,
    }
}

fn small_cfg_is_acyclic(func: &MirFunction) -> bool {
    let n = func.blocks.len();
    if n == 0 || n > MAX_INLINE_BLOCKS {
        return false;
    }
    let mut state = [0u8; MAX_INLINE_BLOCKS];
    fn dfs(func: &MirFunction, u: usize, state: &mut [u8; MAX_INLINE_BLOCKS]) -> bool {
        if u >= func.blocks.len() {
            return false;
        }
        if state[u] == 1 {
            return false;
        }
        if state[u] == 2 {
            return true;
        }
        state[u] = 1;
        let ok = match &func.blocks[u].terminator {
            MirTerminator::Goto(t) => dfs(func, t.0, state),
            MirTerminator::SwitchInt {
                targets, otherwise, ..
            } => {
                targets.iter().all(|(_, t)| dfs(func, t.0, state)) && dfs(func, otherwise.0, state)
            }
            MirTerminator::Return | MirTerminator::Unreachable => true,
            MirTerminator::Call { .. } => false,
        };
        state[u] = 2;
        ok
    }
    for start in 0..n {
        if !dfs(func, start, &mut state) {
            return false;
        }
    }
    true
}

fn inline_candidate_stmt_count(func: &MirFunction) -> Option<usize> {
    if func.name.starts_with(SYNTHETIC_FN_PREFIX)
        || func.slob_limit.is_some()
        || func.blocks.is_empty()
        || func.blocks.len() > MAX_INLINE_BLOCKS
        || func.locals.len() < func.param_count + 1
        || !is_scalar_copy_ty(&func.ret_ty)
    {
        return None;
    }
    if func.locals.iter().any(|l| l.drop_fn.is_some()) {
        return None;
    }
    for param in func.locals.iter().skip(1).take(func.param_count) {
        if !is_scalar_copy_ty(&param.ty) {
            return None;
        }
    }
    if !small_cfg_is_acyclic(func) {
        return None;
    }

    let mut stmt_count = 0usize;
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            match stmt {
                MirStmt::Nop | MirStmt::StorageLive(_) | MirStmt::StorageDead(_) => {}
                MirStmt::Assign { place, rvalue } => {
                    if !place.projections.is_empty() || !rvalue_is_inline_pure(rvalue) {
                        return None;
                    }
                    stmt_count += 1;
                    if stmt_count > MAX_INLINE_STMTS {
                        return None;
                    }
                }
                MirStmt::Drop { .. }
                | MirStmt::Print { .. }
                | MirStmt::MemWriteU16 { .. }
                | MirStmt::SlobStep { .. } => return None,
            }
        }
        match &bb.terminator {
            MirTerminator::Goto(_) | MirTerminator::Return | MirTerminator::Unreachable => {}
            MirTerminator::SwitchInt { discr, .. } => {
                if !operand_is_pure(discr) {
                    return None;
                }
            }
            MirTerminator::Call { .. } => return None,
        }
    }
    Some(stmt_count)
}

fn remap_place(place: &MirPlace, local_base: usize) -> MirPlace {
    MirPlace {
        local: LocalId(place.local.0 + local_base),
        projections: place
            .projections
            .iter()
            .map(|proj| match proj {
                MirProjection::Field(idx, name) => MirProjection::Field(*idx, name.clone()),
                MirProjection::Index(idx_loc) => {
                    MirProjection::Index(LocalId(idx_loc.0 + local_base))
                }
                MirProjection::Deref => MirProjection::Deref,
            })
            .collect(),
    }
}

fn remap_operand(op: &MirOperand, local_base: usize) -> MirOperand {
    match op {
        MirOperand::Copy(p) => MirOperand::Copy(remap_place(p, local_base)),
        MirOperand::Move(p) => MirOperand::Move(remap_place(p, local_base)),
        MirOperand::Const(c) => MirOperand::Const(c.clone()),
    }
}

fn remap_rvalue(rv: &MirRvalue, local_base: usize) -> MirRvalue {
    match rv {
        MirRvalue::Use(op) => MirRvalue::Use(remap_operand(op, local_base)),
        MirRvalue::BinaryOp { op, lhs, rhs, ty } => MirRvalue::BinaryOp {
            op: *op,
            lhs: remap_operand(lhs, local_base),
            rhs: remap_operand(rhs, local_base),
            ty: ty.clone(),
        },
        MirRvalue::UnaryOp { op, operand, ty } => MirRvalue::UnaryOp {
            op: *op,
            operand: remap_operand(operand, local_base),
            ty: ty.clone(),
        },
        MirRvalue::Cast {
            operand,
            from_ty,
            to_ty,
        } => MirRvalue::Cast {
            operand: remap_operand(operand, local_base),
            from_ty: from_ty.clone(),
            to_ty: to_ty.clone(),
        },
        MirRvalue::Ref { mutable, place } => MirRvalue::Ref {
            mutable: *mutable,
            place: remap_place(place, local_base),
        },
        MirRvalue::Len(op) => MirRvalue::Len(remap_operand(op, local_base)),
        MirRvalue::Discriminant(op) => MirRvalue::Discriminant(remap_operand(op, local_base)),
        MirRvalue::MemReadU16(op) => MirRvalue::MemReadU16(remap_operand(op, local_base)),
        MirRvalue::Aggregate { kind, operands } => MirRvalue::Aggregate {
            kind: kind.clone(),
            operands: operands
                .iter()
                .map(|op| remap_operand(op, local_base))
                .collect(),
        },
    }
}

fn remap_stmt(stmt: &MirStmt, local_base: usize) -> MirStmt {
    match stmt {
        MirStmt::StorageLive(l) => MirStmt::StorageLive(LocalId(l.0 + local_base)),
        MirStmt::StorageDead(l) => MirStmt::StorageDead(LocalId(l.0 + local_base)),
        MirStmt::Assign { place, rvalue } => MirStmt::Assign {
            place: remap_place(place, local_base),
            rvalue: remap_rvalue(rvalue, local_base),
        },
        MirStmt::Drop { local, drop_fn } => MirStmt::Drop {
            local: LocalId(local.0 + local_base),
            drop_fn: drop_fn.clone(),
        },
        MirStmt::Print {
            operand,
            ty,
            stderr,
        } => MirStmt::Print {
            operand: remap_operand(operand, local_base),
            ty: ty.clone(),
            stderr: *stderr,
        },
        MirStmt::MemWriteU16 { addr, value } => MirStmt::MemWriteU16 {
            addr: remap_operand(addr, local_base),
            value: remap_operand(value, local_base),
        },
        MirStmt::SlobStep { limit } => MirStmt::SlobStep { limit: *limit },
        MirStmt::Nop => MirStmt::Nop,
    }
}

fn inline_call_site(caller: &mut MirFunction, call_bb_idx: usize, callee: &MirFunction) {
    let local_base = caller.locals.len();
    for cloc in &callee.locals {
        caller.locals.push(MirLocal {
            id: LocalId(local_base + cloc.id.0),
            ty: cloc.ty.clone(),
            mutable: true,
            name: None,
            drop_fn: None,
        });
    }
    let block_base = caller.blocks.len();
    let callee_ret_local = LocalId(local_base);

    let old_term = core::mem::replace(
        &mut caller.blocks[call_bb_idx].terminator,
        MirTerminator::Goto(BlockId(block_base)),
    );
    let MirTerminator::Call {
        args,
        dest,
        target: resume_bb,
        ..
    } = old_term
    else {
        caller.blocks[call_bb_idx].terminator = old_term;
        return;
    };

    for (idx, arg) in args.into_iter().enumerate() {
        caller.blocks[call_bb_idx].stmts.push(MirStmt::Assign {
            place: MirPlace::local(LocalId(local_base + 1 + idx)),
            rvalue: MirRvalue::Use(arg),
        });
    }

    for cbb in &callee.blocks {
        let mut stmts: Vec<MirStmt> = cbb
            .stmts
            .iter()
            .filter(|s| !is_ignorable_stmt(s))
            .map(|s| remap_stmt(s, local_base))
            .collect();
        let terminator = match &cbb.terminator {
            MirTerminator::Goto(t) => MirTerminator::Goto(BlockId(block_base + t.0)),
            MirTerminator::SwitchInt {
                discr,
                targets,
                otherwise,
            } => MirTerminator::SwitchInt {
                discr: remap_operand(discr, local_base),
                targets: targets
                    .iter()
                    .map(|(val, tgt)| (*val, BlockId(block_base + tgt.0)))
                    .collect(),
                otherwise: BlockId(block_base + otherwise.0),
            },
            MirTerminator::Return => {
                stmts.push(MirStmt::Assign {
                    place: dest.clone(),
                    rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(callee_ret_local))),
                });
                MirTerminator::Goto(resume_bb)
            }
            MirTerminator::Unreachable => MirTerminator::Unreachable,
            MirTerminator::Call {
                callee: inner_callee,
                args: inner_args,
                dest: inner_dest,
                target: inner_target,
                is_indirect,
            } => MirTerminator::Call {
                callee: remap_operand(inner_callee, local_base),
                args: inner_args
                    .iter()
                    .map(|a| remap_operand(a, local_base))
                    .collect(),
                dest: remap_place(inner_dest, local_base),
                target: BlockId(block_base + inner_target.0),
                is_indirect: *is_indirect,
            },
        };
        caller.blocks.push(BasicBlock {
            id: BlockId(block_base + cbb.id.0),
            stmts,
            terminator,
        });
    }
}

/// Runs one interprocedural pass of compact, acyclic, pure scalar leaf-function inlining across
/// `program` under `growth_per_caller`'s bounded per-caller statement budget.
pub(super) fn inline_small_pure_functions_pass(
    program: &mut MirProgram,
    growth_per_caller: &mut [usize],
    block_growth_per_caller: &mut [usize],
) -> bool {
    let mut candidates: BTreeMap<String, InlineCandidate> = BTreeMap::new();
    for func in &program.functions {
        if let Some(stmt_count) = inline_candidate_stmt_count(func) {
            candidates.insert(
                func.name.clone(),
                InlineCandidate {
                    func: func.clone(),
                    stmt_count,
                },
            );
        }
    }
    if candidates.is_empty() {
        return false;
    }

    let mut pass_changed = false;
    for (fn_idx, caller) in program.functions.iter_mut().enumerate() {
        let orig_blocks = caller.blocks.len();
        for bb_idx in 0..orig_blocks {
            let callee_key = match &caller.blocks[bb_idx].terminator {
                MirTerminator::Call {
                    callee: MirOperand::Const(MirConst::FnRef(name)),
                    args,
                    is_indirect: false,
                    ..
                } if name != &caller.name => candidates
                    .get(name)
                    .filter(|cand| {
                        let added_blocks = cand.func.blocks.len().saturating_sub(1);
                        cand.func.param_count == args.len()
                            && growth_per_caller[fn_idx] + cand.stmt_count
                                <= MAX_INLINE_GROWTH_PER_CALLER
                            && block_growth_per_caller[fn_idx] + added_blocks
                                <= MAX_INLINE_BLOCK_GROWTH_PER_CALLER
                    })
                    .map(|_| name.clone()),
                _ => None,
            };
            if let Some(key) = callee_key {
                if let Some(cand) = candidates.get(&key) {
                    growth_per_caller[fn_idx] += cand.stmt_count;
                    block_growth_per_caller[fn_idx] += cand.func.blocks.len().saturating_sub(1);
                    inline_call_site(caller, bb_idx, &cand.func);
                    pass_changed = true;
                }
            }
        }
    }
    pass_changed
}

#[cfg(test)]
mod tests {
    use crate::{
        lexer::tokenize,
        mir::{
            lower_optimize_and_verify, verify::verify_mir_program, MirConst, MirFunction,
            MirOperand, MirOverflowMode, MirProgram, MirTerminator,
        },
        parser::parse,
        types,
    };

    fn compile_mir(src: &str, mode: MirOverflowMode) -> MirProgram {
        let tokens = match tokenize(src) {
            Ok(t) => t,
            Err(err) => panic!("tokenize failed: {err:?}"),
        };
        let prog = match parse(tokens) {
            Ok(p) => p,
            Err(err) => panic!("parse failed: {err:?}"),
        };
        if let Err(errs) = types::check(&prog) {
            panic!("types::check failed: {errs:?}");
        }
        let mir = match lower_optimize_and_verify(&prog, mode) {
            Ok(m) => m,
            Err(errs) => panic!("lower_optimize_and_verify failed: {errs:?}"),
        };
        if let Err(errs) = verify_mir_program(&mir) {
            panic!("post-opt verify failed: {errs:?}");
        }
        mir
    }

    fn count_direct_calls(func: &MirFunction, target_name: &str) -> usize {
        func.blocks
            .iter()
            .filter(|bb| {
                matches!(
                    &bb.terminator,
                    MirTerminator::Call {
                        callee: MirOperand::Const(MirConst::FnRef(name)),
                        is_indirect: false,
                        ..
                    } if name == target_name
                )
            })
            .count()
    }

    #[test]
    fn test_self_tail_call_lowers_to_loop_in_wrapping_only() {
        let src = r#"
cook sum_tail |d-_-b n, d-_-b acc| ~> d-_-b {uwu}
    vibe n <=3 0 {uwu}
        cooked acc >_<
    {owo}
    cooked sum_tail (n -_- 1) / (acc +_+ n) // >_<
{owo}
"#;
        let wrapped = compile_mir(src, MirOverflowMode::Wrapping);
        let f_wrap = wrapped
            .functions
            .iter()
            .find(|f| f.name == "sum_tail")
            .expect("sum_tail present");
        assert_eq!(
            count_direct_calls(f_wrap, "sum_tail"),
            0,
            "wrapping self-tail-call must be eliminated into a loop"
        );

        let checked = compile_mir(src, MirOverflowMode::Checked);
        let f_chk = checked
            .functions
            .iter()
            .find(|f| f.name == "sum_tail")
            .expect("sum_tail present");
        assert_eq!(
            count_direct_calls(f_chk, "sum_tail"),
            1,
            "checked mode must preserve recursive call for recursion-depth traps"
        );
    }

    #[test]
    fn test_assoc_accum_halves_fib_calls_and_eliminates_fact_recursion() {
        let src = r#"
cook fib |d-_-b n| ~> d-_-b {uwu}
    vibe n <=3 1 {uwu}
        cooked n >_<
    {owo}
    cooked (fib (n -_- 1) //) +_+ (fib (n -_- 2) //) >_<
{owo}

cook fact |d-_-b n| ~> d-_-b {uwu}
    vibe n <=3 1 {uwu}
        cooked 1 >_<
    {owo}
    cooked n *_* (fact (n -_- 1) //) >_<
{owo}
"#;
        let wrapped = compile_mir(src, MirOverflowMode::Wrapping);
        let fib_fn = wrapped
            .functions
            .iter()
            .find(|f| f.name == "fib")
            .expect("fib present");
        assert_eq!(
            count_direct_calls(fib_fn, "fib"),
            1,
            "fib must have second recursive call converted to loop accumulator"
        );

        let fact_fn = wrapped
            .functions
            .iter()
            .find(|f| f.name == "fact")
            .expect("fact present");
        assert_eq!(
            count_direct_calls(fact_fn, "fact"),
            0,
            "fact must have all self-recursion eliminated via Mul accumulator"
        );

        let checked = compile_mir(src, MirOverflowMode::Checked);
        let fib_chk = checked
            .functions
            .iter()
            .find(|f| f.name == "fib")
            .expect("fib present");
        assert_eq!(
            count_direct_calls(fib_chk, "fib"),
            2,
            "checked mode must keep both recursive calls in fib"
        );
    }

    #[test]
    fn test_small_pure_fn_inlining_and_local_cse() {
        let src = r#"
cook step |d-_-b x, d-_-b i| ~> d-_-b {uwu}
    cooked ((x *_* 3) +_+ i) +_+ ((x *_* 3) +_+ i) >_<
{owo}

cook driver |d-_-b n| ~> d-_-b {uwu}
    jk d-_-b acc ~> 1 >_<
    grind i <-- 0..n {uwu}
        acc ~> step acc / i // >_<
    {owo}
    cooked acc >_<
{owo}
"#;
        let mir = compile_mir(src, MirOverflowMode::Wrapping);
        let driver = mir
            .functions
            .iter()
            .find(|f| f.name == "driver")
            .expect("driver present");
        assert_eq!(
            count_direct_calls(driver, "step"),
            0,
            "small pure scalar helper step() must be inlined into driver()"
        );
        let mul_count: usize = driver
            .blocks
            .iter()
            .flat_map(|b| b.stmts.iter())
            .filter(|s| {
                matches!(
                    s,
                    crate::mir::MirStmt::Assign {
                        rvalue: crate::mir::MirRvalue::BinaryOp {
                            op: crate::ast::BinOp::Mul,
                            ..
                        },
                        ..
                    }
                )
            })
            .count();
        assert_eq!(
            mul_count, 1,
            "per-block local CSE must deduplicate repeated pure (x * 3) + i expression"
        );
    }

    #[test]
    fn test_multiblock_branch_helpers_inline_fold_and_compact_locals() {
        let src = r#"
cook is_zero |d-_-b v| ~> d-_-b {uwu}
    vibe v =_= 0 {uwu} cooked 1 >_< {owo}
    cooked 0 >_<
{owo}

cook safe_div |d-_-b a, d-_-b b| ~> d-_-b {uwu}
    vibe (is_zero b //) </3 0 {uwu} cooked 0 >_< {owo}
    cooked a /_/ b >_<
{owo}

cook iabs_val |d-_-b v| ~> d-_-b {uwu}
    vibe v <3 0 {uwu} cooked 0 -_- v >_< {owo}
    cooked v >_<
{owo}

cook kernel |d-_-b x| ~> d-_-b {uwu}
    fr d-_-b q ~> safe_div x / 320 // >_<
    cooked iabs_val q // >_<
{owo}
"#;
        let mir = compile_mir(src, MirOverflowMode::Wrapping);
        let kernel = mir
            .functions
            .iter()
            .find(|f| f.name == "kernel")
            .expect("kernel present");
        assert_eq!(count_direct_calls(kernel, "safe_div"), 0);
        assert_eq!(count_direct_calls(kernel, "iabs_val"), 0);
        assert_eq!(count_direct_calls(kernel, "is_zero"), 0);
        assert!(
            kernel.locals.len() <= 8,
            "dead temporaries must be compacted out of kernel locals (got {})",
            kernel.locals.len()
        );
    }
}
