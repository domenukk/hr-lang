//! Boxed-element array construction, in-place overwrite, loop-scoped slice hoisting,
//! and O(1) geometric owned-string append lowering for LLVM codegen.

use inkwell::{
    module::Linkage,
    values::{BasicValue, BasicValueEnum, FunctionValue, IntValue, PointerValue},
    AddressSpace, IntPredicate,
};

use super::{
    super::{
        super::{coerce_to_i64, result_type},
        deref_refs_for_value, resolve_codegen_alias, unwrap_ref_type,
    },
    emit_cached_int_array_get, emit_cached_int_array_set, emit_fast_int_array_get,
    emit_fast_int_array_set, emit_int_array_slice_call, emit_ptr_is_non_null, expr_err,
    fn_body_preserves_param_slice, fn_expr_invariant, CachedLlvmIntSlice, Codegen,
};
use crate::{
    ast::{types::HrType, Expr, Stmt},
    error::HrError,
};

/// Lowers `acc ~> acc o_o r1 [o_o r2 ...]` via `hr_str_append_owned` for amortized `O(1)`
/// geometric string growth, copying `.rodata` seeds cleanly when `baggage_flag == 0`.
pub(crate) fn try_compile_llvm_str_append_assign<'ctx>(
    cg: &mut Codegen<'ctx>,
    target: &Expr,
    value: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    if !cg.standalone_exe && !cg.is_jit && cg.has_freestanding_mmio {
        return Ok(None);
    }
    let Some(append_fn) = cg.module.get_function("hr_str_append_owned") else {
        return Ok(None);
    };
    let Expr::Ident { name, .. } = target else {
        return Ok(None);
    };
    let Some(terms) = crate::middle::collect_str_append_spine(name, value) else {
        return Ok(None);
    };
    let resolved_name = cg.resolve_var_name(name);
    let Some(&acc_slot) = cg.variables.get(&resolved_name) else {
        return Ok(None);
    };
    let Some(var_hr) = cg.var_hr_types.get(&resolved_name).cloned() else {
        return Ok(None);
    };
    if *resolve_codegen_alias(cg, &var_hr) != HrType::Str {
        return Ok(None);
    }
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let flag_slot = cg.baggage_flags.get(&resolved_name).copied();
    let mut last_ptr = ptr_ty.const_null();

    for rhs_expr in terms {
        let rhs_ty = super::super::infer_hr_type(cg, rhs_expr);
        let rhs_raw = super::super::compile_expr(cg, rhs_expr, function)?;
        let rhs_str = super::super::coerce_typed_to_string_ptr(cg, rhs_raw, rhs_ty.as_ref())?
            .into_pointer_value();
        let cur_acc = cg
            .builder
            .build_load(ptr_ty, acc_slot, "append_acc")
            .map_err(|e| expr_err(format!("load append acc failed: {e}")))?
            .into_pointer_value();
        let is_owned: IntValue<'ctx> = if let Some(fslot) = flag_slot {
            let b = cg
                .builder
                .build_load(cg.bool_type(), fslot, "append_owned_b")
                .map_err(|e| expr_err(format!("load append flag failed: {e}")))?
                .into_int_value();
            cg.builder
                .build_int_z_extend(b, cg.i64_type(), "append_owned_i64")
                .map_err(|e| expr_err(format!("zext append flag failed: {e}")))?
        } else {
            let owned = cg
                .static_ownership
                .get(&resolved_name)
                .is_none_or(|s| *s == crate::middle::OwnershipState::Owned);
            cg.i64_type().const_int(u64::from(owned), false)
        };
        let append_args = super::CachedStrAppendArgs {
            resolved_name: &resolved_name,
            rhs_expr,
            rhs_str,
            flag_slot,
            is_owned,
            append_fn,
            function,
        };
        let new_ptr =
            if let Some(cached_ptr) = super::try_emit_llvm_cached_str_append(cg, &append_args)? {
                cached_ptr
            } else {
                let p = cg
                    .builder
                    .build_call(
                        append_fn,
                        &[cur_acc.into(), is_owned.into(), rhs_str.into()],
                        "appended_str",
                    )
                    .map_err(|e| expr_err(format!("hr_str_append_owned call failed: {e}")))?
                    .try_as_basic_value()
                    .basic()
                    .unwrap_or_else(|| ptr_ty.const_null().into())
                    .into_pointer_value();
                cg.builder
                    .build_store(acc_slot, p)
                    .map_err(|e| expr_err(format!("store appended acc failed: {e}")))?;
                if let Some(fslot) = flag_slot {
                    cg.builder
                        .build_store(fslot, cg.bool_type().const_int(1, false))
                        .map_err(|e| expr_err(format!("store append flag failed: {e}")))?;
                }
                p
            };
        cg.static_ownership
            .insert(resolved_name.clone(), crate::middle::OwnershipState::Owned);
        crate::codegen::stmt::emit_temp_cleanup(cg)?;
        last_ptr = new_ptr;
    }

    Ok(Some(last_ptr.into()))
}

