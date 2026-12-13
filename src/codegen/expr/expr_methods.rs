use super::*;

// ── Method call compilation ─────────────────────────────────────

/// Compiles `receiver->method(args)` by dispatching to the appropriate
/// runtime function based on the method name.
pub(crate) fn compile_method_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    receiver: &Expr,
    method: &str,
    args: &[Expr],
    labels: &[Option<String>],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    // Determine the mangled method name for kwargs reordering (resolving `aka` aliases & refs)
    let recv_hr_ty = infer_hr_type(cg, receiver);
    let resolved_recv_ty = recv_hr_ty
        .as_ref()
        .map(|t| resolve_codegen_alias(cg, t).clone());
    let mangled_name = match recv_hr_ty.as_ref().map(|t| unwrap_ref_type(cg, t.clone())) {
        Some(HrType::Named(ref type_name)) => {
            let resolved_type = cg
                .lookup_impl_target_name(type_name)
                .unwrap_or_else(|| type_name.clone());
            Some(format!("{resolved_type}_{method}"))
        }
        _ => None,
    };
    let is_user_impl_call = mangled_name
        .as_ref()
        .is_some_and(|mangled| cg.functions.contains_key(mangled));

    // Avoid loading the entire struct by value when passing a place pointer to a user impl method.
    let recv_arg_or_val = if is_user_impl_call
        && matches!(resolved_recv_ty, Some(HrType::Named(_)))
        && is_place(receiver)
    {
        match resolve_place(cg, receiver, function) {
            Ok(place) => place.ptr.into(),
            Err(_not_place) => compile_expr(cg, receiver, function)?,
        }
    } else {
        compile_expr(cg, receiver, function)?
    };

    // Reorder args based on kwargs labels if present
    let reordered_args = if let Some(ref mangled) = mangled_name {
        reorder_codegen_kwargs(cg, mangled, args, labels)?
    } else {
        None
    };
    let args = match reordered_args.as_deref() {
        Some(reordered) => reordered,
        None => args,
    };

    // Compile method arguments along with their inferred AST types
    let mut compiled_args = Vec::with_capacity(args.len());
    let mut arg_hr_types = Vec::with_capacity(args.len());
    for arg in args {
        let arg_ty = infer_hr_type(cg, arg);
        let val = compile_expr(cg, arg, function)?;
        compiled_args.push(val);
        arg_hr_types.push(arg_ty);
        cg.check_and_emit_call_arg_ghosting(arg, function)?;
    }

    // Try user-defined impl method first
    if is_user_impl_call {
        if let Some(ref mangled) = mangled_name {
            let mut all_args = Vec::with_capacity(1 + compiled_args.len());
            all_args.push(recv_arg_or_val);
            all_args.extend_from_slice(&compiled_args);
            if let Some(defaults) = cg.function_defaults.get(mangled).cloned() {
                for (idx, opt_default) in defaults.iter().enumerate().skip(all_args.len()) {
                    let Some(default_expr) = opt_default else {
                        return Err(vec![HrError::new(
                            ErrorKind::Io,
                            format!(
                                "Missing argument {idx} for method call to '{mangled}', and no default value was provided"
                            ),
                            None,
                        )]);
                    };
                    all_args.push(compile_expr(cg, default_expr, function)?);
                }
            }
            return compile_direct_call_with_values(cg, mangled, &all_args);
        }
    }
    let recv_val = recv_arg_or_val;

    // Universal `to_string` method across all types (including structs and references)
    if method == "to_string" {
        return coerce_typed_to_string_ptr(cg, recv_val, recv_hr_ty.as_ref());
    }

    // Auto-dereference `&T` / `&jk T` receivers before dispatching built-in methods
    let (deref_recv, mut deref_ty) = deref_refs_for_value(cg, recv_val, recv_hr_ty)?;

    // Upgrade unannotated empty `{||}` (`HashMap(Void, Void)`) on first `insert` / `set`.
    if matches!(method, "insert") && arg_hr_types.len() >= 2 {
        if let Some(HrType::HashMap(ref k, ref v)) = deref_ty {
            if **k == HrType::Void && **v == HrType::Void {
                if let (Some(kt), Some(vt)) = (
                    arg_hr_types[0].clone().map(|t| unwrap_ref_type(cg, t)),
                    arg_hr_types[1].clone().map(|t| unwrap_ref_type(cg, t)),
                ) {
                    let upgraded = HrType::HashMap(Box::new(kt), Box::new(vt));
                    if let Expr::Ident { name, .. } = receiver {
                        let resolved = cg.resolve_var_name(name);
                        cg.var_hr_types.insert(resolved, upgraded.clone());
                    }
                    deref_ty = Some(upgraded);
                }
            }
        }
    }

    // If receiver is an i64 handle, dispatch to handle-based methods
    if deref_recv.is_int_value() {
        return compile_handle_method(
            cg,
            deref_recv,
            deref_ty.as_ref(),
            method,
            &compiled_args,
            &arg_hr_types,
            function,
        );
    }

    // Dispatch to string methods strictly when receiver is an `HrType::Str` C string
    if is_c_string_value(cg, deref_recv, deref_ty.as_ref()) {
        let mut derefed_args = Vec::with_capacity(compiled_args.len());
        for (a_val, a_ty) in compiled_args.into_iter().zip(arg_hr_types) {
            let (dv, _) = deref_refs_for_value(cg, a_val, a_ty)?;
            derefed_args.push(dv);
        }
        return compile_string_method(cg, deref_recv, method, &derefed_args);
    }

    Err(expr_err(format!(
        "Unsupported method '{method}' on receiver type {deref_ty:?} in LLVM codegen"
    )))
}

