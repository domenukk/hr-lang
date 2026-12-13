//! Strongly-typed `HashMap<K, V>` packing, unpacking, insert, and lookup helpers for LLVM codegen.

use super::*;

pub(crate) fn unwrap_ref_type(cg: &Codegen<'_>, mut ty: HrType) -> HrType {
    loop {
        let resolved = resolve_codegen_alias(cg, &ty).clone();
        match resolved {
            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => ty = *inner,
            other => return other,
        }
    }
}

pub(crate) fn is_hashmap_int_key(cg: &Codegen<'_>, key_ty: Option<&HrType>) -> bool {
    matches!(
        key_ty.map(|t| unwrap_ref_type(cg, t.clone())),
        Some(HrType::Int | HrType::Bool | HrType::Char)
    )
}

pub(crate) fn is_hashmap_word_val(cg: &Codegen<'_>, val_ty: Option<&HrType>) -> bool {
    match val_ty.map(|t| unwrap_ref_type(cg, t.clone())) {
        None | Some(HrType::Str | HrType::Void) => false,
        Some(_) => true,
    }
}

pub(crate) fn pack_llvm_hashmap_word<'ctx>(
    cg: &Codegen<'ctx>,
    raw_val: BasicValueEnum<'ctx>,
    raw_ty: Option<HrType>,
    retain_collection: bool,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    let (val, dty) = deref_refs_for_value(cg, raw_val, raw_ty)?;
    let mut word = crate::codegen::pack_llvm_word_value(cg, val)?;
    if retain_collection
        && matches!(
            dty,
            Some(HrType::Array(_) | HrType::HashMap(..) | HrType::Tuple(_))
        )
    {
        if let Some(retain_fn) = cg.module.get_function("hr_handle_retain") {
            let call = cg
                .builder
                .build_call(retain_fn, &[word.into()], "hm_retain")
                .map_err(|e| expr_err(format!("hr_handle_retain call failed: {e}")))?;
            if let Some(v) = call.try_as_basic_value().basic() {
                word = v.into_int_value();
            }
        }
    }
    Ok(word)
}

pub(crate) fn unpack_llvm_word_value<'ctx>(
    cg: &Codegen<'ctx>,
    word: inkwell::values::IntValue<'ctx>,
    target_ty: Option<&HrType>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let Some(raw_t) = target_ty else {
        return Ok(word.into());
    };
    let resolved = resolve_codegen_alias(cg, raw_t).clone();
    if let Some(function) = cg.builder.get_insert_block().and_then(|bb| bb.get_parent()) {
        if let Some(unboxed) =
            super::stmt::unbox_struct_word_if_needed(cg, word.into(), &resolved, function)?
        {
            return Ok(unboxed);
        }
    } else if let Some(struct_ty) = super::stmt::lookup_boxed_aggregate_llvm_ty(cg, &resolved) {
        let ptr_ty = cg.context.ptr_type(AddressSpace::default());
        let ptr = cg
            .builder
            .build_int_to_ptr(word, ptr_ty, "word_to_sptr")
            .map_err(|e| expr_err(format!("struct inttoptr failed: {e}")))?;
        return cg
            .builder
            .build_load(struct_ty, ptr, "word_struct")
            .map_err(|e| expr_err(format!("struct load failed: {e}")));
    }
    match &resolved {
        HrType::Float => cg
            .builder
            .build_bit_cast(word, cg.context.f64_type(), "word_to_f64")
            .map_err(|e| expr_err(format!("bitcast i64->f64 failed: {e}"))),
        HrType::Bool => cg
            .builder
            .build_int_compare(
                IntPredicate::NE,
                word,
                cg.i64_type().const_int(0, false),
                "word_to_bool",
            )
            .map(Into::into)
            .map_err(|e| expr_err(format!("cmp i64->bool failed: {e}"))),
        HrType::Str | HrType::Ref(..) | HrType::RefMut(..) => {
            let ptr_ty = cg.context.ptr_type(AddressSpace::default());
            cg.builder
                .build_int_to_ptr(word, ptr_ty, "word_to_ptr")
                .map(Into::into)
                .map_err(|e| expr_err(format!("inttoptr failed: {e}")))
        }
        _ => Ok(word.into()),
    }
}