/// Computes `max(sizeof(st), 1)` as an `i64` for a heap-boxed aggregate array element type.
pub(crate) fn compute_boxed_elem_size<'ctx>(
    cg: &Codegen<'ctx>,
    elem_ty: Option<&crate::ast::types::HrType>,
) -> Result<Option<IntValue<'ctx>>, Vec<HrError>> {
    if !cg.standalone_exe && !cg.is_jit && cg.has_freestanding_mmio {
        return Ok(None);
    }
    if cg.module.get_function("hr_array_new_boxed").is_none() {
        return Ok(None);
    }
    let Some(ty) = elem_ty else {
        return Ok(None);
    };
    let Some(st) = crate::codegen::stmt::lookup_boxed_aggregate_llvm_ty(cg, ty) else {
        return Ok(None);
    };
    let Some(raw_sz) = st.size_of() else {
        return Ok(None);
    };
    let one = cg.i64_type().const_int(1, false);
    let is_zero = cg
        .builder
        .build_int_compare(
            IntPredicate::EQ,
            raw_sz,
            cg.i64_type().const_int(0, false),
            "box_sz_z",
        )
        .map_err(|e| expr_err(format!("box size cmp failed: {e}")))?;
    let clamped = cg
        .builder
        .build_select(is_zero, one, raw_sz, "box_elem_sz")
        .map_err(|e| expr_err(format!("box size select failed: {e}")))?
        .into_int_value();
    Ok(Some(clamped))
}

