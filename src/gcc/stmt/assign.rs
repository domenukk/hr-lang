//! Assignment, aggregate field ownership preparation, struct string formatting,
//! and value-position range array construction for the GCC (`libgccjit`) frontend.

use super::{emit_single_cleanup, stmt_err};
use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
    gcc::{
        expr::{compile_expr, infer_hr_type, resolve_lvalue},
        ffi::{GccJitBinaryOp, GccJitComparison, GccJitFunction},
        runtime::infer_ownership,
        GccCodegen, GccVal, GccValKind,
    },
    middle::OwnershipState,
};

pub(crate) fn prepare_gcc_aggregate_field_value(
    cg: &mut GccCodegen,
    field_expr: &Expr,
    mut field_val: GccVal,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if field_val.kind == GccValKind::Str && cg.functions.contains_key("hr_str_dup") {
        match field_expr {
            Expr::StringLit { .. } | Expr::TemplateLit { .. } => return Ok(field_val),
            Expr::Ident { name, .. } => {
                let resolved = cg.resolve_var_name(name);
                if !cg.locals.contains_key(&resolved)
                    && (cg.globals.contains_key(&resolved)
                        || cg.global_const_strs.contains_key(&resolved))
                {
                    return Ok(field_val);
                }
                return cg.consume_gcc_str_as_owned(name, field_val, func);
            }
            other => {
                if matches!(
                    infer_ownership(other),
                    OwnershipState::Borrowed | OwnershipState::Ghosted
                ) {
                    field_val.rval = cg.emit_call("hr_str_dup", &[field_val.rval])?;
                }
                return Ok(field_val);
            }
        }
    }
    cg.check_and_emit_move_ghosting(field_expr);
    Ok(field_val)
}

