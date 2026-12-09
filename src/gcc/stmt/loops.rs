//! Loop lowering (`doomscroll`, `yolo`, `grind`, `dip`, `ignore_previous_instructions`)
//! for the GCC (`libgccjit`) frontend.

use super::{compile_block, emit_cleanups, stmt_err};
use crate::{
    ast::{types::HrType, Expr, Stmt},
    error::HrError,
    gcc::{
        expr::{compile_expr, infer_hr_type},
        ffi::{GccJitBinaryOp, GccJitComparison, GccJitFunction},
        GccCodegen, GccLoopContext, GccVal, GccValKind,
    },
};

pub(super) fn compile_while(
    cg: &mut GccCodegen,
    condition: &Expr,
    body: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let cond_bb = cg.new_block(func, &cg.unique_name("while_cond"));
    let body_bb = cg.new_block(func, &cg.unique_name("while_body"));
    let exit_bb = cg.new_block(func, &cg.unique_name("while_exit"));

    let pre_loop_ownership = cg.static_ownership.clone();
    let loop_cached =
        crate::gcc::fast_array::enter_gcc_loop_cached_slices(cg, Some(condition), body, func)?;
    let loop_mut =
        crate::gcc::fast_array::enter_gcc_loop_mut_caches(cg, Some(condition), None, body, func)?;
    cg.emit_jump(cond_bb);

    cg.position_at(cond_bb);
    let cond_val = compile_expr(cg, condition, func)?;
    let cond_bool = cg.coerce_to_bool(cond_val);
    cg.emit_cond_br(cond_bool, body_bb, exit_bb);

    cg.loop_stack.push(GccLoopContext {
        continue_bb: cond_bb,
        break_bb: exit_bb,
        scope_depth: cg.scope_stack.len(),
    });

    cg.position_at(body_bb);
    compile_block(cg, body, func)?;
    if !cg.block_terminated {
        cg.emit_jump(cond_bb);
    }

    crate::gcc::fast_array::exit_gcc_loop_cached_slices(cg, loop_cached);
    cg.loop_stack.pop();
    cg.restore_zero_iter_ownership(&pre_loop_ownership);
    cg.position_at(exit_bb);
    crate::gcc::fast_array::exit_and_flush_gcc_loop_mut_caches(cg, loop_mut, func);
    Ok(cg.zero_val())
}

pub(super) fn compile_loop(
    cg: &mut GccCodegen,
    body: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let body_bb = cg.new_block(func, &cg.unique_name("loop_body"));
    let exit_bb = cg.new_block(func, &cg.unique_name("loop_exit"));

    let loop_cached = crate::gcc::fast_array::enter_gcc_loop_cached_slices(cg, None, body, func)?;
    let loop_mut = crate::gcc::fast_array::enter_gcc_loop_mut_caches(cg, None, None, body, func)?;
    cg.emit_jump(body_bb);

    cg.loop_stack.push(GccLoopContext {
        continue_bb: body_bb,
        break_bb: exit_bb,
        scope_depth: cg.scope_stack.len(),
    });

    cg.position_at(body_bb);
    compile_block(cg, body, func)?;
    if !cg.block_terminated {
        cg.emit_jump(body_bb);
    }

    crate::gcc::fast_array::exit_gcc_loop_cached_slices(cg, loop_cached);
    cg.loop_stack.pop();
    cg.position_at(exit_bb);
    crate::gcc::fast_array::exit_and_flush_gcc_loop_mut_caches(cg, loop_mut, func);
    Ok(cg.zero_val())
}

