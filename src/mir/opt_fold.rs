//! Pure constant folding, algebraic identities, wrapping-mode strength reduction, and DCE purity
//! predicates for [`crate::mir::opt`] (`#![no_std]` + `alloc`).

use alloc::{vec, vec::Vec};

use super::{
    LocalId, MirConst, MirFunction, MirOperand, MirOverflowMode, MirPlace, MirRvalue, MirStmt,
};
use crate::ast::{
    types::{HrType, IntKind},
    BinOp, UnaryOp,
};

const MAX_I64_SHIFT: u32 = 63;
const MAX_LOCAL_CSE_ENTRIES: usize = 64;

pub(super) fn is_scalar_copy_ty(ty: &HrType) -> bool {
    matches!(
        ty,
        HrType::Int | HrType::SizedInt(_) | HrType::Float | HrType::Bool | HrType::Char
    )
}

pub(super) fn operand_is_pure(op: &MirOperand) -> bool {
    match op {
        MirOperand::Const(_) => true,
        MirOperand::Copy(p) | MirOperand::Move(p) => p.projections.is_empty(),
    }
}

pub(super) fn rvalue_is_pure_for_dce(rv: &MirRvalue, mode: MirOverflowMode) -> bool {
    match rv {
        MirRvalue::Use(op) => operand_is_pure(op),
        MirRvalue::UnaryOp { op, operand, ty } => {
            if !operand_is_pure(operand) {
                return false;
            }
            match op {
                UnaryOp::Not | UnaryOp::BitNot => true,
                UnaryOp::Neg => mode == MirOverflowMode::Wrapping || *ty == HrType::Float,
            }
        }
        MirRvalue::BinaryOp { op, lhs, rhs, ty } => {
            if !operand_is_pure(lhs) || !operand_is_pure(rhs) {
                return false;
            }
            match op {
                BinOp::Div | BinOp::Mod | BinOp::Pow | BinOp::Concat => false,
                BinOp::Add | BinOp::Sub | BinOp::Mul => {
                    mode == MirOverflowMode::Wrapping || *ty == HrType::Float
                }
                BinOp::Shl | BinOp::Shr => mode == MirOverflowMode::Wrapping,
                BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::BitXor
                | BinOp::And
                | BinOp::Or
                | BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Gt
                | BinOp::Le
                | BinOp::Ge => *ty != HrType::Str,
            }
        }
        MirRvalue::Cast {
            operand,
            from_ty,
            to_ty,
        } => operand_is_pure(operand) && *to_ty != HrType::Str && *from_ty != HrType::Float,
        MirRvalue::Ref { place, .. } => place.projections.is_empty(),
        MirRvalue::Len(_)
        | MirRvalue::Discriminant(_)
        | MirRvalue::Aggregate { .. }
        | MirRvalue::MemReadU16(_) => false,
    }
}

