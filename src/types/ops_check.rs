//! Binary and unary operator type checking for `types`.

use alloc::{format, string::String, vec::Vec};

use super::{
    env::TypeEnv, fmt_binop, fmt_type, infer_expr_type, is_numeric, resolve_type_via_aliases,
    type_err, types_compatible, types_compatible_with_aliases,
};
use crate::{
    ast::{types::HrType, BinOp, Expr, UnaryOp},
    error::HrError,
    span::Span,
};

/// Extracts the mathematical integer value of a literal (or negated literal) expression.
/// Unnegated hex/binary literals with bit 63 set (e.g. `0xFFFF_FFFF_FFFF_FFFF`) are interpreted
/// as their unsigned 64-bit bit pattern (`0..=u64::MAX`), whereas `-_- N` is `-i128::from(N)`.
#[inline]
pub(crate) fn int_literal_value_i128(expr: &Expr) -> Option<i128> {
    match expr {
        Expr::IntLit { value, .. } => Some(i128::from(*value as u64)),
        Expr::UnaryOp {
            op: UnaryOp::Neg,
            operand,
            ..
        } => match operand.as_ref() {
            Expr::IntLit { value, .. } => Some(-i128::from(*value as u64)),
            _ => None,
        },
        _ => None,
    }
}

/// Checks whether `expr` (with inferred type `actual`) can be assigned/passed where `expected`
/// is required, applying contextual range-checked integer literal typing for `HrType::SizedInt`.
/// Returns `Ok(())` on success, `Err(true)` if an out-of-range literal diagnostic was already
/// emitted, or `Err(false)` if the caller should emit its standard type-mismatch diagnostic.
pub(crate) fn check_expr_assignable_to(
    env: &TypeEnv,
    expected: &HrType,
    expr: &Expr,
    actual: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Result<(), bool> {
    if types_compatible_with_aliases(env, expected, actual) {
        return Ok(());
    }
    let resolved_expected = resolve_type_via_aliases(env, expected);
    let resolved_actual = resolve_type_via_aliases(env, actual);
    if super::is_dynamic_coercible_to(env, &resolved_expected, &resolved_actual) {
        return Ok(());
    }
    if let HrType::SizedInt(kind) = resolved_expected {
        if let Some(lit_val) = int_literal_value_i128(expr) {
            if kind.fits_i128(lit_val) {
                return Ok(());
            }
            errors.push(type_err(
                format!(
                    "Integer literal {lit_val} is out of range for '{}' ({}..={}). 🔢",
                    kind.as_str(),
                    kind.min_i128(),
                    kind.max_i128()
                ),
                Some(*span),
            ));
            return Err(true);
        }
    }
    Err(false)
}

fn coerce_literal_to_sized_int(
    expr: &Expr,
    ty: HrType,
    peer: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> HrType {
    if ty == HrType::Int {
        if let HrType::SizedInt(kind) = peer {
            if let Some(lit_val) = int_literal_value_i128(expr) {
                if !kind.fits_i128(lit_val) {
                    errors.push(type_err(
                        format!(
                            "Integer literal {lit_val} is out of range for '{}' ({}..={}). 🔢",
                            kind.as_str(),
                            kind.min_i128(),
                            kind.max_i128()
                        ),
                        Some(*span),
                    ));
                }
                return HrType::SizedInt(*kind);
            }
        }
    }
    ty
}

fn is_integer_or_char(ty: &HrType) -> bool {
    matches!(ty, HrType::Int | HrType::SizedInt(_) | HrType::Char)
}

pub(crate) fn is_active_type_param_type(env: &TypeEnv, ty: &HrType) -> Option<String> {
    match ty {
        HrType::Named(name) if env.is_active_type_param(name) => Some(name.clone()),
        _ => None,
    }
}

/// Infers the type of a binary operation.
pub(crate) fn infer_binary_op(
    env: &mut TypeEnv,
    left: &Expr,
    op: BinOp,
    right: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let lty = infer_expr_type(env, left, errors);
    let rty = infer_expr_type(env, right, errors);

    match (lty, rty) {
        (Some(lt_raw), Some(rt_raw)) => {
            let lt_res = resolve_type_via_aliases(env, &lt_raw);
            let rt_res = resolve_type_via_aliases(env, &rt_raw);
            let (lt, rt) = if matches!(op, BinOp::Shl | BinOp::Shr) {
                (lt_res, rt_res)
            } else {
                let lt_c = coerce_literal_to_sized_int(left, lt_res, &rt_res, span, errors);
                let rt_c = coerce_literal_to_sized_int(right, rt_res, &lt_c, span, errors);
                (lt_c, rt_c)
            };
            check_binop_types(env, &lt, op, &rt, span, errors)
        }
        _ => None,
    }
}

/// Validates binary operator types and returns the result type.
pub(crate) fn check_binop_types(
    env: &TypeEnv,
    lt: &HrType,
    op: BinOp,
    rt: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
            check_arithmetic(env, lt, op, rt, span, errors)
        }
        BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
            check_comparison(env, lt, rt, span, errors)
        }
        BinOp::Eq | BinOp::Ne => {
            if !types_compatible(lt, rt) {
                errors.push(type_err(
                    format!(
                        "Can't compare {} with {}. Apples and oranges! 🍎🍊",
                        fmt_type(lt),
                        fmt_type(rt)
                    ),
                    Some(*span),
                ));
            }
            Some(HrType::Bool)
        }
        BinOp::And | BinOp::Or => check_logical(lt, rt, span, errors),
        BinOp::Concat => check_concat(lt, rt, span, errors),
        BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
            check_bitwise(env, lt, op, rt, span, errors)
        }
    }
}