fn coerce_method_str_arg<'ctx>(
    cg: &Codegen<'ctx>,
    args: &[BasicValueEnum<'ctx>],
    arg_tys: &[Option<HrType>],
    idx: usize,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let Some(&raw_val) = args.get(idx) else {
        return Ok(cg
            .context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into());
    };
    let arg_ty = arg_tys
        .get(idx)
        .cloned()
        .flatten()
        .map(|t| resolve_codegen_alias(cg, &t).clone());
    let was_ref = matches!(arg_ty, Some(HrType::Ref(..) | HrType::RefMut(..)));
    let (val, deref_ty) = deref_refs_for_value(cg, raw_val, arg_ty)?;
    if is_c_string_value(cg, val, deref_ty.as_ref()) {
        Ok(val)
    } else if !was_ref && val.is_int_value() {
        coerce_to_ptr(cg, val)
    } else {
        coerce_typed_to_string_ptr(cg, val, deref_ty.as_ref())
    }
}

fn coerce_method_poly_str_arg<'ctx>(
    cg: &Codegen<'ctx>,
    args: &[BasicValueEnum<'ctx>],
    arg_tys: &[Option<HrType>],
    idx: usize,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let Some(&raw_val) = args.get(idx) else {
        return Ok(cg
            .context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into());
    };
    let arg_ty = arg_tys.get(idx).cloned().flatten();
    if raw_val.is_int_value() && arg_ty.is_none() {
        coerce_to_ptr(cg, raw_val)
    } else {
        coerce_typed_to_string_ptr(cg, raw_val, arg_ty.as_ref())
    }
}

