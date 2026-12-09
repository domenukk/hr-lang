use super::*;

/// Attempts to constant-fold an expression into a simpler literal under `mode`.
///
/// Returns `Some(folded_expr)` if the expression can be evaluated at compile time,
/// `None` otherwise.
pub(crate) fn try_fold_expr_with_mode(expr: &Expr, mode: OverflowMode) -> Option<Expr> {
    match expr {
        Expr::BinaryOp {
            left,
            op,
            right,
            span,
        } => try_fold_binary_with_mode(left, *op, right, *span, mode),
        Expr::UnaryOp { op, operand, span } => try_fold_unary_with_mode(*op, operand, *span, mode),
        Expr::Length { value, span } => match value.as_ref() {
            Expr::StringLit { value: s, .. } => Some(Expr::IntLit {
                value: s.len() as i64,
                span: *span,
            }),
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. }
                if elements.iter().all(|e| is_pure_for_mode(e, mode)) =>
            {
                Some(Expr::IntLit {
                    value: elements.len() as i64,
                    span: *span,
                })
            }
            _ => None,
        },
        Expr::FieldAccess { object, field, .. } => match object.as_ref() {
            Expr::StructLit { fields, .. }
                if fields.iter().all(|(_, f)| is_pure_for_mode(f, mode)) =>
            {
                fields
                    .iter()
                    .find(|(fname, _)| fname == field)
                    .map(|(_, fexpr)| fexpr.clone())
            }
            Expr::TupleLit { elements, .. }
                if elements.iter().all(|e| is_pure_for_mode(e, mode)) =>
            {
                match field.parse::<usize>() {
                    Ok(idx) => elements.get(idx).cloned(),
                    Err(_non_numeric) => None,
                }
            }
            _ => None,
        },
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            let cond_val = try_eval_bool(condition)?;
            let branch = if cond_val { then_body } else { else_body };
            if branch.len() == 1 {
                if let Stmt::ExprStmt { expr, .. } = &branch[0] {
                    return Some(expr.clone());
                }
            }
            None
        }
        Expr::Index {
            object,
            index,
            span,
        } => {
            let effective_index = match index.as_ref() {
                Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                other => other,
            };
            match (object.as_ref(), effective_index) {
                (
                    Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. },
                    Expr::IntLit { value: idx, .. },
                ) if *idx >= 0 && elements.iter().all(|e| is_pure_for_mode(e, mode)) => {
                    match usize::try_from(*idx) {
                        Ok(i) => elements.get(i).cloned(),
                        Err(_overflow) => None,
                    }
                }
                (Expr::StringLit { value: s, .. }, Expr::IntLit { value: idx, .. })
                    if *idx >= 0 =>
                {
                    match usize::try_from(*idx) {
                        Ok(i) if i < s.len() => s
                            .chars()
                            .nth(i)
                            .map(|value| Expr::CharLit { value, span: *span }),
                        Ok(_) => None,
                        Err(_overflow) => None,
                    }
                }
                _ => None,
            }
        }
        Expr::StringInterpolation { parts, span } => {
            let mut folded_string = String::new();
            for part in parts {
                match part {
                    StringPart::Literal(s) => folded_string.push_str(s),
                    StringPart::Expr(Expr::StringLit { value: s, .. }) => folded_string.push_str(s),
                    StringPart::Expr(Expr::IntLit { value: v, .. }) => {
                        folded_string.push_str(&v.to_string());
                    }
                    StringPart::Expr(Expr::CharLit { value: c, .. }) => folded_string.push(*c),
                    StringPart::Expr(Expr::BoolLit { value: b, .. }) => {
                        folded_string.push_str(if *b { "love" } else { "nah" });
                    }
                    _ => return None,
                }
            }
            Some(Expr::StringLit {
                value: folded_string,
                span: *span,
            })
        }
        Expr::Cast {
            value,
            target_type,
            span,
        } => try_fold_cast(value, target_type, *span),
        _ => None,
    }
}