/// Checks arithmetic operator types. Both sides must be numeric and same type.
pub(crate) fn check_arithmetic(
    env: &TypeEnv,
    lt: &HrType,
    op: BinOp,
    rt: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if let Some(tp) = is_active_type_param_type(env, lt) {
        if rt == lt || is_numeric(rt) {
            return Some(HrType::Named(tp));
        }
    }
    if let Some(tp) = is_active_type_param_type(env, rt) {
        if is_numeric(lt) {
            return Some(HrType::Named(tp));
        }
    }
    if !is_numeric(lt) || !is_numeric(rt) {
        errors.push(type_err(
            format!(
                "Can't do {} on {} and {}. Math is for numbers, bestie! 🧮",
                fmt_binop(op),
                fmt_type(lt),
                fmt_type(rt)
            ),
            Some(*span),
        ));
        return None;
    }
    if !types_compatible(lt, rt) {
        errors.push(type_err(
            format!(
                "Can't mix {} and {} in arithmetic. Pick one! 🎲",
                fmt_type(lt),
                fmt_type(rt)
            ),
            Some(*span),
        ));
        return None;
    }
    Some(lt.clone())
}

/// Checks comparison operators. Both must be numeric and same type.
pub(crate) fn check_comparison(
    env: &TypeEnv,
    lt: &HrType,
    rt: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if (is_active_type_param_type(env, lt).is_some() && (lt == rt || is_numeric(rt)))
        || (is_active_type_param_type(env, rt).is_some() && is_numeric(lt))
    {
        return Some(HrType::Bool);
    }
    if !is_numeric(lt) || !is_numeric(rt) {
        errors.push(type_err(
            format!(
                "Can't compare {} and {}. Only numbers do that! 📊",
                fmt_type(lt),
                fmt_type(rt)
            ),
            Some(*span),
        ));
        return Some(HrType::Bool);
    }
    if !types_compatible(lt, rt) {
        errors.push(type_err(
            format!(
                "Can't compare {} with {}. Type mismatch! 🔀",
                fmt_type(lt),
                fmt_type(rt)
            ),
            Some(*span),
        ));
    }
    Some(HrType::Bool)
}

