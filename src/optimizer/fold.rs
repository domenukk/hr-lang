use super::*;

/// Returns `true` when `expr` is statically guaranteed to evaluate to a non-negative `i64` (`>= 0`).
pub(crate) fn is_provably_non_negative_int(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { value, .. } => *value >= 0,
        Expr::Length { .. } => true,
        Expr::BinaryOp {
            left,
            op: BinOp::BitAnd,
            right,
            ..
        } => is_provably_non_negative_int(left) || is_provably_non_negative_int(right),
        Expr::BinaryOp {
            left,
            op: BinOp::Shr,
            right,
            ..
        } => {
            is_provably_non_negative_int(left)
                && matches!(right.as_ref(), Expr::IntLit { value, .. } if (0..64).contains(value))
        }
        Expr::BinaryOp {
            left,
            op: BinOp::Mod,
            right,
            ..
        } => {
            is_provably_non_negative_int(left)
                && matches!(right.as_ref(), Expr::IntLit { value, .. } if *value > 0)
        }
        _ => false,
    }
}

/// Returns `true` when `expr` is statically guaranteed to evaluate to a `d-_-b` integer (never `d-__-b`).
fn is_provably_int_expr(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { .. } | Expr::Length { .. } => true,
        Expr::UnaryOp {
            op: UnaryOp::BitNot,
            ..
        } => true,
        Expr::UnaryOp {
            op: UnaryOp::Neg,
            operand,
            ..
        } => is_provably_int_expr(operand),
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => true,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                is_provably_int_expr(left) || is_provably_int_expr(right)
            }
            _ => false,
        },
        _ => false,
    }
}

/// Returns `true` when `expr` is statically guaranteed NOT to evaluate to a `d-__-b` float (so `NaN` is impossible).
fn is_provably_non_float_expr(expr: &Expr) -> bool {
    if is_provably_int_expr(expr) {
        return true;
    }
    match expr {
        Expr::BoolLit { .. } | Expr::CharLit { .. } | Expr::StringLit { .. } => true,
        Expr::UnaryOp {
            op: UnaryOp::Not, ..
        } => true,
        Expr::BinaryOp { op, .. } => matches!(
            op,
            BinOp::And
                | BinOp::Or
                | BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Gt
                | BinOp::Le
                | BinOp::Ge
                | BinOp::Concat
        ),
        _ => false,
    }
}

const MIN_SIZED_INT_MOD_MASK: u64 = 0xFF;

/// Returns `Some(true)` if `c1 == c2` across all integer widths, `Some(false)` if `c1` and `c2`
/// differ in their lowest 8 bits (so they cannot alias modulo `2^8`, `2^16`, `2^32`, or `2^64`),
/// or `None` if `c1 != c2` yet `c1 ≡ c2 (mod 256)` so narrow `SizedInt` wrapping could alias them.
fn width_safe_additive_const_eq(c1: i64, c2: i64) -> Option<bool> {
    let delta = (c1 as u64).wrapping_sub(c2 as u64);
    if delta == 0 {
        Some(true)
    } else if (delta & MIN_SIZED_INT_MOD_MASK) != 0 {
        Some(false)
    } else {
        None
    }
}

