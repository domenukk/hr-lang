use super::*;

// ── Expression optimization (constant propagation + folding) ────

pub(crate) fn fold_expr_bounded(expr: &mut Expr, mode: OverflowMode) {
    let mut passes = 0;
    while let Some(folded) = try_fold_expr_with_mode(expr, mode) {
        *expr = folded;
        passes += 1;
        if passes >= 8 {
            break;
        }
    }
}

pub(crate) fn optimize_expr_with_ctx(
    expr: &mut Expr,
    consts: &mut FxHashMap<String, Expr>,
    ctx: OptCtx<'_>,
) {
    optimize_sub_exprs_with_ctx(expr, consts, ctx);
    fold_expr_bounded(expr, ctx.mode);
}

fn optimize_sub_exprs_with_ctx(
    expr: &mut Expr,
    consts: &mut FxHashMap<String, Expr>,
    ctx: OptCtx<'_>,
) {
    match expr {
        Expr::Ident { name, .. } => {
            if let Some(c) = consts.get(name) {
                *expr = c.clone();
            }
        }
        Expr::BinaryOp { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
            ..
        }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            ..
        }
        | Expr::Yeet {
            collection: left,
            value: right,
            ..
        } => {
            optimize_expr_with_ctx(left, consts, ctx);
            optimize_expr_with_ctx(right, consts, ctx);
        }
        Expr::UnaryOp { operand, .. } => {
            optimize_expr_with_ctx(operand, consts, ctx);
        }
        Expr::Call { callee, args, .. } => {
            optimize_expr_with_ctx(callee, consts, ctx);
            for arg in args {
                optimize_expr_with_ctx(arg, consts, ctx);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            optimize_expr_with_ctx(receiver, consts, ctx);
            for arg in args {
                optimize_expr_with_ctx(arg, consts, ctx);
            }
        }
        Expr::FieldAccess { object, .. }
        | Expr::Withdraw {
            collection: object, ..
        } => optimize_expr_with_ctx(object, consts, ctx),
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for elem in elements {
                optimize_expr_with_ctx(elem, consts, ctx);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                optimize_expr_with_ctx(k, consts, ctx);
                optimize_expr_with_ctx(v, consts, ctx);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, fexpr) in fields {
                optimize_expr_with_ctx(fexpr, consts, ctx);
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    optimize_expr_with_ctx(e, consts, ctx);
                }
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            optimize_expr_with_ctx(condition, consts, ctx);
            optimize_value_stmts_with_ctx(then_body, consts, ctx);
            optimize_value_stmts_with_ctx(else_body, consts, ctx);
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            optimize_expr_with_ctx(scrutinee, consts, ctx);
            for arm in arms {
                let mut bound = Vec::new();
                collect_pattern_bindings(&arm.pattern, ctx.enum_variants, &mut bound);
                let mut arm_undo = Vec::new();
                for b in &bound {
                    remove_const_with_undo(consts, &mut arm_undo, b);
                }
                let mut owned_decl;
                let arm_declared: &FxHashSet<String> =
                    if !ctx.has_hoistable_loop || bound.is_empty() {
                        ctx.enclosing_declared
                    } else {
                        owned_decl = ctx.enclosing_declared.clone();
                        for b in bound {
                            owned_decl.insert(b);
                        }
                        &owned_decl
                    };
                optimize_value_stmts_with_ctx(
                    &mut arm.body,
                    consts,
                    ctx.with_declared(arm_declared),
                );
                rollback_consts(consts, arm_undo);
            }
        }
        Expr::Closure { params, body, .. } => {
            let mut param_undo = Vec::new();
            for p in params.iter() {
                remove_const_with_undo(consts, &mut param_undo, &p.name);
            }
            let mut owned_decl;
            let inner_declared: &FxHashSet<String> = if !ctx.has_hoistable_loop || params.is_empty()
            {
                ctx.enclosing_declared
            } else {
                owned_decl = ctx.enclosing_declared.clone();
                for p in params.iter() {
                    owned_decl.insert(p.name.clone());
                }
                &owned_decl
            };
            optimize_expr_with_ctx(body, consts, ctx.with_declared(inner_declared));
            rollback_consts(consts, param_undo);
        }
        Expr::Lambda { params, body, .. } => {
            let mut param_undo = Vec::new();
            for p in params.iter() {
                remove_const_with_undo(consts, &mut param_undo, &p.name);
            }
            let mut owned_decl;
            let inner_declared: &FxHashSet<String> = if !ctx.has_hoistable_loop || params.is_empty()
            {
                ctx.enclosing_declared
            } else {
                owned_decl = ctx.enclosing_declared.clone();
                for p in params.iter() {
                    owned_decl.insert(p.name.clone());
                }
                &owned_decl
            };
            optimize_value_stmts_with_ctx(body, consts, ctx.with_declared(inner_declared));
            rollback_consts(consts, param_undo);
        }
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            optimize_expr_mode(value, ctx.mode);
        }
        Expr::Deref { value, .. }
        | Expr::Cast { value, .. }
        | Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Length { value, .. }
        | Expr::TryPropagate { value, .. }
        | Expr::Loot { handle: value, .. } => {
            optimize_expr_with_ctx(value, consts, ctx);
        }
        Expr::SideQuest { body, .. } => {
            optimize_value_stmts_with_ctx(body, consts, ctx);
        }
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::None { .. }
        | Expr::SelfRef { .. }
        | Expr::PathExpr { .. }
        | Expr::TemplateLit { .. } => {}
    }
}

