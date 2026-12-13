use super::*;

pub(crate) fn reorder_codegen_kwargs(
    cg: &Codegen<'_>,
    func_name: &str,
    args: &[Expr],
    labels: &[Option<String>],
) -> Result<Option<Vec<Expr>>, Vec<HrError>> {
    crate::middle::reorder_kwargs_with_defaults(
        &cg.function_param_names,
        Some(&cg.function_defaults),
        func_name,
        args,
        labels,
    )
}

/// Emits an inline bridge call to `hr_rust_bridge_call`, marshalling the
/// compiled arguments with correct type tags inferred from their LLVM types.
pub(crate) fn compile_inline_bridge_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    func_name: &str,
    compiled_args: &[BasicValueEnum<'ctx>],
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    use inkwell::{types::BasicTypeEnum, AddressSpace};

    let arg_count = compiled_args.len();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());

    // Build the function name string constant.
    let name_ptr = cg
        .builder
        .build_global_string_ptr(func_name, &format!("bridge_name_{func_name}"))
        .map_err(|e| expr_err(format!("bridge name build failed: {e}")))?
        .as_pointer_value();

    // Marshal arguments into i64 arrays with type tags.
    let (args_ptr, types_ptr): (BasicValueEnum<'ctx>, BasicValueEnum<'ctx>) = if arg_count > 0 {
        let args_alloca = cg
            .builder
            .build_array_alloca(
                cg.i64_type(),
                cg.i64_type().const_int(arg_count as u64, false),
                "args",
            )
            .map_err(|e| expr_err(format!("args alloca failed: {e}")))?;
        let types_alloca = cg
            .builder
            .build_array_alloca(
                cg.i64_type(),
                cg.i64_type().const_int(arg_count as u64, false),
                "types",
            )
            .map_err(|e| expr_err(format!("types alloca failed: {e}")))?;

        for (i, &val) in compiled_args.iter().enumerate() {
            // Convert value to i64 and determine type tag.
            let (val_i64, type_tag) = match val.get_type() {
                BasicTypeEnum::PointerType(_) => {
                    let as_i64 = cg
                        .builder
                        .build_ptr_to_int(val.into_pointer_value(), cg.i64_type(), "ptr2int")
                        .map_err(|e| expr_err(format!("ptr2int failed: {e}")))?;
                    (as_i64, 2u64) // Str
                }
                BasicTypeEnum::FloatType(_) => {
                    let as_i64 = cg
                        .builder
                        .build_bit_cast(val.into_float_value(), cg.i64_type(), "f2i")
                        .map(|v| v.into_int_value())
                        .map_err(|e| expr_err(format!("bitcast failed: {e}")))?;
                    (as_i64, 1u64) // Float
                }
                BasicTypeEnum::IntType(it) if it.get_bit_width() == 1 => {
                    let as_i64 = cg
                        .builder
                        .build_int_z_extend(val.into_int_value(), cg.i64_type(), "bool2i64")
                        .map_err(|e| expr_err(format!("zext failed: {e}")))?;
                    (as_i64, 3u64) // Bool
                }
                BasicTypeEnum::IntType(it) if it.get_bit_width() == 64 => {
                    (val.into_int_value(), 0u64) // Int
                }
                BasicTypeEnum::IntType(_) => {
                    let as_i64 = cg
                        .builder
                        .build_int_z_extend(val.into_int_value(), cg.i64_type(), "zext")
                        .map_err(|e| expr_err(format!("zext failed: {e}")))?;
                    (as_i64, 0u64) // Int
                }
                _ => (cg.i64_type().const_int(0, false), 0u64),
            };

            let args_gep = unsafe {
                cg.builder
                    .build_gep(
                        cg.i64_type(),
                        args_alloca,
                        &[cg.i64_type().const_int(i as u64, false)],
                        "args_gep",
                    )
                    .map_err(|e| expr_err(format!("gep failed: {e}")))?
            };
            cg.builder
                .build_store(args_gep, val_i64)
                .map_err(|e| expr_err(format!("store failed: {e}")))?;

            let tag_val = cg.i64_type().const_int(type_tag, false);
            let types_gep = unsafe {
                cg.builder
                    .build_gep(
                        cg.i64_type(),
                        types_alloca,
                        &[cg.i64_type().const_int(i as u64, false)],
                        "types_gep",
                    )
                    .map_err(|e| expr_err(format!("gep failed: {e}")))?
            };
            cg.builder
                .build_store(types_gep, tag_val)
                .map_err(|e| expr_err(format!("store failed: {e}")))?;
        }
        (args_alloca.into(), types_alloca.into())
    } else {
        (ptr_ty.const_null().into(), ptr_ty.const_null().into())
    };

    // Get or declare hr_rust_bridge_call.
    let bridge_call_fn = match cg.module.get_function("hr_rust_bridge_call") {
        Some(f) => f,
        None => {
            let bridge_fn_ty = cg.i64_type().fn_type(
                &[
                    ptr_ty.into(),
                    ptr_ty.into(),
                    ptr_ty.into(),
                    cg.i64_type().into(),
                ],
                false,
            );
            cg.module
                .add_function("hr_rust_bridge_call", bridge_fn_ty, None)
        }
    };

    let call = cg
        .builder
        .build_call(
            bridge_call_fn,
            &[
                name_ptr.into(),
                args_ptr.into(),
                types_ptr.into(),
                cg.i64_type().const_int(arg_count as u64, false).into(),
            ],
            &format!("{func_name}_bridge_ret"),
        )
        .map_err(|e| expr_err(format!("bridge call to '{func_name}' failed: {e}")))?;

    Ok(call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into()))
}