/// Compiles a method call on a handle-based object (HashMap, Array, etc.).
pub(crate) fn compile_handle_method<'ctx>(
    cg: &mut Codegen<'ctx>,
    handle: BasicValueEnum<'ctx>,
    recv_hr_ty: Option<&HrType>,
    method: &str,
    args: &[BasicValueEnum<'ctx>],
    arg_tys: &[Option<HrType>],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let resolved_recv_ty = recv_hr_ty.map(|t| resolve_codegen_alias(cg, t));
    let map_kv: Option<(&HrType, &HrType)> = match resolved_recv_ty {
        Some(HrType::HashMap(k, v)) => Some((k.as_ref(), v.as_ref())),
        _ => None,
    };
    let eff_key_ty = map_kv
        .map(|(k, _)| k)
        .filter(|k| **k != HrType::Void)
        .or_else(|| arg_tys.first().and_then(Option::as_ref));
    let eff_val_ty = map_kv
        .map(|(_, v)| v)
        .filter(|v| **v != HrType::Void)
        .or_else(|| arg_tys.get(1).and_then(Option::as_ref));

    match method {
        "get" => {
            let int_key = is_hashmap_int_key(cg, eff_key_ty);
            let word_val = map_kv.is_some_and(|(_, v)| is_hashmap_word_val(cg, Some(v)));
            let fn_name = match (int_key, word_val) {
                (false, false) => "hr_hashmap_get_option",
                (false, true) => "hr_hashmap_get_option_word",
                (true, false) => "hr_hashmap_get_option_int_str",
                (true, true) => "hr_hashmap_get_option_int_word",
            };
            let get_fn = cg
                .module
                .get_function(fn_name)
                .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
            let key_meta: inkwell::values::BasicMetadataValueEnum<'ctx> = if int_key {
                let raw_k = args
                    .first()
                    .copied()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
                pack_llvm_hashmap_word(cg, raw_k, eff_key_ty.cloned(), false)?.into()
            } else {
                coerce_method_str_arg(cg, args, arg_tys, 0)?.into()
            };
            let call = cg
                .builder
                .build_call(get_fn, &[handle.into(), key_meta], "hm_get_opt")
                .map_err(|e| expr_err(format!("hashmap get call failed: {e}")))?;
            Ok(call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into()))
        }
        "insert" => {
            let raw_k = args
                .first()
                .copied()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
            let raw_v = args
                .get(1)
                .copied()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
            emit_llvm_hashmap_insert(
                cg,
                handle,
                raw_k,
                eff_key_ty.cloned(),
                raw_v,
                eff_val_ty.cloned(),
                true,
            )?;
            Ok(cg.i64_type().const_int(0, false).into())
        }
        "remove" if map_kv.is_some() => {
            if is_hashmap_int_key(cg, eff_key_ty) {
                let remove_fn = cg
                    .module
                    .get_function("hr_hashmap_remove_int")
                    .ok_or_else(|| expr_err("hr_hashmap_remove_int not declared".to_string()))?;
                let raw_k = args
                    .first()
                    .copied()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
                let kw = pack_llvm_hashmap_word(cg, raw_k, eff_key_ty.cloned(), false)?;
                cg.builder
                    .build_call(remove_fn, &[handle.into(), kw.into()], "")
                    .map_err(|e| expr_err(format!("hashmap remove_int call failed: {e}")))?;
            } else {
                let remove_fn = cg
                    .module
                    .get_function("hr_hashmap_remove")
                    .ok_or_else(|| expr_err("hr_hashmap_remove not declared".to_string()))?;
                let key = coerce_method_str_arg(cg, args, arg_tys, 0)?;
                cg.builder
                    .build_call(remove_fn, &[handle.into(), key.into()], "")
                    .map_err(|e| expr_err(format!("hashmap remove call failed: {e}")))?;
            }
            Ok(cg.i64_type().const_int(0, false).into())
        }
        "clear"
            if args.is_empty()
                && (map_kv.is_some() || matches!(resolved_recv_ty, Some(HrType::Array(_)))) =>
        {
            let sym = if matches!(resolved_recv_ty, Some(HrType::Array(_))) {
                "hr_array_clear"
            } else {
                "hr_hashmap_clear"
            };
            let clear_fn = cg
                .module
                .get_function(sym)
                .ok_or_else(|| expr_err(format!("{sym} not declared")))?;
            cg.builder
                .build_call(clear_fn, &[handle.into()], "")
                .map_err(|e| expr_err(format!("{sym} call failed: {e}")))?;
            Ok(cg.i64_type().const_int(0, false).into())
        }
        "contains" => {
            let raw_res = if let Some(HrType::Array(inner)) = resolved_recv_ty {
                let first_arg = args.first().copied();
                let first_ty = arg_tys.first().and_then(|t| t.as_ref());
                let is_str = *resolve_codegen_alias(cg, inner) == HrType::Str
                    || first_arg.is_some_and(|v| is_c_string_value(cg, v, first_ty));
                if is_str {
                    let contains_fn =
                        cg.module
                            .get_function("hr_array_contains_str")
                            .ok_or_else(|| {
                                expr_err("hr_array_contains_str not declared".to_string())
                            })?;
                    let val = coerce_method_str_arg(cg, args, arg_tys, 0)?;
                    cg.builder
                        .build_call(
                            contains_fn,
                            &[handle.into(), val.into()],
                            "arr_contains_str",
                        )
                        .map_err(|e| expr_err(format!("array contains_str call failed: {e}")))?
                } else {
                    let contains_fn =
                        cg.module
                            .get_function("hr_array_contains_int")
                            .ok_or_else(|| {
                                expr_err("hr_array_contains_int not declared".to_string())
                            })?;
                    let val = match args.first().copied() {
                        Some(v) => super::coerce_to_i64(cg, v)?,
                        None => cg.i64_type().const_int(0, false),
                    };
                    cg.builder
                        .build_call(
                            contains_fn,
                            &[handle.into(), val.into()],
                            "arr_contains_int",
                        )
                        .map_err(|e| expr_err(format!("array contains_int call failed: {e}")))?
                }
            } else if is_hashmap_int_key(cg, eff_key_ty) {
                let contains_fn = cg
                    .module
                    .get_function("hr_hashmap_contains_int")
                    .ok_or_else(|| expr_err("hr_hashmap_contains_int not declared".to_string()))?;
                let raw_k = args
                    .first()
                    .copied()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
                let kw = pack_llvm_hashmap_word(cg, raw_k, eff_key_ty.cloned(), false)?;
                cg.builder
                    .build_call(contains_fn, &[handle.into(), kw.into()], "hm_contains_int")
                    .map_err(|e| expr_err(format!("hashmap contains_int call failed: {e}")))?
            } else {
                let contains_fn = cg
                    .module
                    .get_function("hr_hashmap_contains")
                    .ok_or_else(|| expr_err("hr_hashmap_contains not declared".to_string()))?;
                let key = coerce_method_str_arg(cg, args, arg_tys, 0)?;
                cg.builder
                    .build_call(contains_fn, &[handle.into(), key.into()], "hm_contains")
                    .map_err(|e| expr_err(format!("hashmap contains call failed: {e}")))?
            };
            let raw_int = raw_res
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                .into_int_value();
            let cmp = cg
                .builder
                .build_int_compare(
                    IntPredicate::NE,
                    raw_int,
                    raw_int.get_type().const_int(0, false),
                    "contains_bool",
                )
                .map_err(|e| expr_err(format!("contains bool compare failed: {e}")))?;
            Ok(cmp.into())
        }
        "len" => {
            if let Some(HrType::Array(inner)) = resolved_recv_ty {
                let re = resolve_codegen_alias(cg, inner);
                if *re != HrType::Str && *re != HrType::Void {
                    let h_i64 = super::coerce_to_i64(cg, handle)?;
                    return emit_fast_int_array_len(cg, h_i64, function).map(Into::into);
                }
            }
            let fn_name = match resolved_recv_ty {
                Some(HrType::Array(_)) => "hr_array_len",
                Some(HrType::HashMap(_, _)) => "hr_hashmap_len",
                _ => "hr_hashmap_len",
            };
            let len_fn = cg
                .module
                .get_function(fn_name)
                .or_else(|| cg.module.get_function("hr_array_len"))
                .ok_or_else(|| expr_err("no len function declared".to_string()))?;
            let call = cg
                .builder
                .build_call(len_fn, &[handle.into()], "handle_len")
                .map_err(|e| expr_err(format!("len call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
        "is_empty" => {
            let len_v = if let Some(HrType::Array(inner)) = resolved_recv_ty {
                let re = resolve_codegen_alias(cg, inner);
                if *re != HrType::Str && *re != HrType::Void {
                    let h_i64 = super::coerce_to_i64(cg, handle)?;
                    emit_fast_int_array_len(cg, h_i64, function)?
                } else {
                    let len_fn = cg
                        .module
                        .get_function("hr_array_len")
                        .ok_or_else(|| expr_err("hr_array_len not declared".to_string()))?;
                    cg.builder
                        .build_call(len_fn, &[handle.into()], "handle_is_empty_len")
                        .map_err(|e| expr_err(format!("is_empty len call failed: {e}")))?
                        .try_as_basic_value()
                        .basic()
                        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                        .into_int_value()
                }
            } else {
                let len_fn = cg
                    .module
                    .get_function("hr_hashmap_len")
                    .ok_or_else(|| expr_err("hr_hashmap_len not declared".to_string()))?;
                cg.builder
                    .build_call(len_fn, &[handle.into()], "handle_is_empty_len")
                    .map_err(|e| expr_err(format!("is_empty len call failed: {e}")))?
                    .try_as_basic_value()
                    .basic()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                    .into_int_value()
            };
            cg.builder
                .build_int_compare(
                    IntPredicate::EQ,
                    len_v,
                    cg.i64_type().const_int(0, false),
                    "is_empty_b",
                )
                .map(Into::into)
                .map_err(|e| expr_err(format!("is_empty cmp failed: {e}")))
        }
        "keys" => {
            let fn_name = if map_kv.is_some_and(|(k, _)| is_hashmap_int_key(cg, Some(k))) {
                "hr_hashmap_keys_word"
            } else {
                "hr_hashmap_keys"
            };
            let keys_fn = cg
                .module
                .get_function(fn_name)
                .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
            let call = cg
                .builder
                .build_call(keys_fn, &[handle.into()], "hm_keys")
                .map_err(|e| expr_err(format!("hashmap keys call failed: {e}")))?;
            Ok(call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into()))
        }
        "values" => {
            let fn_name = if map_kv.is_some_and(|(_, v)| is_hashmap_word_val(cg, Some(v))) {
                "hr_hashmap_values_word"
            } else {
                "hr_hashmap_values"
            };
            let values_fn = cg
                .module
                .get_function(fn_name)
                .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
            let call = cg
                .builder
                .build_call(values_fn, &[handle.into()], "hm_values")
                .map_err(|e| expr_err(format!("hashmap values call failed: {e}")))?;
            Ok(call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into()))
        }
        "join" => {
            let join_fn = cg
                .module
                .get_function("hr_array_join")
                .ok_or_else(|| expr_err("hr_array_join not declared".to_string()))?;
            let sep = coerce_method_str_arg(cg, args, arg_tys, 0)?;
            let call = cg
                .builder
                .build_call(join_fn, &[handle.into(), sep.into()], "arr_join")
                .map_err(|e| expr_err(format!("array join call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "reverse" => {
            let rev_fn = cg
                .module
                .get_function("hr_array_reverse")
                .ok_or_else(|| expr_err("hr_array_reverse not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(rev_fn, &[handle.into()], "arr_rev")
                .map_err(|e| expr_err(format!("array reverse call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
        "map" => {
            let map_fn = cg
                .module
                .get_function("hr_array_map")
                .ok_or_else(|| expr_err("hr_array_map not declared".to_string()))?;
            let closure_ptr = args
                .first()
                .copied()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
            let call = cg
                .builder
                .build_call(map_fn, &[handle.into(), closure_ptr.into()], "arr_map")
                .map_err(|e| expr_err(format!("array map call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
        "filter" => {
            let filter_fn = cg
                .module
                .get_function("hr_array_filter")
                .ok_or_else(|| expr_err("hr_array_filter not declared".to_string()))?;
            let closure_ptr = args
                .first()
                .copied()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
            let call = cg
                .builder
                .build_call(
                    filter_fn,
                    &[handle.into(), closure_ptr.into()],
                    "arr_filter",
                )
                .map_err(|e| expr_err(format!("array filter call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }

        "put_on" => {
            let put_on_fn = cg
                .module
                .get_function("hr_template_context_put_on")
                .ok_or_else(|| expr_err("hr_template_context_put_on not declared".to_string()))?;
            let key = coerce_method_str_arg(cg, args, arg_tys, 0)?;
            let val = coerce_method_poly_str_arg(cg, args, arg_tys, 1)?;
            cg.builder
                .build_call(
                    put_on_fn,
                    &[handle.into(), key.into(), val.into()],
                    "ctx_put_on",
                )
                .map_err(|e| expr_err(format!("template context put_on call failed: {e}")))?;
            Ok(cg.i64_type().const_int(0, false).into())
        }

        other if matches!(resolved_recv_ty, Some(HrType::Array(_))) => Err(expr_err(format!(
            "Unsupported array method '{other}' in LLVM codegen"
        ))),

        // Default: try calling hr_hashmap_get for field-like access
        _ => {
            let get_fn = cg
                .module
                .get_function("hr_hashmap_get")
                .ok_or_else(|| expr_err("hr_hashmap_get not declared".to_string()))?;
            let method_str = cg
                .builder
                .build_global_string_ptr(method, "method_name")
                .map_err(|e| expr_err(format!("method str failed: {e}")))?;
            let call = cg
                .builder
                .build_call(
                    get_fn,
                    &[handle.into(), method_str.as_pointer_value().into()],
                    "hm_get_field",
                )
                .map_err(|e| expr_err(format!("hashmap get field call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
    }
}

/// Coerces a value to a pointer type. If it's already a pointer, return as-is.
/// If it's an integer, perform inttoptr (for ptrtoint'd string handles).
pub(crate) fn coerce_to_ptr<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if val.is_pointer_value() {
        Ok(val)
    } else if val.is_int_value() {
        let ptr_ty = cg.context.ptr_type(inkwell::AddressSpace::default());
        let ptr = cg
            .builder
            .build_int_to_ptr(val.into_int_value(), ptr_ty, "arg_itp")
            .map_err(|e| expr_err(format!("inttoptr arg coercion failed: {e}")))?;
        Ok(ptr.into())
    } else {
        Ok(val)
    }
}

/// Compiles the length operator `#expr` by dereferencing any `&T`/`&jk T` reference
/// and dispatching to `hr_str_len` (for `$_$`) or `hr_array_len` (for collection handles).
pub(crate) fn compile_length<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if let Some(name) = crate::middle::peel_deref_ident(value) {
        if let Some(&cached) = cg.cached_int_slices.get(name) {
            return emit_cached_int_array_len(cg, cached, function).map(Into::into);
        }
    }
    let raw_ty = infer_hr_type(cg, value);
    let raw_val = compile_expr(cg, value, function)?;
    let (val, deref_ty) = deref_refs_for_value(cg, raw_val, raw_ty)?;
    if is_c_string_value(cg, val, deref_ty.as_ref()) {
        let str_len_fn = cg
            .module
            .get_function("hr_str_len")
            .ok_or_else(|| expr_err("hr_str_len not declared".to_string()))?;
        let call = cg
            .builder
            .build_call(str_len_fn, &[val.into()], "str_len_call")
            .map_err(|e| expr_err(format!("str len call failed: {e}")))?;
        return match call.try_as_basic_value().basic() {
            Some(v) => Ok(v),
            None => Ok(cg.i64_type().const_int(0, false).into()),
        };
    }
    if let Some(HrType::Array(ref inner)) = deref_ty.as_ref().map(|t| resolve_codegen_alias(cg, t))
    {
        let re = resolve_codegen_alias(cg, inner);
        if *re != HrType::Str && *re != HrType::Void {
            let h_i64 = super::coerce_to_i64(cg, val)?;
            return emit_fast_int_array_len(cg, h_i64, function).map(Into::into);
        }
    }
    if matches!(
        deref_ty.as_ref().map(|t| resolve_codegen_alias(cg, t)),
        Some(HrType::HashMap(..))
    ) {
        if let Some(hm_len_fn) = cg.module.get_function("hr_hashmap_len") {
            let h_i64 = super::coerce_to_i64(cg, val)?;
            let call = cg
                .builder
                .build_call(hm_len_fn, &[h_i64.into()], "hm_len_call")
                .map_err(|e| expr_err(format!("hashmap len call failed: {e}")))?;
            return Ok(call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into()));
        }
    }
    let len_fn = cg
        .module
        .get_function("hr_array_len")
        .ok_or_else(|| expr_err("hr_array_len not declared".to_string()))?;
    let handle_val = if val.is_pointer_value() {
        super::coerce_to_i64(cg, val)?.into()
    } else {
        val
    };
    let call = cg
        .builder
        .build_call(len_fn, &[handle_val.into()], "len_call")
        .map_err(|e| expr_err(format!("array len call failed: {e}")))?;
    match call.try_as_basic_value().basic() {
        Some(v) => Ok(v),
        None => Ok(cg.i64_type().const_int(0, false).into()),
    }
}

/// Compiles `yeet(collection, value)` — pushes a value onto an array handle.
pub(crate) fn compile_yeet<'ctx>(
    cg: &mut Codegen<'ctx>,
    collection: &Expr,
    value: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let coll_ty = infer_hr_type(cg, collection);
    let raw_coll = compile_expr(cg, collection, function)?;
    let (handle, deref_coll_ty) = deref_refs_for_value(cg, raw_coll, coll_ty)?;
    let val_ty = infer_hr_type(cg, value);
    let val = compile_expr(cg, value, function)?;
    let val_is_str = is_c_string_value(cg, val, val_ty.as_ref());
    if !val_is_str {
        cg.check_and_emit_move_ghosting(value, function)?;
    }

    let resolved_elem_is_str = match deref_coll_ty.as_ref().map(|t| resolve_codegen_alias(cg, t)) {
        Some(HrType::Array(inner)) => Some(*resolve_codegen_alias(cg, inner) == HrType::Str),
        _ => None,
    };
    if val_is_str || resolved_elem_is_str == Some(true) {
        let push_str_fn = cg
            .module
            .get_function("hr_array_push_str")
            .ok_or_else(|| expr_err("hr_array_push_str not declared".to_string()))?;
        let str_val = if val_is_str {
            val
        } else if val.is_int_value() && val_ty.is_none() {
            coerce_to_str_ptr(cg, val)?
        } else {
            coerce_typed_to_string_ptr(cg, val, val_ty.as_ref())?
        };
        cg.builder
            .build_call(push_str_fn, &[handle.into(), str_val.into()], "push_str")
            .map_err(|e| expr_err(format!("array push_str call failed: {e}")))?;
        return Ok(cg.i64_type().const_int(0, false).into());
    }
    if resolved_elem_is_str == Some(false) || val.is_float_value() {
        let push_int_fn = cg
            .module
            .get_function("hr_array_push_int")
            .ok_or_else(|| expr_err("hr_array_push_int not declared".to_string()))?;
        let int_val =
            if !val.is_int_value() || val.into_int_value().get_type().get_bit_width() != 64 {
                crate::codegen::pack_llvm_word_value(cg, val)?.into()
            } else {
                val
            };
        if !try_emit_llvm_cached_int_push(
            cg,
            collection,
            handle.into_int_value(),
            int_val.into_int_value(),
            push_int_fn,
            function,
        )? {
            cg.builder
                .build_call(push_int_fn, &[handle.into(), int_val.into()], "push_int")
                .map_err(|e| expr_err(format!("array push_int call failed: {e}")))?;
        }
        return Ok(cg.i64_type().const_int(0, false).into());
    }

    let is_int_fn = cg
        .module
        .get_function("hr_array_is_int")
        .ok_or_else(|| expr_err("hr_array_is_int not declared".to_string()))?;
    let is_int_call = cg
        .builder
        .build_call(is_int_fn, &[handle.into()], "is_int")
        .map_err(|e| expr_err(format!("array_is_int call failed: {e}")))?;
    let is_int = is_int_call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
    let is_int_bool = cg
        .builder
        .build_int_compare(
            IntPredicate::NE,
            is_int.into_int_value(),
            cg.i64_type().const_int(0, false),
            "is_int_cmp",
        )
        .map_err(|e| expr_err(format!("is_int compare failed: {e}")))?;

    let int_bb = cg.context.append_basic_block(function, "push_int_bb");
    let str_bb = cg.context.append_basic_block(function, "push_str_bb");
    let merge_bb = cg.context.append_basic_block(function, "push_merge");

    cg.builder
        .build_conditional_branch(is_int_bool, int_bb, str_bb)
        .map_err(|e| expr_err(format!("push branch failed: {e}")))?;

    cg.builder.position_at_end(int_bb);
    let push_int_fn = cg
        .module
        .get_function("hr_array_push_int")
        .ok_or_else(|| expr_err("hr_array_push_int not declared".to_string()))?;
    let int_val = if !val.is_int_value() || val.into_int_value().get_type().get_bit_width() != 64 {
        crate::codegen::pack_llvm_word_value(cg, val)?.into()
    } else {
        val
    };
    cg.builder
        .build_call(push_int_fn, &[handle.into(), int_val.into()], "push_int")
        .map_err(|e| expr_err(format!("array push_int call failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("push_int br failed: {e}")))?;

    cg.builder.position_at_end(str_bb);
    let push_str_fn = cg
        .module
        .get_function("hr_array_push_str")
        .ok_or_else(|| expr_err("hr_array_push_str not declared".to_string()))?;
    let str_val = if val.is_int_value() && val_ty.is_none() {
        coerce_to_str_ptr(cg, val)?
    } else {
        coerce_typed_to_string_ptr(cg, val, val_ty.as_ref())?
    };
    cg.builder
        .build_call(push_str_fn, &[handle.into(), str_val.into()], "push_str")
        .map_err(|e| expr_err(format!("array push_str call failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("push_str br failed: {e}")))?;

    cg.builder.position_at_end(merge_bb);
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles `withdraw(collection)` — pops the last element from an array handle
/// and returns a tagged `Option` `{ tag, payload }` (`{0, 0}` when empty,
/// `{1, int_val}` for integer arrays, `{2, str_ptr_as_i64}` for string arrays).
pub(crate) fn compile_withdraw<'ctx>(
    cg: &mut Codegen<'ctx>,
    collection: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let coll_ty = infer_hr_type(cg, collection);
    let raw_coll = compile_expr(cg, collection, function)?;
    let (handle, deref_ty) = deref_refs_for_value(cg, raw_coll, coll_ty)?;
    if let Some(HrType::Array(ref inner)) = deref_ty.as_ref().map(|t| resolve_codegen_alias(cg, t))
    {
        let re = resolve_codegen_alias(cg, inner);
        if *re != HrType::Str
            && *re != HrType::Void
            && cg.module.get_function("hr_array_try_pop_int").is_some()
        {
            let h_i64 = super::coerce_to_i64(cg, handle)?;
            return emit_fast_int_array_try_pop(cg, h_i64);
        }
    }
    compile_withdraw_handle(cg, handle, function)
}

pub(crate) fn compile_withdraw_handle<'ctx>(
    cg: &mut Codegen<'ctx>,
    handle: BasicValueEnum<'ctx>,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    use inkwell::values::BasicValue;
    let len_fn = cg
        .module
        .get_function("hr_array_len")
        .ok_or_else(|| expr_err("hr_array_len not declared".to_string()))?;
    let len_call = cg
        .builder
        .build_call(len_fn, &[handle.into()], "pop_len")
        .map_err(|e| expr_err(format!("array_len call failed: {e}")))?;
    let len_val = len_call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
        .into_int_value();
    let has_elem = cg
        .builder
        .build_int_compare(
            IntPredicate::SGT,
            len_val,
            cg.i64_type().const_int(0, false),
            "pop_nonempty",
        )
        .map_err(|e| expr_err(format!("pop_nonempty compare failed: {e}")))?;

    let nonempty_bb = cg.context.append_basic_block(function, "pop_nonempty_bb");
    let empty_bb = cg.context.append_basic_block(function, "pop_empty_bb");
    let int_bb = cg.context.append_basic_block(function, "pop_int");
    let str_bb = cg.context.append_basic_block(function, "pop_str");
    let merge_bb = cg.context.append_basic_block(function, "pop_merge");

    cg.builder
        .build_conditional_branch(has_elem, nonempty_bb, empty_bb)
        .map_err(|e| expr_err(format!("pop empty branch failed: {e}")))?;

    // Empty array path -> nope `{0, 0}`
    cg.builder.position_at_end(empty_bb);
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("pop empty merge br failed: {e}")))?;

    // Non-empty path: dispatch int vs string array via hr_array_is_int
    cg.builder.position_at_end(nonempty_bb);
    let is_int_fn = cg
        .module
        .get_function("hr_array_is_int")
        .ok_or_else(|| expr_err("hr_array_is_int not declared".to_string()))?;
    let is_int_call = cg
        .builder
        .build_call(is_int_fn, &[handle.into()], "is_int")
        .map_err(|e| expr_err(format!("array_is_int call failed: {e}")))?;
    let is_int = is_int_call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
    let is_int_bool = cg
        .builder
        .build_int_compare(
            IntPredicate::NE,
            is_int.into_int_value(),
            cg.i64_type().const_int(0, false),
            "is_int_cmp",
        )
        .map_err(|e| expr_err(format!("is_int compare failed: {e}")))?;
    cg.builder
        .build_conditional_branch(is_int_bool, int_bb, str_bb)
        .map_err(|e| expr_err(format!("pop branch failed: {e}")))?;

    // Integer pop path -> `{1, int_val}`
    cg.builder.position_at_end(int_bb);
    let pop_int_fn = cg
        .module
        .get_function("hr_array_pop_int")
        .ok_or_else(|| expr_err("hr_array_pop_int not declared".to_string()))?;
    let int_result = cg
        .builder
        .build_call(pop_int_fn, &[handle.into()], "pop_int_call")
        .map_err(|e| expr_err(format!("pop_int call failed: {e}")))?;
    let int_val = int_result
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
        .into_int_value();
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("pop_int branch failed: {e}")))?;

    // String pop path -> `{2, str_as_int}`
    cg.builder.position_at_end(str_bb);
    let pop_str_fn = cg
        .module
        .get_function("hr_array_pop_str")
        .ok_or_else(|| expr_err("hr_array_pop_str not declared".to_string()))?;
    let str_result = cg
        .builder
        .build_call(pop_str_fn, &[handle.into()], "pop_str_call")
        .map_err(|e| expr_err(format!("pop_str call failed: {e}")))?;
    let str_val = str_result
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
    let str_as_int = super::coerce_to_i64(cg, str_val)?;
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("pop_str branch failed: {e}")))?;

    // Merge into `{ tag, payload }`
    cg.builder.position_at_end(merge_bb);
    let i64_ty = cg.i64_type();
    let tag_phi = cg
        .builder
        .build_phi(i64_ty, "pop_tag")
        .map_err(|e| expr_err(format!("pop tag phi failed: {e}")))?;
    let zero = i64_ty.const_int(0, false);
    let one = i64_ty.const_int(1, false);
    let two = i64_ty.const_int(2, false);
    tag_phi.add_incoming(&[(&zero, empty_bb), (&one, int_bb), (&two, str_bb)]);

    let val_phi = cg
        .builder
        .build_phi(i64_ty, "pop_payload")
        .map_err(|e| expr_err(format!("pop payload phi failed: {e}")))?;
    val_phi.add_incoming(&[(&zero, empty_bb), (&int_val, int_bb), (&str_as_int, str_bb)]);

    let rt = super::result_type(cg);
    let agg = cg
        .builder
        .build_insert_value(rt.const_zero(), tag_phi.as_basic_value(), 0, "opt_tag")
        .map_err(|e| expr_err(format!("insert opt_tag failed: {e}")))?;
    let agg = cg
        .builder
        .build_insert_value(
            agg.into_struct_value(),
            val_phi.as_basic_value(),
            1,
            "opt_payload",
        )
        .map_err(|e| expr_err(format!("insert opt_payload failed: {e}")))?;
    Ok(agg.as_basic_value_enum())
}

pub(crate) fn compile_struct_lit<'ctx>(
    cg: &mut Codegen<'ctx>,
    raw_name: &str,
    fields: &[(String, Expr)],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let resolved_ty = resolve_codegen_alias(cg, &HrType::Named(raw_name.to_string())).clone();
    let name = match &resolved_ty {
        HrType::Named(s) => s.as_str(),
        _ => raw_name,
    };
    if let Some(struct_ty) = cg.lookup_struct_type(name) {
        let mut struct_val = struct_ty.const_zero();
        let field_types = cg.lookup_struct_field_types(name).cloned();
        if let Some(field_offsets) = cg.lookup_struct_field_offsets(name).cloned() {
            for (field_name, field_expr) in fields {
                if let Some(&idx) = field_offsets.get(field_name) {
                    let expected_ty = field_types.as_ref().and_then(|m| m.get(field_name));
                    let raw_val =
                        compile_expr_with_expected(cg, field_expr, expected_ty, function)?;
                    let field_val = cg.prepare_aggregate_field_value(
                        field_expr,
                        raw_val,
                        expected_ty,
                        function,
                    )?;
                    struct_val = cg
                        .builder
                        .build_insert_value(
                            struct_val,
                            field_val,
                            idx,
                            &format!("{name}_{field_name}"),
                        )
                        .map_err(|e| expr_err(format!("insert_value failed: {e}")))?
                        .into_struct_value();
                }
            }
        }
        return Ok(struct_val.into());
    }

    let struct_new_fn = cg
        .module
        .get_function("hr_struct_new")
        .ok_or_else(|| expr_err("hr_struct_new not declared".to_string()))?;
    let struct_set_field_fn = cg
        .module
        .get_function("hr_struct_set_field")
        .ok_or_else(|| expr_err("hr_struct_set_field not declared".to_string()))?;

    // 1. Allocate a struct handle
    let handle_val = cg
        .builder
        .build_call(struct_new_fn, &[], "struct_handle")
        .map_err(|e| expr_err(format!("hr_struct_new call failed: {e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err("hr_struct_new returned void".to_string()))?;

    // 2. Set each field
    for (field_name, field_expr) in fields {
        let raw_val = compile_expr(cg, field_expr, function)?;
        let field_val = cg.prepare_aggregate_field_value(field_expr, raw_val, None, function)?;
        // Store the raw i64 value directly — don't convert to string pointer.
        // This preserves integer values (e.g. port numbers) for correct I/O.
        let val_i64 = super::coerce_to_i64(cg, field_val)?;

        let field_name_ptr = cg
            .builder
            .build_global_string_ptr(field_name, &format!("struct_field_{field_name}"))
            .map_err(|e| expr_err(format!("Failed to build field name string: {e}")))?
            .as_pointer_value();

        cg.builder
            .build_call(
                struct_set_field_fn,
                &[handle_val.into(), field_name_ptr.into(), val_i64.into()],
                "",
            )
            .map_err(|e| expr_err(format!("hr_struct_set_field call failed: {e}")))?;
    }

    Ok(handle_val)
}

pub(crate) fn compile_tuple_lit<'ctx>(
    cg: &mut Codegen<'ctx>,
    elements: &[Expr],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let mut compiled_elements = Vec::new();
    let mut element_types = Vec::new();

    for elem in elements {
        let raw_val = compile_expr(cg, elem, function)?;
        let val = cg.prepare_aggregate_field_value(elem, raw_val, None, function)?;
        compiled_elements.push(val);
        element_types.push(val.get_type());
    }

    // Create an anonymous LLVM struct type
    let struct_ty = cg.context.struct_type(&element_types, false);

    // Construct the struct value by setting fields one by one
    // Start with undef
    let mut struct_val = struct_ty.get_undef();

    for (i, val) in compiled_elements.into_iter().enumerate() {
        struct_val = cg
            .builder
            .build_insert_value(struct_val, val, i as u32, &format!("tuple_insert_{i}"))
            .map_err(|e| expr_err(format!("Failed to insert value into tuple: {e}")))?
            .into_struct_value();
    }

    Ok(struct_val.into())
}