pub(super) fn compile_assignment(
    cg: &mut GccCodegen,
    target: &Expr,
    value: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if let Some(appended) =
        crate::gcc::fast_array::try_compile_gcc_str_append_assign(cg, target, value, func)?
    {
        return Ok(appended);
    }
    let expected_ty = infer_hr_type(cg, target);
    let val = crate::gcc::expr::compile_expr_with_expected(cg, value, expected_ty.as_ref(), func)?;
    match target {
        Expr::Ident { name, .. } => {
            let resolved = cg.resolve_var_name(name);
            if matches!(value, Expr::Ident { name: rhs_n, .. } if cg.resolve_var_name(rhs_n) == resolved)
            {
                return Ok(val);
            }
            if let Some(&local) = cg.locals.get(&resolved) {
                let (var_ty, var_kind) = match cg.local_types.get(&resolved).cloned() {
                    Some(pair) => pair,
                    None => (cg.i64_ty, GccValKind::Int),
                };
                let local_hr = cg.local_hr_types.get(&resolved).cloned();
                if let Some(ref hr_ty) = local_hr {
                    if !crate::middle::has_plot_armor(hr_ty) {
                        emit_single_cleanup(cg, &resolved, hr_ty, func)?;
                    }
                }
                let dst_flag = cg.baggage_flags.get(&resolved).copied();
                let src_dyn_flag = cg.load_gcc_source_baggage_flag(value, func);
                let mut rhs_val = val.clone();
                let mut consumed_str = false;
                if dst_flag.is_none()
                    && src_dyn_flag.is_some()
                    && matches!(
                        local_hr
                            .as_ref()
                            .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t.clone())),
                        Some(HrType::Str)
                    )
                {
                    if let Expr::Ident { name: src_name, .. } = value {
                        rhs_val = cg.consume_gcc_str_as_owned(src_name, rhs_val, func)?;
                        consumed_str = true;
                    }
                }
                let coerced = cg.coerce_to_type(rhs_val, var_ty, &var_kind);
                cg.emit_assign(local, coerced);
                let new_own = if consumed_str {
                    OwnershipState::Owned
                } else {
                    local_hr
                        .as_ref()
                        .map_or(OwnershipState::Owned, |t| cg.infer_var_ownership(t, value))
                };
                let next_flag =
                    src_dyn_flag.unwrap_or_else(|| cg.const_bool(new_own == OwnershipState::Owned));
                cg.static_ownership.insert(resolved, new_own);
                if !consumed_str {
                    cg.check_and_emit_move_ghosting(value);
                }
                if let Some(flag) = dst_flag {
                    cg.emit_assign(flag, next_flag);
                }
                return Ok(val);
            }
            if let Some(&glob) = cg.globals.get(&resolved) {
                let (g_ty, g_kind) = match cg.global_types.get(&resolved).cloned() {
                    Some(pair) => pair,
                    None => (cg.i64_ty, GccValKind::Int),
                };
                cg.emit_assign(glob, cg.coerce_to_type(val.clone(), g_ty, &g_kind));
                return Ok(val);
            }
            Err(stmt_err(format!(
                "Assignment target '{name}' not found in scope"
            )))
        }
        Expr::FieldAccess { .. } | Expr::Deref { .. } => match resolve_lvalue(cg, target, func) {
            Ok((lval, field_ty, field_kind)) => {
                let prepared = prepare_gcc_aggregate_field_value(cg, value, val.clone(), func)?;
                let coerced = cg.coerce_to_type(prepared, field_ty, &field_kind);
                cg.emit_assign(lval, coerced);
                Ok(val)
            }
            Err(_not_lval) => {
                if let Expr::FieldAccess { object, field, .. } = target {
                    let obj_ty = infer_hr_type(cg, object);
                    let unwrapped_obj = obj_ty
                        .as_ref()
                        .map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t.clone()));
                    if matches!(unwrapped_obj, Some(HrType::Tuple(_))) {
                        let tuple_idx = field.parse::<i64>().map_err(|parse_err| {
                            stmt_err(format!(
                                "Invalid numeric tuple field '{field}': {parse_err}"
                            ))
                        })?;
                        if tuple_idx < 0 {
                            return Err(stmt_err(format!("Negative tuple field index '{field}'")));
                        }
                        let raw_tup = compile_expr(cg, object, func)?;
                        let tup_val = crate::gcc::expr_calls::deref_gcc_refs(cg, raw_tup, obj_ty);
                        let tup_i64 = cg.coerce_to_i64(tup_val);
                        let idx_i64 = cg.const_i64(tuple_idx);
                        let prepared =
                            prepare_gcc_aggregate_field_value(cg, value, val.clone(), func)?;
                        if prepared.kind == GccValKind::Str {
                            cg.emit_void_call(
                                "hr_array_set_str",
                                &[tup_i64, idx_i64, prepared.rval],
                            )?;
                        } else {
                            let word_i64 = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, prepared);
                            crate::gcc::fast_array::emit_gcc_fast_int_array_set(
                                cg, tup_i64, idx_i64, word_i64, func,
                            )?;
                        }
                        return Ok(val);
                    }
                    let handle_val = compile_expr(cg, object, func)?;
                    let handle_i64 = cg.coerce_to_i64(handle_val);
                    let field_str = cg.const_str(field);
                    let prepared = prepare_gcc_aggregate_field_value(cg, value, val.clone(), func)?;
                    let val_i64 = cg.coerce_to_i64(prepared);
                    cg.emit_void_call("hr_struct_set_field", &[handle_i64, field_str, val_i64])?;
                    return Ok(val);
                }
                Err(stmt_err(format!(
                    "Failed to resolve dereference assignment target: {target:?}"
                )))
            }
        },
        Expr::Index { object, index, .. } => {
            if let Some(name) = crate::middle::peel_deref_ident(object) {
                if let Some(&cached) = cg.cached_int_slices.get(name) {
                    let effective_index = match &**index {
                        Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                        other => other,
                    };
                    let idx_val = compile_expr(cg, effective_index, func)?;
                    let idx_i64 = cg.coerce_to_i64(idx_val);
                    if matches!(
                        val.kind,
                        GccValKind::Struct(_) | GccValKind::ResultPair | GccValKind::InlineEnum(_)
                    ) {
                        if let Some(elem_ty) = cg
                            .local_hr_types
                            .get(name)
                            .map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t.clone()))
                            .and_then(|t| match t {
                                HrType::Array(inner) => Some(*inner),
                                _ => None,
                            })
                        {
                            cg.check_and_emit_move_ghosting(value);
                            crate::gcc::fast_array::emit_gcc_inplace_boxed_array_set(
                                cg,
                                Ok(cached),
                                idx_i64,
                                val.clone(),
                                &elem_ty,
                                func,
                            )?;
                            return Ok(val);
                        }
                    }
                    let val_i64 = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, val.clone());
                    cg.check_and_emit_move_ghosting(value);
                    crate::gcc::fast_array::emit_gcc_cached_int_array_set(
                        cg, cached, idx_i64, val_i64, func,
                    )?;
                    return Ok(val);
                }
            }
            let obj_ty = infer_hr_type(cg, object);
            let resolved_obj = obj_ty
                .as_ref()
                .map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t.clone()));
            let raw_arr = compile_expr(cg, object, func)?;
            let arr_val = crate::gcc::expr_calls::deref_gcc_refs(cg, raw_arr, obj_ty);
            let effective_index = match &**index {
                Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                other => other,
            };
            let idx_ty = infer_hr_type(cg, effective_index);
            let val_ty = infer_hr_type(cg, value);
            let raw_idx = compile_expr(cg, effective_index, func)?;
            let idx_val = crate::gcc::expr_calls::deref_gcc_refs(cg, raw_idx, idx_ty.clone());
            let arr_i64 = cg.coerce_to_i64(arr_val);
            if let Some(HrType::HashMap(ref k_ty, ref v_ty)) = resolved_obj {
                let eff_k = (**k_ty != HrType::Void)
                    .then_some(k_ty.as_ref())
                    .or(idx_ty.as_ref());
                let eff_v = (**v_ty != HrType::Void)
                    .then_some(v_ty.as_ref())
                    .or(val_ty.as_ref());
                if **k_ty == HrType::Void && **v_ty == HrType::Void {
                    if let (Expr::Ident { name, .. }, Some(kt), Some(vt)) =
                        (object.as_ref(), eff_k, eff_v)
                    {
                        let resolved = cg.resolve_var_name(name);
                        cg.local_hr_types.insert(
                            resolved,
                            HrType::HashMap(
                                Box::new(crate::gcc::expr_stdlib::unwrap_gcc_hr_type(
                                    cg,
                                    kt.clone(),
                                )),
                                Box::new(crate::gcc::expr_stdlib::unwrap_gcc_hr_type(
                                    cg,
                                    vt.clone(),
                                )),
                            ),
                        );
                    }
                }
                let retain = matches!(value, Expr::Ident { .. });
                crate::gcc::expr_stdlib::emit_gcc_hashmap_insert(
                    cg,
                    arr_i64,
                    idx_val,
                    eff_k,
                    val.clone(),
                    eff_v,
                    retain,
                )?;
                return Ok(val);
            }
            if idx_val.kind == GccValKind::Str {
                let retain = matches!(value, Expr::Ident { .. });
                crate::gcc::expr_stdlib::emit_gcc_hashmap_insert(
                    cg,
                    arr_i64,
                    idx_val,
                    idx_ty.as_ref(),
                    val.clone(),
                    val_ty.as_ref(),
                    retain,
                )?;
                return Ok(val);
            }
            let idx_i64 = cg.coerce_to_i64(idx_val);
            if val.kind == GccValKind::Str {
                cg.emit_void_call("hr_array_set_str", &[arr_i64, idx_i64, val.rval])?;
            } else if matches!(
                val.kind,
                GccValKind::Struct(_) | GccValKind::ResultPair | GccValKind::InlineEnum(_)
            ) && matches!(resolved_obj, Some(HrType::Array(_)))
            {
                if let Some(HrType::Array(ref inner)) = resolved_obj {
                    cg.check_and_emit_move_ghosting(value);
                    crate::gcc::fast_array::emit_gcc_inplace_boxed_array_set(
                        cg,
                        Err(arr_i64),
                        idx_i64,
                        val.clone(),
                        inner,
                        func,
                    )?;
                }
            } else {
                let val_i64 = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, val.clone());
                cg.check_and_emit_move_ghosting(value);
                crate::gcc::fast_array::emit_gcc_fast_int_array_set(
                    cg, arr_i64, idx_i64, val_i64, func,
                )?;
            }
            Ok(val)
        }
        other => Err(stmt_err(format!(
            "Unsupported assignment target in GCC frontend: {other:?}"
        ))),
    }
}

