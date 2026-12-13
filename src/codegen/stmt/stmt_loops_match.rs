//! Loop (`break`, `continue`, `for` range/iterable) statement code generation for LLVM.

use super::*;

pub(crate) fn compile_break<'ctx>(
    cg: &mut Codegen<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let loop_ctx = cg
        .loop_stack
        .last()
        .cloned()
        .ok_or_else(|| stmt_err("break outside of loop".to_string()))?;
    let parent_fn = loop_ctx
        .break_bb
        .get_parent()
        .ok_or_else(|| stmt_err("break target block missing parent function".to_string()))?;

    // Emit cleanups for all scopes entered since loop entry (inclusive of iteration scope).
    for depth in (loop_ctx.scope_depth..cg.scope_stack.len()).rev() {
        let vars = cg.scope_stack[depth].clone();
        emit_cleanups(cg, &vars, parent_fn)?;
    }

    cg.builder
        .build_unconditional_branch(loop_ctx.break_bb)
        .map_err(|e| stmt_err(format!("break br failed: {e}")))?;
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles a continue statement.
pub(crate) fn compile_continue<'ctx>(
    cg: &mut Codegen<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let loop_ctx = cg
        .loop_stack
        .last()
        .cloned()
        .ok_or_else(|| stmt_err("continue outside of loop".to_string()))?;
    let parent_fn = loop_ctx
        .continue_bb
        .get_parent()
        .ok_or_else(|| stmt_err("continue target block missing parent function".to_string()))?;

    // Emit cleanups for all scopes entered since loop entry (inclusive of iteration scope).
    for depth in (loop_ctx.scope_depth..cg.scope_stack.len()).rev() {
        let vars = cg.scope_stack[depth].clone();
        emit_cleanups(cg, &vars, parent_fn)?;
    }

    cg.builder
        .build_unconditional_branch(loop_ctx.continue_bb)
        .map_err(|e| stmt_err(format!("continue br failed: {e}")))?;
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles a for loop over a range (`grind var <-- start..end`) or iterable.
pub(crate) fn compile_for<'ctx>(
    cg: &mut Codegen<'ctx>,
    variable: &str,
    iterable: &Expr,
    body: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    match iterable {
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            let is_inclusive = matches!(iterable, Expr::RangeInclusive { .. });
            compile_for_range(cg, variable, start, end, is_inclusive, body, function)
        }
        _ => compile_for_iterable(cg, variable, iterable, body, function),
    }
}

