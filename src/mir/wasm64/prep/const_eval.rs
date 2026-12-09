//! Full 64-bit compile-time constant expression evaluation (`i64`, `u64`, `u32::MAX`, `f64`).

use alloc::{collections::BTreeMap, format, string::String};

use crate::{
    ast::{types::HrType, BinOp, Expr, UnaryOp},
    mir::MirConst,
    span::Span,
};

pub(super) fn eval_const_64(
    expr: &Expr,
    consts: &BTreeMap<String, (HrType, MirConst)>,
    target_ty: Option<&HrType>,
) -> Option<MirConst> {
    let raw = match expr {
        Expr::IntLit { value, .. } => MirConst::Int(*value),
        Expr::FloatLit { value, .. } => match value.parse::<f64>() {
            Ok(f) => MirConst::Float(f),
            Err(_parse_err) => return None,
        },
        Expr::BoolLit { value, .. } => MirConst::Bool(*value),
        Expr::CharLit { value, .. } => MirConst::Char(*value),
        Expr::StringLit { value, .. } => MirConst::Str(value.clone()),
        Expr::Ident { name, .. } => consts.get(name).map(|(_, c)| c.clone())?,
        Expr::PathExpr { segments, .. } => {
            let joined = segments.join("::");
            if let Some((_, c)) = consts.get(&joined) {
                c.clone()
            } else {
                let last = segments.last()?;
                consts.get(last).map(|(_, c)| c.clone())?
            }
        }
        Expr::UnaryOp { op, operand, .. } => {
            let val = eval_const_64(operand, consts, target_ty)?;
            match (op, val) {
                (UnaryOp::Neg, MirConst::Int(v)) => MirConst::Int(v.wrapping_neg()),
                (UnaryOp::Neg, MirConst::SizedInt { bits, kind }) => MirConst::SizedInt {
                    bits: kind.normalize_bits((bits as i64).wrapping_neg() as u64),
                    kind,
                },
                (UnaryOp::Neg, MirConst::Float(f)) => MirConst::Float(-f),
                (UnaryOp::Not, MirConst::Bool(b)) => MirConst::Bool(!b),
                (UnaryOp::Not, MirConst::Int(v)) => MirConst::Bool(v == 0),
                (UnaryOp::BitNot, MirConst::Int(v)) => MirConst::Int(!v),
                (UnaryOp::BitNot, MirConst::SizedInt { bits, kind }) => MirConst::SizedInt {
                    bits: kind.normalize_bits(!bits),
                    kind,
                },
                _ => return None,
            }
        }
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            let lv = eval_const_64(left, consts, target_ty)?;
            if *op == BinOp::And {
                let lb = const_truthy(&lv)?;
                if !lb {
                    return Some(MirConst::Bool(false));
                }
                let rv = eval_const_64(right, consts, target_ty)?;
                return Some(MirConst::Bool(const_truthy(&rv)?));
            }
            if *op == BinOp::Or {
                let lb = const_truthy(&lv)?;
                if lb {
                    return Some(MirConst::Bool(true));
                }
                let rv = eval_const_64(right, consts, target_ty)?;
                return Some(MirConst::Bool(const_truthy(&rv)?));
            }
            let rv = eval_const_64(right, consts, target_ty)?;
            eval_const_binop(*op, lv, rv, target_ty)?
        }
        Expr::Cast {
            value, target_type, ..
        } => {
            let v = eval_const_64(value, consts, Some(target_type))?;
            cast_const(v, target_type)?
        }
        _ => return None,
    };
    Some(coerce_mir_const(raw, target_ty))
}

fn const_truthy(c: &MirConst) -> Option<bool> {
    match c {
        MirConst::Bool(b) => Some(*b),
        MirConst::Int(v) => Some(*v != 0),
        MirConst::SizedInt { bits, .. } => Some(*bits != 0),
        _ => None,
    }
}

pub(super) fn const_as_i64(c: &MirConst) -> Option<i64> {
    match c {
        MirConst::Int(v) => Some(*v),
        MirConst::SizedInt { bits, .. } => Some(*bits as i64),
        MirConst::Bool(b) => Some(i64::from(*b)),
        MirConst::Char(ch) => Some(*ch as i64),
        _ => None,
    }
}