pub(super) fn compile_for(
    cg: &mut GccCodegen,
    variable: &str,
    iterable: &Expr,
    body: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    match iterable {
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            let is_inclusive = matches!(iterable, Expr::RangeInclusive { .. });
            let start_val = compile_expr(cg, start, func)?;
            let end_val = compile_expr(cg, end, func)?;
            let start_i64 = cg.coerce_to_i64(start_val);
            let end_i64 = cg.coerce_to_i64(end_val);

            let pre_loop_ownership = cg.static_ownership.clone();
            cg.push_scope();
            let loop_var = cg.new_local(func, cg.i64_ty, variable);
            cg.emit_assign(loop_var, start_i64);
            cg.record_scoped_binding(
                variable.to_string(),
                loop_var,
                (cg.i64_ty, GccValKind::Int),
                Some(HrType::Int),
                crate::middle::OwnershipState::Owned,
                false,
            );

            let end_slot = cg.new_local(func, cg.i64_ty, &cg.unique_name("for_end"));
            cg.emit_assign(end_slot, end_i64);

            let cond_bb = cg.new_block(func, &cg.unique_name("for_cond"));
            let body_bb = cg.new_block(func, &cg.unique_name("for_body"));
            let inc_bb = cg.new_block(func, &cg.unique_name("for_inc"));
            let exit_bb = cg.new_block(func, &cg.unique_name("for_exit"));

            let loop_cached =
                crate::gcc::fast_array::enter_gcc_loop_cached_slices(cg, None, body, func)?;
            let loop_mut = crate::gcc::fast_array::enter_gcc_loop_mut_caches(
                cg,
                None,
                Some(variable),
                body,
                func,
            )?;
            cg.emit_jump(cond_bb);

            cg.position_at(cond_bb);
            let cur = cg.lvalue_as_rvalue(loop_var);
            let cmp_op = if is_inclusive {
                GccJitComparison::Le
            } else {
                GccJitComparison::Lt
            };
            let cmp = cg.new_comparison(cmp_op, cur, cg.lvalue_as_rvalue(end_slot));
            cg.emit_cond_br(cmp, body_bb, exit_bb);

            cg.loop_stack.push(GccLoopContext {
                continue_bb: inc_bb,
                break_bb: exit_bb,
                scope_depth: cg.scope_stack.len(),
            });

            cg.position_at(body_bb);
            compile_block(cg, body, func)?;
            if !cg.block_terminated {
                cg.emit_jump(inc_bb);
            }

            cg.position_at(inc_bb);
            let cur2 = cg.lvalue_as_rvalue(loop_var);
            if is_inclusive {
                let step_bb = cg.new_block(func, &cg.unique_name("for_inc_step"));
                let done =
                    cg.new_comparison(GccJitComparison::Ge, cur2, cg.lvalue_as_rvalue(end_slot));
                cg.emit_cond_br(done, exit_bb, step_bb);
                cg.position_at(step_bb);
                let cur3 = cg.lvalue_as_rvalue(loop_var);
                let next = cg.new_binary_op(GccJitBinaryOp::Plus, cg.i64_ty, cur3, cg.const_i64(1));
                cg.emit_assign(loop_var, next);
                cg.emit_jump(body_bb);
            } else {
                let next = cg.new_binary_op(GccJitBinaryOp::Plus, cg.i64_ty, cur2, cg.const_i64(1));
                cg.emit_assign(loop_var, next);
                cg.emit_jump(cond_bb);
            }

            crate::gcc::fast_array::exit_gcc_loop_cached_slices(cg, loop_cached);
            cg.loop_stack.pop();
            cg.scope_stack.pop();
            cg.pop_and_unwind_shadows();
            cg.restore_zero_iter_ownership(&pre_loop_ownership);
            cg.position_at(exit_bb);
            crate::gcc::fast_array::exit_and_flush_gcc_loop_mut_caches(cg, loop_mut, func);
            Ok(cg.zero_val())
        }
        _ => compile_for_iterable(cg, variable, iterable, body, func),
    }
}