/// Coerce a value to match an expected parameter type.
/// Inserts inttoptr or ptrtoint when there's a type mismatch.
pub(crate) fn coerce_arg_type<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    expected_ty: BasicTypeEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let val_ty = val.get_type();
    // If types already match, no coercion needed
    if val_ty == expected_ty {
        return Ok(val);
    }

    match (val_ty, expected_ty) {
        // i64 → ptr: insert inttoptr
        (BasicTypeEnum::IntType(_), BasicTypeEnum::PointerType(pt)) => {
            let iv = val.into_int_value();
            let ptr_val = cg
                .builder
                .build_int_to_ptr(iv, pt, "i2p_coerce")
                .map_err(|e| expr_err(format!("inttoptr coercion failed: {e}")))?;
            Ok(ptr_val.into())
        }
        // ptr → i64: insert ptrtoint
        (BasicTypeEnum::PointerType(_), BasicTypeEnum::IntType(it)) => {
            let pv = val.into_pointer_value();
            let int_val = cg
                .builder
                .build_ptr_to_int(pv, it, "p2i_coerce")
                .map_err(|e| expr_err(format!("ptrtoint coercion failed: {e}")))?;
            Ok(int_val.into())
        }
        // i1 → i64: zero-extend
        (BasicTypeEnum::IntType(src), BasicTypeEnum::IntType(dst))
            if src.get_bit_width() == 1 && dst.get_bit_width() == 64 =>
        {
            let iv = val.into_int_value();
            let ext = cg
                .builder
                .build_int_z_extend(iv, dst, "zext_coerce")
                .map_err(|e| expr_err(format!("zext coercion failed: {e}")))?;
            Ok(ext.into())
        }
        // struct → i64: store in entry alloca and convert pointer to i64
        (BasicTypeEnum::StructType(_), BasicTypeEnum::IntType(it)) => {
            let parent_fn = cg
                .builder
                .get_insert_block()
                .and_then(|bb| bb.get_parent())
                .ok_or_else(|| expr_err("struct_alloca missing parent fn".to_string()))?;
            let alloca = cg.create_entry_alloca(parent_fn, "struct_alloca", val.get_type());
            cg.builder
                .build_store(alloca, val)
                .map_err(|e| expr_err(format!("struct_store failed: {e}")))?;
            let int_val = cg
                .builder
                .build_ptr_to_int(alloca, it, "struct2i_coerce")
                .map_err(|e| expr_err(format!("struct2i coercion failed: {e}")))?;
            Ok(int_val.into())
        }
        // struct → ptr: store in entry alloca and return pointer
        (BasicTypeEnum::StructType(_), BasicTypeEnum::PointerType(_)) => {
            let parent_fn = cg
                .builder
                .get_insert_block()
                .and_then(|bb| bb.get_parent())
                .ok_or_else(|| expr_err("struct_alloca missing parent fn".to_string()))?;
            let alloca = cg.create_entry_alloca(parent_fn, "struct_alloca", val.get_type());
            cg.builder
                .build_store(alloca, val)
                .map_err(|e| expr_err(format!("struct_store failed: {e}")))?;
            Ok(alloca.into())
        }
        // ptr → struct: load struct value from pointer
        (BasicTypeEnum::PointerType(_), BasicTypeEnum::StructType(st)) => {
            let pv = val.into_pointer_value();
            let loaded = cg
                .builder
                .build_load(st, pv, "ptr2struct_load")
                .map_err(|e| expr_err(format!("ptr2struct load failed: {e}")))?;
            Ok(loaded)
        }
        _ => Ok(val), // No coercion possible, pass as-is
    }
}

/// Compiles a path expression (e.g. used as a constant reference).
pub(crate) fn compile_path_expr<'ctx>(
    cg: &Codegen<'ctx>,
    segments: &[String],
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    // 1. If length is 1, check local variables
    if segments.len() == 1 {
        let name = &segments[0];
        let resolved_name = cg.resolve_var_name(name);
        if let Some(ptr) = cg.variables.get(&resolved_name) {
            let load_ty = cg
                .var_types
                .get(&resolved_name)
                .copied()
                .unwrap_or_else(|| cg.i64_type().into());
            let val = cg
                .builder
                .build_load(load_ty, *ptr, &resolved_name)
                .map_err(|e| expr_err(format!("Failed to load '{name}': {e}")))?;
            return Ok(val);
        }
    }

    // 2. Try to resolve the path as a global constant (mangled name)
    let resolved_path_mangled = if segments.len() > 1 {
        if let Some(resolved) = cg.resolve_path_alias(segments) {
            resolved
        } else {
            format!("hr_{}", segments.join("_"))
        }
    } else {
        cg.resolve_var_name(&segments[0])
    };

    if let Some(ptr) = cg.globals.get(&resolved_path_mangled) {
        let global_ty = cg
            .global_types
            .get(&resolved_path_mangled)
            .copied()
            .unwrap_or_else(|| cg.i64_type().into());
        if matches!(global_ty, BasicTypeEnum::PointerType(_)) {
            return Ok((*ptr).into());
        }
        let val = cg
            .builder
            .build_load(global_ty, *ptr, &resolved_path_mangled)
            .map_err(|e| {
                expr_err(format!(
                    "Failed to load global '{resolved_path_mangled}': {e}"
                ))
            })?;
        return Ok(val);
    }

    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles the try-propagate (`sep`) operator.
