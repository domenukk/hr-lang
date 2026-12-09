//! Scope-exit RAII destructors and discarded statement-rvalue cleanups for the GCC backend.

use super::{compile_expr, compile_stmt};
use crate::{
    ast::{types::HrType, Expr, Stmt},
    error::HrError,
    gcc::{
        ffi::{GccJitFunction, GccJitLValue},
        GccCodegen, GccVal, GccValKind,
    },
    middle::OwnershipState,
};

fn emit_crashout_call_on_lval(
    cg: &mut GccCodegen,
    type_name: &str,
    local_lval: *mut GccJitLValue,
    val_ty: *mut crate::gcc::ffi::GccJitType,
    val_kind: GccValKind,
) -> Result<(), Vec<HrError>> {
    if !cg.crashout_types.contains(type_name) {
        return Ok(());
    }
    let crashout_fn = format!("{type_name}_{}", crate::lexer::token::METHOD_ON_CRASHOUT);
    if !cg.functions.contains_key(&crashout_fn) {
        return Ok(());
    }
    let first_arg = match cg
        .function_param_types
        .get(&crashout_fn)
        .and_then(|ps| ps.first())
        .cloned()
    {
        Some((p0_ty, GccValKind::Ptr(_))) => unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_address(local_lval),
                p0_ty,
            )
        },
        Some((p0_ty, p0_kind)) => {
            let lval_v = GccVal {
                rval: cg.lvalue_as_rvalue(local_lval),
                ty: val_ty,
                kind: val_kind,
            };
            cg.coerce_to_type(lval_v, p0_ty, &p0_kind)
        }
        None => cg.lvalue_address(local_lval),
    };
    if cg.void_return_functions.contains(&crashout_fn) {
        cg.emit_void_call(&crashout_fn, &[first_arg])?;
    } else {
        cg.emit_call(&crashout_fn, &[first_arg])?;
    }
    Ok(())
}

/// Emits cleanup/destructor calls for all variables in a scope in reverse declaration order.
pub(crate) fn emit_cleanups(
    cg: &mut GccCodegen,
    vars: &[String],
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    for var in vars.iter().rev() {
        if let Some(hr_ty) = cg.local_hr_types.get(var).cloned() {
            if !crate::middle::has_plot_armor(&hr_ty) {
                emit_single_cleanup(cg, var, &hr_ty, func)?;
            }
        }
    }
    Ok(())
}

pub(crate) fn emit_single_cleanup(
    cg: &mut GccCodegen,
    var: &str,
    hr_ty: &HrType,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    if let Some(&flag_lval) = cg.baggage_flags.get(var) {
        let drop_bb = cg.new_block(func, &cg.unique_name("drop"));
        let merge_bb = cg.new_block(func, &cg.unique_name("drop_merge"));
        cg.emit_cond_br(cg.lvalue_as_rvalue(flag_lval), drop_bb, merge_bb);
        cg.position_at(drop_bb);
        emit_destructor_call(cg, var, hr_ty, func)?;
        cg.emit_jump(merge_bb);
        cg.position_at(merge_bb);
    } else if cg
        .static_ownership
        .get(var)
        .is_none_or(|s| *s == OwnershipState::Owned)
    {
        emit_destructor_call(cg, var, hr_ty, func)?;
    }
    Ok(())
}

fn prepare_gcc_value_expr(
    cg: &mut GccCodegen,
    expr: &Expr,
    mut val: GccVal,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if let Expr::Ident { name, .. } = expr {
        let resolved = cg.resolve_var_name(name);
        let var_ty = cg
            .local_hr_types
            .get(&resolved)
            .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t.clone()));
        if matches!(var_ty, Some(HrType::Str)) && val.kind == GccValKind::Str {
            return cg.consume_gcc_str_as_owned(name, val, func);
        }
        if matches!(var_ty, Some(HrType::Array(_) | HrType::HashMap(_, _))) {
            return cg.consume_gcc_handle_as_owned(name, val, func);
        }
        cg.check_and_emit_move_ghosting(expr);
        return Ok(val);
    }
    if val.kind == GccValKind::Str
        && cg.functions.contains_key("hr_str_dup")
        && cg.functions.contains_key("hr_str_free")
        && crate::gcc::runtime::infer_ownership(expr) != OwnershipState::Owned
    {
        val.rval = cg.emit_call("hr_str_dup", &[val.rval])?;
    }
    Ok(val)
}

pub(crate) fn infer_gcc_stmts_tail_type(cg: &GccCodegen, stmts: &[Stmt]) -> Option<HrType> {
    match stmts.last()? {
        Stmt::ExprStmt { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        } => crate::gcc::expr::infer_hr_type(cg, expr),
        Stmt::Block { stmts: inner, .. } => infer_gcc_stmts_tail_type(cg, inner),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            ..
        } => infer_gcc_stmts_tail_type(cg, then_body)
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .find_map(|(_, b)| infer_gcc_stmts_tail_type(cg, b))
            })
            .or_else(|| infer_gcc_stmts_tail_type(cg, eb)),
        Stmt::Match {
            scrutinee, arms, ..
        } => crate::gcc::side_quest::infer_gcc_match_expr_type(cg, scrutinee, arms),
        _ => None,
    }
}

