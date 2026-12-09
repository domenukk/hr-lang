//! Bulk/boxed array literals, in-place boxed element overwrite, loop-scoped slice caching,
//! and O(1) geometric owned-string append lowering for the GCC backend.

use super::{
    emit_gcc_cached_int_array_get, emit_gcc_cached_int_array_set, emit_gcc_fast_int_array_get,
    emit_gcc_fast_int_array_set, emit_gcc_int_array_slice, gcc_fn_body_preserves_param_slice,
    gcc_fn_expr_inv, has_gcc_fast_slice, CachedGccIntSlice,
};
use crate::{
    ast::{types::HrType, Expr, Stmt},
    error::HrError,
    gcc::{
        ffi::{GccJitComparison, GccJitFunction, GccJitRValue},
        GccCodegen, GccVal, GccValKind,
    },
};

/// Lowers `acc ~> acc o_o r1 [o_o r2 ...]` via `hr_str_append_owned` for amortized `O(1)`
/// geometric string growth in the GCC backend.
pub(crate) fn try_compile_gcc_str_append_assign(
    cg: &mut GccCodegen,
    target: &Expr,
    value: &Expr,
    func: *mut GccJitFunction,
) -> Result<Option<GccVal>, Vec<HrError>> {
    if !cg.functions.contains_key("hr_str_append_owned") {
        return Ok(None);
    }
    let Expr::Ident { name, .. } = target else {
        return Ok(None);
    };
    let Some(terms) = crate::middle::collect_str_append_spine(name, value) else {
        return Ok(None);
    };
    let resolved = cg.resolve_var_name(name);
    let Some(&acc_local) = cg.locals.get(&resolved) else {
        return Ok(None);
    };
    let Some(local_hr) = cg.local_hr_types.get(&resolved).cloned() else {
        return Ok(None);
    };
    if crate::gcc::expr_stdlib::resolve_gcc_alias(cg, local_hr) != HrType::Str {
        return Ok(None);
    }
    let dst_flag = cg.baggage_flags.get(&resolved).copied();
    let mut last_rval = cg.lvalue_as_rvalue(acc_local);

    for rhs_expr in terms {
        let rhs_val = crate::gcc::expr::compile_expr(cg, rhs_expr, func)?;
        let rhs_is_fresh_temp = match rhs_val.kind {
            GccValKind::Int | GccValKind::Float | GccValKind::ResultPair => true,
            GccValKind::Str => {
                !matches!(
                    rhs_expr,
                    Expr::Ident { .. } | Expr::StringLit { .. } | Expr::TemplateLit { .. }
                ) && crate::gcc::runtime::infer_ownership(rhs_expr)
                    == crate::middle::OwnershipState::Owned
            }
            _ => false,
        };
        let rhs_ptr_raw = cg.coerce_to_str_ptr(rhs_val)?;
        let rhs_tmp_local = if rhs_is_fresh_temp && cg.functions.contains_key("hr_str_free") {
            let lv = cg.new_local(func, cg.const_char_ptr_ty, &cg.unique_name("cat_rhs"));
            cg.emit_assign(lv, rhs_ptr_raw);
            Some(lv)
        } else {
            None
        };
        let rhs_ptr = match rhs_tmp_local {
            Some(lv) => cg.lvalue_as_rvalue(lv),
            None => rhs_ptr_raw,
        };
        let cur_acc = cg.lvalue_as_rvalue(acc_local);
        let is_owned = if let Some(flag_lv) = dst_flag {
            unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    cg.lvalue_as_rvalue(flag_lv),
                    cg.i64_ty,
                )
            }
        } else {
            let owned = cg
                .static_ownership
                .get(&resolved)
                .is_none_or(|s| *s == crate::middle::OwnershipState::Owned);
            cg.const_i64(i64::from(owned))
        };
        let append_args = super::GccCachedStrAppendArgs {
            resolved_name: &resolved,
            rhs_expr,
            rhs_ptr,
            dst_flag,
            is_owned,
            func,
        };
        let next_ptr =
            if let Some(cached_ptr) = super::try_emit_gcc_cached_str_append(cg, &append_args)? {
                cached_ptr
            } else {
                let p = cg.emit_call("hr_str_append_owned", &[cur_acc, is_owned, rhs_ptr])?;
                cg.emit_assign(acc_local, p);
                if let Some(flag_lv) = dst_flag {
                    cg.emit_assign(flag_lv, cg.const_bool(true));
                }
                p
            };
        if let Some(lv) = rhs_tmp_local {
            cg.emit_void_call("hr_str_free", &[cg.lvalue_as_rvalue(lv)])?;
        }
        cg.static_ownership
            .insert(resolved.clone(), crate::middle::OwnershipState::Owned);
        last_rval = next_ptr;
    }

    Ok(Some(GccVal {
        rval: last_rval,
        ty: cg.const_char_ptr_ty,
        kind: GccValKind::Str,
    }))
}

