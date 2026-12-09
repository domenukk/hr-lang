//! Direct `{ ptr, len }` TLS slice lowering and bulk integer-array helpers for LLVM codegen.

mod boxed_and_loops;
mod loop_mut;

pub(crate) use boxed_and_loops::*;
pub(crate) use loop_mut::{
    enter_llvm_loop_mut_caches, exit_and_flush_llvm_loop_mut_caches, try_emit_llvm_cached_int_push,
    try_emit_llvm_cached_str_append, CachedStrAppendArgs, LlvmLoopMutCaches,
};

use inkwell::{
    module::Linkage,
    values::{FunctionValue, IntValue, PointerValue},
    AddressSpace, IntPredicate,
};

use super::{expr_err, Codegen};
use crate::{
    ast::{Expr, Stmt},
    error::HrError,
};

/// Function-scoped cached `{ ptr, len }` slice metadata for an array parameter proven strictly
/// non-resizing across the entire function body (including self-recursion).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CachedLlvmIntSlice<'ctx> {
    pub(crate) handle: IntValue<'ctx>,
    pub(crate) ptr: PointerValue<'ctx>,
    pub(crate) len: IntValue<'ctx>,
    pub(crate) is_fast: IntValue<'ctx>,
}

/// Populates `cg.cached_int_slices` at function entry for every array/array-ref parameter whose
/// `(handle, ptr, len)` is inductively invariant across the function body.
pub(crate) fn populate_fn_cached_slices<'ctx>(
    cg: &mut Codegen<'ctx>,
    f: &crate::ast::FunctionDecl,
) -> Result<(), Vec<HrError>> {
    if f.is_plz_follow || cg.module.get_function("hr_int_array_slice").is_none() {
        return Ok(());
    }
    for param in &f.params {
        let base_ty = super::unwrap_ref_type(cg, param.ty.clone());
        let crate::ast::types::HrType::Array(inner) = base_ty else {
            continue;
        };
        let elem = super::resolve_codegen_alias(cg, &inner);
        if matches!(
            elem,
            crate::ast::types::HrType::Str | crate::ast::types::HrType::Void
        ) {
            continue;
        }
        if !fn_body_preserves_param_slice(&f.name, &param.name, &f.body) {
            continue;
        }
        let Some(&slot_ptr) = cg.variables.get(&param.name) else {
            continue;
        };
        let Some(&slot_ty) = cg.var_types.get(&param.name) else {
            continue;
        };
        let raw_val = cg
            .builder
            .build_load(slot_ty, slot_ptr, "slice_param_val")
            .map_err(|e| expr_err(format!("load param for slice cache failed: {e}")))?;
        let (deref_v, _) = super::deref_refs_for_value(cg, raw_val, Some(param.ty.clone()))?;
        let handle = super::coerce_to_i64(cg, deref_v)?;
        let (ptr, len) = emit_int_array_slice_call(cg, handle)?;
        let is_fast = emit_ptr_is_non_null(cg, ptr, "param_slice_fast")?;
        cg.cached_int_slices.insert(
            param.name.clone(),
            CachedLlvmIntSlice {
                handle,
                ptr,
                len,
                is_fast,
            },
        );
    }
    Ok(())
}

/// Fast `arr@idx` read using pre-hoisted slice metadata (zero handle reload or FFI in hot loops).
pub(crate) fn emit_cached_int_array_get<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmIntSlice<'ctx>,
    idx: IntValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    emit_int_array_get_with_slice(cg, cached, idx, function)
}

/// Fast `arr@idx ~> val` write using pre-hoisted slice metadata.
pub(crate) fn emit_cached_int_array_set<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmIntSlice<'ctx>,
    idx: IntValue<'ctx>,
    val_word: IntValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    emit_int_array_set_with_slice(cg, cached, idx, val_word, function)
}

/// Fast `#arr` using pre-hoisted slice metadata.
pub(crate) fn emit_cached_int_array_len<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmIntSlice<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    emit_int_array_len_with_slice(cg, cached, function)
}

/// Returns `true` when every statement in `body` is inductively free of array resizes, clears,
/// drops, promotions, thread spawns, re-bindings of `param_name`, and non-self calls, guaranteeing
/// that `param_name`'s `(handle, slice.ptr, slice.len)` remains invariant for the whole call.
pub(crate) fn fn_body_preserves_param_slice(
    fn_name: &str,
    param_name: &str,
    body: &[Stmt],
) -> bool {
    body.iter()
        .all(|s| fn_stmt_invariant(s, fn_name, param_name))
}