fn eval_const_binop(
    op: BinOp,
    lv: MirConst,
    rv: MirConst,
    target_ty: Option<&HrType>,
) -> Option<MirConst> {
    if let (MirConst::Float(a), MirConst::Float(b)) = (&lv, &rv) {
        return match op {
            BinOp::Add => Some(MirConst::Float(a + b)),
            BinOp::Sub => Some(MirConst::Float(a - b)),
            BinOp::Mul => Some(MirConst::Float(a * b)),
            BinOp::Div => Some(MirConst::Float(a / b)),
            BinOp::Eq => Some(MirConst::Bool(a == b)),
            BinOp::Ne => Some(MirConst::Bool(a != b)),
            BinOp::Lt => Some(MirConst::Bool(a < b)),
            BinOp::Gt => Some(MirConst::Bool(a > b)),
            BinOp::Le => Some(MirConst::Bool(a <= b)),
            BinOp::Ge => Some(MirConst::Bool(a >= b)),
            _ => None,
        };
    }
    let l = const_as_i64(&lv)?;
    let r = const_as_i64(&rv)?;
    let unsigned = matches!(lv, MirConst::SizedInt { kind, .. } if !kind.is_signed())
        || matches!(target_ty, Some(t) if t.is_unsigned_int());
    let lu = l as u64;
    let ru = r as u64;
    match op {
        BinOp::Add => Some(MirConst::Int(l.wrapping_add(r))),
        BinOp::Sub => Some(MirConst::Int(l.wrapping_sub(r))),
        BinOp::Mul => Some(MirConst::Int(l.wrapping_mul(r))),
        BinOp::Div => {
            if r == 0 {
                return None;
            }
            if unsigned {
                Some(MirConst::Int((lu / ru) as i64))
            } else {
                Some(MirConst::Int(l.wrapping_div(r)))
            }
        }
        BinOp::Mod => {
            if r == 0 {
                return None;
            }
            if unsigned {
                Some(MirConst::Int((lu % ru) as i64))
            } else {
                Some(MirConst::Int(l.wrapping_rem(r)))
            }
        }
        BinOp::Pow => Some(MirConst::Int(if r < 0 {
            0
        } else {
            pow_i64_wrapping(l, r as u64)
        })),
        BinOp::BitAnd => Some(MirConst::Int(l & r)),
        BinOp::BitOr => Some(MirConst::Int(l | r)),
        BinOp::BitXor => Some(MirConst::Int(l ^ r)),
        BinOp::Shl => Some(MirConst::Int(l.wrapping_shl(r as u32))),
        BinOp::Shr => {
            if unsigned {
                Some(MirConst::Int(lu.wrapping_shr(r as u32) as i64))
            } else {
                Some(MirConst::Int(l.wrapping_shr(r as u32)))
            }
        }
        BinOp::Eq => Some(MirConst::Bool(l == r)),
        BinOp::Ne => Some(MirConst::Bool(l != r)),
        BinOp::Lt => Some(MirConst::Bool(if unsigned { lu < ru } else { l < r })),
        BinOp::Gt => Some(MirConst::Bool(if unsigned { lu > ru } else { l > r })),
        BinOp::Le => Some(MirConst::Bool(if unsigned { lu <= ru } else { l <= r })),
        BinOp::Ge => Some(MirConst::Bool(if unsigned { lu >= ru } else { l >= r })),
        _ => None,
    }
}

fn pow_i64_wrapping(mut base: i64, mut exp: u64) -> i64 {
    let mut acc = 1i64;
    while exp > 0 {
        if (exp & 1) != 0 {
            acc = acc.wrapping_mul(base);
        }
        base = base.wrapping_mul(base);
        exp >>= 1;
    }
    acc
}

fn cast_const(val: MirConst, target_ty: &HrType) -> Option<MirConst> {
    match target_ty {
        HrType::SizedInt(kind) => {
            let bits = match val {
                MirConst::Int(v) => v as u64,
                MirConst::SizedInt { bits, .. } => bits,
                MirConst::Float(f) => {
                    if kind.is_signed() {
                        (f as i64) as u64
                    } else {
                        f as u64
                    }
                }
                MirConst::Bool(b) => u64::from(b),
                MirConst::Char(c) => c as u64,
                _ => return None,
            };
            Some(MirConst::SizedInt {
                bits: kind.normalize_bits(bits),
                kind: *kind,
            })
        }
        HrType::Int => match val {
            MirConst::Int(v) => Some(MirConst::Int(v)),
            MirConst::SizedInt { bits, .. } => Some(MirConst::Int(bits as i64)),
            MirConst::Float(f) => Some(MirConst::Int(f as i64)),
            MirConst::Bool(b) => Some(MirConst::Int(i64::from(b))),
            MirConst::Char(c) => Some(MirConst::Int(c as i64)),
            _ => None,
        },
        HrType::Float => match val {
            MirConst::Float(f) => Some(MirConst::Float(f)),
            MirConst::Int(v) => Some(MirConst::Float(v as f64)),
            MirConst::SizedInt { bits, kind } => Some(MirConst::Float(if kind.is_signed() {
                (bits as i64) as f64
            } else {
                bits as f64
            })),
            _ => None,
        },
        HrType::Bool => Some(MirConst::Bool(const_truthy(&val)?)),
        _ => None,
    }
}

fn coerce_mir_const(c: MirConst, target_ty: Option<&HrType>) -> MirConst {
    match (c, target_ty) {
        (MirConst::Int(v), Some(HrType::SizedInt(kind))) => MirConst::SizedInt {
            bits: kind.normalize_bits(v as u64),
            kind: *kind,
        },
        (MirConst::Bool(b), Some(HrType::Int)) => MirConst::Int(i64::from(b)),
        (other, _) => other,
    }
}

pub(super) fn mir_const_to_expr(c: &MirConst, span: Span) -> Expr {
    match c {
        MirConst::Int(v) => Expr::IntLit { value: *v, span },
        MirConst::SizedInt { bits, .. } => Expr::IntLit {
            value: *bits as i64,
            span,
        },
        MirConst::Float(f) => Expr::FloatLit {
            value: format!("{f}"),
            span,
        },
        MirConst::Bool(b) => Expr::BoolLit { value: *b, span },
        MirConst::Char(ch) => Expr::CharLit { value: *ch, span },
        MirConst::Str(s) => Expr::StringLit {
            value: s.clone(),
            span,
        },
        MirConst::Unit => Expr::IntLit { value: 0, span },
        MirConst::FnRef(name) => Expr::Ident {
            name: name.clone(),
            span,
        },
    }
}