pub(crate) fn try_fold_binary_with_mode(
    left: &Expr,
    op: BinOp,
    right: &Expr,
    span: Span,
    mode: OverflowMode,
) -> Option<Expr> {
    let allow_wrapping = mode == OverflowMode::Wrapping;
    // 1. Check identical expressions with self-identities.
    // Never fold `Sub` or comparisons on arbitrary `Ident`/`FieldAccess`/`Index`/`Call`/`UnaryOp`
    // expressions that may evaluate to `d-__-b` (`NaN`/`Inf` or `Float -> Int` type corruption).
    if is_pure_for_mode(left, mode) && exprs_structurally_equal(left, right) {
        match op {
            BinOp::Sub if is_provably_int_expr(left) => {
                return Some(Expr::IntLit { value: 0, span })
            }
            BinOp::BitXor => return Some(Expr::IntLit { value: 0, span }),
            BinOp::BitAnd | BinOp::BitOr => return Some(left.clone()),
            BinOp::And | BinOp::Or => return Some(left.clone()),
            BinOp::Eq | BinOp::Le | BinOp::Ge if is_provably_non_float_expr(left) => {
                return Some(Expr::BoolLit { value: true, span });
            }
            BinOp::Ne | BinOp::Lt | BinOp::Gt if is_provably_non_float_expr(left) => {
                return Some(Expr::BoolLit { value: false, span });
            }
            _ => {}
        }
    }

    // Wrapping-only additive cancellation comparisons: (x + c1) ==/!= (x + c2) and (x + c) ==/!= x.
    // Skipped under Checked overflow mode, when `x` is already an un-folded overflowing IntLit,
    // or when `c1 != c2` yet `c1 ≡ c2 (mod 256)` so narrow `SizedInt` (`i8`/`u8`/`i16`/`u16`/`i32`/`u32`)
    // wrapping could make `(x + c1)` and `(x + c2)` equal.
    if allow_wrapping {
        if let (
            Expr::BinaryOp {
                left: x1,
                op: BinOp::Add,
                right: c1_expr,
                ..
            },
            Expr::BinaryOp {
                left: x2,
                op: BinOp::Add,
                right: c2_expr,
                ..
            },
        ) = (left, right)
        {
            if !matches!(x1.as_ref(), Expr::IntLit { .. })
                && is_pure_expr(x1)
                && exprs_structurally_equal(x1, x2)
            {
                if let (Expr::IntLit { value: c1, .. }, Expr::IntLit { value: c2, .. }) =
                    (c1_expr.as_ref(), c2_expr.as_ref())
                {
                    if let Some(is_eq) = width_safe_additive_const_eq(*c1, *c2) {
                        match op {
                            BinOp::Eq => {
                                return Some(Expr::BoolLit { value: is_eq, span });
                            }
                            BinOp::Ne => {
                                return Some(Expr::BoolLit {
                                    value: !is_eq,
                                    span,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if let Expr::BinaryOp {
            left: x1,
            op: BinOp::Add,
            right: c1_expr,
            ..
        } = left
        {
            if !matches!(x1.as_ref(), Expr::IntLit { .. })
                && is_pure_expr(x1)
                && exprs_structurally_equal(x1, right)
            {
                if let Expr::IntLit { value: c1, .. } = c1_expr.as_ref() {
                    if let Some(is_eq) = width_safe_additive_const_eq(*c1, 0) {
                        match op {
                            BinOp::Eq => {
                                return Some(Expr::BoolLit { value: is_eq, span });
                            }
                            BinOp::Ne => {
                                return Some(Expr::BoolLit {
                                    value: !is_eq,
                                    span,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if let Expr::BinaryOp {
            left: x2,
            op: BinOp::Add,
            right: c2_expr,
            ..
        } = right
        {
            if !matches!(x2.as_ref(), Expr::IntLit { .. })
                && is_pure_expr(x2)
                && exprs_structurally_equal(left, x2)
            {
                if let Expr::IntLit { value: c2, .. } = c2_expr.as_ref() {
                    if let Some(is_eq) = width_safe_additive_const_eq(0, *c2) {
                        match op {
                            BinOp::Eq => {
                                return Some(Expr::BoolLit { value: is_eq, span });
                            }
                            BinOp::Ne => {
                                return Some(Expr::BoolLit {
                                    value: !is_eq,
                                    span,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    match (left, op, right) {
        // Int op Int
        (Expr::IntLit { value: lv, .. }, op, Expr::IntLit { value: rv, .. }) => {
            fold_int_binary(*lv, op, *rv, span)
        }
        // Float op Float
        (Expr::FloatLit { value: lv, .. }, op, Expr::FloatLit { value: rv, .. }) => {
            fold_float_binary(lv, op, rv, span)
        }
        // String concat
        (Expr::StringLit { value: lv, .. }, op, Expr::StringLit { value: rv, .. }) => {
            fold_string_binary(lv, op, rv, span)
        }
        // Bool op Bool
        (Expr::BoolLit { value: lv, .. }, op, Expr::BoolLit { value: rv, .. }) => {
            fold_bool_binary(*lv, op, *rv, span)
        }
        // Algebraic identities: x + 0 -> x, 0 + x -> x
        (x, BinOp::Add, Expr::IntLit { value: 0, .. })
        | (Expr::IntLit { value: 0, .. }, BinOp::Add, x) => Some(x.clone()),
        // x - 0 -> x
        (x, BinOp::Sub, Expr::IntLit { value: 0, .. }) => Some(x.clone()),
        // x * 1 -> x, 1 * x -> x
        (x, BinOp::Mul, Expr::IntLit { value: 1, .. })
        | (Expr::IntLit { value: 1, .. }, BinOp::Mul, x) => Some(x.clone()),
        // x * 0 -> 0, 0 * x -> 0 (when x is pure and overflow-free under mode)
        (x, BinOp::Mul, Expr::IntLit { value: 0, .. })
        | (Expr::IntLit { value: 0, .. }, BinOp::Mul, x)
            if is_pure_for_mode(x, mode) =>
        {
            Some(Expr::IntLit { value: 0, span })
        }
        // x / 1 -> x
        (x, BinOp::Div, Expr::IntLit { value: 1, .. }) => Some(x.clone()),
        // x % 1 -> 0 (when x is pure and overflow-free under mode)
        (x, BinOp::Mod, Expr::IntLit { value: 1, .. }) if is_pure_for_mode(x, mode) => {
            Some(Expr::IntLit { value: 0, span })
        }
        // x & 0 -> 0, 0 & x -> 0 (when x is pure and overflow-free under mode)
        (x, BinOp::BitAnd, Expr::IntLit { value: 0, .. })
        | (Expr::IntLit { value: 0, .. }, BinOp::BitAnd, x)
            if is_pure_for_mode(x, mode) =>
        {
            Some(Expr::IntLit { value: 0, span })
        }
        // x & -1 -> x, -1 & x -> x
        (x, BinOp::BitAnd, Expr::IntLit { value: -1, .. })
        | (Expr::IntLit { value: -1, .. }, BinOp::BitAnd, x) => Some(x.clone()),
        // x | 0 -> x, 0 | x -> x
        (x, BinOp::BitOr, Expr::IntLit { value: 0, .. })
        | (Expr::IntLit { value: 0, .. }, BinOp::BitOr, x) => Some(x.clone()),
        // x | -1 -> -1, -1 | x -> -1 (when x is pure and overflow-free under mode)
        (x, BinOp::BitOr, Expr::IntLit { value: -1, .. })
        | (Expr::IntLit { value: -1, .. }, BinOp::BitOr, x)
            if is_pure_for_mode(x, mode) =>
        {
            Some(Expr::IntLit { value: -1, span })
        }
        // x ^ 0 -> x, 0 ^ x -> x
        (x, BinOp::BitXor, Expr::IntLit { value: 0, .. })
        | (Expr::IntLit { value: 0, .. }, BinOp::BitXor, x) => Some(x.clone()),
        // x ^ -1 -> ~x, -1 ^ x -> ~x
        (x, BinOp::BitXor, Expr::IntLit { value: -1, .. })
        | (Expr::IntLit { value: -1, .. }, BinOp::BitXor, x) => Some(Expr::UnaryOp {
            op: UnaryOp::BitNot,
            operand: Box::new(x.clone()),
            span,
        }),
        // x << 0 -> x, x >> 0 -> x
        (x, BinOp::Shl | BinOp::Shr, Expr::IntLit { value: 0, .. }) => Some(x.clone()),
        // Strength reduction: x * 2^k -> x << k (wrapping mode only; checked i64::MAX * 2 traps)
        (x, BinOp::Mul, Expr::IntLit { value: k, .. })
            if allow_wrapping
                && !matches!(x, Expr::IntLit { .. })
                && *k > 1
                && (*k as u64).is_power_of_two() =>
        {
            let shift = k.trailing_zeros() as i64;
            Some(Expr::BinaryOp {
                left: Box::new(x.clone()),
                op: BinOp::Shl,
                right: Box::new(Expr::IntLit { value: shift, span }),
                span,
            })
        }
        (Expr::IntLit { value: k, .. }, BinOp::Mul, x)
            if allow_wrapping
                && !matches!(x, Expr::IntLit { .. })
                && *k > 1
                && (*k as u64).is_power_of_two() =>
        {
            let shift = k.trailing_zeros() as i64;
            Some(Expr::BinaryOp {
                left: Box::new(x.clone()),
                op: BinOp::Shl,
                right: Box::new(Expr::IntLit { value: shift, span }),
                span,
            })
        }
        // Sound modulo strength reduction: n % 2^k -> n & (2^k - 1) ONLY when n >= 0 is guaranteed
        // (signed negative values satisfy -7 % 4 == -3 != (-7 & 3) == 1).
        (x, BinOp::Mod, Expr::IntLit { value: k, .. })
            if !matches!(x, Expr::IntLit { .. })
                && *k > 1
                && (*k as u64).is_power_of_two()
                && is_provably_non_negative_int(x) =>
        {
            let mask = *k - 1;
            let simplified = match x {
                Expr::BinaryOp {
                    left: inner,
                    op: BinOp::BitAnd,
                    right: mask_expr,
                    ..
                } => match mask_expr.as_ref() {
                    Expr::IntLit { value: prev_m, .. } if *prev_m >= 0 => Expr::BinaryOp {
                        left: inner.clone(),
                        op: BinOp::BitAnd,
                        right: Box::new(Expr::IntLit {
                            value: *prev_m & mask,
                            span,
                        }),
                        span,
                    },
                    _ => Expr::BinaryOp {
                        left: Box::new(x.clone()),
                        op: BinOp::BitAnd,
                        right: Box::new(Expr::IntLit { value: mask, span }),
                        span,
                    },
                },
                _ => Expr::BinaryOp {
                    left: Box::new(x.clone()),
                    op: BinOp::BitAnd,
                    right: Box::new(Expr::IntLit { value: mask, span }),
                    span,
                },
            };
            Some(simplified)
        }
        // Bool identities
        (x, BinOp::And, Expr::BoolLit { value: true, .. })
        | (Expr::BoolLit { value: true, .. }, BinOp::And, x) => Some(x.clone()),
        (x, BinOp::And, Expr::BoolLit { value: false, .. }) if is_pure_for_mode(x, mode) => {
            Some(Expr::BoolLit { value: false, span })
        }
        (Expr::BoolLit { value: false, .. }, BinOp::And, _) => {
            Some(Expr::BoolLit { value: false, span })
        }
        (x, BinOp::Or, Expr::BoolLit { value: false, .. })
        | (Expr::BoolLit { value: false, .. }, BinOp::Or, x) => Some(x.clone()),
        (x, BinOp::Or, Expr::BoolLit { value: true, .. }) if is_pure_for_mode(x, mode) => {
            Some(Expr::BoolLit { value: true, span })
        }
        (Expr::BoolLit { value: true, .. }, BinOp::Or, _) => {
            Some(Expr::BoolLit { value: true, span })
        }
        // Constant Reassociation (wrapping mode only; skipped on un-folded overflowing IntLit):
        // (x + c1) + c2 -> x + (c1 + c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Add,
                right: inner_c1,
                ..
            },
            BinOp::Add,
            Expr::IntLit { value: c2, .. },
        ) if allow_wrapping && !matches!(inner_x.as_ref(), Expr::IntLit { .. }) => {
            match inner_c1.as_ref() {
                Expr::IntLit { value: c1, .. } => {
                    let folded_c = c1.wrapping_add(*c2);
                    if folded_c == 0 {
                        Some((**inner_x).clone())
                    } else {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Add,
                            right: Box::new(Expr::IntLit {
                                value: folded_c,
                                span,
                            }),
                            span,
                        })
                    }
                }
                _ => None,
            }
        }
        // (x - c1) - c2 -> x - (c1 + c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Sub,
                right: inner_c1,
                ..
            },
            BinOp::Sub,
            Expr::IntLit { value: c2, .. },
        ) if allow_wrapping && !matches!(inner_x.as_ref(), Expr::IntLit { .. }) => {
            match inner_c1.as_ref() {
                Expr::IntLit { value: c1, .. } => {
                    let folded_c = c1.wrapping_add(*c2);
                    if folded_c == 0 {
                        Some((**inner_x).clone())
                    } else {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Sub,
                            right: Box::new(Expr::IntLit {
                                value: folded_c,
                                span,
                            }),
                            span,
                        })
                    }
                }
                _ => None,
            }
        }
        // (x + c1) - c2 -> x + (c1 - c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Add,
                right: inner_c1,
                ..
            },
            BinOp::Sub,
            Expr::IntLit { value: c2, .. },
        ) if allow_wrapping && !matches!(inner_x.as_ref(), Expr::IntLit { .. }) => {
            match inner_c1.as_ref() {
                Expr::IntLit { value: c1, .. } => {
                    let diff = c1.wrapping_sub(*c2);
                    if diff == 0 {
                        Some((**inner_x).clone())
                    } else if diff > 0 {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Add,
                            right: Box::new(Expr::IntLit { value: diff, span }),
                            span,
                        })
                    } else {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Sub,
                            right: Box::new(Expr::IntLit {
                                value: diff.wrapping_neg(),
                                span,
                            }),
                            span,
                        })
                    }
                }
                _ => None,
            }
        }
        // (x - c1) + c2 -> x + (c2 - c1)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Sub,
                right: inner_c1,
                ..
            },
            BinOp::Add,
            Expr::IntLit { value: c2, .. },
        ) if allow_wrapping && !matches!(inner_x.as_ref(), Expr::IntLit { .. }) => {
            match inner_c1.as_ref() {
                Expr::IntLit { value: c1, .. } => {
                    let diff = c2.wrapping_sub(*c1);
                    if diff == 0 {
                        Some((**inner_x).clone())
                    } else if diff > 0 {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Add,
                            right: Box::new(Expr::IntLit { value: diff, span }),
                            span,
                        })
                    } else {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Sub,
                            right: Box::new(Expr::IntLit {
                                value: diff.wrapping_neg(),
                                span,
                            }),
                            span,
                        })
                    }
                }
                _ => None,
            }
        }
        // (x * c1) * c2 -> x * (c1 * c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Mul,
                right: inner_c1,
                ..
            },
            BinOp::Mul,
            Expr::IntLit { value: c2, .. },
        ) if allow_wrapping && !matches!(inner_x.as_ref(), Expr::IntLit { .. }) => {
            match inner_c1.as_ref() {
                Expr::IntLit { value: c1, .. } => {
                    let folded_c = c1.wrapping_mul(*c2);
                    if folded_c == 0 && is_pure_expr(inner_x) {
                        Some(Expr::IntLit { value: 0, span })
                    } else if folded_c == 1 {
                        Some((**inner_x).clone())
                    } else if folded_c > 1 && (folded_c as u64).is_power_of_two() {
                        let shift = folded_c.trailing_zeros() as i64;
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Shl,
                            right: Box::new(Expr::IntLit { value: shift, span }),
                            span,
                        })
                    } else {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Mul,
                            right: Box::new(Expr::IntLit {
                                value: folded_c,
                                span,
                            }),
                            span,
                        })
                    }
                }
                _ => None,
            }
        }
        // (x << c1) << c2 -> x << (c1 + c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Shl,
                right: inner_c1,
                ..
            },
            BinOp::Shl,
            Expr::IntLit { value: c2, .. },
        ) => match inner_c1.as_ref() {
            Expr::IntLit { value: c1, .. } => {
                if *c1 >= 0 && *c2 >= 0 && *c1 + *c2 < 64 {
                    let sum = *c1 + *c2;
                    if sum == 0 {
                        Some((**inner_x).clone())
                    } else {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Shl,
                            right: Box::new(Expr::IntLit { value: sum, span }),
                            span,
                        })
                    }
                } else {
                    None
                }
            }
            _ => None,
        },
        // (x >> c1) >> c2 -> x >> (c1 + c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Shr,
                right: inner_c1,
                ..
            },
            BinOp::Shr,
            Expr::IntLit { value: c2, .. },
        ) => match inner_c1.as_ref() {
            Expr::IntLit { value: c1, .. } => {
                if *c1 >= 0 && *c2 >= 0 && *c1 + *c2 < 64 {
                    let sum = *c1 + *c2;
                    if sum == 0 {
                        Some((**inner_x).clone())
                    } else {
                        Some(Expr::BinaryOp {
                            left: inner_x.clone(),
                            op: BinOp::Shr,
                            right: Box::new(Expr::IntLit { value: sum, span }),
                            span,
                        })
                    }
                } else {
                    None
                }
            }
            _ => None,
        },
        // (x ^ c1) ^ c2 -> x ^ (c1 ^ c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::BitXor,
                right: inner_c1,
                ..
            },
            BinOp::BitXor,
            Expr::IntLit { value: c2, .. },
        ) => match inner_c1.as_ref() {
            Expr::IntLit { value: c1, .. } => {
                let folded_c = *c1 ^ *c2;
                if folded_c == 0 {
                    Some((**inner_x).clone())
                } else if folded_c == -1 {
                    Some(Expr::UnaryOp {
                        op: UnaryOp::BitNot,
                        operand: inner_x.clone(),
                        span,
                    })
                } else {
                    Some(Expr::BinaryOp {
                        left: inner_x.clone(),
                        op: BinOp::BitXor,
                        right: Box::new(Expr::IntLit {
                            value: folded_c,
                            span,
                        }),
                        span,
                    })
                }
            }
            _ => None,
        },
        // (x & c1) & c2 -> x & (c1 & c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::BitAnd,
                right: inner_c1,
                ..
            },
            BinOp::BitAnd,
            Expr::IntLit { value: c2, .. },
        ) => match inner_c1.as_ref() {
            Expr::IntLit { value: c1, .. } => {
                let folded_c = *c1 & *c2;
                if folded_c == 0 && is_pure_for_mode(inner_x, mode) {
                    Some(Expr::IntLit { value: 0, span })
                } else if folded_c == -1 {
                    Some((**inner_x).clone())
                } else {
                    Some(Expr::BinaryOp {
                        left: inner_x.clone(),
                        op: BinOp::BitAnd,
                        right: Box::new(Expr::IntLit {
                            value: folded_c,
                            span,
                        }),
                        span,
                    })
                }
            }
            _ => None,
        },
        // (x | c1) | c2 -> x | (c1 | c2)
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::BitOr,
                right: inner_c1,
                ..
            },
            BinOp::BitOr,
            Expr::IntLit { value: c2, .. },
        ) => match inner_c1.as_ref() {
            Expr::IntLit { value: c1, .. } => {
                let folded_c = *c1 | *c2;
                if folded_c == 0 {
                    Some((**inner_x).clone())
                } else if folded_c == -1 && is_pure_for_mode(inner_x, mode) {
                    Some(Expr::IntLit { value: -1, span })
                } else {
                    Some(Expr::BinaryOp {
                        left: inner_x.clone(),
                        op: BinOp::BitOr,
                        right: Box::new(Expr::IntLit {
                            value: folded_c,
                            span,
                        }),
                        span,
                    })
                }
            }
            _ => None,
        },
        // Absorption: (x | c) & c -> c
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::BitOr,
                right: inner_c,
                ..
            },
            BinOp::BitAnd,
            Expr::IntLit { value: c2, .. },
        ) if is_pure_for_mode(inner_x, mode) => {
            if let Expr::IntLit { value: c1, .. } = inner_c.as_ref() {
                if c1 == c2 {
                    return Some(Expr::IntLit { value: *c2, span });
                }
            }
            None
        }
        // Absorption: (x & c) | c -> c
        (
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::BitAnd,
                right: inner_c,
                ..
            },
            BinOp::BitOr,
            Expr::IntLit { value: c2, .. },
        ) if is_pure_for_mode(inner_x, mode) => {
            if let Expr::IntLit { value: c1, .. } = inner_c.as_ref() {
                if c1 == c2 {
                    return Some(Expr::IntLit { value: *c2, span });
                }
            }
            None
        }
        _ => None,
    }
}