fn fn_stmt_invariant(stmt: &Stmt, fn_name: &str, param_name: &str) -> bool {
    match stmt {
        Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
            name != param_name && fn_expr_invariant(value, fn_name, param_name)
        }
        Stmt::Assignment { target, value, .. } => match target.as_ref() {
            Expr::Ident { name, .. } => {
                name != param_name && fn_expr_invariant(value, fn_name, param_name)
            }
            Expr::Index { object, index, .. } => {
                fn_expr_invariant(object, fn_name, param_name)
                    && fn_expr_invariant(index, fn_name, param_name)
                    && fn_expr_invariant(value, fn_name, param_name)
            }
            Expr::FieldAccess { object, .. } => {
                fn_expr_invariant(object, fn_name, param_name)
                    && fn_expr_invariant(value, fn_name, param_name)
            }
            _ => false,
        },
        Stmt::ExprStmt { expr, .. } => fn_expr_invariant(expr, fn_name, param_name),
        Stmt::Return { value, .. } => value
            .as_ref()
            .is_none_or(|e| fn_expr_invariant(e, fn_name, param_name)),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            fn_expr_invariant(condition, fn_name, param_name)
                && then_body
                    .iter()
                    .all(|s| fn_stmt_invariant(s, fn_name, param_name))
                && else_if_clauses.iter().all(|(c, b)| {
                    fn_expr_invariant(c, fn_name, param_name)
                        && b.iter().all(|s| fn_stmt_invariant(s, fn_name, param_name))
                })
                && else_body
                    .as_ref()
                    .is_none_or(|b| b.iter().all(|s| fn_stmt_invariant(s, fn_name, param_name)))
        }
        Stmt::While {
            condition, body, ..
        } => {
            fn_expr_invariant(condition, fn_name, param_name)
                && body
                    .iter()
                    .all(|s| fn_stmt_invariant(s, fn_name, param_name))
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => body
            .iter()
            .all(|s| fn_stmt_invariant(s, fn_name, param_name)),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            variable != param_name
                && fn_expr_invariant(iterable, fn_name, param_name)
                && body
                    .iter()
                    .all(|s| fn_stmt_invariant(s, fn_name, param_name))
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => true,
        Stmt::Match { .. }
        | Stmt::Destructure { .. }
        | Stmt::Print { .. }
        | Stmt::PrintErr { .. }
        | Stmt::ReadIn { .. }
        | Stmt::Ghosted { .. } => false,
    }
}

pub(super) fn fn_expr_invariant(expr: &Expr, fn_name: &str, param_name: &str) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::Ident { .. }
        | Expr::SelfRef { .. }
        | Expr::None { .. } => true,
        Expr::UnaryOp { operand, .. }
        | Expr::Length { value: operand, .. }
        | Expr::Cast { value: operand, .. }
        | Expr::Ref { value: operand, .. }
        | Expr::RefMut { value: operand, .. }
        | Expr::Deref { value: operand, .. }
        | Expr::FieldAccess {
            object: operand, ..
        } => fn_expr_invariant(operand, fn_name, param_name),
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
        } => {
            fn_expr_invariant(left, fn_name, param_name)
                && fn_expr_invariant(right, fn_name, param_name)
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            matches!(method.as_str(), "len" | "is_empty" | "contains")
                && fn_expr_invariant(receiver, fn_name, param_name)
                && args
                    .iter()
                    .all(|a| fn_expr_invariant(a, fn_name, param_name))
        }
        Expr::Call { callee, args, .. } => {
            let safe_callee = match callee.as_ref() {
                Expr::Ident { name, .. } => name == fn_name,
                Expr::PathExpr { segments, .. } => segments.len() == 2 && segments[0] == "math",
                _ => false,
            };
            safe_callee
                && args
                    .iter()
                    .all(|a| fn_expr_invariant(a, fn_name, param_name))
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            fn_expr_invariant(condition, fn_name, param_name)
                && then_body
                    .iter()
                    .all(|s| fn_stmt_invariant(s, fn_name, param_name))
                && else_body
                    .iter()
                    .all(|s| fn_stmt_invariant(s, fn_name, param_name))
        }
        _ => false,
    }
}