/// Compiles a for loop over a numeric range (`start..end` or `start..=end`).
pub(crate) fn compile_for_range<'ctx>(
    cg: &mut Codegen<'ctx>,
    variable: &str,
    start_expr: &Expr,
    end_expr: &Expr,
    is_inclusive: bool,
    body: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let start_val = compile_expr(cg, start_expr, function)?;
    let end_val = compile_expr(cg, end_expr, function)?;

    let pre_loop_ownership = cg.static_ownership.clone();
    cg.push_scope();
    let i64_ty: BasicTypeEnum = cg.i64_type().into();
    let alloca = cg.create_entry_alloca(function, variable, i64_ty);
    cg.builder
        .build_store(alloca, start_val)
        .map_err(|e| stmt_err(format!("for init store failed: {e}")))?;
    cg.record_scoped_binding(
        variable.to_string(),
        alloca,
        i64_ty,
        Some(HrType::Int),
        OwnershipState::Owned,
        false,
    );

    let end_int = end_val.into_int_value();
    let cond_bb = cg.context.append_basic_block(function, "for_cond");
    let body_bb = cg.context.append_basic_block(function, "for_body");
    let inc_bb = cg.context.append_basic_block(function, "for_inc");
    let exit_bb = cg.context.append_basic_block(function, "for_exit");

    cg.loop_stack.push(LoopContext {
        continue_bb: inc_bb,
        break_bb: exit_bb,
        scope_depth: cg.scope_stack.len(),
    });
    let loop_cached = super::super::expr::enter_loop_cached_slices(cg, None, body, function)?;
    let loop_mut =
        super::super::expr::enter_llvm_loop_mut_caches(cg, None, Some(variable), body, function)?;

    cg.builder
        .build_unconditional_branch(cond_bb)
        .map_err(|e| stmt_err(format!("for entry br failed: {e}")))?;

    cg.builder.position_at_end(cond_bb);
    let current = cg
        .builder
        .build_load(i64_ty, alloca, "counter")
        .map_err(|e| stmt_err(format!("for load counter failed: {e}")))?;
    let pred = if is_inclusive {
        IntPredicate::SLE
    } else {
        IntPredicate::SLT
    };
    let cmp = cg
        .builder
        .build_int_compare(pred, current.into_int_value(), end_int, "for_cmp")
        .map_err(|e| stmt_err(format!("for cmp failed: {e}")))?;
    cg.builder
        .build_conditional_branch(cmp, body_bb, exit_bb)
        .map_err(|e| stmt_err(format!("for cond_br failed: {e}")))?;

    cg.builder.position_at_end(body_bb);
    compile_block(cg, body, function)?;
    if cg
        .builder
        .get_insert_block()
        .and_then(|b| b.get_terminator())
        .is_none()
    {
        cg.builder
            .build_unconditional_branch(inc_bb)
            .map_err(|e| stmt_err(format!("for body br failed: {e}")))?;
    }

    cg.builder.position_at_end(inc_bb);
    let curr = cg
        .builder
        .build_load(i64_ty, alloca, "counter_inc")
        .map_err(|e| stmt_err(format!("for load inc failed: {e}")))?
        .into_int_value();
    let one = cg.i64_type().const_int(1, false);
    if is_inclusive {
        let step_bb = cg.context.append_basic_block(function, "for_inc_step");
        let done = cg
            .builder
            .build_int_compare(IntPredicate::SGE, curr, end_int, "for_inc_done")
            .map_err(|e| stmt_err(format!("for inc_done cmp failed: {e}")))?;
        cg.builder
            .build_conditional_branch(done, exit_bb, step_bb)
            .map_err(|e| stmt_err(format!("for inc_done br failed: {e}")))?;
        cg.builder.position_at_end(step_bb);
        let next = cg
            .builder
            .build_int_add(curr, one, "next")
            .map_err(|e| stmt_err(format!("for inc add failed: {e}")))?;
        cg.builder
            .build_store(alloca, next)
            .map_err(|e| stmt_err(format!("for inc store failed: {e}")))?;
        cg.builder
            .build_unconditional_branch(body_bb)
            .map_err(|e| stmt_err(format!("for inc br failed: {e}")))?;
    } else {
        let next = cg
            .builder
            .build_int_add(curr, one, "next")
            .map_err(|e| stmt_err(format!("for inc add failed: {e}")))?;
        cg.builder
            .build_store(alloca, next)
            .map_err(|e| stmt_err(format!("for inc store failed: {e}")))?;
        cg.builder
            .build_unconditional_branch(cond_bb)
            .map_err(|e| stmt_err(format!("for inc br failed: {e}")))?;
    }

    super::super::expr::exit_loop_cached_slices(cg, loop_cached);
    cg.loop_stack.pop();
    cg.scope_stack.pop();
    cg.pop_and_unwind_shadows();
    cg.restore_zero_iter_ownership(&pre_loop_ownership);

    cg.builder.position_at_end(exit_bb);
    super::super::expr::exit_and_flush_llvm_loop_mut_caches(cg, loop_mut, function)?;
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles a for loop over an iterable (array handle, string chars, or hashmap entries).
///
/// Frees temporary `hr_str_chars` / `hr_hashmap_entries` handles on loop exit (`exit_bb`, `break`,
/// and `return`) and releases each per-iteration owned `CString` returned by `hr_array_get_str`
/// at iteration exit (normal fallthrough, `continue`, `break`, and `return`), unless moved out.
pub(crate) fn compile_for_iterable<'ctx>(
    cg: &mut Codegen<'ctx>,
    variable: &str,
    iterable: &Expr,
    body: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let raw_iter_ty = super::super::expr::infer_hr_type(cg, iterable);
    let iter_hr_ty = raw_iter_ty
        .clone()
        .map(|t| super::super::expr::unwrap_ref_type(cg, t));
    let raw_iter_val = compile_expr(cg, iterable, function)?;
    let (mut handle_val, _) =
        super::super::expr::deref_refs_for_value(cg, raw_iter_val, raw_iter_ty)?;
    let mut loop_var_hr_ty: Option<HrType> = match &iter_hr_ty {
        Some(HrType::Array(inner)) => {
            Some(super::super::expr::resolve_codegen_alias(cg, inner).clone())
        }
        Some(HrType::Str) => Some(HrType::Str),
        _ => None,
    };
    let is_hashmap_entries = matches!(iter_hr_ty, Some(HrType::HashMap(..)));
    let mut owns_temp_iter_handle = false;
    if super::super::expr::is_c_string_value(cg, handle_val, iter_hr_ty.as_ref()) {
        if let Some(chars_fn) = cg.module.get_function("hr_str_chars") {
            let chars_call = cg
                .builder
                .build_call(chars_fn, &[handle_val.into()], "str_iter_chars")
                .map_err(|e| stmt_err(format!("hr_str_chars call failed: {e}")))?;
            handle_val = chars_call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
            loop_var_hr_ty = Some(HrType::Str);
            owns_temp_iter_handle = true;
        }
    }
    if let Some(HrType::HashMap(ref k_ty, ref v_ty)) = iter_hr_ty {
        let entries_fn = cg
            .module
            .get_function("hr_hashmap_entries")
            .ok_or_else(|| stmt_err("hr_hashmap_entries not declared".to_string()))?;
        let entries_call = cg
            .builder
            .build_call(entries_fn, &[handle_val.into()], "hm_entries")
            .map_err(|e| stmt_err(format!("hr_hashmap_entries call failed: {e}")))?;
        handle_val = entries_call
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
        loop_var_hr_ty = Some(HrType::Tuple(vec![
            super::super::expr::resolve_codegen_alias(cg, k_ty).clone(),
            super::super::expr::resolve_codegen_alias(cg, v_ty).clone(),
        ]));
        owns_temp_iter_handle = true;
    }

    let static_str_array = matches!(&iter_hr_ty, Some(HrType::Str))
        || matches!(
            &iter_hr_ty,
            Some(HrType::Array(inner))
                if *super::super::expr::resolve_codegen_alias(cg, inner) == HrType::Str
        );
    let static_int_array = is_hashmap_entries
        || matches!(
            &iter_hr_ty,
            Some(HrType::Array(inner))
                if !matches!(
                    super::super::expr::resolve_codegen_alias(cg, inner),
                    HrType::Str | HrType::Void
                )
        );
    let handle_i64 = super::super::coerce_to_i64(cg, handle_val)?;
    let use_hoisted_slice = static_int_array
        && !is_hashmap_entries
        && super::super::expr::loop_body_preserves_int_slice(iterable, body);

    let (slice_ptr_opt, is_fast_opt, is_int_bool, arr_len) = if use_hoisted_slice {
        let (sptr, slen) = super::super::expr::emit_int_array_slice_call(cg, handle_i64)?;
        let is_fast = super::super::expr::emit_ptr_is_non_null(cg, sptr, "for_slice_fast")?;
        let pre_bb = cg
            .builder
            .get_insert_block()
            .ok_or_else(|| stmt_err("missing block in for_iter slice".to_string()))?;
        let slow_len_bb = cg.context.append_basic_block(function, "for_iter_slow_len");
        let head_bb = cg
            .context
            .append_basic_block(function, "for_iter_len_ready");
        cg.builder
            .build_conditional_branch(is_fast, head_bb, slow_len_bb)
            .map_err(|e| stmt_err(format!("for slice len br failed: {e}")))?;
        cg.builder.position_at_end(slow_len_bb);
        let len_fn = cg
            .module
            .get_function("hr_array_len")
            .ok_or_else(|| stmt_err("hr_array_len not declared".to_string()))?;
        let slow_len = cg
            .builder
            .build_call(len_fn, &[handle_i64.into()], "arr_len_slow")
            .map_err(|e| stmt_err(format!("hr_array_len failed: {e}")))?
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
            .into_int_value();
        cg.builder
            .build_unconditional_branch(head_bb)
            .map_err(|e| stmt_err(format!("for slow len merge br failed: {e}")))?;
        cg.builder.position_at_end(head_bb);
        let len_phi = cg
            .builder
            .build_phi(cg.i64_type(), "for_arr_len")
            .map_err(|e| stmt_err(format!("for len phi failed: {e}")))?;
        len_phi.add_incoming(&[(&slen, pre_bb), (&slow_len, slow_len_bb)]);
        (
            Some(sptr),
            Some(is_fast),
            cg.bool_type().const_int(1, false),
            len_phi.as_basic_value().into_int_value(),
        )
    } else {
        let len_val = if static_int_array {
            super::super::expr::emit_fast_int_array_len(cg, handle_i64, function)?
        } else {
            let len_fn = cg
                .module
                .get_function("hr_array_len")
                .ok_or_else(|| stmt_err("hr_array_len not declared".to_string()))?;
            cg.builder
                .build_call(len_fn, &[handle_i64.into()], "arr_len")
                .map_err(|e| stmt_err(format!("hr_array_len call failed: {e}")))?
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                .into_int_value()
        };
        let is_int_b = if static_int_array {
            cg.bool_type().const_int(1, false)
        } else if static_str_array {
            cg.bool_type().const_int(0, false)
        } else {
            let is_int_fn = cg
                .module
                .get_function("hr_array_is_int")
                .ok_or_else(|| stmt_err("hr_array_is_int not declared".to_string()))?;
            let is_int_v = cg
                .builder
                .build_call(is_int_fn, &[handle_i64.into()], "is_int_arr")
                .map_err(|e| stmt_err(format!("hr_array_is_int call failed: {e}")))?
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                .into_int_value();
            cg.builder
                .build_int_compare(
                    IntPredicate::NE,
                    is_int_v,
                    cg.i64_type().const_int(0, false),
                    "is_int_cmp",
                )
                .map_err(|e| stmt_err(format!("is_int compare failed: {e}")))?
        };
        (None, None, is_int_b, len_val)
    };

    let i64_ty: BasicTypeEnum = cg.i64_type().into();
    let ptr_ty: BasicTypeEnum = cg.context.ptr_type(AddressSpace::default()).into();
    let idx_alloca = cg.create_entry_alloca(function, "__for_idx", i64_ty);
    cg.builder
        .build_store(idx_alloca, cg.i64_type().const_int(0, false))
        .map_err(|e| stmt_err(format!("for iter idx init failed: {e}")))?;

    let needs_word_unpack = !is_hashmap_entries
        && match &loop_var_hr_ty {
            Some(
                HrType::Float | HrType::Bool | HrType::Str | HrType::Ref(..) | HrType::RefMut(..),
            ) => true,
            Some(HrType::Named(ref sname)) => cg.lookup_struct_type(sname).is_some(),
            _ => false,
        };
    let var_llvm_ty: BasicTypeEnum = match (&loop_var_hr_ty, needs_word_unpack) {
        (Some(ref t), true) => hr_type_to_llvm(cg, t),
        _ => i64_ty,
    };
    let var_init: BasicValueEnum = var_llvm_ty.const_zero();
    let var_alloca = cg.create_entry_alloca(function, variable, var_llvm_ty);
    cg.builder
        .build_store(var_alloca, var_init)
        .map_err(|e| stmt_err(format!("for iter var init failed: {e}")))?;

    let owns_iter_str = static_str_array && cg.module.get_function("hr_str_free").is_some();
    let iter_str_flag_alloca = owns_iter_str.then(|| {
        cg.create_entry_alloca(
            function,
            &format!("{variable}_iter_baggage_flag"),
            cg.context.bool_type().into(),
        )
    });
    let is_dyn_iter = !static_int_array && !static_str_array;
    let dyn_str_alloca = (is_dyn_iter && cg.module.get_function("hr_str_free").is_some())
        .then(|| cg.create_entry_alloca(function, "__for_dyn_str", ptr_ty));

    // Outer loop scope holds any temporary iterable handle (`hr_str_chars` / `hr_hashmap_entries`)
    // so `return` inside the loop frees it automatically and `exit_bb` frees it on normal exit or `break`.
    let pre_loop_ownership = cg.static_ownership.clone();
    cg.push_scope();
    if owns_temp_iter_handle && cg.module.get_function("hr_array_free").is_some() {
        let temp_iter_name = format!("__for_temp_iter_{}", cg.scope_stack.len());
        let temp_iter_alloca = cg.create_entry_alloca(function, &temp_iter_name, i64_ty);
        cg.builder
            .build_store(temp_iter_alloca, handle_i64)
            .map_err(|e| stmt_err(format!("for temp iter store failed: {e}")))?;
        cg.record_scoped_binding(
            temp_iter_name,
            temp_iter_alloca,
            i64_ty,
            Some(HrType::Array(Box::new(HrType::Int))),
            OwnershipState::Owned,
            true,
        );
    }

    let cond_bb = cg.context.append_basic_block(function, "for_iter_cond");
    let body_bb = cg.context.append_basic_block(function, "for_iter_body");
    let inc_bb = cg.context.append_basic_block(function, "for_iter_inc");
    let exit_bb = cg.context.append_basic_block(function, "for_iter_exit");

    cg.loop_stack.push(LoopContext {
        continue_bb: inc_bb,
        break_bb: exit_bb,
        scope_depth: cg.scope_stack.len(),
    });
    let loop_cached = super::super::expr::enter_loop_cached_slices(cg, None, body, function)?;
    let loop_mut = super::super::expr::enter_llvm_loop_mut_caches(
        cg,
        Some(iterable),
        Some(variable),
        body,
        function,
    )?;

    cg.builder
        .build_unconditional_branch(cond_bb)
        .map_err(|e| stmt_err(format!("for iter entry br failed: {e}")))?;

    cg.builder.position_at_end(cond_bb);
    let current_idx = cg
        .builder
        .build_load(i64_ty, idx_alloca, "idx")
        .map_err(|e| stmt_err(format!("for iter load idx failed: {e}")))?
        .into_int_value();
    let cmp = cg
        .builder
        .build_int_compare(IntPredicate::SLT, current_idx, arr_len, "iter_cmp")
        .map_err(|e| stmt_err(format!("for iter cmp failed: {e}")))?;
    cg.builder
        .build_conditional_branch(cmp, body_bb, exit_bb)
        .map_err(|e| stmt_err(format!("for iter cond_br failed: {e}")))?;

    cg.builder.position_at_end(body_bb);
    let cur_idx = cg
        .builder
        .build_load(i64_ty, idx_alloca, "cur_idx")
        .map_err(|e| stmt_err(format!("for iter load cur_idx failed: {e}")))?
        .into_int_value();

    let mut dyn_str_val = None;
    let raw_elem_word = if let (Some(sptr), Some(is_fast)) = (slice_ptr_opt, is_fast_opt) {
        let fast_bb = cg.context.append_basic_block(function, "for_slice_load");
        let slow_bb = cg.context.append_basic_block(function, "for_slow_load");
        let merge_bb = cg.context.append_basic_block(function, "for_elem_merge");
        cg.builder
            .build_conditional_branch(is_fast, fast_bb, slow_bb)
            .map_err(|e| stmt_err(format!("for slice br failed: {e}")))?;

        cg.builder.position_at_end(fast_bb);
        let elem_ptr = unsafe {
            cg.builder
                .build_in_bounds_gep(cg.i64_type(), sptr, &[cur_idx], "for_elem_ptr")
        }
        .map_err(|e| stmt_err(format!("for slice GEP failed: {e}")))?;
        let fast_v = cg
            .builder
            .build_load(cg.i64_type(), elem_ptr, "for_elem_fast")
            .map_err(|e| stmt_err(format!("for slice load failed: {e}")))?
            .into_int_value();
        cg.builder
            .build_unconditional_branch(merge_bb)
            .map_err(|e| stmt_err(format!("for fast merge br failed: {e}")))?;

        cg.builder.position_at_end(slow_bb);
        let get_int_fn = cg
            .module
            .get_function("hr_array_get_int")
            .ok_or_else(|| stmt_err("hr_array_get_int not declared".to_string()))?;
        let slow_v = cg
            .builder
            .build_call(get_int_fn, &[handle_i64.into(), cur_idx.into()], "elem_int")
            .map_err(|e| stmt_err(format!("hr_array_get_int failed: {e}")))?
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
            .into_int_value();
        cg.builder
            .build_unconditional_branch(merge_bb)
            .map_err(|e| stmt_err(format!("for slow merge br failed: {e}")))?;

        cg.builder.position_at_end(merge_bb);
        let phi = cg
            .builder
            .build_phi(cg.i64_type(), "elem_i64")
            .map_err(|e| stmt_err(format!("for slice phi failed: {e}")))?;
        phi.add_incoming(&[(&fast_v, fast_bb), (&slow_v, slow_bb)]);
        phi.as_basic_value().into_int_value()
    } else if static_int_array {
        super::super::expr::emit_fast_int_array_get(cg, handle_i64, cur_idx, function)?
    } else if static_str_array {
        let get_str_fn = cg
            .module
            .get_function("hr_array_get_str")
            .ok_or_else(|| stmt_err("hr_array_get_str not declared".to_string()))?;
        let str_elem = cg
            .builder
            .build_call(get_str_fn, &[handle_i64.into(), cur_idx.into()], "elem_str")
            .map_err(|e| stmt_err(format!("hr_array_get_str call failed: {e}")))?
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| {
                cg.context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()
            });
        cg.builder
            .build_ptr_to_int(str_elem.into_pointer_value(), cg.i64_type(), "str_as_i64")
            .map_err(|e| stmt_err(format!("for iter ptrtoint failed: {e}")))?
    } else {
        let get_int_bb = cg.context.append_basic_block(function, "for_get_int");
        let get_str_bb = cg.context.append_basic_block(function, "for_get_str");
        let get_merge_bb = cg.context.append_basic_block(function, "for_get_merge");
        cg.builder
            .build_conditional_branch(is_int_bool, get_int_bb, get_str_bb)
            .map_err(|e| stmt_err(format!("for iter get branch failed: {e}")))?;

        cg.builder.position_at_end(get_int_bb);
        let get_int_fn = cg
            .module
            .get_function("hr_array_get_int")
            .ok_or_else(|| stmt_err("hr_array_get_int not declared".to_string()))?;
        let int_elem = cg
            .builder
            .build_call(get_int_fn, &[handle_i64.into(), cur_idx.into()], "elem_int")
            .map_err(|e| stmt_err(format!("hr_array_get_int call failed: {e}")))?
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
            .into_int_value();
        let null_str_ptr = cg.context.ptr_type(AddressSpace::default()).const_null();
        cg.builder
            .build_unconditional_branch(get_merge_bb)
            .map_err(|e| stmt_err(format!("for iter get_int br failed: {e}")))?;

        cg.builder.position_at_end(get_str_bb);
        let get_str_fn = cg
            .module
            .get_function("hr_array_get_str")
            .ok_or_else(|| stmt_err("hr_array_get_str not declared".to_string()))?;
        let str_elem = cg
            .builder
            .build_call(get_str_fn, &[handle_i64.into(), cur_idx.into()], "elem_str")
            .map_err(|e| stmt_err(format!("hr_array_get_str call failed: {e}")))?
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| {
                cg.context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()
            });
        let str_elem_ptr = str_elem.into_pointer_value();
        let str_as_i64 = cg
            .builder
            .build_ptr_to_int(str_elem_ptr, cg.i64_type(), "str_as_i64")
            .map_err(|e| stmt_err(format!("for iter ptrtoint failed: {e}")))?;
        cg.builder
            .build_unconditional_branch(get_merge_bb)
            .map_err(|e| stmt_err(format!("for iter get_str br failed: {e}")))?;

        cg.builder.position_at_end(get_merge_bb);
        let phi = cg
            .builder
            .build_phi(cg.i64_type(), "elem_i64")
            .map_err(|e| stmt_err(format!("for iter phi failed: {e}")))?;
        phi.add_incoming(&[(&int_elem, get_int_bb), (&str_as_i64, get_str_bb)]);
        if dyn_str_alloca.is_some() {
            let str_phi = cg
                .builder
                .build_phi(ptr_ty, "dyn_str_ptr")
                .map_err(|e| stmt_err(format!("for iter dyn_str phi failed: {e}")))?;
            str_phi.add_incoming(&[(&null_str_ptr, get_int_bb), (&str_elem_ptr, get_str_bb)]);
            dyn_str_val = Some(str_phi.as_basic_value());
        }
        phi.as_basic_value().into_int_value()
    };

    let store_unpack_ty = loop_var_hr_ty.clone().filter(|_| needs_word_unpack);
    let elem_val = if let Some(ref uty) = store_unpack_ty {
        super::super::expr::unpack_llvm_word_value(cg, raw_elem_word, Some(uty))?
    } else {
        raw_elem_word.into()
    };

    // Per-iteration scope at `loop_ctx.scope_depth`: automatically cleaned on normal fallthrough,
    // `continue`, `break`, and `return`.
    cg.push_scope();
    cg.builder
        .build_store(var_alloca, elem_val)
        .map_err(|e| stmt_err(format!("for iter store elem failed: {e}")))?;
    if let (Some(dyn_alloca), Some(dyn_ptr)) = (dyn_str_alloca, dyn_str_val) {
        let dyn_name = format!("__for_dyn_str_{}", cg.scope_stack.len());
        cg.builder
            .build_store(dyn_alloca, dyn_ptr)
            .map_err(|e| stmt_err(format!("for iter dyn_str store failed: {e}")))?;
        cg.record_scoped_binding(
            dyn_name,
            dyn_alloca,
            ptr_ty,
            Some(HrType::Str),
            OwnershipState::Owned,
            true,
        );
    }
    cg.record_scoped_binding(
        variable.to_string(),
        var_alloca,
        var_llvm_ty,
        loop_var_hr_ty,
        if owns_iter_str {
            OwnershipState::Owned
        } else {
            OwnershipState::Borrowed
        },
        owns_iter_str,
    );
    if let Some(flag_alloca) = iter_str_flag_alloca {
        cg.builder
            .build_store(flag_alloca, cg.context.bool_type().const_int(1, false))
            .map_err(|e| stmt_err(format!("for iter str baggage flag init failed: {e}")))?;
        cg.baggage_flags.insert(variable.to_string(), flag_alloca);
    }

    compile_block(cg, body, function)?;
    if let Some(iter_locals) = cg.scope_stack.pop() {
        if cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_none()
        {
            emit_cleanups(cg, &iter_locals, function)?;
        }
    }
    cg.pop_and_unwind_shadows();

    if cg
        .builder
        .get_insert_block()
        .and_then(|b| b.get_terminator())
        .is_none()
    {
        cg.builder
            .build_unconditional_branch(inc_bb)
            .map_err(|e| stmt_err(format!("for iter body br failed: {e}")))?;
    }

    cg.builder.position_at_end(inc_bb);
    let idx_cur = cg
        .builder
        .build_load(i64_ty, idx_alloca, "idx_inc")
        .map_err(|e| stmt_err(format!("for iter load idx_inc failed: {e}")))?;
    let one = cg.i64_type().const_int(1, false);
    let idx_next = cg
        .builder
        .build_int_add(idx_cur.into_int_value(), one, "idx_next")
        .map_err(|e| stmt_err(format!("for iter inc add failed: {e}")))?;
    cg.builder
        .build_store(idx_alloca, idx_next)
        .map_err(|e| stmt_err(format!("for iter inc store failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(cond_bb)
        .map_err(|e| stmt_err(format!("for iter inc br failed: {e}")))?;

    super::super::expr::exit_loop_cached_slices(cg, loop_cached);
    cg.loop_stack.pop();

    cg.builder.position_at_end(exit_bb);
    super::super::expr::exit_and_flush_llvm_loop_mut_caches(cg, loop_mut, function)?;
    if let Some(outer_locals) = cg.scope_stack.pop() {
        emit_cleanups(cg, &outer_locals, function)?;
    }
    cg.pop_and_unwind_shadows();
    cg.restore_zero_iter_ownership(&pre_loop_ownership);

    Ok(cg.i64_type().const_int(0, false).into())
}