/// Checks logical operators. Both sides must be vibes (bool).
pub(crate) fn check_logical(
    lt: &HrType,
    rt: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if *lt != HrType::Bool || *rt != HrType::Bool {
        errors.push(type_err(
            format!(
                "Logical ops need vibes on both sides, got {} and {}. Bad vibes! 😬",
                fmt_type(lt),
                fmt_type(rt)
            ),
            Some(*span),
        ));
    }
    Some(HrType::Bool)
}

/// Checks string concatenation.
pub(crate) fn check_concat(
    lt: &HrType,
    rt: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if *lt != HrType::Str || *rt != HrType::Str {
        errors.push(type_err(
            format!(
                "Concat needs $_$ on both sides, got {} and {}. String me along! 🧵",
                fmt_type(lt),
                fmt_type(rt)
            ),
            Some(*span),
        ));
    }
    Some(HrType::Str)
}

/// Checks bitwise operators. Both must be integers (or an in-scope generic type parameter).
pub(crate) fn check_bitwise(
    env: &TypeEnv,
    lt: &HrType,
    op: BinOp,
    rt: &HrType,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if let Some(tp) = is_active_type_param_type(env, lt) {
        if rt == lt || is_integer_or_char(rt) {
            return Some(HrType::Named(tp));
        }
    }
    if let Some(tp) = is_active_type_param_type(env, rt) {
        if is_integer_or_char(lt) {
            return Some(HrType::Named(tp));
        }
    }
    if !is_integer_or_char(lt) || !is_integer_or_char(rt) {
        errors.push(type_err(
            format!(
                "Bitwise ops need integer types (d-_-b / i8..i32 / u8..u64 / usize) on both sides, got {} and {}. Bits only! 🔢",
                fmt_type(lt),
                fmt_type(rt)
            ),
            Some(*span),
        ));
        return Some(HrType::Int);
    }
    if !matches!(op, BinOp::Shl | BinOp::Shr) && !types_compatible(lt, rt) {
        errors.push(type_err(
            format!(
                "Can't mix {} and {} in bitwise {}. Cast explicitly with `~~~>`! 🔢",
                fmt_type(lt),
                fmt_type(rt),
                fmt_binop(op)
            ),
            Some(*span),
        ));
    }
    if matches!(lt, HrType::SizedInt(_)) {
        Some(lt.clone())
    } else {
        Some(HrType::Int)
    }
}

/// Infers unary operator result type.
pub(crate) fn infer_unary_op(
    env: &mut TypeEnv,
    op: UnaryOp,
    operand: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let raw_operand_ty = infer_expr_type(env, operand, errors)?;
    let operand_ty = resolve_type_via_aliases(env, &raw_operand_ty);
    match op {
        UnaryOp::Not => {
            if operand_ty != HrType::Bool {
                errors.push(type_err(
                    format!(
                        "!> needs vibes, got {}. Wrong vibe! 🙅",
                        fmt_type(&operand_ty)
                    ),
                    Some(*span),
                ));
            }
            Some(HrType::Bool)
        }
        UnaryOp::Neg => {
            if matches!(operand_ty, HrType::SizedInt(k) if !k.is_signed()) {
                errors.push(type_err(
                    format!(
                        "Can't apply unary `-_-` to unsigned integer type '{}'. ➖",
                        fmt_type(&operand_ty)
                    ),
                    Some(*span),
                ));
            } else if !is_numeric(&operand_ty) {
                errors.push(type_err(
                    format!(
                        "Can't negate {}. Only numbers go negative! ➖",
                        fmt_type(&operand_ty)
                    ),
                    Some(*span),
                ));
            }
            Some(operand_ty)
        }
        UnaryOp::BitNot => {
            if !operand_ty.is_integer() {
                errors.push(type_err(
                    format!(
                        "Bitwise NOT needs an integer type (d-_-b / i8..i32 / u8..u64 / usize), got {}. 🔢",
                        fmt_type(&operand_ty)
                    ),
                    Some(*span),
                ));
                return Some(HrType::Int);
            }
            Some(operand_ty)
        }
    }
}