/// Emits (or returns cached) an internal `i64`-returning wrapper `__hr_bool_fn_thunk_<name>` for
/// a `Bool`-returning (`i1`) HR function when taken as a first-class function pointer, preventing
/// `i64` vs `i1` ABI mismatch under indirect calls, `hr_array_filter`, and `-O3` devirtualization.
pub(crate) fn get_or_create_bool_fn_thunk<'ctx>(
    cg: &Codegen<'ctx>,
    resolved_fn: &str,
    fn_val: FunctionValue<'ctx>,
) -> Result<FunctionValue<'ctx>, Vec<HrError>> {
    let thunk_name = format!("__hr_bool_fn_thunk_{resolved_fn}");
    if let Some(existing) = cg.module.get_function(&thunk_name) {
        return Ok(existing);
    }
    let orig_ty = fn_val.get_type();
    let param_metas: Vec<inkwell::types::BasicMetadataTypeEnum<'ctx>> = orig_ty
        .get_param_types()
        .into_iter()
        .map(Into::into)
        .collect();
    let thunk_ty = cg.i64_type().fn_type(&param_metas, orig_ty.is_var_arg());
    let thunk_fn = cg
        .module
        .add_function(&thunk_name, thunk_ty, Some(Linkage::Internal));
    crate::codegen::debug_info::attach_uwtable(cg.context, thunk_fn);

    let tb = cg.context.create_builder();
    let entry = cg.context.append_basic_block(thunk_fn, "entry");
    tb.position_at_end(entry);
    let forwarded: Vec<inkwell::values::BasicMetadataValueEnum<'ctx>> =
        thunk_fn.get_params().into_iter().map(Into::into).collect();
    let call = tb
        .build_call(fn_val, &forwarded, "bool_fn_call")
        .map_err(|e| expr_err(format!("bool thunk call failed: {e}")))?;
    let i1_val = call
        .try_as_basic_value()
        .left()
        .unwrap_or_else(|| cg.bool_type().const_int(0, false).into())
        .into_int_value();
    let zext = tb
        .build_int_z_extend(i1_val, cg.i64_type(), "bool_fn_i64")
        .map_err(|e| expr_err(format!("bool thunk zext failed: {e}")))?;
    tb.build_return(Some(&zext))
        .map_err(|e| expr_err(format!("bool thunk ret failed: {e}")))?;
    Ok(thunk_fn)
}

/// Emits `hr_int_array_slice(handle)` and extracts `(ptr, len)`.
/// Returns `(null, 0)` if `hr_int_array_slice` is not declared.
pub(crate) fn emit_int_array_slice_call<'ctx>(
    cg: &Codegen<'ctx>,
    handle: IntValue<'ctx>,
) -> Result<(PointerValue<'ctx>, IntValue<'ctx>), Vec<HrError>> {
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let i64_ty = cg.i64_type();
    let Some(slice_fn) = cg.module.get_function("hr_int_array_slice") else {
        return Ok((ptr_ty.const_null(), i64_ty.const_int(0, false)));
    };
    let call = cg
        .builder
        .build_call(slice_fn, &[handle.into()], "arr_slice")
        .map_err(|e| expr_err(format!("hr_int_array_slice call failed: {e}")))?;
    let sv = call
        .try_as_basic_value()
        .left()
        .ok_or_else(|| expr_err("hr_int_array_slice returned void".to_string()))?
        .into_struct_value();
    let ptr = cg
        .builder
        .build_extract_value(sv, 0, "slice_ptr")
        .map_err(|e| expr_err(format!("extract slice_ptr failed: {e}")))?
        .into_pointer_value();
    let len = cg
        .builder
        .build_extract_value(sv, 1, "slice_len")
        .map_err(|e| expr_err(format!("extract slice_len failed: {e}")))?
        .into_int_value();
    Ok((ptr, len))
}

#[inline]
pub(crate) fn emit_ptr_is_non_null<'ctx>(
    cg: &Codegen<'ctx>,
    ptr: PointerValue<'ctx>,
    label: &str,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    cg.builder
        .build_is_not_null(ptr, label)
        .map_err(|e| expr_err(format!("is_not_null failed: {e}")))
}

/// Fast `#arr` / `arr's len` lowering for statically typed non-`Str` arrays: returns `slice.len`
/// directly on TLS hit, falling back to `hr_array_len(handle)` when shared/promoted.
pub(crate) fn emit_fast_int_array_len<'ctx>(
    cg: &Codegen<'ctx>,
    handle: IntValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    let (ptr, len) = emit_int_array_slice_call(cg, handle)?;
    let is_fast = emit_ptr_is_non_null(cg, ptr, "len_is_fast")?;
    emit_int_array_len_with_slice(
        cg,
        CachedLlvmIntSlice {
            handle,
            ptr,
            len,
            is_fast,
        },
        function,
    )
}