/// Bulk-constructs an integer/boxed array `[e0, e1, ...]` via `hr_array_from_ints` or
/// `hr_array_from_boxed` (backing all-constant scalar literals with an immutable `.rodata` global).
pub(crate) fn emit_bulk_int_array_lit<'ctx>(
    cg: &mut Codegen<'ctx>,
    words: &[IntValue<'ctx>],
    boxed_elem_size: Option<IntValue<'ctx>>,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let i64_ty = cg.i64_type();
    if words.is_empty() {
        if let Some(elem_sz) = boxed_elem_size {
            let new_boxed = cg
                .module
                .get_function("hr_array_new_boxed")
                .ok_or_else(|| expr_err("hr_array_new_boxed not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(new_boxed, &[elem_sz.into()], "arr_new_boxed")
                .map_err(|e| expr_err(format!("hr_array_new_boxed failed: {e}")))?;
            return Ok(call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| i64_ty.const_int(0, false).into()));
        }
        let new_fn = cg
            .module
            .get_function("hr_array_new_int")
            .ok_or_else(|| expr_err("hr_array_new_int not declared".to_string()))?;
        let call = cg
            .builder
            .build_call(new_fn, &[], "arr_new")
            .map_err(|e| expr_err(format!("hr_array_new_int failed: {e}")))?;
        return Ok(call
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| i64_ty.const_int(0, false).into()));
    }

    let count = words.len();
    let arr_ty = i64_ty.array_type(count as u32);
    let all_const = boxed_elem_size.is_none() && words.iter().all(|w| w.is_const());

    let buf_ptr: PointerValue<'ctx> = if all_const {
        let const_arr = i64_ty.const_array(words);
        let gname = format!("__hr_const_iarr_{}", cg.get_unique_id());
        let gv = cg
            .module
            .add_global(arr_ty, Some(AddressSpace::default()), &gname);
        gv.set_linkage(Linkage::Private);
        gv.set_constant(true);
        gv.set_unnamed_addr(true);
        gv.set_initializer(&const_arr);
        gv.as_pointer_value()
    } else {
        let buf = cg.create_entry_alloca(function, "arr_lit_buf", arr_ty.into());
        let zero = i64_ty.const_int(0, false);
        for (i, &w) in words.iter().enumerate() {
            let idx = i64_ty.const_int(i as u64, false);
            let slot = unsafe {
                cg.builder
                    .build_in_bounds_gep(arr_ty, buf, &[zero, idx], "arr_lit_slot")
            }
            .map_err(|e| expr_err(format!("arr_lit GEP failed: {e}")))?;
            cg.builder
                .build_store(slot, w)
                .map_err(|e| expr_err(format!("arr_lit store failed: {e}")))?;
        }
        buf
    };

    let len_val = i64_ty.const_int(count as u64, false);
    let call = if let Some(elem_sz) = boxed_elem_size {
        let from_boxed = cg
            .module
            .get_function("hr_array_from_boxed")
            .ok_or_else(|| expr_err("hr_array_from_boxed not declared".to_string()))?;
        cg.builder
            .build_call(
                from_boxed,
                &[buf_ptr.into(), len_val.into(), elem_sz.into()],
                "arr_from_boxed",
            )
            .map_err(|e| expr_err(format!("hr_array_from_boxed failed: {e}")))?
    } else {
        let from_fn = cg
            .module
            .get_function("hr_array_from_ints")
            .ok_or_else(|| expr_err("hr_array_from_ints not declared".to_string()))?;
        cg.builder
            .build_call(from_fn, &[buf_ptr.into(), len_val.into()], "arr_from_ints")
            .map_err(|e| expr_err(format!("hr_array_from_ints failed: {e}")))?
    };
    Ok(call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| i64_ty.const_int(0, false).into()))
}

/// Overwrites a boxed aggregate element `arr@idx ~> struct_val` directly inside its existing heap
/// slot (running `Crashout::on_crashout` first when needed) with zero `malloc` or `free`.
pub(crate) fn emit_inplace_boxed_array_set<'ctx>(
    cg: &mut Codegen<'ctx>,
    cached_or_handle: Result<CachedLlvmIntSlice<'ctx>, IntValue<'ctx>>,
    idx: IntValue<'ctx>,
    val: inkwell::values::StructValue<'ctx>,
    elem_ty: &crate::ast::types::HrType,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let existing = match cached_or_handle {
        Ok(cached) => emit_cached_int_array_get(cg, cached, idx, function)?,
        Err(handle) => emit_fast_int_array_get(cg, handle, idx, function)?,
    };
    let is_non_null = cg
        .builder
        .build_int_compare(
            IntPredicate::NE,
            existing,
            cg.i64_type().const_int(0, false),
            "box_slot_live",
        )
        .map_err(|e| expr_err(format!("box slot non-null cmp failed: {e}")))?;
    let inplace_bb = cg.context.append_basic_block(function, "arr_box_inplace");
    let fresh_bb = cg.context.append_basic_block(function, "arr_box_fresh");
    let done_bb = cg.context.append_basic_block(function, "arr_box_done");
    cg.builder
        .build_conditional_branch(is_non_null, inplace_bb, fresh_bb)
        .map_err(|e| expr_err(format!("box inplace br failed: {e}")))?;

    cg.builder.position_at_end(inplace_bb);
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let box_ptr = cg
        .builder
        .build_int_to_ptr(existing, ptr_ty, "arr_box_ptr")
        .map_err(|e| expr_err(format!("box inttoptr failed: {e}")))?;
    let resolved_elem = resolve_codegen_alias(cg, elem_ty).clone();
    if let crate::ast::types::HrType::Named(ref sname) = resolved_elem {
        if cg.crashout_types.contains(sname) {
            let mangled = format!("{sname}_{}", crate::lexer::token::METHOD_ON_CRASHOUT);
            if let Some(exit_fn) = cg.functions.get(&mangled).copied() {
                let first_arg: inkwell::values::BasicMetadataValueEnum<'ctx> = if exit_fn
                    .get_type()
                    .get_param_types()
                    .first()
                    .is_some_and(|t| t.is_pointer_type())
                {
                    box_ptr.into()
                } else {
                    let old_sv = cg
                        .builder
                        .build_load(val.get_type(), box_ptr, "old_crashout_elem")
                        .map_err(|e| expr_err(format!("load old crashout elem failed: {e}")))?;
                    old_sv.into()
                };
                cg.builder
                    .build_call(exit_fn, &[first_arg], "elem_crashout")
                    .map_err(|e| expr_err(format!("elem crashout call failed: {e}")))?;
            }
        }
    }
    cg.builder
        .build_store(box_ptr, val)
        .map_err(|e| expr_err(format!("box inplace store failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("box inplace done br failed: {e}")))?;

    cg.builder.position_at_end(fresh_bb);
    let fresh_word = crate::codegen::box_struct_value_to_i64(cg, val)?;
    match cached_or_handle {
        Ok(cached) => emit_cached_int_array_set(cg, cached, idx, fresh_word, function)?,
        Err(handle) => emit_fast_int_array_set(cg, handle, idx, fresh_word, function)?,
    }
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("box fresh done br failed: {e}")))?;

    cg.builder.position_at_end(done_bb);
    Ok(())
}