/// Tries to fold a unary operation where the operand is a constant.
pub(crate) fn try_fold_unary_with_mode(
    op: UnaryOp,
    operand: &Expr,
    span: Span,
    mode: OverflowMode,
) -> Option<Expr> {
    let allow_wrapping = mode == OverflowMode::Wrapping;
    match (op, operand) {
        (UnaryOp::Neg, Expr::IntLit { value, .. }) => value
            .checked_neg()
            .map(|neg| Expr::IntLit { value: neg, span }),
        (UnaryOp::Neg, Expr::FloatLit { value, .. }) => {
            let f: f64 = match value.parse() {
                Ok(parsed) => parsed,
                Err(_parse_err) => return None,
            };
            if !f.is_finite() {
                return None;
            }
            Some(Expr::FloatLit {
                value: format_float_lit(-f),
                span,
            })
        }
        (UnaryOp::Not, Expr::BoolLit { value, .. }) => Some(Expr::BoolLit {
            value: !value,
            span,
        }),
        (UnaryOp::BitNot, Expr::IntLit { value, .. }) => Some(Expr::IntLit {
            value: !value,
            span,
        }),
        // Logical and bitwise double negations (always overflow-free)
        (
            UnaryOp::Not,
            Expr::UnaryOp {
                op: UnaryOp::Not,
                operand: inner,
                ..
            },
        )
        | (
            UnaryOp::BitNot,
            Expr::UnaryOp {
                op: UnaryOp::BitNot,
                operand: inner,
                ..
            },
        ) => Some((**inner).clone()),
        // Arithmetic double negation (-(-i64::MIN) traps in checked mode)
        (
            UnaryOp::Neg,
            Expr::UnaryOp {
                op: UnaryOp::Neg,
                operand: inner,
                ..
            },
        ) if allow_wrapping && !matches!(inner.as_ref(), Expr::IntLit { .. }) => {
            Some((**inner).clone())
        }
        // -(c - x) -> x - c (only wrapping-safe)
        (
            UnaryOp::Neg,
            Expr::BinaryOp {
                left: inner_c,
                op: BinOp::Sub,
                right: inner_x,
                ..
            },
        ) if allow_wrapping
            && matches!(inner_c.as_ref(), Expr::IntLit { .. })
            && !matches!(inner_x.as_ref(), Expr::IntLit { .. }) =>
        {
            Some(Expr::BinaryOp {
                left: inner_x.clone(),
                op: BinOp::Sub,
                right: inner_c.clone(),
                span,
            })
        }
        // -(x - c) -> c - x (only wrapping-safe)
        (
            UnaryOp::Neg,
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::Sub,
                right: inner_c,
                ..
            },
        ) if allow_wrapping
            && matches!(inner_c.as_ref(), Expr::IntLit { .. })
            && !matches!(inner_x.as_ref(), Expr::IntLit { .. }) =>
        {
            Some(Expr::BinaryOp {
                left: inner_c.clone(),
                op: BinOp::Sub,
                right: inner_x.clone(),
                span,
            })
        }
        // ~(x ^ c) -> x ^ (~c)
        (
            UnaryOp::BitNot,
            Expr::BinaryOp {
                left: inner_x,
                op: BinOp::BitXor,
                right: inner_c,
                ..
            },
        ) if matches!(inner_c.as_ref(), Expr::IntLit { .. }) => {
            if let Expr::IntLit { value: c, .. } = inner_c.as_ref() {
                Some(Expr::BinaryOp {
                    left: inner_x.clone(),
                    op: BinOp::BitXor,
                    right: Box::new(Expr::IntLit { value: !c, span }),
                    span,
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Tries to constant-fold type casts.
pub(crate) fn try_fold_cast(
    value: &Expr,
    target_type: &crate::ast::types::HrType,
    span: Span,
) -> Option<Expr> {
    use crate::ast::types::HrType;
    match (value, target_type) {
        (Expr::IntLit { value: v, .. }, HrType::Int) => Some(Expr::IntLit { value: *v, span }),
        (Expr::IntLit { value: v, .. }, HrType::Float) => Some(Expr::FloatLit {
            value: format!("{}.0", v),
            span,
        }),
        (Expr::IntLit { value: v, .. }, HrType::Str) => Some(Expr::StringLit {
            value: v.to_string(),
            span,
        }),
        (Expr::FloatLit { value: v, .. }, HrType::Float) => Some(Expr::FloatLit {
            value: v.clone(),
            span,
        }),
        (Expr::FloatLit { value: v, .. }, HrType::Int) => {
            let f: f64 = match v.parse() {
                Ok(parsed) => parsed,
                Err(_parse_err) => return None,
            };
            Some(Expr::IntLit {
                value: f as i64,
                span,
            })
        }
        (Expr::BoolLit { value: v, .. }, HrType::Bool) => Some(Expr::BoolLit { value: *v, span }),
        (Expr::BoolLit { value: v, .. }, HrType::Str) => Some(Expr::StringLit {
            value: if *v {
                "love".to_string()
            } else {
                "nah".to_string()
            },
            span,
        }),
        (Expr::StringLit { value: v, .. }, HrType::Str) => Some(Expr::StringLit {
            value: v.clone(),
            span,
        }),
        _ => None,
    }
}

/// Checks if two expressions are structurally equal, ignoring source spans.
pub fn exprs_structurally_equal(a: &Expr, b: &Expr) -> bool {
    match (a, b) {
        (Expr::IntLit { value: v1, .. }, Expr::IntLit { value: v2, .. }) => v1 == v2,
        (Expr::FloatLit { value: v1, .. }, Expr::FloatLit { value: v2, .. }) => v1 == v2,
        (Expr::StringLit { value: v1, .. }, Expr::StringLit { value: v2, .. }) => v1 == v2,
        (Expr::CharLit { value: v1, .. }, Expr::CharLit { value: v2, .. }) => v1 == v2,
        (Expr::BoolLit { value: v1, .. }, Expr::BoolLit { value: v2, .. }) => v1 == v2,
        (Expr::Ident { name: n1, .. }, Expr::Ident { name: n2, .. }) => n1 == n2,
        (Expr::None { .. }, Expr::None { .. }) | (Expr::SelfRef { .. }, Expr::SelfRef { .. }) => {
            true
        }
        (
            Expr::BinaryOp {
                left: l1,
                op: o1,
                right: r1,
                ..
            },
            Expr::BinaryOp {
                left: l2,
                op: o2,
                right: r2,
                ..
            },
        ) => o1 == o2 && exprs_structurally_equal(l1, l2) && exprs_structurally_equal(r1, r2),
        (
            Expr::UnaryOp {
                op: o1,
                operand: op1,
                ..
            },
            Expr::UnaryOp {
                op: o2,
                operand: op2,
                ..
            },
        ) => o1 == o2 && exprs_structurally_equal(op1, op2),
        (
            Expr::FieldAccess {
                object: obj1,
                field: f1,
                ..
            },
            Expr::FieldAccess {
                object: obj2,
                field: f2,
                ..
            },
        ) => f1 == f2 && exprs_structurally_equal(obj1, obj2),
        (
            Expr::Index {
                object: obj1,
                index: idx1,
                ..
            },
            Expr::Index {
                object: obj2,
                index: idx2,
                ..
            },
        ) => exprs_structurally_equal(obj1, obj2) && exprs_structurally_equal(idx1, idx2),
        (Expr::ArrayLit { elements: e1, .. }, Expr::ArrayLit { elements: e2, .. })
        | (Expr::TupleLit { elements: e1, .. }, Expr::TupleLit { elements: e2, .. }) => {
            e1.len() == e2.len()
                && e1
                    .iter()
                    .zip(e2.iter())
                    .all(|(x, y)| exprs_structurally_equal(x, y))
        }
        (
            Expr::Cast {
                value: v1,
                target_type: t1,
                ..
            },
            Expr::Cast {
                value: v2,
                target_type: t2,
                ..
            },
        ) => t1 == t2 && exprs_structurally_equal(v1, v2),
        (Expr::Some { value: v1, .. }, Expr::Some { value: v2, .. })
        | (Expr::Ok { value: v1, .. }, Expr::Ok { value: v2, .. })
        | (Expr::Err { value: v1, .. }, Expr::Err { value: v2, .. })
        | (Expr::Ref { value: v1, .. }, Expr::Ref { value: v2, .. })
        | (Expr::RefMut { value: v1, .. }, Expr::RefMut { value: v2, .. })
        | (Expr::Deref { value: v1, .. }, Expr::Deref { value: v2, .. })
        | (Expr::Rebound { value: v1, .. }, Expr::Rebound { value: v2, .. })
        | (Expr::Length { value: v1, .. }, Expr::Length { value: v2, .. }) => {
            exprs_structurally_equal(v1, v2)
        }
        _ => false,
    }
}

fn is_nonzero_nonneg_one_divisor(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { value, .. } => *value != 0 && *value != -1,
        Expr::FloatLit { value, .. } => value.parse::<f64>().is_ok_and(|v| v != 0.0),
        _ => false,
    }
}

#[inline]
fn is_valid_const_shift_rhs(expr: &Expr) -> bool {
    matches!(expr, Expr::IntLit { value, .. } if (0..=63).contains(value))
}

#[inline]
pub(crate) fn is_provably_numeric_scalar_expr(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::Length { .. } => true,
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::BitNot | UnaryOp::Not => true,
            UnaryOp::Neg => is_provably_numeric_scalar_expr(operand),
        },
        Expr::BinaryOp { op, .. } => !matches!(op, BinOp::Concat),
        Expr::Cast {
            value, target_type, ..
        } => is_infallible_scalar_cast(value, target_type),
        _ => false,
    }
}

#[inline]
pub(crate) fn is_provably_bool_expr(expr: &Expr) -> bool {
    match expr {
        Expr::BoolLit { .. } => true,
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
        ),
        _ => false,
    }
}

/// Returns `true` only when `value ~~~> target_type` is guaranteed infallible at runtime
/// and produces a primitive `Copy` scalar (`Int`, `Float`, or `Bool`).
#[inline]
pub(crate) fn is_infallible_scalar_cast(
    value: &Expr,
    target_type: &crate::ast::types::HrType,
) -> bool {
    use crate::ast::types::HrType;
    match target_type {
        HrType::Int | HrType::Float => is_provably_numeric_scalar_expr(value),
        HrType::Bool => is_provably_bool_expr(value),
        _ => false,
    }
}

#[inline]
fn is_infallible_cast(value: &Expr, target_type: &crate::ast::types::HrType) -> bool {
    use crate::ast::types::HrType;
    match target_type {
        HrType::Str => {
            matches!(value, Expr::StringLit { .. }) || is_provably_numeric_scalar_expr(value)
        }
        _ => is_infallible_scalar_cast(value, target_type),
    }
}

fn is_trapping_binary_any_mode(op: BinOp, right: &Expr) -> bool {
    match op {
        BinOp::Div | BinOp::Mod => !is_nonzero_nonneg_one_divisor(right),
        BinOp::Pow => true,
        BinOp::Shl | BinOp::Shr => !is_valid_const_shift_rhs(right),
        _ => false,
    }
}

fn may_trap_checked_overflow(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. }
        | Expr::SelfRef { .. }
        | Expr::PathExpr { .. }
        | Expr::None { .. } => false,
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Pow)
                || is_trapping_binary_any_mode(*op, right)
                || may_trap_checked_overflow(left)
                || may_trap_checked_overflow(right)
        }
        Expr::UnaryOp { op, operand, .. } => {
            matches!(op, UnaryOp::Neg) || may_trap_checked_overflow(operand)
        }
        Expr::Cast {
            value, target_type, ..
        } => !is_infallible_cast(value, target_type) || may_trap_checked_overflow(value),
        Expr::FieldAccess { object, .. }
        | Expr::Some { value: object, .. }
        | Expr::Ok { value: object, .. }
        | Expr::Err { value: object, .. }
        | Expr::Ref { value: object, .. }
        | Expr::RefMut { value: object, .. }
        | Expr::Rebound { value: object, .. }
        | Expr::Length { value: object, .. } => may_trap_checked_overflow(object),
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            elements.iter().any(may_trap_checked_overflow)
        }
        Expr::StructLit { fields, .. } => fields.iter().any(|(_, f)| may_trap_checked_overflow(f)),
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .any(|(k, v)| may_trap_checked_overflow(k) || may_trap_checked_overflow(v)),
        Expr::StringInterpolation { parts, .. } => parts.iter().any(|p| match p {
            StringPart::Expr(e) => may_trap_checked_overflow(e),
            StringPart::Literal(_) => false,
        }),
        // Conservatively treat Deref, Index, calls, and range/control expressions as trapping.
        _ => true,
    }
}