///
/// Semantics (matching the interpreter):
/// - If the inner value is Ok/Some (tag == 1), unwrap to the payload.
/// - If the inner value is Err/None (tag == 0), early-return the entire
///   Result/Option struct from the enclosing function.
pub(crate) fn compile_try_propagate<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    _span: Span,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let src_hr_ty = infer_hr_type(cg, value);
    let (inner_hr_ty, err_is_str) = super::stmt::unwrap_try_propagate_types(cg, src_hr_ty);
    let result_val = compile_expr(cg, value, function)?;
    let source_borrowed =
        super::stmt::consume_or_check_borrowed_result_source(cg, value, function)?;

    let (tag, payload) = if result_val.is_struct_value() {
        let sv = result_val.into_struct_value();
        let tag = cg
            .builder
            .build_extract_value(sv, 0, "try_tag")
            .map_err(|e| expr_err(format!("try_propagate extract tag failed: {e}")))?;
        let payload = cg
            .builder
            .build_extract_value(sv, 1, "try_payload")
            .map_err(|e| expr_err(format!("try_propagate extract payload failed: {e}")))?;
        (tag, payload)
    } else if result_val.is_pointer_value() {
        let ptr = result_val.into_pointer_value();
        let res_ty = super::result_type(cg);
        let tag_ptr = cg
            .builder
            .build_struct_gep(res_ty, ptr, 0, "try_tag_gep")
            .map_err(|e| expr_err(format!("try_propagate GEP tag failed: {e}")))?;
        let tag = cg
            .builder
            .build_load(cg.i64_type(), tag_ptr, "try_tag")
            .map_err(|e| expr_err(format!("try_propagate load tag failed: {e}")))?;
        let payload_ptr = cg
            .builder
            .build_struct_gep(res_ty, ptr, 1, "try_payload_gep")
            .map_err(|e| expr_err(format!("try_propagate GEP payload failed: {e}")))?;
        let payload = cg
            .builder
            .build_load(cg.i64_type(), payload_ptr, "try_payload")
            .map_err(|e| expr_err(format!("try_propagate load payload failed: {e}")))?;
        (tag, payload)
    } else {
        (result_val, result_val)
    };

    // Branch: tag >= 1 means Ok/Some (1 = non-string, 2 = owned string); tag == 0 means Err/None
    let is_ok = cg
        .builder
        .build_int_compare(
            IntPredicate::SGE,
            tag.into_int_value(),
            cg.i64_type().const_int(1, false),
            "try_is_ok",
        )
        .map_err(|e| expr_err(format!("try_propagate cmp failed: {e}")))?;

    let ok_bb = cg.context.append_basic_block(function, "try_ok");
    let err_bb = cg.context.append_basic_block(function, "try_err");

    cg.builder
        .build_conditional_branch(is_ok, ok_bb, err_bb)
        .map_err(|e| expr_err(format!("try_propagate cond_br failed: {e}")))?;

    // Error/None path: execute scope destructors (emit_cleanups) before early return.
    cg.builder.position_at_end(err_bb);
    for scope in cg.scope_stack.clone().iter().rev() {
        super::stmt::emit_cleanups(cg, scope, function)?;
    }

    let ret_ty = function.get_type().get_return_type();
    match ret_ty {
        Some(target_ty) => {
            let ret_src = if source_borrowed && result_val.is_struct_value() {
                super::stmt::emit_clone_result_str_payload(
                    cg,
                    result_val.into_struct_value(),
                    err_is_str,
                    function,
                )?
            } else {
                result_val
            };
            let coerced_ret = super::stmt::coerce_value_to_type(cg, ret_src, target_ty)?;
            cg.builder
                .build_return(Some(&coerced_ret))
                .map_err(|e| expr_err(format!("try_propagate early return failed: {e}")))?;
        }
        None => {
            cg.builder
                .build_return(None)
                .map_err(|e| expr_err(format!("try_propagate early return void failed: {e}")))?;
        }
    }

    // Ok/Some path: continue with the unwrapped payload (unboxing boxed aggregates when needed).
    cg.builder.position_at_end(ok_bb);
    if let Some(ref ty) = inner_hr_ty {
        if let Some(unboxed) = super::stmt::unbox_struct_word_if_needed(cg, payload, ty, function)?
        {
            return Ok(unboxed);
        }
        if *ty == HrType::Str && payload.is_int_value() {
            let s_ptr = cg
                .builder
                .build_int_to_ptr(
                    payload.into_int_value(),
                    cg.context.ptr_type(AddressSpace::default()),
                    "try_str",
                )
                .map_err(|e| expr_err(format!("try_propagate str cast failed: {e}")))?;
            if source_borrowed {
                if let Some(dup_v) = call_rt_opt(cg, "hr_str_dup", &[s_ptr.into()], "try_str_dup")?
                {
                    return Ok(dup_v);
                }
            }
            return Ok(s_ptr.into());
        }
        if *ty == HrType::Float && payload.is_int_value() {
            let f_val = cg
                .builder
                .build_bit_cast(payload.into_int_value(), cg.f64_type(), "try_f64")
                .map_err(|e| expr_err(format!("try_propagate f64 cast failed: {e}")))?;
            return Ok(f_val);
        }
    }
    Ok(payload)
}

pub(crate) fn compile_field_access<'ctx>(
    cg: &mut Codegen<'ctx>,
    object: &Expr,
    field: &str,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let place_expr = Expr::FieldAccess {
        object: Box::new(object.clone()),
        field: field.to_string(),
        span: object.span(),
    };
    match resolve_place(cg, &place_expr, function) {
        Ok(place) => cg
            .builder
            .build_load(place.llvm_ty, place.ptr, &format!("{field}_val"))
            .map_err(|e| expr_err(format!("load struct field failed: {e}"))),
        Err(_not_place) => compile_rvalue_field_access(cg, object, field, function),
    }
}