/// Computes the `i64` byte size of a heap-boxed aggregate array element type in GCC.
pub(crate) fn compute_gcc_boxed_elem_size(
    cg: &mut GccCodegen,
    elem_ty: Option<&HrType>,
    func: *mut GccJitFunction,
) -> Option<*mut GccJitRValue> {
    if !cg.functions.contains_key("hr_array_new_boxed") {
        return None;
    }
    let resolved = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, elem_ty?.clone());
    let (gcc_ty, kind) = cg.hr_type_to_gcc(&resolved);
    let raw_sz = match kind {
        GccValKind::Struct(ref sname) => cg.struct_alloc_size_rval(gcc_ty, sname),
        GccValKind::ResultPair => cg.struct_alloc_size_rval(gcc_ty, "__HrResultPair"),
        GccValKind::InlineEnum(arity) => cg.const_i64(((arity as i64) + 1) * 8),
        _ => return None,
    };
    let sz_ty = unsafe { (cg.lib.gcc_jit_rvalue_get_type)(raw_sz) };
    let sz_i64 = if sz_ty == cg.i64_ty {
        raw_sz
    } else {
        unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), raw_sz, cg.i64_ty)
        }
    };
    // Clamp empty structs (`sizeof == 0`) to `1` byte so `malloc(1)` stays non-null.
    let res_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("gcc_box_sz"));
    cg.emit_assign(res_local, sz_i64);
    let is_pos = cg.new_comparison(
        GccJitComparison::Gt,
        cg.lvalue_as_rvalue(res_local),
        cg.const_i64(0),
    );
    let fix_bb = cg.new_block(func, &cg.unique_name("gcc_box_sz_one"));
    let ok_bb = cg.new_block(func, &cg.unique_name("gcc_box_sz_ok"));
    cg.emit_cond_br(is_pos, ok_bb, fix_bb);
    cg.position_at(fix_bb);
    cg.emit_assign(res_local, cg.const_i64(1));
    cg.emit_jump(ok_bb);
    cg.position_at(ok_bb);
    Some(cg.lvalue_as_rvalue(res_local))
}