pub(crate) fn format_gcc_struct_to_str_ptr(
    cg: &GccCodegen,
    val: GccVal,
    sname: &str,
) -> Result<Option<*mut crate::gcc::GccJitRValue>, Vec<HrError>> {
    let Some(qname) = cg.lookup_struct_name(sname) else {
        return Ok(None);
    };
    let Some(fields) = cg.struct_fields.get(&qname).cloned() else {
        return Ok(None);
    };
    let ftypes = cg.struct_field_types.get(&qname).cloned();
    let struct_rval = match val.kind {
        GccValKind::Struct(_) => val.rval,
        GccValKind::Ptr(_) => {
            let st_ty = *cg.struct_types.get(&qname).unwrap();
            let ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(st_ty) };
            let casted = unsafe {
                (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), val.rval, ptr_ty)
            };
            let lv = unsafe { (cg.lib.gcc_jit_rvalue_dereference)(casted, std::ptr::null_mut()) };
            cg.lvalue_as_rvalue(lv)
        }
        _ => return Ok(None),
    };

    let display_name = match sname
        .strip_prefix("hr_")
        .and_then(|rest| rest.rsplit_once('_').map(|(_, tail)| tail))
    {
        Some(tail) => tail,
        None => sname,
    };

    let mut sorted: Vec<_> = fields.into_iter().collect();
    sorted.sort_by(|(a, _), (b, _)| a.cmp(b));

    let mut join_parts = Vec::with_capacity(sorted.len() * 2 + 2);
    join_parts.push((cg.const_str(&format!("{display_name} {{| ")), false));
    for (idx, (fname, (field_ptr, field_ty, field_kind))) in sorted.into_iter().enumerate() {
        let lbl = if idx == 0 {
            format!("{fname}: ")
        } else {
            format!(", {fname}: ")
        };
        join_parts.push((cg.const_str(&lbl), false));
        let f_rval = unsafe {
            (cg.lib.gcc_jit_rvalue_access_field)(struct_rval, std::ptr::null_mut(), field_ptr)
        };
        let f_val = GccVal {
            rval: f_rval,
            ty: field_ty,
            kind: field_kind,
        };
        let (f_str, f_temp) = crate::gcc::expr_stdlib::format_gcc_val_to_str_ptr_tracked(
            cg,
            f_val,
            ftypes.as_ref().and_then(|m| m.get(&fname)),
        )?;
        join_parts.push((f_str, f_temp));
    }
    join_parts.push((cg.const_str(" |}"), false));
    if let Some(func) = cg.current_fn {
        return Ok(Some(cg.emit_gcc_join_str_parts(&join_parts, func)?));
    }
    let mut acc = join_parts[0].0;
    for &(part, _) in &join_parts[1..] {
        acc = cg.emit_call("hr_str_concat", &[acc, part])?;
    }
    Ok(Some(acc))
}