fn compile_rvalue_field_access<'ctx>(
    cg: &mut Codegen<'ctx>,
    object: &Expr,
    field: &str,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let raw_obj_ty = infer_hr_type(cg, object);
    let raw_obj = compile_expr(cg, object, function)?;
    let (obj, obj_ty) = deref_refs_for_value(cg, raw_obj, raw_obj_ty)?;
    if obj.is_struct_value() {
        let agg = obj.into_struct_value();
        match field.parse::<u32>() {
            Ok(idx) => {
                let extracted = cg
                    .builder
                    .build_extract_value(agg, idx, &format!("field_{idx}"))
                    .map_err(|e| expr_err(format!("extractvalue failed: {e}")))?;
                Ok(extracted)
            }
            Err(_non_numeric) => {
                for offsets in cg.struct_field_offsets.values() {
                    if let Some(&idx) = offsets.get(field) {
                        let extracted = cg
                            .builder
                            .build_extract_value(agg, idx, &format!("field_{field}"))
                            .map_err(|e| expr_err(format!("extractvalue failed: {e}")))?;
                        return Ok(extracted);
                    }
                }
                Ok(obj)
            }
        }
    } else if obj.is_int_value() {
        if !field.is_empty() && field.bytes().all(|b| b.is_ascii_digit()) {
            if let Some(HrType::Tuple(ref elems)) =
                obj_ty.as_ref().map(|t| resolve_codegen_alias(cg, t))
            {
                let idx = field
                    .parse::<usize>()
                    .map_err(|err| expr_err(format!("invalid tuple field '{field}': {err}")))?;
                let get_int_fn = cg
                    .module
                    .get_function("hr_array_get_int")
                    .ok_or_else(|| expr_err("hr_array_get_int not declared".to_string()))?;
                let idx_val = cg.i64_type().const_int(idx as u64, false);
                let call = cg
                    .builder
                    .build_call(get_int_fn, &[obj.into(), idx_val.into()], "tuple_field_int")
                    .map_err(|e| expr_err(format!("hr_array_get_int tuple field failed: {e}")))?;
                let raw_elem = call
                    .try_as_basic_value()
                    .basic()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                    .into_int_value();
                return unpack_llvm_word_value(cg, raw_elem, elems.get(idx));
            }
        }
        // Named field access on an i64 handle — use hr_struct_get_field or hr_hashmap_get
        let get_fn = cg
            .module
            .get_function("hr_struct_get_field")
            .or_else(|| cg.module.get_function("hr_hashmap_get"))
            .ok_or_else(|| expr_err("no field access function declared".to_string()))?;
        let field_str = cg
            .builder
            .build_global_string_ptr(field, "field_name")
            .map_err(|e| expr_err(format!("field name str failed: {e}")))?;
        let result = cg
            .builder
            .build_call(
                get_fn,
                &[obj.into(), field_str.as_pointer_value().into()],
                "field_get",
            )
            .map_err(|e| expr_err(format!("field access call failed: {e}")))?;
        match result.try_as_basic_value().basic() {
            Some(val) => {
                // hr_struct_get_field returns i64 directly — no conversion needed.
                // If it somehow returns a pointer (shouldn't happen), convert to i64.
                if val.is_pointer_value() {
                    let i64_val = cg
                        .builder
                        .build_ptr_to_int(val.into_pointer_value(), cg.i64_type(), "field_pti")
                        .map_err(|e| expr_err(format!("ptrtoint on field access failed: {e}")))?;
                    Ok(i64_val.into())
                } else {
                    Ok(val)
                }
            }
            None => Ok(cg.i64_type().const_int(0, false).into()),
        }
    } else {
        // Named field access on non-handle objects — not supported
        Ok(cg.i64_type().const_int(0, false).into())
    }
}