/// Hoists `{ ptr, len }` slices into `cg.cached_int_slices` for the duration of a single loop for
/// any in-scope local `[T]` / `&[T]` array whose handle and length are invariant across the loop.
pub(crate) fn enter_loop_cached_slices<'ctx>(
    cg: &mut Codegen<'ctx>,
    cond: Option<&Expr>,
    body: &[Stmt],
    _function: FunctionValue<'ctx>,
) -> Result<Vec<String>, Vec<HrError>> {
    if cg.module.get_function("hr_int_array_slice").is_none() {
        return Ok(Vec::new());
    }
    let mut candidates: Vec<String> = cg
        .var_hr_types
        .iter()
        .filter_map(|(name, ty)| {
            if cg.cached_int_slices.contains_key(name) || !cg.variables.contains_key(name) {
                return None;
            }
            let base = unwrap_ref_type(cg, ty.clone());
            let crate::ast::types::HrType::Array(inner) = base else {
                return None;
            };
            let elem = resolve_codegen_alias(cg, &inner);
            if matches!(
                elem,
                crate::ast::types::HrType::Str | crate::ast::types::HrType::Void
            ) {
                return None;
            }
            let used = body.iter().any(|s| stmt_uses_array_name(s, name))
                || cond.is_some_and(|c| crate::middle::expr_mentions_ident(c, name));
            if !used {
                return None;
            }
            let cond_ok = cond.is_none_or(|c| fn_expr_invariant(c, "", name));
            if cond_ok && fn_body_preserves_param_slice("", name, body) {
                Some(name.clone())
            } else {
                None
            }
        })
        .collect();
    candidates.sort();
    let mut inserted = Vec::with_capacity(candidates.len());
    for name in candidates {
        let Some(&slot_ptr) = cg.variables.get(&name) else {
            continue;
        };
        let Some(&slot_ty) = cg.var_types.get(&name) else {
            continue;
        };
        let var_hr = cg.var_hr_types.get(&name).cloned();
        let raw_val = cg
            .builder
            .build_load(slot_ty, slot_ptr, "loop_slice_val")
            .map_err(|e| expr_err(format!("load local for loop slice cache failed: {e}")))?;
        let (deref_v, _) = deref_refs_for_value(cg, raw_val, var_hr)?;
        let handle = coerce_to_i64(cg, deref_v)?;
        let (ptr, len) = emit_int_array_slice_call(cg, handle)?;
        let is_fast = emit_ptr_is_non_null(cg, ptr, "loop_slice_fast")?;
        cg.cached_int_slices.insert(
            name.clone(),
            CachedLlvmIntSlice {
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

pub(crate) fn exit_loop_cached_slices(cg: &mut Codegen<'_>, inserted: Vec<String>) {
    for name in inserted {
        cg.cached_int_slices.remove(&name);
    }
}

fn stmt_uses_array_name(stmt: &Stmt, target: &str) -> bool {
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
                || then_body.iter().any(|s| stmt_uses_array_name(s, target))
                || else_if_clauses.iter().any(|(c, b)| {
                    crate::middle::expr_mentions_ident(c, target)
                        || b.iter().any(|s| stmt_uses_array_name(s, target))
                })
                || else_body
                    .as_ref()
                    .is_some_and(|b| b.iter().any(|s| stmt_uses_array_name(s, target)))
        }
        Stmt::While {
            condition, body, ..
        } => {
            crate::middle::expr_mentions_ident(condition, target)
                || body.iter().any(|s| stmt_uses_array_name(s, target))
        }
        Stmt::For { iterable, body, .. } => {
            crate::middle::expr_mentions_ident(iterable, target)
                || body.iter().any(|s| stmt_uses_array_name(s, target))
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            body.iter().any(|s| stmt_uses_array_name(s, target))
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            crate::middle::expr_mentions_ident(scrutinee, target)
                || arms
                    .iter()
                    .any(|a| a.body.iter().any(|s| stmt_uses_array_name(s, target)))
        }
        _ => false,
    }
}

/// Emits single-call `hr_array_try_pop_int(handle)` returning `{ tag, payload }`.
pub(crate) fn emit_fast_int_array_try_pop<'ctx>(
    cg: &Codegen<'ctx>,
    handle: IntValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let pop_fn = cg
        .module
        .get_function("hr_array_try_pop_int")
        .ok_or_else(|| expr_err("hr_array_try_pop_int not declared".to_string()))?;
    let call = cg
        .builder
        .build_call(pop_fn, &[handle.into()], "arr_try_pop")
        .map_err(|e| expr_err(format!("hr_array_try_pop_int failed: {e}")))?;
    Ok(call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| result_type(cg).const_zero().as_basic_value_enum()))
}