pub(crate) fn compile_gcc_value_block(
    cg: &mut GccCodegen,
    stmts: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    cg.push_scope();
    let val = compile_gcc_value_stmts(cg, stmts, func)?;
    if let Some(locals) = cg.scope_stack.pop() {
        if !cg.block_terminated {
            emit_cleanups(cg, &locals, func)?;
        }
        cg.pop_and_unwind_shadows();
    }
    Ok(val)
}

pub(crate) fn compile_gcc_value_stmts(
    cg: &mut GccCodegen,
    stmts: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let Some((last, prefix)) = stmts.split_last() else {
        return Ok(cg.zero_val());
    };
    for s in prefix {
        if cg.block_terminated {
            return Ok(cg.zero_val());
        }
        compile_stmt(cg, s, func)?;
    }
    if cg.block_terminated {
        return Ok(cg.zero_val());
    }
    match last {
        Stmt::ExprStmt { expr, .. } => {
            let val = compile_expr(cg, expr, func)?;
            prepare_gcc_value_expr(cg, expr, val, func)
        }
        Stmt::Block { stmts: inner, .. } => compile_gcc_value_block(cg, inner, func),
        Stmt::Match {
            scrutinee, arms, ..
        } => super::compile_match(cg, scrutinee, arms, true, func),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            span,
        } => {
            let mut folded_else = eb.clone();
            for (c, b) in else_if_clauses.iter().rev() {
                folded_else = vec![Stmt::ExprStmt {
                    expr: Expr::IfExpr {
                        condition: Box::new(c.clone()),
                        then_body: b.clone(),
                        else_body: folded_else,
                        span: *span,
                    },
                    span: *span,
                }];
            }
            crate::gcc::expr::compile_if_expr(cg, condition, then_body, &folded_else, func)
        }
        other => compile_stmt(cg, other, func),
    }
}

pub(super) fn emit_gcc_discarded_expr_cleanup(
    cg: &mut GccCodegen,
    expr: &Expr,
    val: &GccVal,
    hr_ty: Option<&HrType>,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    if !crate::middle::expr_produces_discardable_rvalue(expr)
        && !matches!(expr, Expr::TryPropagate { .. })
    {
        return Ok(());
    }
    let Some(raw_ty) = hr_ty else {
        return Ok(());
    };
    let resolved = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, raw_ty.clone());
    if let HrType::Named(ref type_name) = resolved {
        if cg.crashout_types.contains(type_name) {
            let tmp = cg.new_local(func, val.ty, &cg.unique_name("discard_drop"));
            cg.emit_assign(tmp, val.rval);
            emit_crashout_call_on_lval(cg, type_name, tmp, val.ty, val.kind.clone())?;
        }
    }
    if !matches!(expr, Expr::Loot { .. }) {
        return Ok(());
    }
    match &resolved {
        HrType::Str if cg.functions.contains_key("hr_str_free") => {
            cg.emit_void_call("hr_str_free", &[val.rval])?;
        }
        HrType::Array(_) | HrType::HashMap(_, _) if cg.functions.contains_key("hr_array_free") => {
            cg.emit_void_call("hr_array_free", &[cg.coerce_to_i64(val.clone())])?;
        }
        HrType::Named(ename) if crate::middle::is_enum_name_in(ename, &cg.enums) => {
            let tmp = cg.new_local(func, val.ty, &cg.unique_name("discard_enum"));
            cg.emit_assign(tmp, val.rval);
            cg.emit_gcc_enum_cleanup(ename, tmp, func)?;
        }
        _ => {}
    }
    Ok(())
}

fn emit_destructor_call(
    cg: &mut GccCodegen,
    var: &str,
    hr_ty: &HrType,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    let Some(&local_lval) = cg.locals.get(var) else {
        return Ok(());
    };
    let resolved_hr = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, hr_ty.clone());
    if let HrType::Named(ref type_name) = resolved_hr {
        let (lty, lkind) = match cg.local_types.get(var).cloned() {
            Some(pair) => pair,
            None => (cg.i64_ty, GccValKind::Int),
        };
        emit_crashout_call_on_lval(cg, type_name, local_lval, lty, lkind)?;
    }
    match &resolved_hr {
        HrType::Str if cg.functions.contains_key("hr_str_free") => {
            cg.emit_void_call("hr_str_free", &[cg.lvalue_as_rvalue(local_lval)])?;
        }
        HrType::Array(_) | HrType::HashMap(_, _) if cg.functions.contains_key("hr_array_free") => {
            cg.emit_void_call("hr_array_free", &[cg.lvalue_as_rvalue(local_lval)])?;
        }
        HrType::Named(enum_name) if crate::middle::is_enum_name_in(enum_name, &cg.enums) => {
            cg.emit_gcc_enum_cleanup(enum_name, local_lval, func)?;
        }
        _ => {}
    }
    Ok(())
}