/// Compiles HashMap index: `request@["method"]` → `hr_hashmap_get(handle, key)`.
pub(crate) fn compile_index<'ctx>(
    cg: &mut Codegen<'ctx>,
    object: &Expr,
    index: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if let Some(name) = crate::middle::peel_deref_ident(object) {
        if let Some(&cached) = cg.cached_int_slices.get(name) {
            let effective_index = match index {
                Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                other => other,
            };
            let raw_idx = compile_expr(cg, effective_index, function)?;
            let idx_i64 = super::coerce_to_i64(cg, raw_idx)?;
            let raw_word = super::emit_cached_int_array_get(cg, cached, idx_i64, function)?;
            let elem_ty = cg
                .var_hr_types
                .get(name)
                .map(|t| unwrap_ref_type(cg, t.clone()))
                .and_then(|t| match t {
                    HrType::Array(inner) => Some(resolve_codegen_alias(cg, &inner).clone()),
                    _ => None,
                });
            if let Some(ref et) = elem_ty {
                if let Some(unboxed) =
                    super::stmt::unbox_struct_word_if_needed(cg, raw_word.into(), et, function)?
                {
                    return Ok(unboxed);
                }
            }
            return unpack_llvm_word_value(cg, raw_word, elem_ty.as_ref());
        }
    }
    let raw_obj_ty = infer_hr_type(cg, object);
    let raw_obj_val = compile_expr(cg, object, function)?;
    let (obj_val, obj_ty) = deref_refs_for_value(cg, raw_obj_val, raw_obj_ty)?;
    // Unwrap single-element ArrayLit: @["key"] parses as Index { index: ArrayLit([StringLit]) }
    let effective_index = match index {
        Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
        other => other,
    };
    let raw_idx_ty = infer_hr_type(cg, effective_index);
    let raw_idx_val = compile_expr(cg, effective_index, function)?;
    let (idx_val, idx_ty) = deref_refs_for_value(cg, raw_idx_val, raw_idx_ty)?;

    if let Some(HrType::HashMap(k_ty, v_ty)) = obj_ty.as_ref().map(|t| resolve_codegen_alias(cg, t))
    {
        return emit_llvm_hashmap_index_get(
            cg,
            obj_val,
            idx_val,
            idx_ty.as_ref(),
            Some(k_ty.as_ref()),
            Some(v_ty.as_ref()),
        );
    }

    // If the index is a C string (e.g. HttpRequest handle), use hr_hashmap_get
    if is_c_string_value(cg, idx_val, idx_ty.as_ref()) {
        return emit_llvm_hashmap_index_get(cg, obj_val, idx_val, idx_ty.as_ref(), None, None);
    }
    {
        // Integer index
        if obj_val.is_struct_value() {
            // Extract from struct (tuple-style access on in-register structs)
            let sv = obj_val.into_struct_value();
            let idx = if idx_val.is_int_value() {
                let iv = idx_val.into_int_value();
                iv.get_zero_extended_constant().map_or(0, |n| n as u32)
            } else {
                0
            };
            // Real `HrType::Tuple` values have 0-based fields (`{ f0, f1, ... }`), whereas
            // multi-field Result payloads returned from `extract_payload` carry `{ tag, f0, f1, err }`.
            let is_plain_tuple = matches!(
                obj_ty.as_ref().map(|t| resolve_codegen_alias(cg, t)),
                Some(HrType::Tuple(_))
            );
            let actual_idx = if is_plain_tuple { idx } else { idx + 1 };
            let field = cg
                .builder
                .build_extract_value(sv, actual_idx, &format!("field_{idx}"))
                .map_err(|e| expr_err(format!("struct index failed: {e}")))?;
            Ok(field)
        } else if is_c_string_value(cg, obj_val, obj_ty.as_ref())
            || matches!(
                obj_ty.as_ref().map(|t| resolve_codegen_alias(cg, t)),
                Some(HrType::Str)
            )
        {
            let str_ptr = super::coerce_to_str_ptr(cg, obj_val)?;
            let idx_i64 = super::coerce_to_i64(cg, idx_val)?;
            Ok(call_rt_opt(
                cg,
                "hr_str_char_code_at",
                &[str_ptr.into(), idx_i64.into()],
                "str_char_at",
            )?
            .unwrap_or_else(|| cg.i64_type().const_int(0, false).into()))
        } else if obj_val.is_int_value() || obj_val.is_pointer_value() {
            let zero_i64 = cg.i64_type().const_int(0, false);
            let handle_i64 = super::coerce_to_i64(cg, obj_val)?;
            let idx_i64 = super::coerce_to_i64(cg, idx_val)?;
            let resolved_obj = obj_ty
                .as_ref()
                .map(|t| resolve_codegen_alias(cg, t).clone());

            // Static dispatch: eliminates per-access `hr_tuple_get` + `hr_is_tuple` + `hr_array_is_int`.
            match resolved_obj {
                Some(HrType::Array(ref elem)) => {
                    let resolved_elem = resolve_codegen_alias(cg, elem).clone();
                    if resolved_elem == HrType::Str {
                        return Ok(call_rt_opt(
                            cg,
                            "hr_array_get_str",
                            &[handle_i64.into(), idx_i64.into()],
                            "arr_get_str",
                        )?
                        .unwrap_or_else(|| {
                            cg.context
                                .ptr_type(AddressSpace::default())
                                .const_null()
                                .into()
                        }));
                    }
                    if resolved_elem != HrType::Void {
                        let raw_word =
                            super::emit_fast_int_array_get(cg, handle_i64, idx_i64, function)?;
                        return unpack_llvm_word_value(cg, raw_word, Some(&resolved_elem));
                    }
                }
                Some(HrType::Tuple(ref elems)) => {
                    let raw_word = call_rt_opt(
                        cg,
                        "hr_tuple_get",
                        &[handle_i64.into(), idx_i64.into()],
                        "tuple_get",
                    )?
                    .unwrap_or_else(|| zero_i64.into())
                    .into_int_value();
                    let elem_ty = match effective_index {
                        Expr::IntLit { value, .. } if *value >= 0 => elems.get(*value as usize),
                        _ => None,
                    };
                    return unpack_llvm_word_value(cg, raw_word, elem_ty);
                }
                _ => {}
            }

            let handle_val: BasicValueEnum<'ctx> = handle_i64.into();
            let is_tuple_val =
                call_rt_opt(cg, "hr_is_tuple", &[handle_val.into()], "is_tuple_call")?
                    .unwrap_or_else(|| zero_i64.into());
            let is_tuple_handle = cg
                .builder
                .build_int_compare(
                    IntPredicate::NE,
                    is_tuple_val.into_int_value(),
                    zero_i64,
                    "is_tuple_handle",
                )
                .map_err(|e| expr_err(format!("tuple cmp failed: {e}")))?;

            let tuple_bb = cg.context.append_basic_block(function, "idx_tuple");
            let array_bb = cg.context.append_basic_block(function, "idx_array");
            let merge_bb = cg.context.append_basic_block(function, "idx_merge");

            cg.builder
                .build_conditional_branch(is_tuple_handle, tuple_bb, array_bb)
                .map_err(|e| expr_err(format!("tuple/array branch failed: {e}")))?;

            cg.builder.position_at_end(tuple_bb);
            let tuple_val = call_rt_opt(
                cg,
                "hr_tuple_get",
                &[handle_val.into(), idx_i64.into()],
                "tuple_get",
            )?
            .unwrap_or_else(|| zero_i64.into());
            cg.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| expr_err(format!("tuple br failed: {e}")))?;

            // Dynamic non-int/non-tuple handle -> string array lookup
            cg.builder.position_at_end(array_bb);
            let str_val = call_rt_opt(
                cg,
                "hr_array_get_str",
                &[handle_val.into(), idx_i64.into()],
                "arr_get_str",
            )?
            .unwrap_or_else(|| {
                cg.context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()
            });
            let str_as_i64 = super::coerce_to_i64(cg, str_val)?;
            cg.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| expr_err(format!("idx_get_str br failed: {e}")))?;

            cg.builder.position_at_end(merge_bb);
            let phi = cg
                .builder
                .build_phi(cg.i64_type(), "idx_result")
                .map_err(|e| expr_err(format!("idx phi failed: {e}")))?;
            phi.add_incoming(&[
                (&tuple_val.into_int_value(), tuple_bb),
                (&str_as_i64, array_bb),
            ]);
            Ok(phi.as_basic_value())
        } else {
            Ok(cg.i64_type().const_int(0, false).into())
        }
    }
}