pub(crate) fn emit_llvm_hashmap_insert<'ctx>(
    cg: &Codegen<'ctx>,
    handle: BasicValueEnum<'ctx>,
    key_val: BasicValueEnum<'ctx>,
    key_ty: Option<HrType>,
    val: BasicValueEnum<'ctx>,
    val_ty: Option<HrType>,
    retain_collection: bool,
) -> Result<(), Vec<HrError>> {
    let int_key = is_hashmap_int_key(cg, key_ty.as_ref());
    let word_val = is_hashmap_word_val(cg, val_ty.as_ref())
        || (val_ty.is_none() && (val.is_float_value() || val.is_int_value()));
    match (int_key, word_val) {
        (false, false) => {
            let f = cg
                .module
                .get_function("hr_hashmap_insert")
                .ok_or_else(|| expr_err("hr_hashmap_insert not declared".to_string()))?;
            let (kd, kt) = deref_refs_for_value(cg, key_val, key_ty)?;
            let (vd, vt) = deref_refs_for_value(cg, val, val_ty)?;
            let kp = coerce_typed_to_string_ptr(cg, kd, kt.as_ref())?;
            let vp = coerce_typed_to_string_ptr(cg, vd, vt.as_ref())?;
            cg.builder
                .build_call(f, &[handle.into(), kp.into(), vp.into()], "")
                .map_err(|e| expr_err(format!("hr_hashmap_insert failed: {e}")))?;
        }
        (false, true) => {
            let f = cg
                .module
                .get_function("hr_hashmap_insert_word")
                .ok_or_else(|| expr_err("hr_hashmap_insert_word not declared".to_string()))?;
            let (kd, kt) = deref_refs_for_value(cg, key_val, key_ty)?;
            let kp = coerce_typed_to_string_ptr(cg, kd, kt.as_ref())?;
            let vw = pack_llvm_hashmap_word(cg, val, val_ty, retain_collection)?;
            cg.builder
                .build_call(f, &[handle.into(), kp.into(), vw.into()], "")
                .map_err(|e| expr_err(format!("hr_hashmap_insert_word failed: {e}")))?;
        }
        (true, false) => {
            let f = cg
                .module
                .get_function("hr_hashmap_insert_int_str")
                .ok_or_else(|| expr_err("hr_hashmap_insert_int_str not declared".to_string()))?;
            let kw = pack_llvm_hashmap_word(cg, key_val, key_ty, false)?;
            let (vd, vt) = deref_refs_for_value(cg, val, val_ty)?;
            let vp = coerce_typed_to_string_ptr(cg, vd, vt.as_ref())?;
            cg.builder
                .build_call(f, &[handle.into(), kw.into(), vp.into()], "")
                .map_err(|e| expr_err(format!("hr_hashmap_insert_int_str failed: {e}")))?;
        }
        (true, true) => {
            let f = cg
                .module
                .get_function("hr_hashmap_insert_int_word")
                .ok_or_else(|| expr_err("hr_hashmap_insert_int_word not declared".to_string()))?;
            let kw = pack_llvm_hashmap_word(cg, key_val, key_ty, false)?;
            let vw = pack_llvm_hashmap_word(cg, val, val_ty, retain_collection)?;
            cg.builder
                .build_call(f, &[handle.into(), kw.into(), vw.into()], "")
                .map_err(|e| expr_err(format!("hr_hashmap_insert_int_word failed: {e}")))?;
        }
    }
    Ok(())
}