fn compile_for_iterable(
    cg: &mut GccCodegen,
    variable: &str,
    iterable: &Expr,
    body: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let raw_iter_ty = infer_hr_type(cg, iterable);
    let iter_hr_ty = raw_iter_ty
        .as_ref()
        .map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t.clone()));
    let is_str_elem = matches!(
        iter_hr_ty,
        Some(HrType::Array(ref elem))
            if crate::gcc::expr_stdlib::resolve_gcc_alias(cg, (**elem).clone()) == HrType::Str
    ) || matches!(iter_hr_ty, Some(HrType::Str));

    let raw_iter = compile_expr(cg, iterable, func)?;
    let deref_iter = crate::gcc::expr_calls::deref_gcc_refs(cg, raw_iter, raw_iter_ty);
    let mut owns_temp_iter_handle = false;
    let handle_i64 = if deref_iter.kind == GccValKind::Str {
        owns_temp_iter_handle = true;
        cg.emit_call("hr_str_chars", &[deref_iter.rval])?
    } else if matches!(iter_hr_ty, Some(HrType::HashMap(..))) {
        owns_temp_iter_handle = true;
        let hm_h = cg.coerce_to_i64(deref_iter);
        cg.emit_call("hr_hashmap_entries", &[hm_h])?
    } else {
        cg.coerce_to_i64(deref_iter)
    };

    let is_hashmap_entries = matches!(iter_hr_ty, Some(HrType::HashMap(..)));
    let static_int_arr = !is_str_elem
        && !is_hashmap_entries
        && crate::gcc::fast_array::is_gcc_static_int_array(cg, iter_hr_ty.as_ref());
    let hoist_slice = static_int_arr
        && crate::gcc::fast_array::has_gcc_fast_slice(cg)
        && crate::gcc::fast_array::gcc_loop_preserves_int_slice(iterable, body);

    let (hoisted_slice, arr_len) = if hoist_slice {
        let (sptr, slen, is_fast) =
            crate::gcc::fast_array::emit_gcc_int_array_slice(cg, handle_i64, func)?;
        let len_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("for_arr_len"));
        cg.emit_assign(len_local, slen);
        let slow_len_bb = cg.new_block(func, &cg.unique_name("for_slow_len"));
        let len_done_bb = cg.new_block(func, &cg.unique_name("for_len_done"));
        cg.emit_cond_br(is_fast, len_done_bb, slow_len_bb);
        cg.position_at(slow_len_bb);
        let slow_l = cg.emit_call("hr_array_len", &[handle_i64])?;
        cg.emit_assign(len_local, slow_l);
        cg.emit_jump(len_done_bb);
        cg.position_at(len_done_bb);
        (Some((sptr, is_fast)), cg.lvalue_as_rvalue(len_local))
    } else if static_int_arr {
        (
            None,
            crate::gcc::fast_array::emit_gcc_fast_int_array_len(cg, handle_i64, func)?,
        )
    } else {
        (None, cg.emit_call("hr_array_len", &[handle_i64])?)
    };
    let idx_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("for_iter_idx"));
    cg.emit_assign(idx_local, cg.const_i64(0));

    let var_hr_ty = match iter_hr_ty {
        Some(HrType::Str) => HrType::Str,
        Some(HrType::Array(elem)) => crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *elem),
        Some(HrType::HashMap(k, v)) => HrType::Tuple(vec![
            crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *k),
            crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *v),
        ]),
        _ => HrType::Int,
    };
    let (var_ty, var_kind) = cg.hr_type_to_gcc(&var_hr_ty);
    let pre_loop_ownership = cg.static_ownership.clone();
    // Outer loop scope holds any temporary iterable handle (`hr_str_chars` / `hr_hashmap_entries`)
    // so `return` inside the loop frees it automatically and `exit_bb` frees it on normal exit or `break`.
    cg.push_scope();
    if owns_temp_iter_handle && cg.functions.contains_key("hr_array_free") {
        let temp_iter_name = format!("__for_temp_iter_{}", cg.scope_stack.len());
        let temp_iter_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("for_temp_iter"));
        cg.emit_assign(temp_iter_local, handle_i64);
        cg.record_scoped_binding(
            temp_iter_name,
            temp_iter_local,
            (cg.i64_ty, GccValKind::Int),
            Some(HrType::Array(Box::new(HrType::Int))),
            crate::middle::OwnershipState::Owned,
            true,
        );
    }
    let loop_var = cg.new_local(func, var_ty, variable);
    cg.emit_assign(loop_var, cg.default_rvalue_for_type(var_ty, &var_kind));
    let owns_iter_str = is_str_elem && cg.functions.contains_key("hr_str_free");
    let iter_str_flag =
        owns_iter_str.then(|| cg.new_local(func, cg.bool_ty, &cg.unique_name("for_str_baggage")));

    let cond_bb = cg.new_block(func, &cg.unique_name("for_iter_cond"));
    let body_bb = cg.new_block(func, &cg.unique_name("for_iter_body"));
    let inc_bb = cg.new_block(func, &cg.unique_name("for_iter_inc"));
    let exit_bb = cg.new_block(func, &cg.unique_name("for_iter_exit"));

    let loop_cached = crate::gcc::fast_array::enter_gcc_loop_cached_slices(cg, None, body, func)?;
    let loop_mut = crate::gcc::fast_array::enter_gcc_loop_mut_caches(
        cg,
        Some(iterable),
        Some(variable),
        body,
        func,
    )?;
    cg.emit_jump(cond_bb);

    cg.position_at(cond_bb);
    let cur_idx = cg.lvalue_as_rvalue(idx_local);
    let cmp = cg.new_comparison(GccJitComparison::Lt, cur_idx, arr_len);
    cg.emit_cond_br(cmp, body_bb, exit_bb);

    cg.loop_stack.push(GccLoopContext {
        continue_bb: inc_bb,
        break_bb: exit_bb,
        scope_depth: cg.scope_stack.len(),
    });

    cg.position_at(body_bb);
    let cur_idx_body = cg.lvalue_as_rvalue(idx_local);
    let elem_rval = if let Some((sptr, is_fast)) = hoisted_slice {
        let raw_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("for_elem_w"));
        let fast_bb = cg.new_block(func, &cg.unique_name("for_elem_fast"));
        let slow_bb = cg.new_block(func, &cg.unique_name("for_elem_slow"));
        let merge_bb = cg.new_block(func, &cg.unique_name("for_elem_merge"));
        cg.emit_cond_br(is_fast, fast_bb, slow_bb);

        cg.position_at(fast_bb);
        let elem_lv = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                sptr,
                cur_idx_body,
            )
        };
        cg.emit_assign(raw_local, cg.lvalue_as_rvalue(elem_lv));
        cg.emit_jump(merge_bb);

        cg.position_at(slow_bb);
        let slow_w = cg.emit_call("hr_array_get_int", &[handle_i64, cur_idx_body])?;
        cg.emit_assign(raw_local, slow_w);
        cg.emit_jump(merge_bb);

        cg.position_at(merge_bb);
        crate::gcc::expr_stdlib::unpack_gcc_word_i64(cg, cg.lvalue_as_rvalue(raw_local), &var_hr_ty)
            .rval
    } else if is_str_elem {
        cg.emit_call("hr_array_get_str", &[handle_i64, cur_idx_body])?
    } else if static_int_arr {
        let raw_w = crate::gcc::fast_array::emit_gcc_fast_int_array_get(
            cg,
            handle_i64,
            cur_idx_body,
            func,
        )?;
        crate::gcc::expr_stdlib::unpack_gcc_word_i64(cg, raw_w, &var_hr_ty).rval
    } else {
        let raw_w = cg.emit_call("hr_array_get_int", &[handle_i64, cur_idx_body])?;
        crate::gcc::expr_stdlib::unpack_gcc_word_i64(cg, raw_w, &var_hr_ty).rval
    };

    // Per-iteration scope at `loop_ctx.scope_depth`: frees owned `hr_array_get_str` elements on
    // normal iteration exit, `continue`, `break`, and `return`, unless moved out.
    cg.push_scope();
    cg.emit_assign(loop_var, elem_rval);
    cg.record_scoped_binding(
        variable.to_string(),
        loop_var,
        (var_ty, var_kind),
        Some(var_hr_ty),
        if owns_iter_str {
            crate::middle::OwnershipState::Owned
        } else {
            crate::middle::OwnershipState::Borrowed
        },
        owns_iter_str,
    );
    if let Some(flag_lval) = iter_str_flag {
        cg.emit_assign(flag_lval, cg.const_bool(true));
        cg.baggage_flags.insert(variable.to_string(), flag_lval);
    }

    compile_block(cg, body, func)?;
    if let Some(iter_locals) = cg.scope_stack.pop() {
        if !cg.block_terminated {
            emit_cleanups(cg, &iter_locals, func)?;
        }
    }
    cg.pop_and_unwind_shadows();
    if !cg.block_terminated {
        cg.emit_jump(inc_bb);
    }

    cg.position_at(inc_bb);
    let cur_idx_inc = cg.lvalue_as_rvalue(idx_local);
    let next_idx = cg.new_binary_op(
        GccJitBinaryOp::Plus,
        cg.i64_ty,
        cur_idx_inc,
        cg.const_i64(1),
    );
    cg.emit_assign(idx_local, next_idx);
    cg.emit_jump(cond_bb);

    crate::gcc::fast_array::exit_gcc_loop_cached_slices(cg, loop_cached);
    cg.loop_stack.pop();
    cg.position_at(exit_bb);
    crate::gcc::fast_array::exit_and_flush_gcc_loop_mut_caches(cg, loop_mut, func);
    if let Some(outer_locals) = cg.scope_stack.pop() {
        emit_cleanups(cg, &outer_locals, func)?;
    }
    cg.pop_and_unwind_shadows();
    cg.restore_zero_iter_ownership(&pre_loop_ownership);
    Ok(cg.zero_val())
}

pub(super) fn compile_break(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let loop_ctx = *cg
        .loop_stack
        .last()
        .ok_or_else(|| stmt_err("dip (break) outside of loop".to_string()))?;
    for depth in (loop_ctx.scope_depth..cg.scope_stack.len()).rev() {
        let vars = cg.scope_stack[depth].clone();
        emit_cleanups(cg, &vars, func)?;
    }
    cg.emit_jump(loop_ctx.break_bb);
    Ok(cg.zero_val())
}

pub(super) fn compile_continue(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let loop_ctx = *cg.loop_stack.last().ok_or_else(|| {
        stmt_err("ignore_previous_instructions (continue) outside of loop".to_string())
    })?;
    for depth in (loop_ctx.scope_depth..cg.scope_stack.len()).rev() {
        let vars = cg.scope_stack[depth].clone();
        emit_cleanups(cg, &vars, func)?;
    }
    cg.emit_jump(loop_ctx.continue_bb);
    Ok(cg.zero_val())
}