/// Folds integer binary operations.
pub(crate) fn fold_int_binary(lv: i64, op: BinOp, rv: i64, span: Span) -> Option<Expr> {
    match op {
        BinOp::Add => lv.checked_add(rv).map(|value| Expr::IntLit { value, span }),
        BinOp::Sub => lv.checked_sub(rv).map(|value| Expr::IntLit { value, span }),
        BinOp::Mul => lv.checked_mul(rv).map(|value| Expr::IntLit { value, span }),
        BinOp::Div => {
            if rv == 0 {
                return None;
            } // Don't fold division by zero — let runtime handle it
            lv.checked_div(rv).map(|value| Expr::IntLit { value, span })
        }
        BinOp::Mod => {
            if rv == 0 {
                return None;
            }
            lv.checked_rem(rv).map(|value| Expr::IntLit { value, span })
        }
        BinOp::Pow => {
            if rv < 0 || rv > u32::MAX as i64 {
                return None;
            }
            lv.checked_pow(rv as u32)
                .map(|value| Expr::IntLit { value, span })
        }
        BinOp::Lt => Some(Expr::BoolLit {
            value: lv < rv,
            span,
        }),
        BinOp::Gt => Some(Expr::BoolLit {
            value: lv > rv,
            span,
        }),
        BinOp::Le => Some(Expr::BoolLit {
            value: lv <= rv,
            span,
        }),
        BinOp::Ge => Some(Expr::BoolLit {
            value: lv >= rv,
            span,
        }),
        BinOp::Eq => Some(Expr::BoolLit {
            value: lv == rv,
            span,
        }),
        BinOp::Ne => Some(Expr::BoolLit {
            value: lv != rv,
            span,
        }),
        BinOp::BitAnd => Some(Expr::IntLit {
            value: lv & rv,
            span,
        }),
        BinOp::BitOr => Some(Expr::IntLit {
            value: lv | rv,
            span,
        }),
        BinOp::BitXor => Some(Expr::IntLit {
            value: lv ^ rv,
            span,
        }),
        BinOp::Shl => {
            if !(0..=63).contains(&rv) {
                return None;
            }
            Some(Expr::IntLit {
                value: lv << rv,
                span,
            })
        }
        BinOp::Shr => {
            if !(0..=63).contains(&rv) {
                return None;
            }
            Some(Expr::IntLit {
                value: lv >> rv,
                span,
            })
        }
        BinOp::Concat | BinOp::And | BinOp::Or => None,
    }
}