pub(crate) fn compile_if_expr<'ctx>(
    cg: &mut Codegen<'ctx>,
    condition: &Expr,
    then_body: &[crate::ast::Stmt],
    else_body: &[crate::ast::Stmt],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let cond_val = compile_expr(cg, condition, function)?;

    // Convert condition to i1 if needed
    let cond_bool = if cond_val.is_int_value() {
        let iv = cond_val.into_int_value();
        if iv.get_type().get_bit_width() == 1 {
            iv
        } else {
            let zero = iv.get_type().const_int(0, false);
            cg.builder
                .build_int_compare(IntPredicate::NE, iv, zero, "ifcond")
                .map_err(|e| expr_err(format!("if cond compare failed: {e}")))?
        }
    } else {
        return Ok(cg.i64_type().const_int(0, false).into());
    };

    let then_bb = cg.context.append_basic_block(function, "then");
    let else_bb = cg.context.append_basic_block(function, "else");
    let merge_bb = cg.context.append_basic_block(function, "ifmerge");

    cg.builder
        .build_conditional_branch(cond_bool, then_bb, else_bb)
        .map_err(|e| expr_err(format!("cond_br failed: {e}")))?;

    let pre_if_ownership = cg.static_ownership.clone();

    // Then block
    cg.builder.position_at_end(then_bb);
    let then_val = super::stmt::compile_value_stmts(cg, then_body, function)?;
    let mut incoming = Vec::new();
    let then_end_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing then end block".to_string()))?;
    if then_end_bb.get_terminator().is_none() {
        cg.builder
            .build_unconditional_branch(merge_bb)
            .map_err(|e| expr_err(format!("then branch failed: {e}")))?;
        incoming.push((Some(then_val), then_end_bb));
    }

    // Else block
    cg.restore_zero_iter_ownership(&pre_if_ownership);
    cg.builder.position_at_end(else_bb);
    let else_val = super::stmt::compile_value_stmts(cg, else_body, function)?;
    let else_end_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing else end block".to_string()))?;
    if else_end_bb.get_terminator().is_none() {
        cg.builder
            .build_unconditional_branch(merge_bb)
            .map_err(|e| expr_err(format!("else branch failed: {e}")))?;
        incoming.push((Some(else_val), else_end_bb));
    }

    cg.restore_zero_iter_ownership(&pre_if_ownership);
    // Merge block with typed phi
    cg.builder.position_at_end(merge_bb);
    super::stmt::build_phi_or_default(cg, true, incoming)
}

/// Compiles a direct function call (by identifier name).
/// If kwargs labels are present, reorders args to match parameter positions.
pub(crate) fn compile_direct_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    func_name: &str,
    args: &[Expr],
    labels: &[Option<String>],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let reordered_args = reorder_codegen_kwargs(cg, func_name, args, labels)?;
    let args = match reordered_args.as_deref() {
        Some(reordered) => reordered,
        None => args,
    };
    let mut compiled_args = Vec::new();
    if let Some(defaults) = cg.function_defaults.get(func_name).cloned() {
        for (i, opt_default) in defaults.iter().enumerate() {
            if let Some(arg) = args.get(i) {
                let val = compile_expr(cg, arg, function)?;
                compiled_args.push(val);
                cg.check_and_emit_call_arg_ghosting(arg, function)?;
            } else if let Some(default_expr) = opt_default {
                let val = compile_expr(cg, default_expr, function)?;
                compiled_args.push(val);
            } else {
                return Err(vec![HrError::new(
                    ErrorKind::Io,
                    format!("Missing argument {i} for function call to '{func_name}', and no default value was provided"),
                    None,
                )]);
            }
        }
    } else {
        for arg in args {
            let val = compile_expr(cg, arg, function)?;
            compiled_args.push(val);
            cg.check_and_emit_call_arg_ghosting(arg, function)?;
        }
    }
    compile_direct_call_with_values(cg, func_name, &compiled_args)
}