/// Overwrites a boxed aggregate element `arr@idx ~> val` in-place with zero `malloc` or `free`.
pub(crate) fn emit_gcc_inplace_boxed_array_set(
    cg: &mut GccCodegen,
    cached_or_handle: Result<CachedGccIntSlice, *mut GccJitRValue>,
    idx_i64: *mut GccJitRValue,
    val: GccVal,
    elem_ty: &HrType,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    let raw_word = match cached_or_handle {
        Ok(cached) => emit_gcc_cached_int_array_get(cg, cached, idx_i64, func)?,
        Err(handle) => emit_gcc_fast_int_array_get(cg, handle, idx_i64, func)?,
    };
    let word_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("box_prev_w"));
    cg.emit_assign(word_local, raw_word);
    let word_rv = cg.lvalue_as_rvalue(word_local);
    let is_live = cg.new_comparison(GccJitComparison::Ne, word_rv, cg.const_i64(0));
    let inplace_bb = cg.new_block(func, &cg.unique_name("box_inplace"));
    let fresh_bb = cg.new_block(func, &cg.unique_name("box_fresh"));
    let done_bb = cg.new_block(func, &cg.unique_name("box_done"));
    cg.emit_cond_br(is_live, inplace_bb, fresh_bb);

    cg.position_at(inplace_bb);
    let ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(val.ty) };
    let as_size = if cg.size_t_ty == cg.i64_ty {
        word_rv
    } else {
        unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), word_rv, cg.size_t_ty)
        }
    };
    let typed_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), as_size, ptr_ty)
    };
    let resolved_elem = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, elem_ty.clone());
    if let HrType::Named(ref sname) = resolved_elem {
        let qname = cg
            .lookup_struct_name(sname)
            .unwrap_or_else(|| sname.clone());
        if cg.crashout_types.contains(&qname) {
            let mangled = format!("{qname}_{}", crate::lexer::token::METHOD_ON_CRASHOUT);
            if cg.functions.contains_key(&mangled) {
                let takes_ptr = cg
                    .function_param_types
                    .get(&mangled)
                    .and_then(|ps| ps.first())
                    .is_some_and(|(_, k)| matches!(k, GccValKind::Ptr(_)));
                let arg = if takes_ptr {
                    typed_ptr
                } else {
                    let deref_lv = unsafe {
                        (cg.lib.gcc_jit_rvalue_dereference)(typed_ptr, std::ptr::null_mut())
                    };
                    cg.lvalue_as_rvalue(deref_lv)
                };
                cg.emit_void_call(&mangled, &[arg])?;
            }
        }
    }
    let deref_slot =
        unsafe { (cg.lib.gcc_jit_rvalue_dereference)(typed_ptr, std::ptr::null_mut()) };
    cg.emit_assign(deref_slot, val.rval);
    cg.emit_jump(done_bb);

    cg.position_at(fresh_bb);
    let boxed_w = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, val);
    match cached_or_handle {
        Ok(cached) => emit_gcc_cached_int_array_set(cg, cached, idx_i64, boxed_w, func)?,
        Err(handle) => emit_gcc_fast_int_array_set(cg, handle, idx_i64, boxed_w, func)?,
    }
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(())
}