fn emit_int_array_len_with_slice<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmIntSlice<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    let (handle, slice_len, is_fast) = (cached.handle, cached.len, cached.is_fast);
    let entry_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing block in fast len".to_string()))?;
    let slow_bb = cg.context.append_basic_block(function, "arr_len_slow");
    let merge_bb = cg.context.append_basic_block(function, "arr_len_merge");

    cg.builder
        .build_conditional_branch(is_fast, merge_bb, slow_bb)
        .map_err(|e| expr_err(format!("fast len br failed: {e}")))?;

    cg.builder.position_at_end(slow_bb);
    let len_fn = cg
        .module
        .get_function("hr_array_len")
        .ok_or_else(|| expr_err("hr_array_len not declared".to_string()))?;
    let slow_val = cg
        .builder
        .build_call(len_fn, &[handle.into()], "arr_len_fallback")
        .map_err(|e| expr_err(format!("hr_array_len failed: {e}")))?
        .try_as_basic_value()
        .left()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
        .into_int_value();
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("slow len br failed: {e}")))?;

    cg.builder.position_at_end(merge_bb);
    let phi = cg
        .builder
        .build_phi(cg.i64_type(), "arr_len_res")
        .map_err(|e| expr_err(format!("arr_len phi failed: {e}")))?;
    phi.add_incoming(&[(&slice_len, entry_bb), (&slow_val, slow_bb)]);
    Ok(phi.as_basic_value().into_int_value())
}

/// Fast `arr@idx` lowering for statically typed non-`Str` arrays: performs a single unsigned
/// bounds check + direct `i64` load on TLS hit, falling back to `hr_array_get_int` when shared.
pub(crate) fn emit_fast_int_array_get<'ctx>(
    cg: &Codegen<'ctx>,
    handle: IntValue<'ctx>,
    idx: IntValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    let (ptr, len) = emit_int_array_slice_call(cg, handle)?;
    let is_fast = emit_ptr_is_non_null(cg, ptr, "get_is_fast")?;
    emit_int_array_get_with_slice(
        cg,
        CachedLlvmIntSlice {
            handle,
            ptr,
            len,
            is_fast,
        },
        idx,
        function,
    )
}

fn emit_int_array_get_with_slice<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmIntSlice<'ctx>,
    idx: IntValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    let (handle, slice_ptr, slice_len, is_fast) =
        (cached.handle, cached.ptr, cached.len, cached.is_fast);
    let i64_ty = cg.i64_type();

    let fast_bb = cg.context.append_basic_block(function, "arr_get_fast");
    let hit_bb = cg.context.append_basic_block(function, "arr_get_hit");
    let oob_bb = cg.context.append_basic_block(function, "arr_get_oob");
    let slow_bb = cg.context.append_basic_block(function, "arr_get_slow");
    let merge_bb = cg.context.append_basic_block(function, "arr_get_merge");

    cg.builder
        .build_conditional_branch(is_fast, fast_bb, slow_bb)
        .map_err(|e| expr_err(format!("fast get br failed: {e}")))?;

    cg.builder.position_at_end(fast_bb);
    let in_bounds = cg
        .builder
        .build_int_compare(IntPredicate::ULT, idx, slice_len, "arr_get_inb")
        .map_err(|e| expr_err(format!("fast get bounds cmp failed: {e}")))?;
    cg.builder
        .build_conditional_branch(in_bounds, hit_bb, oob_bb)
        .map_err(|e| expr_err(format!("fast get bounds br failed: {e}")))?;

    cg.builder.position_at_end(oob_bb);
    let oob_fn = cg
        .module
        .get_function("hr_oob_panic")
        .ok_or_else(|| expr_err("hr_oob_panic not declared".to_string()))?;
    cg.builder
        .build_call(oob_fn, &[idx.into(), slice_len.into()], "")
        .map_err(|e| expr_err(format!("hr_oob_panic call failed: {e}")))?;
    cg.builder
        .build_unreachable()
        .map_err(|e| expr_err(format!("oob unreachable failed: {e}")))?;

    cg.builder.position_at_end(hit_bb);
    let elem_ptr = unsafe {
        cg.builder
            .build_in_bounds_gep(i64_ty, slice_ptr, &[idx], "arr_get_ptr")
    }
    .map_err(|e| expr_err(format!("fast get GEP failed: {e}")))?;
    let fast_val = cg
        .builder
        .build_load(i64_ty, elem_ptr, "arr_get_val")
        .map_err(|e| expr_err(format!("fast get load failed: {e}")))?
        .into_int_value();
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("fast get merge br failed: {e}")))?;

    cg.builder.position_at_end(slow_bb);
    let get_fn = cg
        .module
        .get_function("hr_array_get_int")
        .ok_or_else(|| expr_err("hr_array_get_int not declared".to_string()))?;
    let slow_val = cg
        .builder
        .build_call(get_fn, &[handle.into(), idx.into()], "arr_get_fallback")
        .map_err(|e| expr_err(format!("hr_array_get_int failed: {e}")))?
        .try_as_basic_value()
        .left()
        .unwrap_or_else(|| i64_ty.const_int(0, false).into())
        .into_int_value();
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("slow get merge br failed: {e}")))?;

    cg.builder.position_at_end(merge_bb);
    let phi = cg
        .builder
        .build_phi(i64_ty, "arr_elem")
        .map_err(|e| expr_err(format!("arr_get phi failed: {e}")))?;
    phi.add_incoming(&[(&fast_val, hit_bb), (&slow_val, slow_bb)]);
    Ok(phi.as_basic_value().into_int_value())
}