/// Compiles a typed `HashMap<K, V>` index lookup (`hm@k`).
pub(crate) fn emit_llvm_hashmap_index_get<'ctx>(
    cg: &Codegen<'ctx>,
    handle_val: BasicValueEnum<'ctx>,
    idx_val: BasicValueEnum<'ctx>,
    idx_ty: Option<&HrType>,
    key_ty: Option<&HrType>,
    val_ty: Option<&HrType>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let handle: BasicValueEnum<'ctx> = if handle_val.is_int_value() {
        handle_val
    } else {
        super::coerce_to_i64(cg, handle_val)?.into()
    };
    let eff_k = key_ty.filter(|k| **k != HrType::Void).or(idx_ty);
    let int_key = is_hashmap_int_key(cg, eff_k);
    let word_val = is_hashmap_word_val(cg, val_ty);

    match (int_key, word_val) {
        (false, false) => {
            let f = cg
                .module
                .get_function("hr_hashmap_get")
                .ok_or_else(|| expr_err("hr_hashmap_get not declared".to_string()))?;
            let kp = if is_c_string_value(cg, idx_val, idx_ty) {
                idx_val
            } else {
                coerce_typed_to_string_ptr(cg, idx_val, idx_ty)?
            };
            let res = cg
                .builder
                .build_call(f, &[handle.into(), kp.into()], "hm_get_str")
                .map_err(|e| expr_err(format!("hr_hashmap_get failed: {e}")))?;
            Ok(res.try_as_basic_value().basic().unwrap_or_else(|| {
                cg.context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()
            }))
        }
        (false, true) => {
            let f = cg
                .module
                .get_function("hr_hashmap_get_word")
                .ok_or_else(|| expr_err("hr_hashmap_get_word not declared".to_string()))?;
            let kp = if is_c_string_value(cg, idx_val, idx_ty) {
                idx_val
            } else {
                coerce_typed_to_string_ptr(cg, idx_val, idx_ty)?
            };
            let res = cg
                .builder
                .build_call(f, &[handle.into(), kp.into()], "hm_get_word")
                .map_err(|e| expr_err(format!("hr_hashmap_get_word failed: {e}")))?;
            let word = res
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                .into_int_value();
            unpack_llvm_word_value(cg, word, val_ty)
        }
        (true, false) => {
            let f = cg
                .module
                .get_function("hr_hashmap_get_int_str")
                .ok_or_else(|| expr_err("hr_hashmap_get_int_str not declared".to_string()))?;
            let kw = super::coerce_to_i64(cg, idx_val)?;
            let res = cg
                .builder
                .build_call(f, &[handle.into(), kw.into()], "hm_get_istr")
                .map_err(|e| expr_err(format!("hr_hashmap_get_int_str failed: {e}")))?;
            Ok(res.try_as_basic_value().basic().unwrap_or_else(|| {
                cg.context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()
            }))
        }
        (true, true) => {
            let f = cg
                .module
                .get_function("hr_hashmap_get_int_word")
                .ok_or_else(|| expr_err("hr_hashmap_get_int_word not declared".to_string()))?;
            let kw = super::coerce_to_i64(cg, idx_val)?;
            let res = cg
                .builder
                .build_call(f, &[handle.into(), kw.into()], "hm_get_iword")
                .map_err(|e| expr_err(format!("hr_hashmap_get_int_word failed: {e}")))?;
            let word = res
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                .into_int_value();
            unpack_llvm_word_value(cg, word, val_ty)
        }
    }
}

/// Compiles `{| k1: v1, k2: v2 |}` into a hashmap handle.
pub(crate) fn compile_hashmap_lit<'ctx>(
    cg: &mut Codegen<'ctx>,
    entries: &[(Expr, Expr)],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let new_fn = cg
        .module
        .get_function("hr_hashmap_new")
        .ok_or_else(|| expr_err("hr_hashmap_new not declared".to_string()))?;
    let handle_call = cg
        .builder
        .build_call(new_fn, &[], "hm_new")
        .map_err(|e| expr_err(format!("hashmap_new call failed: {e}")))?;
    let handle = handle_call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());

    for (key_expr, val_expr) in entries {
        let key_ty = infer_hr_type(cg, key_expr);
        let val_ty = infer_hr_type(cg, val_expr);
        let key = compile_expr(cg, key_expr, function)?;
        let val = compile_expr(cg, val_expr, function)?;
        let retain = matches!(val_expr, Expr::Ident { .. });
        emit_llvm_hashmap_insert(cg, handle, key, key_ty, val, val_ty, retain)?;
    }

    Ok(handle)
}