/// Folds float binary operations.
pub(crate) fn fold_float_binary(lv: &str, op: BinOp, rv: &str, span: Span) -> Option<Expr> {
    let lf: f64 = match lv.parse() {
        Ok(parsed) => parsed,
        Err(_parse_err) => return None,
    };
    let rf: f64 = match rv.parse() {
        Ok(parsed) => parsed,
        Err(_parse_err) => return None,
    };
    let result = match op {
        BinOp::Add => lf + rf,
        BinOp::Sub => lf - rf,
        BinOp::Mul => lf * rf,
        BinOp::Div => {
            if rf == 0.0 {
                return None;
            }
            lf / rf
        }
        #[cfg(all(feature = "std", not(target_os = "none")))]
        BinOp::Pow => lf.powf(rf),
        #[cfg(any(not(feature = "std"), target_os = "none"))]
        BinOp::Pow => return None,
        BinOp::Lt => {
            return Some(Expr::BoolLit {
                value: lf < rf,
                span,
            })
        }
        BinOp::Gt => {
            return Some(Expr::BoolLit {
                value: lf > rf,
                span,
            })
        }
        BinOp::Le => {
            return Some(Expr::BoolLit {
                value: lf <= rf,
                span,
            })
        }
        BinOp::Ge => {
            return Some(Expr::BoolLit {
                value: lf >= rf,
                span,
            })
        }
        BinOp::Eq => {
            return Some(Expr::BoolLit {
                value: lf == rf,
                span,
            })
        }
        BinOp::Ne => {
            return Some(Expr::BoolLit {
                value: lf != rf,
                span,
            })
        }
        _ => return None,
    };
    if !result.is_finite() {
        return None;
    }
    Some(Expr::FloatLit {
        value: format_float_lit(result),
        span,
    })
}