/// Fast `arr@idx ~> val` lowering for integer/word array element assignment.
pub(crate) fn emit_fast_int_array_set<'ctx>(
    cg: &Codegen<'ctx>,
    handle: IntValue<'ctx>,
    idx: IntValue<'ctx>,
    val_word: IntValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let (ptr, len) = emit_int_array_slice_call(cg, handle)?;
    let is_fast = emit_ptr_is_non_null(cg, ptr, "set_is_fast")?;
    emit_int_array_set_with_slice(
        cg,
        CachedLlvmIntSlice {
            handle,
            ptr,
            len,
            is_fast,
        },
        idx,
        val_word,
        function,
    )
}

fn emit_int_array_set_with_slice<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmIntSlice<'ctx>,
    idx: IntValue<'ctx>,
    val_word: IntValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let (handle, slice_ptr, slice_len, is_fast) =
        (cached.handle, cached.ptr, cached.len, cached.is_fast);
    let i64_ty = cg.i64_type();

    let fast_bb = cg.context.append_basic_block(function, "arr_set_fast");
    let hit_bb = cg.context.append_basic_block(function, "arr_set_hit");
    let oob_bb = cg.context.append_basic_block(function, "arr_set_oob");
    let slow_bb = cg.context.append_basic_block(function, "arr_set_slow");
    let done_bb = cg.context.append_basic_block(function, "arr_set_done");

    cg.builder
        .build_conditional_branch(is_fast, fast_bb, slow_bb)
        .map_err(|e| expr_err(format!("fast set br failed: {e}")))?;

    cg.builder.position_at_end(fast_bb);
    let in_bounds = cg
        .builder
        .build_int_compare(IntPredicate::ULT, idx, slice_len, "arr_set_inb")
        .map_err(|e| expr_err(format!("fast set bounds cmp failed: {e}")))?;
    cg.builder
        .build_conditional_branch(in_bounds, hit_bb, oob_bb)
        .map_err(|e| expr_err(format!("fast set bounds br failed: {e}")))?;

    cg.builder.position_at_end(oob_bb);
    let oob_fn = cg
        .module
        .get_function("hr_oob_panic")
        .ok_or_else(|| expr_err("hr_oob_panic not declared".to_string()))?;
    cg.builder
        .build_call(oob_fn, &[idx.into(), slice_len.into()], "")
        .map_err(|e| expr_err(format!("hr_oob_panic call failed: {e}")))?;
    cg.builder
        .build_unreachable()
        .map_err(|e| expr_err(format!("oob unreachable failed: {e}")))?;

    cg.builder.position_at_end(hit_bb);
    let elem_ptr = unsafe {
        cg.builder
            .build_in_bounds_gep(i64_ty, slice_ptr, &[idx], "arr_set_ptr")
    }
    .map_err(|e| expr_err(format!("fast set GEP failed: {e}")))?;
    cg.builder
        .build_store(elem_ptr, val_word)
        .map_err(|e| expr_err(format!("fast set store failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("fast set done br failed: {e}")))?;

    cg.builder.position_at_end(slow_bb);
    let set_fn = cg
        .module
        .get_function("hr_array_set_int")
        .ok_or_else(|| expr_err("hr_array_set_int not declared".to_string()))?;
    cg.builder
        .build_call(set_fn, &[handle.into(), idx.into(), val_word.into()], "")
        .map_err(|e| expr_err(format!("hr_array_set_int failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("slow set done br failed: {e}")))?;

    cg.builder.position_at_end(done_bb);
    Ok(())
}