/// Compiles an array literal `[e1, e2, ...]` into a handle-based array, respecting
/// an optional expected `HrType` when the literal is empty (`[]`).
pub(crate) fn compile_array_lit_with_expected<'ctx>(
    cg: &mut Codegen<'ctx>,
    elements: &[Expr],
    expected_ty: Option<&HrType>,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let mut compiled = Vec::with_capacity(elements.len());
    let mut elem_tys = Vec::with_capacity(elements.len());
    for elem in elements {
        elem_tys.push(infer_hr_type(cg, elem));
        compiled.push(compile_expr(cg, elem, function)?);
    }

    let first_ty = elem_tys.first().and_then(|t| t.as_ref());
    let is_str_elem = if let Some(first_val) = compiled.first() {
        is_c_string_value(cg, *first_val, first_ty)
    } else {
        expected_ty.is_some_and(|et| {
            matches!(
                resolve_codegen_alias(cg, et),
                HrType::Array(inner) if *resolve_codegen_alias(cg, inner) == HrType::Str
            )
        })
    };
    let is_int = !is_str_elem;

    if is_int && cg.module.get_function("hr_array_from_ints").is_some() {
        let inferred_elem = first_ty.cloned().or_else(|| {
            expected_ty.and_then(|et| match resolve_codegen_alias(cg, et) {
                HrType::Array(inner) => Some(resolve_codegen_alias(cg, inner).clone()),
                _ => None,
            })
        });
        let boxed_elem_size = compute_boxed_elem_size(cg, inferred_elem.as_ref())?;
        let mut words = Vec::with_capacity(elements.len());
        for (elem, val) in elements.iter().zip(compiled.iter()) {
            let w = if val.is_int_value() && val.into_int_value().get_type().get_bit_width() == 64 {
                val.into_int_value()
            } else {
                crate::codegen::pack_llvm_word_value(cg, *val)?
            };
            cg.check_and_emit_move_ghosting(elem, function)?;
            words.push(w);
        }
        return emit_bulk_int_array_lit(cg, &words, boxed_elem_size, function);
    }

    let new_fn_name = if is_int {
        "hr_array_new_int"
    } else {
        "hr_array_new_str"
    };
    let push_fn_name = if is_int {
        "hr_array_push_int"
    } else {
        "hr_array_push_str"
    };

    let new_fn = cg
        .module
        .get_function(new_fn_name)
        .ok_or_else(|| expr_err(format!("{new_fn_name} not declared")))?;
    let push_fn = cg
        .module
        .get_function(push_fn_name)
        .ok_or_else(|| expr_err(format!("{push_fn_name} not declared")))?;

    let handle_call = cg
        .builder
        .build_call(new_fn, &[], "arr_new")
        .map_err(|e| expr_err(format!("array new call failed: {e}")))?;
    let handle = handle_call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());

    for ((elem, val), ety) in elements.iter().zip(compiled.iter()).zip(elem_tys.iter()) {
        let push_val = if is_int
            && (!val.is_int_value() || val.into_int_value().get_type().get_bit_width() != 64)
        {
            crate::codegen::pack_llvm_word_value(cg, *val)?.into()
        } else if !is_int && !is_c_string_value(cg, *val, ety.as_ref()) {
            coerce_typed_to_string_ptr(cg, *val, ety.as_ref())?
        } else {
            *val
        };
        if is_int {
            cg.check_and_emit_move_ghosting(elem, function)?;
        }
        cg.builder
            .build_call(push_fn, &[handle.into(), push_val.into()], "arr_push")
            .map_err(|e| expr_err(format!("array push call failed: {e}")))?;
    }

    Ok(handle)
}