pub(crate) fn compile_enum_val<'ctx>(
    cg: &mut Codegen<'ctx>,
    tag: usize,
    args: &[Expr],
    fields: &[HrType],
    inline_arity: Option<usize>,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let mut compiled_args = Vec::with_capacity(args.len());
    for (i, arg) in args.iter().enumerate() {
        let raw_val = compile_expr(cg, arg, function)?;
        let val = cg.prepare_aggregate_field_value(arg, raw_val, fields.get(i), function)?;
        compiled_args.push(val);
    }
    if let Some(arity @ (2 | 3)) = inline_arity {
        let i64_b: BasicTypeEnum<'ctx> = cg.i64_type().into();
        let sty = if arity == 2 {
            cg.context.struct_type(&[i64_b, i64_b, i64_b], false)
        } else {
            cg.context.struct_type(&[i64_b, i64_b, i64_b, i64_b], false)
        };
        let mut sv = sty.const_zero();
        sv = cg
            .builder
            .build_insert_value(
                sv,
                cg.i64_type().const_int(tag as u64, false),
                0,
                "enum_tag",
            )
            .map_err(|e| expr_err(format!("insert inline enum tag failed: {e}")))?
            .into_struct_value();
        for (idx, val) in compiled_args.into_iter().enumerate() {
            let w = super::coerce_to_i64(cg, val)?;
            sv = cg
                .builder
                .build_insert_value(sv, w, (1 + idx) as u32, &format!("enum_f{idx}"))
                .map_err(|e| expr_err(format!("insert inline enum field {idx} failed: {e}")))?
                .into_struct_value();
        }
        return Ok(sv.into());
    }
    let payload_ptr: BasicValueEnum<'ctx> = if fields.is_empty() {
        cg.context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into()
    } else if inline_arity.is_some() && fields.len() == 1 {
        let val = compiled_args
            .into_iter()
            .next()
            .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
        let word = super::coerce_to_i64(cg, val)?;
        cg.builder
            .build_int_to_ptr(
                word,
                cg.context.ptr_type(AddressSpace::default()),
                "inline_enum_payload",
            )
            .map_err(|e| expr_err(format!("inline enum inttoptr failed: {e}")))?
            .into()
    } else {
        let field_tys: Vec<BasicTypeEnum<'ctx>> = fields
            .iter()
            .map(|t| super::hr_type_to_llvm(cg, t))
            .collect();
        let payload_struct_ty = cg.context.struct_type(&field_tys, false);
        let alloc_ptr = super::expr_threads::alloc_checked_box(
            cg,
            payload_struct_ty,
            "enum_payload",
            function,
        )?;
        for (i, val) in compiled_args.into_iter().enumerate() {
            let field_ptr = cg
                .builder
                .build_struct_gep(
                    payload_struct_ty,
                    alloc_ptr,
                    i as u32,
                    &format!("field_{i}_ptr"),
                )
                .map_err(|e| expr_err(format!("GEP to payload field {i} failed: {e}")))?;
            cg.builder
                .build_store(field_ptr, val)
                .map_err(|e| expr_err(format!("store payload field {i} failed: {e}")))?;
        }
        alloc_ptr.into()
    };
    let mut enum_val = crate::codegen::enum_type(cg).get_undef();
    enum_val = cg
        .builder
        .build_insert_value(
            enum_val,
            cg.i64_type().const_int(tag as u64, false),
            0,
            "tag",
        )
        .map_err(|e| expr_err(format!("insert tag failed: {e}")))?
        .into_struct_value();
    enum_val = cg
        .builder
        .build_insert_value(enum_val, payload_ptr, 1, "payload")
        .map_err(|e| expr_err(format!("insert payload failed: {e}")))?
        .into_struct_value();
    Ok(enum_val.into())
}

fn call_rt_opt<'ctx>(
    cg: &Codegen<'ctx>,
    fn_name: &str,
    args: &[BasicMetadataValueEnum<'ctx>],
    label: &str,
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    let f = cg
        .module
        .get_function(fn_name)
        .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
    let call = cg
        .builder
        .build_call(f, args, label)
        .map_err(|e| expr_err(format!("{fn_name} call failed: {e}")))?;
    Ok(call.try_as_basic_value().basic())
}

fn emit_llvm_indirect_branch<'ctx>(
    cg: &Codegen<'ctx>,
    ret_ty: BasicTypeEnum<'ctx>,
    params: &[inkwell::types::BasicMetadataTypeEnum<'ctx>],
    fn_ptr: PointerValue<'ctx>,
    args: &[BasicMetadataValueEnum<'ctx>],
    merge_bb: inkwell::basic_block::BasicBlock<'ctx>,
    label: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let fn_ty = match ret_ty {
        BasicTypeEnum::IntType(it) => it.fn_type(params, false),
        BasicTypeEnum::FloatType(ft) => ft.fn_type(params, false),
        BasicTypeEnum::PointerType(pt) => pt.fn_type(params, false),
        BasicTypeEnum::StructType(st) => st.fn_type(params, false),
        _ => cg.i64_type().fn_type(params, false),
    };
    let call = cg
        .builder
        .build_indirect_call(fn_ty, fn_ptr, args, label)
        .map_err(|e| expr_err(format!("{label} call failed: {e}")))?;
    let ret = call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("{label} br failed: {e}")))?;
    Ok(ret)
}