/// Conservatively checks whether `body` could resize, clear, free, promote, or alias-mutate the
/// integer array iterated by `grind var <-- iterable` (allowing hoisting `(slice.ptr, slice.len)`
/// across the whole loop only when guaranteed invariant).
pub(crate) fn loop_body_preserves_int_slice(iterable: &Expr, body: &[Stmt]) -> bool {
    let iter_name = match iterable {
        Expr::Ident { name, .. } => Some(name.as_str()),
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => match value.as_ref() {
            Expr::Ident { name, .. } => Some(name.as_str()),
            _ => return false,
        },
        Expr::ArrayLit { .. } => None,
        _ => return false,
    };
    body.iter().all(|s| stmt_preserves_slice(s, iter_name))
}

fn stmt_preserves_slice(stmt: &Stmt, iter_name: Option<&str>) -> bool {
    match stmt {
        Stmt::VarDecl { value, .. } | Stmt::ConstDecl { value, .. } => {
            expr_preserves_slice(value, iter_name)
        }
        Stmt::Assignment { target, value, .. } => {
            if let Some(n) = iter_name {
                if matches!(target.as_ref(), Expr::Ident { name, .. } if name == n) {
                    return false;
                }
            }
            expr_preserves_slice(target, iter_name) && expr_preserves_slice(value, iter_name)
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            expr_preserves_slice(expr, iter_name)
        }
        Stmt::Return { value, .. } => value
            .as_ref()
            .is_none_or(|e| expr_preserves_slice(e, iter_name)),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            expr_preserves_slice(condition, iter_name)
                && then_body.iter().all(|s| stmt_preserves_slice(s, iter_name))
                && else_if_clauses.iter().all(|(c, b)| {
                    expr_preserves_slice(c, iter_name)
                        && b.iter().all(|s| stmt_preserves_slice(s, iter_name))
                })
                && else_body
                    .as_ref()
                    .is_none_or(|b| b.iter().all(|s| stmt_preserves_slice(s, iter_name)))
        }
        Stmt::While {
            condition, body, ..
        } => {
            expr_preserves_slice(condition, iter_name)
                && body.iter().all(|s| stmt_preserves_slice(s, iter_name))
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            body.iter().all(|s| stmt_preserves_slice(s, iter_name))
        }
        Stmt::For { iterable, body, .. } => {
            expr_preserves_slice(iterable, iter_name)
                && body.iter().all(|s| stmt_preserves_slice(s, iter_name))
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            expr_preserves_slice(scrutinee, iter_name)
                && arms
                    .iter()
                    .all(|a| a.body.iter().all(|s| stmt_preserves_slice(s, iter_name)))
        }
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Ghosted { .. } => true,
        Stmt::Destructure { value, .. } => expr_preserves_slice(value, iter_name),
        Stmt::ReadIn { target, .. } => iter_name.is_none_or(|n| target != n),
    }
}