/// Checks if an expression statement can be eliminated without hiding runtime errors under `mode`.
pub(crate) fn is_safe_to_eliminate_expr_for_mode(expr: &Expr, mode: OverflowMode) -> bool {
    is_safe_to_eliminate_expr(expr)
        && (mode == OverflowMode::Wrapping || !may_trap_checked_overflow(expr))
}

/// Checks if `expr` is pure and safe to discard/cancel under `mode`.
pub(crate) fn is_pure_for_mode(expr: &Expr, mode: OverflowMode) -> bool {
    is_pure_expr(expr) && (mode == OverflowMode::Wrapping || !may_trap_checked_overflow(expr))
}

/// Checks if an expression statement is safe to eliminate completely without hiding runtime errors.
pub(crate) fn is_safe_to_eliminate_expr(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::None { .. } => true,
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            !is_trapping_binary_any_mode(*op, right)
                && is_safe_to_eliminate_expr(left)
                && is_safe_to_eliminate_expr(right)
        }
        Expr::UnaryOp { operand, .. } => is_safe_to_eliminate_expr(operand),
        Expr::Cast {
            value, target_type, ..
        } => is_infallible_cast(value, target_type) && is_safe_to_eliminate_expr(value),
        Expr::Some { value, .. } | Expr::Ok { value, .. } | Expr::Err { value, .. } => {
            is_safe_to_eliminate_expr(value)
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            elements.iter().all(is_safe_to_eliminate_expr)
        }
        Expr::StructLit { .. } => false,
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .all(|(k, v)| is_safe_to_eliminate_expr(k) && is_safe_to_eliminate_expr(v)),
        _ => false,
    }
}