/// Compiles an indirect call through a thin function pointer (`>= 0`) or bit-63 fat closure (`< 0`).
pub(crate) fn compile_indirect_closure_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    callee: &Expr,
    args: &[Expr],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let callee_hr_ty = infer_hr_type(cg, callee).map(|t| resolve_codegen_alias(cg, &t).clone());
    let (param_hr_tys, ret_hr_ty) = match callee_hr_ty {
        Some(HrType::Function(ps, ret)) => (Some(ps), resolve_codegen_alias(cg, &ret).clone()),
        _ => (None, HrType::Int),
    };
    let raw_callee = compile_expr(cg, callee, function)?;
    let callee_i64 = super::coerce_to_i64(cg, raw_callee)?;
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());

    let mut llvm_param_tys = Vec::with_capacity(args.len());
    let mut coerced_args: Vec<BasicMetadataValueEnum<'ctx>> = Vec::with_capacity(args.len());
    for (i, arg) in args.iter().enumerate() {
        let val = compile_expr(cg, arg, function)?;
        cg.check_and_emit_call_arg_ghosting(arg, function)?;
        let expected = param_hr_tys
            .as_ref()
            .and_then(|ps| ps.get(i))
            .map(|pty| super::hr_type_to_llvm(cg, pty))
            .unwrap_or_else(|| val.get_type());
        llvm_param_tys.push(expected.into());
        coerced_args.push(coerce_arg_type(cg, val, expected)?.into());
    }

    let ret_llvm_ty = if matches!(ret_hr_ty, HrType::Bool | HrType::Void) {
        cg.i64_type().into()
    } else {
        super::hr_type_to_llvm(cg, &ret_hr_ty)
    };
    let zero_i64 = cg.i64_type().const_int(0, false);
    let is_fat = cg
        .builder
        .build_int_compare(IntPredicate::SLT, callee_i64, zero_i64, "is_fat_closure")
        .map_err(|e| expr_err(format!("closure tag cmp failed: {e}")))?;
    let fat_bb = cg.context.append_basic_block(function, "closure_fat");
    let thin_bb = cg.context.append_basic_block(function, "closure_thin");
    let merge_bb = cg.context.append_basic_block(function, "closure_merge");
    cg.builder
        .build_conditional_branch(is_fat, fat_bb, thin_bb)
        .map_err(|e| expr_err(format!("closure cond_br failed: {e}")))?;

    cg.builder.position_at_end(fat_bb);
    let mask = cg.i64_type().const_int(i64::MAX as u64, false);
    let unmasked = cg
        .builder
        .build_and(callee_i64, mask, "unmask_cl")
        .map_err(|e| expr_err(format!("closure unmask failed: {e}")))?;
    let rec_ptr = cg
        .builder
        .build_int_to_ptr(unmasked, ptr_ty, "closure_rec_ptr")
        .map_err(|e| expr_err(format!("closure rec inttoptr failed: {e}")))?;
    let fat_fn_ptr = cg
        .builder
        .build_load(ptr_ty, rec_ptr, "fat_fn_ptr")
        .map_err(|e| expr_err(format!("load fat fn_ptr failed: {e}")))?
        .into_pointer_value();
    let mut fat_param_tys = Vec::with_capacity(1 + llvm_param_tys.len());
    fat_param_tys.push(ptr_ty.into());
    fat_param_tys.extend_from_slice(&llvm_param_tys);
    let mut fat_args = Vec::with_capacity(1 + coerced_args.len());
    fat_args.push(rec_ptr.into());
    fat_args.extend_from_slice(&coerced_args);
    let fat_ret = emit_llvm_indirect_branch(
        cg,
        ret_llvm_ty,
        &fat_param_tys,
        fat_fn_ptr,
        &fat_args,
        merge_bb,
        "fat_cl",
    )?;

    cg.builder.position_at_end(thin_bb);
    let thin_fn_ptr = cg
        .builder
        .build_int_to_ptr(callee_i64, ptr_ty, "thin_fn_ptr")
        .map_err(|e| expr_err(format!("thin closure inttoptr failed: {e}")))?;
    let thin_ret = emit_llvm_indirect_branch(
        cg,
        ret_llvm_ty,
        &llvm_param_tys,
        thin_fn_ptr,
        &coerced_args,
        merge_bb,
        "thin_cl",
    )?;

    cg.builder.position_at_end(merge_bb);
    let phi = cg
        .builder
        .build_phi(ret_llvm_ty, "closure_call_res")
        .map_err(|e| expr_err(format!("closure call phi failed: {e}")))?;
    phi.add_incoming(&[(&fat_ret, fat_bb), (&thin_ret, thin_bb)]);
    let raw_ret = phi.as_basic_value();
    if ret_hr_ty == HrType::Bool && raw_ret.is_int_value() {
        let b_val = cg
            .builder
            .build_int_truncate(raw_ret.into_int_value(), cg.bool_type(), "closure_ret_bool")
            .map_err(|e| expr_err(format!("closure bool trunc failed: {e}")))?;
        return Ok(b_val.into());
    }
    Ok(raw_ret)
}

/// Determines whether an expression produces a **Borrowed** or **Owned** string.
pub(crate) fn infer_ownership(expr: &crate::ast::Expr) -> crate::consent::env::OwnershipState {
    use crate::{ast::Expr, consent::env::OwnershipState};
    match expr {
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::FieldAccess { .. } => {
            OwnershipState::Borrowed
        }
        Expr::Index { index, .. } => {
            let effective = match index.as_ref() {
                Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                other => other,
            };
            if matches!(effective, Expr::StringLit { .. }) {
                OwnershipState::Borrowed
            } else {
                OwnershipState::Owned
            }
        }
        Expr::Call { callee, .. } => {
            if let Expr::PathExpr { segments, .. } = callee.as_ref() {
                if matches!(
                    segments.join("::").as_str(),
                    "http::status_text" | "io::mime_type" | "fax::mime_type"
                ) {
                    return OwnershipState::Borrowed;
                }
            }
            OwnershipState::Owned
        }
        _ => OwnershipState::Owned,
    }
}