fn expr_mentions_ident(expr: &Expr, target: &str) -> bool {
    match expr {
        Expr::Ident { name, .. } => name == target,
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } | Expr::Deref { value, .. } => {
            expr_mentions_ident(value, target)
        }
        _ => false,
    }
}

fn expr_preserves_slice(expr: &Expr, iter_name: Option<&str>) -> bool {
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
        // Spawning a thread flushes TLS handles into global REGISTRY.
        Expr::SideQuest { .. } => false,
        Expr::Loot { handle, .. } => expr_preserves_slice(handle, iter_name),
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
        } => expr_preserves_slice(operand, iter_name),
        Expr::RefMut { value, .. } => {
            iter_name.is_none_or(|n| !expr_mentions_ident(value, n))
                && expr_preserves_slice(value, iter_name)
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
        } => expr_preserves_slice(left, iter_name) && expr_preserves_slice(right, iter_name),
        Expr::Yeet {
            collection, value, ..
        } => {
            iter_name.is_none_or(|n| !expr_mentions_ident(collection, n))
                && expr_preserves_slice(collection, iter_name)
                && expr_preserves_slice(value, iter_name)
        }
        Expr::Withdraw { collection, .. } => {
            iter_name.is_none_or(|n| !expr_mentions_ident(collection, n))
                && expr_preserves_slice(collection, iter_name)
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            if let Some(n) = iter_name {
                if expr_mentions_ident(receiver, n)
                    && !matches!(method.as_str(), "len" | "is_empty" | "contains" | "join")
                {
                    return false;
                }
            }
            // User-defined or unknown methods could spawn threads or mutate captured/passed arrays.
            let known_safe_method = matches!(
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
            );
            known_safe_method
                && expr_preserves_slice(receiver, iter_name)
                && args.iter().all(|a| expr_preserves_slice(a, iter_name))
        }
        // Arbitrary function/closure calls could call `thread::spawn` or mutate aliased handles;
        // allow pure `math::*`, `str::*`, `fmt::*` stdlib calls.
        Expr::Call { callee, args, .. } => {
            let is_pure_stdlib = matches!(
                callee.as_ref(),
                Expr::PathExpr { segments, .. }
                    if segments.len() == 2
                        && matches!(segments[0].as_str(), "math" | "str" | "fmt" | "time")
            );
            is_pure_stdlib && args.iter().all(|a| expr_preserves_slice(a, iter_name))
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            elements.iter().all(|e| expr_preserves_slice(e, iter_name))
        }
        Expr::StructLit { fields, .. } => fields
            .iter()
            .all(|(_, e)| expr_preserves_slice(e, iter_name)),
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .all(|(k, v)| expr_preserves_slice(k, iter_name) && expr_preserves_slice(v, iter_name)),
        Expr::StringInterpolation { parts, .. } => parts.iter().all(|p| match p {
            crate::ast::StringPart::Literal(_) => true,
            crate::ast::StringPart::Expr(e) => expr_preserves_slice(e, iter_name),
        }),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            expr_preserves_slice(condition, iter_name)
                && then_body.iter().all(|s| stmt_preserves_slice(s, iter_name))
                && else_body.iter().all(|s| stmt_preserves_slice(s, iter_name))
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            expr_preserves_slice(scrutinee, iter_name)
                && arms
                    .iter()
                    .all(|a| a.body.iter().all(|s| stmt_preserves_slice(s, iter_name)))
        }
    }
}