/// Hoists `{ ptr, len }` slices into `cg.cached_int_slices` across a single GCC loop.
pub(crate) fn enter_gcc_loop_cached_slices(
    cg: &mut GccCodegen,
    cond: Option<&Expr>,
    body: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<Vec<String>, Vec<HrError>> {
    if !has_gcc_fast_slice(cg) {
        return Ok(Vec::new());
    }
    let mut candidates: Vec<String> = cg
        .local_hr_types
        .iter()
        .filter_map(|(name, ty)| {
            if cg.cached_int_slices.contains_key(name) || !cg.locals.contains_key(name) {
                return None;
            }
            if !is_gcc_static_int_array(cg, Some(ty)) {
                return None;
            }
            let used = body.iter().any(|s| gcc_stmt_uses_ident(s, name))
                || cond.is_some_and(|c| crate::middle::expr_mentions_ident(c, name));
            if !used {
                return None;
            }
            let cond_ok = cond.is_none_or(|c| gcc_fn_expr_inv(c, ""));
            if cond_ok && gcc_fn_body_preserves_param_slice("", name, body) {
                Some(name.clone())
            } else {
                None
            }
        })
        .collect();
    candidates.sort();
    let mut inserted = Vec::with_capacity(candidates.len());
    for name in candidates {
        let Some(&local) = cg.locals.get(&name) else {
            continue;
        };
        let Some((lty, lkind)) = cg.local_types.get(&name).cloned() else {
            continue;
        };
        let lhr = cg.local_hr_types.get(&name).cloned();
        let raw_val = GccVal {
            rval: cg.lvalue_as_rvalue(local),
            ty: lty,
            kind: lkind,
        };
        let deref = crate::gcc::expr_stdlib::deref_gcc_refs(cg, raw_val, lhr);
        let h_raw = cg.coerce_to_i64(deref);
        let h_loc = cg.new_local(func, cg.i64_ty, &cg.unique_name("loop_arr_h"));
        cg.emit_assign(h_loc, h_raw);
        let handle = cg.lvalue_as_rvalue(h_loc);
        let (ptr, len, is_fast) = emit_gcc_int_array_slice(cg, handle, func)?;
        cg.cached_int_slices.insert(
            name.clone(),
            CachedGccIntSlice {
                handle,
                ptr,
                len,
                is_fast,
            },
        );
        inserted.push(name);
    }
    Ok(inserted)
}

pub(crate) fn exit_gcc_loop_cached_slices(cg: &mut GccCodegen, inserted: Vec<String>) {
    for name in inserted {
        cg.cached_int_slices.remove(&name);
    }
}

fn gcc_stmt_uses_ident(stmt: &Stmt, target: &str) -> bool {
    match stmt {
        Stmt::VarDecl { value: e, .. }
        | Stmt::ConstDecl { value: e, .. }
        | Stmt::ExprStmt { expr: e, .. }
        | Stmt::Print { expr: e, .. }
        | Stmt::PrintErr { expr: e, .. } => crate::middle::expr_mentions_ident(e, target),
        Stmt::Assignment {
            target: lhs, value, ..
        } => {
            crate::middle::expr_mentions_ident(lhs, target)
                || crate::middle::expr_mentions_ident(value, target)
        }
        Stmt::Return { value: Some(e), .. } | Stmt::Break { value: Some(e), .. } => {
            crate::middle::expr_mentions_ident(e, target)
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            crate::middle::expr_mentions_ident(condition, target)
                || then_body.iter().any(|s| gcc_stmt_uses_ident(s, target))
                || else_if_clauses.iter().any(|(c, b)| {
                    crate::middle::expr_mentions_ident(c, target)
                        || b.iter().any(|s| gcc_stmt_uses_ident(s, target))
                })
                || else_body
                    .as_ref()
                    .is_some_and(|b| b.iter().any(|s| gcc_stmt_uses_ident(s, target)))
        }
        Stmt::While {
            condition, body, ..
        } => {
            crate::middle::expr_mentions_ident(condition, target)
                || body.iter().any(|s| gcc_stmt_uses_ident(s, target))
        }
        Stmt::For { iterable, body, .. } => {
            crate::middle::expr_mentions_ident(iterable, target)
                || body.iter().any(|s| gcc_stmt_uses_ident(s, target))
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            body.iter().any(|s| gcc_stmt_uses_ident(s, target))
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            crate::middle::expr_mentions_ident(scrutinee, target)
                || arms
                    .iter()
                    .any(|a| a.body.iter().any(|s| gcc_stmt_uses_ident(s, target)))
        }
        _ => false,
    }
}

/// Bulk-constructs an integer/boxed array via `hr_array_from_ints` or `hr_array_from_boxed`.
pub(crate) fn emit_gcc_bulk_int_array(
    cg: &mut GccCodegen,
    words: &[*mut GccJitRValue],
    boxed_elem_size: Option<*mut GccJitRValue>,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if words.is_empty() {
        let h = if let Some(elem_sz) = boxed_elem_size {
            cg.emit_call("hr_array_new_boxed", &[elem_sz])?
        } else {
            cg.emit_call("hr_array_new_int", &[])?
        };
        return Ok(GccVal {
            rval: h,
            ty: cg.i64_ty,
            kind: GccValKind::Int,
        });
    }
    let arr_ty = unsafe {
        (cg.lib.gcc_jit_context_new_array_type)(
            cg.ctxt,
            std::ptr::null_mut(),
            cg.i64_ty,
            words.len() as std::ffi::c_ulong,
        )
    };
    let buf_local = cg.new_local(func, arr_ty, &cg.unique_name("arr_lit_buf"));
    let buf_rv = cg.lvalue_as_rvalue(buf_local);
    for (idx, &w) in words.iter().enumerate() {
        let slot = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                buf_rv,
                cg.const_i64(idx as i64),
            )
        };
        cg.emit_assign(slot, w);
    }
    let addr = cg.lvalue_address(buf_local);
    let void_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), addr, cg.ptr_ty)
    };
    let len_rv = cg.const_i64(words.len() as i64);
    let handle = if let Some(elem_sz) = boxed_elem_size {
        cg.emit_call("hr_array_from_boxed", &[void_ptr, len_rv, elem_sz])?
    } else {
        cg.emit_call("hr_array_from_ints", &[void_ptr, len_rv])?
    };
    Ok(GccVal {
        rval: handle,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Returns `true` when `ty` resolves to a statically typed non-`Str` array `[T]`.
pub(crate) fn is_gcc_static_int_array(cg: &GccCodegen, ty: Option<&HrType>) -> bool {
    let Some(t) = ty else {
        return false;
    };
    match crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t.clone()) {
        HrType::Array(inner) => {
            let re = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner);
            !matches!(re, HrType::Str | HrType::Void)
        }
        _ => false,
    }
}