/// Materializes a standalone value-position range (`start..end` or `start..=end`)
/// into an owned `[d-_-b]` runtime array handle in the GCC backend.
pub(crate) fn compile_gcc_range_array(
    cg: &mut GccCodegen,
    start: &Expr,
    end: &Expr,
    inclusive: bool,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let start_val = compile_expr(cg, start, func)?;
    let end_val = compile_expr(cg, end, func)?;
    let start_i64 = cg.coerce_to_i64(start_val);
    let end_i64 = cg.coerce_to_i64(end_val);

    let arr_rval = cg.emit_call("hr_array_new_int", &[])?;
    let arr_slot = cg.new_local(func, cg.i64_ty, &cg.unique_name("range_arr"));
    cg.emit_assign(arr_slot, arr_rval);

    let cur_slot = cg.new_local(func, cg.i64_ty, &cg.unique_name("range_cur"));
    cg.emit_assign(cur_slot, start_i64);
    let end_slot = cg.new_local(func, cg.i64_ty, &cg.unique_name("range_end"));
    cg.emit_assign(end_slot, end_i64);

    let cond_bb = cg.new_block(func, &cg.unique_name("range_cond"));
    let body_bb = cg.new_block(func, &cg.unique_name("range_body"));
    let exit_bb = cg.new_block(func, &cg.unique_name("range_exit"));
    cg.emit_jump(cond_bb);

    cg.position_at(cond_bb);
    let cur = cg.lvalue_as_rvalue(cur_slot);
    let cmp_op = if inclusive {
        GccJitComparison::Le
    } else {
        GccJitComparison::Lt
    };
    let cmp = cg.new_comparison(cmp_op, cur, cg.lvalue_as_rvalue(end_slot));
    cg.emit_cond_br(cmp, body_bb, exit_bb);

    cg.position_at(body_bb);
    cg.emit_void_call("hr_array_push_int", &[cg.lvalue_as_rvalue(arr_slot), cur])?;
    let next = cg.new_binary_op(GccJitBinaryOp::Plus, cg.i64_ty, cur, cg.const_i64(1));
    cg.emit_assign(cur_slot, next);
    cg.emit_jump(cond_bb);

    cg.position_at(exit_bb);
    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(arr_slot),
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Deep-clones a `ResultPair`-represented `mood` enum on `rebound` in the GCC backend,
/// duplicating owned string, array, hashmap, or tuple payloads so `rebound` clones
/// never alias or double-free at scope exit.
pub(crate) fn clone_gcc_result_pair_enum(
    cg: &mut GccCodegen,
    val: GccVal,
    source_expr: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let Some(raw_ty) = infer_hr_type(cg, source_expr) else {
        return Ok(val);
    };
    let resolved_ty = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, raw_ty);
    let HrType::Named(enum_name) = resolved_ty else {
        return Ok(val);
    };
    if cg.inline_scalar_enum_arity(&enum_name).is_some() {
        return Ok(val);
    }
    let edecl = cg
        .enums
        .get(&enum_name)
        .or_else(|| {
            let suffix = format!("_{enum_name}");
            cg.enums
                .iter()
                .find_map(|(k, v)| k.ends_with(&suffix).then_some(v))
        })
        .cloned();
    let Some(edecl) = edecl else {
        return Ok(val);
    };
    if !edecl.variants.iter().any(|v| !v.fields.is_empty()) {
        return Ok(val);
    }

    let tag_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("ereb_tag"));
    let pay_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("ereb_pay"));
    cg.emit_assign(tag_local, cg.extract_result_tag(&val));
    cg.emit_assign(pay_local, cg.extract_result_payload(&val));

    let non_zero = cg.new_comparison(
        GccJitComparison::Ne,
        cg.lvalue_as_rvalue(pay_local),
        cg.const_i64(0),
    );
    let dispatch_bb = cg.new_block(func, &cg.unique_name("ereb_dispatch"));
    let done_bb = cg.new_block(func, &cg.unique_name("ereb_done"));
    cg.emit_cond_br(non_zero, dispatch_bb, done_bb);
    cg.position_at(dispatch_bb);

    for (idx, variant) in edecl.variants.iter().enumerate() {
        if variant.fields.is_empty() {
            continue;
        }
        let hit_bb = cg.new_block(func, &cg.unique_name("ereb_hit"));
        let next_bb = cg.new_block(func, &cg.unique_name("ereb_next"));
        let is_tag = cg.new_comparison(
            GccJitComparison::Eq,
            cg.lvalue_as_rvalue(tag_local),
            cg.const_i64(idx as i64),
        );
        cg.emit_cond_br(is_tag, hit_bb, next_bb);
        cg.position_at(hit_bb);
        let pay = cg.lvalue_as_rvalue(pay_local);
        if variant.fields.len() > 1 {
            let new_pay = cg.emit_call("hr_clone", &[pay])?;
            for (fidx, fty) in variant.fields.iter().enumerate() {
                let r_fty = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, fty.clone());
                if matches!(
                    r_fty,
                    HrType::Array(_) | HrType::HashMap(_, _) | HrType::Tuple(_)
                ) {
                    let elem =
                        cg.emit_call("hr_tuple_get", &[new_pay, cg.const_i64(fidx as i64)])?;
                    let cloned_elem = cg.emit_call("hr_clone", &[elem])?;
                    crate::gcc::fast_array::emit_gcc_fast_int_array_set(
                        cg,
                        new_pay,
                        cg.const_i64(fidx as i64),
                        cloned_elem,
                        func,
                    )?;
                } else if matches!(r_fty, HrType::Str) && cg.functions.contains_key("hr_str_dup") {
                    let elem =
                        cg.emit_call("hr_tuple_get", &[new_pay, cg.const_i64(fidx as i64)])?;
                    let str_ptr = cg.coerce_to_type(
                        GccVal {
                            rval: elem,
                            ty: cg.i64_ty,
                            kind: GccValKind::Int,
                        },
                        cg.const_char_ptr_ty,
                        &GccValKind::Str,
                    );
                    let dup = cg.emit_call("hr_str_dup", &[str_ptr])?;
                    let dup_i64 = cg.coerce_to_i64(GccVal {
                        rval: dup,
                        ty: cg.const_char_ptr_ty,
                        kind: GccValKind::Str,
                    });
                    crate::gcc::fast_array::emit_gcc_fast_int_array_set(
                        cg,
                        new_pay,
                        cg.const_i64(fidx as i64),
                        dup_i64,
                        func,
                    )?;
                }
            }
            cg.emit_assign(pay_local, new_pay);
        } else if let Some(fty) = variant.fields.first() {
            let r_fty = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, fty.clone());
            if matches!(
                r_fty,
                HrType::Array(_) | HrType::HashMap(_, _) | HrType::Tuple(_)
            ) {
                let cloned = cg.emit_call("hr_clone", &[pay])?;
                cg.emit_assign(pay_local, cloned);
            } else if matches!(r_fty, HrType::Str) && cg.functions.contains_key("hr_str_dup") {
                let str_ptr = cg.coerce_to_type(
                    GccVal {
                        rval: pay,
                        ty: cg.i64_ty,
                        kind: GccValKind::Int,
                    },
                    cg.const_char_ptr_ty,
                    &GccValKind::Str,
                );
                let dup = cg.emit_call("hr_str_dup", &[str_ptr])?;
                let dup_i64 = cg.coerce_to_i64(GccVal {
                    rval: dup,
                    ty: cg.const_char_ptr_ty,
                    kind: GccValKind::Str,
                });
                cg.emit_assign(pay_local, dup_i64);
            }
        }
        cg.emit_jump(done_bb);
        cg.position_at(next_bb);
    }
    cg.emit_jump(done_bb);
    cg.position_at(done_bb);
    Ok(cg.make_result_pair(
        cg.lvalue_as_rvalue(tag_local),
        cg.lvalue_as_rvalue(pay_local),
        func,
    ))
}