/// Formats a finite `f64` as an HR-Lang float literal, guaranteeing a decimal point or exponent
/// so whole-valued floats (e.g. `3.0`) never round-trip through the formatter as integer literals.
pub(crate) fn format_float_lit(val: f64) -> String {
    let s = alloc::format!("{val}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        alloc::format!("{s}.0")
    }
}

/// Folds string binary operations (concatenation).
pub(crate) fn fold_string_binary(lv: &str, op: BinOp, rv: &str, span: Span) -> Option<Expr> {
    match op {
        BinOp::Concat => Some(Expr::StringLit {
            value: format!("{lv}{rv}"),
            span,
        }),
        BinOp::Eq => Some(Expr::BoolLit {
            value: lv == rv,
            span,
        }),
        BinOp::Ne => Some(Expr::BoolLit {
            value: lv != rv,
            span,
        }),
        _ => None,
    }
}

/// Folds boolean binary operations.
pub(crate) fn fold_bool_binary(lv: bool, op: BinOp, rv: bool, span: Span) -> Option<Expr> {
    match op {
        BinOp::And => Some(Expr::BoolLit {
            value: lv && rv,
            span,
        }),
        BinOp::Or => Some(Expr::BoolLit {
            value: lv || rv,
            span,
        }),
        BinOp::Eq => Some(Expr::BoolLit {
            value: lv == rv,
            span,
        }),
        BinOp::Ne => Some(Expr::BoolLit {
            value: lv != rv,
            span,
        }),
        _ => None,
    }
}