/// Emits single-call `hr_array_try_pop_int(handle)` returning `__HrResultPair`.
pub(crate) fn emit_gcc_fast_try_pop_int(
    cg: &GccCodegen,
    handle_i64: *mut GccJitRValue,
) -> Result<GccVal, Vec<HrError>> {
    let res = cg.emit_call("hr_array_try_pop_int", &[handle_i64])?;
    Ok(GccVal {
        rval: res,
        ty: cg.result_struct_ty,
        kind: GccValKind::ResultPair,
    })
}

/// Returns `true` when `body` cannot resize, clear, free, promote, or thread-share `iterable`,
/// allowing `grind var <-- iterable` to hoist `(slice.ptr, slice.len)` outside the loop.
pub(crate) fn gcc_loop_preserves_int_slice(iterable: &Expr, body: &[Stmt]) -> bool {
    let iter_name = match iterable {
        Expr::Ident { name, .. } => Some(name.as_str()),
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => match value.as_ref() {
            Expr::Ident { name, .. } => Some(name.as_str()),
            _ => return false,
        },
        Expr::ArrayLit { .. } => None,
        _ => return false,
    };
    body.iter().all(|s| stmt_ok(s, iter_name))
}

fn mentions(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::Ident { name, .. } => name == target,
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } | Expr::Deref { value, .. } => {
            mentions(value, target)
        }
        _ => false,
    }
}

fn stmt_ok(stmt: &Stmt, iter_name: Option<&str>) -> bool {
    match stmt {
        Stmt::VarDecl { value, .. } | Stmt::ConstDecl { value, .. } => expr_ok(value, iter_name),
        Stmt::Assignment { target, value, .. } => {
            iter_name
                .is_none_or(|n| !matches!(target.as_ref(), Expr::Ident { name, .. } if name == n))
                && expr_ok(target, iter_name)
                && expr_ok(value, iter_name)
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            expr_ok(expr, iter_name)
        }
        Stmt::Return { value, .. } => value.as_ref().is_none_or(|e| expr_ok(e, iter_name)),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            expr_ok(condition, iter_name)
                && then_body.iter().all(|s| stmt_ok(s, iter_name))
                && else_if_clauses
                    .iter()
                    .all(|(c, b)| expr_ok(c, iter_name) && b.iter().all(|s| stmt_ok(s, iter_name)))
                && else_body
                    .as_ref()
                    .is_none_or(|b| b.iter().all(|s| stmt_ok(s, iter_name)))
        }
        Stmt::While {
            condition, body, ..
        } => expr_ok(condition, iter_name) && body.iter().all(|s| stmt_ok(s, iter_name)),
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            body.iter().all(|s| stmt_ok(s, iter_name))
        }
        Stmt::For { iterable, body, .. } => {
            expr_ok(iterable, iter_name) && body.iter().all(|s| stmt_ok(s, iter_name))
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            expr_ok(scrutinee, iter_name)
                && arms
                    .iter()
                    .all(|a| a.body.iter().all(|s| stmt_ok(s, iter_name)))
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Ghosted { .. } => true,
        Stmt::Destructure { value, .. } => expr_ok(value, iter_name),
        Stmt::ReadIn { target, .. } => iter_name.is_none_or(|n| target != n),
    }
}