/// Checks if an expression has no side effects or unconditional traps and is safe to discard/replicate.
pub(crate) fn is_pure_expr(expr: &Expr) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. }
        | Expr::SelfRef { .. }
        | Expr::None { .. } => true,
        Expr::BinaryOp {
            left, op, right, ..
        } => !is_trapping_binary_any_mode(*op, right) && is_pure_expr(left) && is_pure_expr(right),
        Expr::UnaryOp { operand, .. } => is_pure_expr(operand),
        Expr::FieldAccess { object, .. } => is_pure_expr(object),
        Expr::Cast {
            value, target_type, ..
        } => is_infallible_cast(value, target_type) && is_pure_expr(value),
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            elements.iter().all(is_pure_expr)
        }
        Expr::StructLit { fields, .. } => fields.iter().all(|(_, f)| is_pure_expr(f)),
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .all(|(k, v)| is_pure_expr(k) && is_pure_expr(v)),
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Ref { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Length { value, .. } => is_pure_expr(value),
        _ => false,
    }
}

/// Attempts to evaluate a boolean value from a constant expression.
/// Used for dead branch elimination.
pub(crate) fn try_eval_bool(expr: &Expr) -> Option<bool> {
    match expr {
        Expr::BoolLit { value, .. } => Some(*value),
        Expr::IntLit { value, .. } => Some(*value != 0),
        Expr::StringLit { value, .. } => Some(!value.is_empty()),
        _ => None,
    }
}