pub(crate) fn optimize_expr(expr: &mut Expr) {
    optimize_expr_mode(expr, OverflowMode::Wrapping);
}

pub(crate) fn optimize_expr_mode(expr: &mut Expr, mode: OverflowMode) {
    optimize_sub_exprs_mode(expr, mode);
    fold_expr_bounded(expr, mode);
}

/// Recursively optimize sub-expressions before attempting to fold.
fn optimize_sub_exprs_mode(expr: &mut Expr, mode: OverflowMode) {
    match expr {
        Expr::BinaryOp { left, right, .. } => {
            optimize_expr_mode(left, mode);
            optimize_expr_mode(right, mode);
        }
        Expr::UnaryOp { operand, .. } => optimize_expr_mode(operand, mode),
        Expr::Call { callee, args, .. } => {
            optimize_expr_mode(callee, mode);
            for arg in args {
                optimize_expr_mode(arg, mode);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            optimize_expr_mode(receiver, mode);
            for arg in args {
                optimize_expr_mode(arg, mode);
            }
        }
        Expr::FieldAccess { object, .. } => optimize_expr_mode(object, mode),
        Expr::Index { object, index, .. } => {
            optimize_expr_mode(object, mode);
            optimize_expr_mode(index, mode);
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for elem in elements {
                optimize_expr_mode(elem, mode);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                optimize_expr_mode(k, mode);
                optimize_expr_mode(v, mode);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, fexpr) in fields {
                optimize_expr_mode(fexpr, mode);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            optimize_expr_mode(condition, mode);
            optimize_value_stmts_mode(then_body, mode);
            optimize_value_stmts_mode(else_body, mode);
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            optimize_expr_mode(scrutinee, mode);
            optimize_match_arms_mode(arms, mode);
        }
        Expr::Closure { body, .. } => optimize_expr_mode(body, mode),
        Expr::Lambda { body, .. } => optimize_value_stmts_mode(body, mode),
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Ref { value, .. }
        | Expr::RefMut { value, .. }
        | Expr::Deref { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Length { value, .. }
        | Expr::TryPropagate { value, .. } => optimize_expr_mode(value, mode),
        Expr::Cast { value, .. } => optimize_expr_mode(value, mode),
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            optimize_expr_mode(start, mode);
            optimize_expr_mode(end, mode);
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let StringPart::Expr(e) = part {
                    optimize_expr_mode(e, mode);
                }
            }
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            optimize_expr_mode(collection, mode);
            optimize_expr_mode(value, mode);
        }
        Expr::Withdraw { collection, .. } => optimize_expr_mode(collection, mode),
        Expr::SideQuest { body, .. } => optimize_value_stmts_mode(body, mode),
        Expr::Loot { handle, .. } => optimize_expr_mode(handle, mode),
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::Ident { .. }
        | Expr::None { .. }
        | Expr::SelfRef { .. }
        | Expr::PathExpr { .. }
        | Expr::TemplateLit { .. } => {}
    }
}

fn optimize_match_arms_mode(arms: &mut [MatchArm], mode: OverflowMode) {
    for arm in arms {
        optimize_value_stmts_mode(&mut arm.body, mode);
    }
}