fn expr_ok(expr: &Expr, iter_name: Option<&str>) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::StringLit { .. }
        | Expr::TemplateLit { .. }
        | Expr::Ident { .. }
        | Expr::PathExpr { .. }
        | Expr::SelfRef { .. }
        | Expr::None { .. }
        | Expr::Closure { .. }
        | Expr::Lambda { .. } => true,
        Expr::SideQuest { .. } => false,
        Expr::Loot { handle, .. } => expr_ok(handle, iter_name),
        Expr::UnaryOp { operand, .. }
        | Expr::Length { value: operand, .. }
        | Expr::Ok { value: operand, .. }
        | Expr::Err { value: operand, .. }
        | Expr::Some { value: operand, .. }
        | Expr::Cast { value: operand, .. }
        | Expr::Rebound { value: operand, .. }
        | Expr::Ref { value: operand, .. }
        | Expr::Deref { value: operand, .. }
        | Expr::TryPropagate { value: operand, .. }
        | Expr::FieldAccess {
            object: operand, ..
        } => expr_ok(operand, iter_name),
        Expr::RefMut { value, .. } => {
            iter_name.is_none_or(|n| !mentions(value, n)) && expr_ok(value, iter_name)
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
        } => expr_ok(left, iter_name) && expr_ok(right, iter_name),
        Expr::Yeet {
            collection, value, ..
        } => {
            iter_name.is_none_or(|n| !mentions(collection, n))
                && expr_ok(collection, iter_name)
                && expr_ok(value, iter_name)
        }
        Expr::Withdraw { collection, .. } => {
            iter_name.is_none_or(|n| !mentions(collection, n)) && expr_ok(collection, iter_name)
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            if iter_name.is_some_and(|n| {
                mentions(receiver, n)
                    && !matches!(method.as_str(), "len" | "is_empty" | "contains" | "join")
            }) {
                return false;
            }
            matches!(
                method.as_str(),
                "clear"
                    | "reverse"
                    | "len"
                    | "is_empty"
                    | "contains"
                    | "join"
                    | "get"
                    | "insert"
                    | "remove"
                    | "keys"
                    | "values"
                    | "trim"
                    | "to_upper"
                    | "to_lower"
                    | "starts_with"
                    | "ends_with"
                    | "slice"
                    | "index_of"
                    | "repeat"
                    | "pad_start"
                    | "pad_end"
                    | "split"
                    | "replace"
                    | "to_string"
            ) && expr_ok(receiver, iter_name)
                && args.iter().all(|a| expr_ok(a, iter_name))
        }
        Expr::Call { callee, args, .. } => {
            matches!(
                callee.as_ref(),
                Expr::PathExpr { segments, .. }
                    if segments.len() == 2
                        && matches!(segments[0].as_str(), "math" | "str" | "fmt" | "time")
            ) && args.iter().all(|a| expr_ok(a, iter_name))
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            elements.iter().all(|e| expr_ok(e, iter_name))
        }
        Expr::StructLit { fields, .. } => fields.iter().all(|(_, e)| expr_ok(e, iter_name)),
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .all(|(k, v)| expr_ok(k, iter_name) && expr_ok(v, iter_name)),
        Expr::StringInterpolation { parts, .. } => parts.iter().all(|p| match p {
            crate::ast::StringPart::Literal(_) => true,
            crate::ast::StringPart::Expr(e) => expr_ok(e, iter_name),
        }),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            expr_ok(condition, iter_name)
                && then_body.iter().all(|s| stmt_ok(s, iter_name))
                && else_body.iter().all(|s| stmt_ok(s, iter_name))
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            expr_ok(scrutinee, iter_name)
                && arms
                    .iter()
                    .all(|a| a.body.iter().all(|s| stmt_ok(s, iter_name)))
        }
    }
}