fn shift_amount_checked(c: &MirConst, max_shift: u32) -> Option<u32> {
    let max_i64 = i64::from(max_shift);
    match c {
        MirConst::Int(v) if (0..=max_i64).contains(v) => Some(*v as u32),
        MirConst::SizedInt { bits, kind } => {
            let norm = kind.normalize_bits(*bits);
            if kind.is_signed() {
                let sv = norm as i64;
                if (0..=max_i64).contains(&sv) {
                    Some(sv as u32)
                } else {
                    None
                }
            } else if norm <= u64::from(max_shift) {
                Some(norm as u32)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn fold_unary_const(
    op: UnaryOp,
    c: &MirConst,
    mode: MirOverflowMode,
) -> Option<MirConst> {
    match (op, c) {
        (UnaryOp::Not, MirConst::Bool(b)) => Some(MirConst::Bool(!b)),
        (UnaryOp::Neg, MirConst::Int(n)) => match mode {
            MirOverflowMode::Checked => n.checked_neg().map(MirConst::Int),
            MirOverflowMode::Wrapping => Some(MirConst::Int(n.wrapping_neg())),
        },
        (UnaryOp::Neg, MirConst::SizedInt { bits, kind }) if kind.is_signed() => {
            Some(MirConst::SizedInt {
                bits: kind.normalize_bits((*bits as i64).wrapping_neg() as u64),
                kind: *kind,
            })
        }
        (UnaryOp::Neg, MirConst::Float(f)) if f.is_finite() => Some(MirConst::Float(-f)),
        (UnaryOp::BitNot, MirConst::Int(n)) => Some(MirConst::Int(!n)),
        (UnaryOp::BitNot, MirConst::SizedInt { bits, kind }) => Some(MirConst::SizedInt {
            bits: kind.normalize_bits(!bits),
            kind: *kind,
        }),
        _ => None,
    }
}

pub(super) fn fold_binary_const(
    op: BinOp,
    l: &MirConst,
    r: &MirConst,
    mode: MirOverflowMode,
) -> Option<MirConst> {
    if matches!(op, BinOp::Shl | BinOp::Shr) {
        match l {
            MirConst::Int(a) => {
                let sh = shift_amount_checked(r, MAX_I64_SHIFT)?;
                return Some(MirConst::Int(if op == BinOp::Shl {
                    a.wrapping_shl(sh)
                } else {
                    a.wrapping_shr(sh)
                }));
            }
            MirConst::SizedInt { bits: a, kind } => {
                let max_sh = kind.bit_width().saturating_sub(1);
                let sh = shift_amount_checked(r, max_sh)?;
                let la = kind.normalize_bits(*a);
                let raw = if op == BinOp::Shl {
                    la.wrapping_shl(sh)
                } else if kind.is_signed() {
                    (la as i64).wrapping_shr(sh) as u64
                } else {
                    la.wrapping_shr(sh)
                };
                return Some(MirConst::SizedInt {
                    bits: kind.normalize_bits(raw),
                    kind: *kind,
                });
            }
            _ => return None,
        }
    }

    match (l, r) {
        (MirConst::Int(a), MirConst::Int(b)) => match op {
            BinOp::Add => match mode {
                MirOverflowMode::Checked => a.checked_add(*b).map(MirConst::Int),
                MirOverflowMode::Wrapping => Some(MirConst::Int(a.wrapping_add(*b))),
            },
            BinOp::Sub => match mode {
                MirOverflowMode::Checked => a.checked_sub(*b).map(MirConst::Int),
                MirOverflowMode::Wrapping => Some(MirConst::Int(a.wrapping_sub(*b))),
            },
            BinOp::Mul => match mode {
                MirOverflowMode::Checked => a.checked_mul(*b).map(MirConst::Int),
                MirOverflowMode::Wrapping => Some(MirConst::Int(a.wrapping_mul(*b))),
            },
            BinOp::Div if *b != 0 => {
                if *a == i64::MIN && *b == -1 {
                    (mode == MirOverflowMode::Wrapping).then_some(MirConst::Int(i64::MIN))
                } else {
                    Some(MirConst::Int(a / b))
                }
            }
            BinOp::Mod if *b != 0 => {
                if *a == i64::MIN && *b == -1 {
                    (mode == MirOverflowMode::Wrapping).then_some(MirConst::Int(0))
                } else {
                    Some(MirConst::Int(a % b))
                }
            }
            BinOp::BitAnd => Some(MirConst::Int(a & b)),
            BinOp::BitOr => Some(MirConst::Int(a | b)),
            BinOp::BitXor => Some(MirConst::Int(a ^ b)),
            BinOp::Eq => Some(MirConst::Bool(a == b)),
            BinOp::Ne => Some(MirConst::Bool(a != b)),
            BinOp::Lt => Some(MirConst::Bool(a < b)),
            BinOp::Gt => Some(MirConst::Bool(a > b)),
            BinOp::Le => Some(MirConst::Bool(a <= b)),
            BinOp::Ge => Some(MirConst::Bool(a >= b)),
            _ => None,
        },
        (MirConst::SizedInt { bits: a, kind }, MirConst::SizedInt { bits: b, kind: kb })
            if kind == kb =>
        {
            let la = kind.normalize_bits(*a);
            let rb = kind.normalize_bits(*b);
            let unsigned = !kind.is_signed();
            let mk = |raw: u64| {
                Some(MirConst::SizedInt {
                    bits: kind.normalize_bits(raw),
                    kind: *kind,
                })
            };
            match op {
                BinOp::Add => mk(la.wrapping_add(rb)),
                BinOp::Sub => mk(la.wrapping_sub(rb)),
                BinOp::Mul => mk(la.wrapping_mul(rb)),
                BinOp::Div if rb != 0 => {
                    if unsigned {
                        mk(la / rb)
                    } else {
                        mk((la as i64).wrapping_div(rb as i64) as u64)
                    }
                }
                BinOp::Mod if rb != 0 => {
                    if unsigned {
                        mk(la % rb)
                    } else {
                        mk((la as i64).wrapping_rem(rb as i64) as u64)
                    }
                }
                BinOp::BitAnd => mk(la & rb),
                BinOp::BitOr => mk(la | rb),
                BinOp::BitXor => mk(la ^ rb),
                BinOp::Eq => Some(MirConst::Bool(la == rb)),
                BinOp::Ne => Some(MirConst::Bool(la != rb)),
                BinOp::Lt => Some(MirConst::Bool(if unsigned {
                    la < rb
                } else {
                    (la as i64) < (rb as i64)
                })),
                BinOp::Gt => Some(MirConst::Bool(if unsigned {
                    la > rb
                } else {
                    (la as i64) > (rb as i64)
                })),
                BinOp::Le => Some(MirConst::Bool(if unsigned {
                    la <= rb
                } else {
                    (la as i64) <= (rb as i64)
                })),
                BinOp::Ge => Some(MirConst::Bool(if unsigned {
                    la >= rb
                } else {
                    (la as i64) >= (rb as i64)
                })),
                _ => None,
            }
        }
        (MirConst::Float(a), MirConst::Float(b)) if a.is_finite() && b.is_finite() => match op {
            BinOp::Add => {
                let res = *a + *b;
                res.is_finite().then_some(MirConst::Float(res))
            }
            BinOp::Sub => {
                let res = *a - *b;
                res.is_finite().then_some(MirConst::Float(res))
            }
            BinOp::Mul => {
                let res = *a * *b;
                res.is_finite().then_some(MirConst::Float(res))
            }
            BinOp::Div if *b != 0.0 => {
                let res = *a / *b;
                res.is_finite().then_some(MirConst::Float(res))
            }
            BinOp::Eq => Some(MirConst::Bool(a == b)),
            BinOp::Ne => Some(MirConst::Bool(a != b)),
            BinOp::Lt => Some(MirConst::Bool(a < b)),
            BinOp::Gt => Some(MirConst::Bool(a > b)),
            BinOp::Le => Some(MirConst::Bool(a <= b)),
            BinOp::Ge => Some(MirConst::Bool(a >= b)),
            _ => None,
        },
        (MirConst::Bool(a), MirConst::Bool(b)) => match op {
            BinOp::Eq => Some(MirConst::Bool(a == b)),
            BinOp::Ne => Some(MirConst::Bool(a != b)),
            BinOp::And => Some(MirConst::Bool(*a && *b)),
            BinOp::Or => Some(MirConst::Bool(*a || *b)),
            _ => None,
        },
        _ => None,
    }
}

fn int_const_value_for_ty(op: &MirOperand, ty: &HrType) -> Option<i64> {
    match (op, ty) {
        (MirOperand::Const(MirConst::Int(v)), HrType::Int) => Some(*v),
        (MirOperand::Const(MirConst::SizedInt { bits, kind }), HrType::SizedInt(expected))
            if kind == expected =>
        {
            Some(kind.normalize_bits(*bits) as i64)
        }
        _ => None,
    }
}

fn int_zero_const_for_ty(ty: &HrType) -> Option<MirConst> {
    match ty {
        HrType::Int => Some(MirConst::Int(0)),
        HrType::SizedInt(kind) => Some(MirConst::SizedInt {
            bits: 0,
            kind: *kind,
        }),
        _ => None,
    }
}

struct Pow2Info {
    shift: u32,
    magnitude: u64,
    sized_kind: Option<IntKind>,
}

fn int_pow2_shift(op: &MirOperand, ty: &HrType) -> Option<Pow2Info> {
    match (op, ty) {
        (MirOperand::Const(MirConst::Int(v)), HrType::Int) => {
            if *v > 1 && (*v as u64).is_power_of_two() {
                let shift = (*v as u64).trailing_zeros();
                if shift < 64 {
                    return Some(Pow2Info {
                        shift,
                        magnitude: *v as u64,
                        sized_kind: None,
                    });
                }
            }
            None
        }
        (MirOperand::Const(MirConst::SizedInt { bits, kind }), HrType::SizedInt(expected))
            if kind == expected =>
        {
            let norm = kind.normalize_bits(*bits);
            let mag = if kind.is_signed() {
                let sv = norm as i64;
                if sv <= 1 {
                    return None;
                }
                sv as u64
            } else {
                if norm <= 1 {
                    return None;
                }
                norm
            };
            if mag.is_power_of_two() {
                let shift = mag.trailing_zeros();
                if shift < kind.bit_width() {
                    return Some(Pow2Info {
                        shift,
                        magnitude: mag,
                        sized_kind: Some(*kind),
                    });
                }
            }
            None
        }
        _ => None,
    }
}

pub(super) fn simplify_binary_algebraic(
    op: BinOp,
    lhs: &MirOperand,
    rhs: &MirOperand,
    ty: &HrType,
    mode: MirOverflowMode,
) -> Option<MirRvalue> {
    if !ty.is_integer() {
        return None;
    }
    let lval = int_const_value_for_ty(lhs, ty);
    let rval = int_const_value_for_ty(rhs, ty);
    match op {
        BinOp::Add => {
            if rval == Some(0) {
                return Some(MirRvalue::Use(lhs.clone()));
            }
            if lval == Some(0) {
                return Some(MirRvalue::Use(rhs.clone()));
            }
        }
        BinOp::Sub => {
            if rval == Some(0) {
                return Some(MirRvalue::Use(lhs.clone()));
            }
        }
        BinOp::Mul => {
            if rval == Some(1) {
                return Some(MirRvalue::Use(lhs.clone()));
            }
            if lval == Some(1) {
                return Some(MirRvalue::Use(rhs.clone()));
            }
            if mode == MirOverflowMode::Wrapping {
                if let Some(info) = int_pow2_shift(rhs, ty) {
                    return Some(MirRvalue::BinaryOp {
                        op: BinOp::Shl,
                        lhs: lhs.clone(),
                        rhs: MirOperand::Const(MirConst::Int(i64::from(info.shift))),
                        ty: ty.clone(),
                    });
                }
                if let Some(info) = int_pow2_shift(lhs, ty) {
                    return Some(MirRvalue::BinaryOp {
                        op: BinOp::Shl,
                        lhs: rhs.clone(),
                        rhs: MirOperand::Const(MirConst::Int(i64::from(info.shift))),
                        ty: ty.clone(),
                    });
                }
            }
        }
        BinOp::Div if mode == MirOverflowMode::Wrapping && ty.is_unsigned_int() => {
            if let Some(info) = int_pow2_shift(rhs, ty) {
                return Some(MirRvalue::BinaryOp {
                    op: BinOp::Shr,
                    lhs: lhs.clone(),
                    rhs: MirOperand::Const(MirConst::Int(i64::from(info.shift))),
                    ty: ty.clone(),
                });
            }
        }
        BinOp::Mod if mode == MirOverflowMode::Wrapping && ty.is_unsigned_int() => {
            if let Some(Pow2Info {
                magnitude,
                sized_kind: Some(kind),
                ..
            }) = int_pow2_shift(rhs, ty)
            {
                return Some(MirRvalue::BinaryOp {
                    op: BinOp::BitAnd,
                    lhs: lhs.clone(),
                    rhs: MirOperand::Const(MirConst::SizedInt {
                        bits: kind.normalize_bits(magnitude - 1),
                        kind,
                    }),
                    ty: ty.clone(),
                });
            }
        }
        BinOp::BitAnd => {
            if rval == Some(0) && operand_is_pure(lhs) {
                return int_zero_const_for_ty(ty).map(|z| MirRvalue::Use(MirOperand::Const(z)));
            }
            if lval == Some(0) && operand_is_pure(rhs) {
                return int_zero_const_for_ty(ty).map(|z| MirRvalue::Use(MirOperand::Const(z)));
            }
        }
        BinOp::BitOr | BinOp::BitXor => {
            if rval == Some(0) {
                return Some(MirRvalue::Use(lhs.clone()));
            }
            if lval == Some(0) {
                return Some(MirRvalue::Use(rhs.clone()));
            }
        }
        _ => {}
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CseScalarTy {
    Int,
    SizedInt(IntKind),
    Bool,
    Char,
}

impl CseScalarTy {
    fn from_hr_ty(ty: &HrType) -> Option<Self> {
        match ty {
            HrType::Int => Some(Self::Int),
            HrType::SizedInt(k) => Some(Self::SizedInt(*k)),
            HrType::Bool => Some(Self::Bool),
            HrType::Char => Some(Self::Char),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CseOperand {
    Local(LocalId),
    Int(i64),
    SizedInt { bits: u64, kind: IntKind },
    Bool(bool),
    Char(char),
}

impl CseOperand {
    fn from_mir(op: &MirOperand, addr_taken: &[bool], n_locals: usize) -> Option<Self> {
        match op {
            MirOperand::Copy(p) | MirOperand::Move(p) => {
                if p.projections.is_empty() && p.local.0 < n_locals && !addr_taken[p.local.0] {
                    Some(Self::Local(p.local))
                } else {
                    None
                }
            }
            MirOperand::Const(MirConst::Int(v)) => Some(Self::Int(*v)),
            MirOperand::Const(MirConst::SizedInt { bits, kind }) => Some(Self::SizedInt {
                bits: kind.normalize_bits(*bits),
                kind: *kind,
            }),
            MirOperand::Const(MirConst::Bool(b)) => Some(Self::Bool(*b)),
            MirOperand::Const(MirConst::Char(c)) => Some(Self::Char(*c)),
            MirOperand::Const(_) => None,
        }
    }

    const fn tag_rank(self) -> u8 {
        match self {
            Self::Local(_) => 0,
            Self::Int(_) => 1,
            Self::SizedInt { .. } => 2,
            Self::Bool(_) => 3,
            Self::Char(_) => 4,
        }
    }

    const fn kind_rank(kind: IntKind) -> u8 {
        match kind {
            IntKind::I8 => 0,
            IntKind::I16 => 1,
            IntKind::I32 => 2,
            IntKind::U8 => 3,
            IntKind::U16 => 4,
            IntKind::U32 => 5,
            IntKind::U64 => 6,
            IntKind::Usize => 7,
        }
    }

    fn is_greater_than(self, other: Self) -> bool {
        let r_self = self.tag_rank();
        let r_other = other.tag_rank();
        if r_self != r_other {
            return r_self > r_other;
        }
        match (self, other) {
            (Self::Local(a), Self::Local(b)) => a.0 > b.0,
            (Self::Int(a), Self::Int(b)) => a > b,
            (Self::SizedInt { bits: ba, kind: ka }, Self::SizedInt { bits: bb, kind: kb }) => {
                let ra = Self::kind_rank(ka);
                let rb = Self::kind_rank(kb);
                if ra != rb {
                    ra > rb
                } else {
                    ba > bb
                }
            }
            (Self::Bool(a), Self::Bool(b)) => a && !b,
            (Self::Char(a), Self::Char(b)) => a > b,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CseKey {
    Unary {
        op: UnaryOp,
        operand: CseOperand,
        ty: CseScalarTy,
    },
    Binary {
        op: BinOp,
        lhs: CseOperand,
        rhs: CseOperand,
        ty: CseScalarTy,
    },
}

impl CseKey {
    fn uses_local(self, target: LocalId) -> bool {
        match self {
            Self::Unary { operand, .. } => operand == CseOperand::Local(target),
            Self::Binary { lhs, rhs, .. } => {
                lhs == CseOperand::Local(target) || rhs == CseOperand::Local(target)
            }
        }
    }
}

struct CseEntry {
    key: CseKey,
    dst: LocalId,
}

fn is_commutative_cse_op(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add
            | BinOp::Mul
            | BinOp::BitAnd
            | BinOp::BitOr
            | BinOp::BitXor
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::And
            | BinOp::Or
    )
}

fn cse_key_for_rvalue(
    rvalue: &MirRvalue,
    mode: MirOverflowMode,
    addr_taken: &[bool],
    n_locals: usize,
) -> Option<CseKey> {
    if !rvalue_is_pure_for_dce(rvalue, mode) {
        return None;
    }
    match rvalue {
        MirRvalue::UnaryOp { op, operand, ty } => {
            let scalar_ty = CseScalarTy::from_hr_ty(ty)?;
            let cse_op = CseOperand::from_mir(operand, addr_taken, n_locals)?;
            Some(CseKey::Unary {
                op: *op,
                operand: cse_op,
                ty: scalar_ty,
            })
        }
        MirRvalue::BinaryOp { op, lhs, rhs, ty } => {
            let scalar_ty = CseScalarTy::from_hr_ty(ty)?;
            let mut l_op = CseOperand::from_mir(lhs, addr_taken, n_locals)?;
            let mut r_op = CseOperand::from_mir(rhs, addr_taken, n_locals)?;
            if is_commutative_cse_op(*op) && l_op.is_greater_than(r_op) {
                core::mem::swap(&mut l_op, &mut r_op);
            }
            Some(CseKey::Binary {
                op: *op,
                lhs: l_op,
                rhs: r_op,
                ty: scalar_ty,
            })
        }
        _ => None,
    }
}

fn invalidate_cse_local(table: &mut Vec<CseEntry>, local: LocalId) {
    table.retain(|entry| entry.dst != local && !entry.key.uses_local(local));
}

/// Per-block local CSE for pure scalar `BinaryOp` and `UnaryOp` rvalues.
///
/// Respects [`MirOverflowMode::Checked`] via [`rvalue_is_pure_for_dce`], skips address-taken
/// locals, and clears available expressions across any side-effecting statement.
pub(super) fn eliminate_local_cse(func: &mut MirFunction, mode: MirOverflowMode) -> bool {
    let n_locals = func.locals.len();
    let mut addr_taken = vec![false; n_locals];
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            if let MirStmt::Assign {
                rvalue: MirRvalue::Ref { place, .. },
                ..
            } = stmt
            {
                if place.local.0 < n_locals {
                    addr_taken[place.local.0] = true;
                }
            }
        }
    }

    let mut changed = false;
    let mut table: Vec<CseEntry> = Vec::new();
    for bb in &mut func.blocks {
        table.clear();
        for stmt in &mut bb.stmts {
            match stmt {
                MirStmt::Assign { place, rvalue } => {
                    if place.projections.is_empty() && place.local.0 < n_locals {
                        let dst = place.local;
                        let dst_eligible = !addr_taken[dst.0]
                            && func.locals[dst.0].drop_fn.is_none()
                            && CseScalarTy::from_hr_ty(&func.locals[dst.0].ty).is_some();
                        if dst_eligible {
                            if let Some(key) =
                                cse_key_for_rvalue(rvalue, mode, &addr_taken, n_locals)
                            {
                                let hit = table.iter().find_map(|entry| {
                                    (entry.key == key
                                        && entry.dst != dst
                                        && func.locals[entry.dst.0].ty == func.locals[dst.0].ty)
                                        .then_some(entry.dst)
                                });
                                if let Some(existing_dst) = hit {
                                    *rvalue = MirRvalue::Use(MirOperand::Copy(MirPlace::local(
                                        existing_dst,
                                    )));
                                    changed = true;
                                    invalidate_cse_local(&mut table, dst);
                                    continue;
                                }
                                invalidate_cse_local(&mut table, dst);
                                if !key.uses_local(dst) && table.len() < MAX_LOCAL_CSE_ENTRIES {
                                    table.push(CseEntry { key, dst });
                                }
                                continue;
                            }
                        }
                        invalidate_cse_local(&mut table, dst);
                    } else if place.local.0 < n_locals {
                        invalidate_cse_local(&mut table, place.local);
                    }
                }
                MirStmt::StorageLive(loc) | MirStmt::StorageDead(loc) => {
                    invalidate_cse_local(&mut table, *loc);
                }
                MirStmt::Drop { .. }
                | MirStmt::Print { .. }
                | MirStmt::MemWriteU16 { .. }
                | MirStmt::SlobStep { .. } => {
                    table.clear();
                }
                MirStmt::Nop => {}
            }
        }
    }
    changed
}
