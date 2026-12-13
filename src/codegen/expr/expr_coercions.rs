use super::*;

/// Resolves `aka` type aliases transitively against `cg.type_aliases`.
pub(crate) fn resolve_codegen_alias<'a>(cg: &'a Codegen<'_>, mut ty: &'a HrType) -> &'a HrType {
    let mut depth = 0usize;
    while let HrType::Named(name) = ty {
        let Some(target) = cg.type_aliases.get(name) else {
            break;
        };
        ty = target;
        depth += 1;
        if depth >= 16 {
            break;
        }
    }
    ty
}

/// Returns `true` iff `val` is an LLVM pointer representing a NUL-terminated HR-Lang string (`$_$`),
/// resolving `aka` type aliases and excluding `&T` / `&jk T` references and struct/function pointers.
#[inline]
pub(crate) fn is_c_string_value(
    cg: &Codegen<'_>,
    val: BasicValueEnum<'_>,
    hr_ty: Option<&HrType>,
) -> bool {
    if !val.is_pointer_value() {
        return false;
    }
    matches!(
        hr_ty.map(|t| resolve_codegen_alias(cg, t)),
        Some(HrType::Str) | None
    )
}

/// Auto-dereferences `&T` / `&jk T` reference values (including struct references) down to
/// their underlying pointee value and `HrType` before passing into dynamically-typed APIs.
pub(crate) fn deref_refs_for_value<'ctx>(
    cg: &Codegen<'ctx>,
    mut val: BasicValueEnum<'ctx>,
    mut hr_ty: Option<HrType>,
) -> Result<(BasicValueEnum<'ctx>, Option<HrType>), Vec<HrError>> {
    loop {
        let resolved = hr_ty.as_ref().map(|t| resolve_codegen_alias(cg, t).clone());
        let Some(HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = resolved else {
            hr_ty = resolved;
            break;
        };
        let next_ty = *inner;
        if !val.is_pointer_value() {
            hr_ty = Some(next_ty);
            break;
        }
        let pointee_llvm_ty = super::hr_type_to_llvm(cg, &next_ty);
        val = cg
            .builder
            .build_load(pointee_llvm_ty, val.into_pointer_value(), "deref_dyn_arg")
            .map_err(|e| expr_err(format!("deref load failed: {e}")))?;
        hr_ty = Some(next_ty);
    }
    Ok((val, hr_ty))
}

/// Compiles `fmt::format(template, arg1, arg2, ...)` by dispatching to
/// the arity-specific `hr_fmt_format_N` function.
pub(crate) fn compile_fmt_format<'ctx>(
    cg: &mut Codegen<'ctx>,
    args: &[Expr],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if args.is_empty() {
        return Err(expr_err(
            "fmt::format requires at least a template argument".to_string(),
        ));
    }

    let tmpl_ty = infer_hr_type(cg, &args[0]);
    let raw_tmpl = compile_expr(cg, &args[0], function)?;
    let template = coerce_typed_to_string_ptr(cg, raw_tmpl, tmpl_ty.as_ref())?;

    let mut coerced_args: Vec<BasicMetadataValueEnum<'ctx>> = vec![template.into()];
    for arg in &args[1..] {
        let arg_ty = infer_hr_type(cg, arg);
        let val = compile_expr(cg, arg, function)?;
        let str_val = coerce_typed_to_string_ptr(cg, val, arg_ty.as_ref())?;
        coerced_args.push(str_val.into());
    }

    let arity = args.len() - 1;
    let fn_name = format!("hr_fmt_format_{arity}");
    let fmt_fn = cg.functions.get(&fn_name).copied().ok_or_else(|| {
        expr_err(format!(
            "Format function '{fn_name}' not declared (arity {arity} not supported)"
        ))
    })?;

    let call = cg
        .builder
        .build_call(fmt_fn, &coerced_args, "fmt_call")
        .map_err(|e| expr_err(format!("fmt::format call failed: {e}")))?;

    let val = match call.try_as_basic_value().basic() {
        Some(v) => v,
        None => cg
            .context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into(),
    };
    Ok(val)
}

const MAX_JOIN_CHUNK_PARTS: usize = u64::BITS as usize;

/// Returns `true` iff evaluating `expr` directly allocates a fresh temporary `CString`
/// that is not borrowed from any variable, global `.rodata`, or handle registry.
fn expr_yields_fresh_temp_c_string(expr: &Expr) -> bool {
    match expr {
        Expr::BinaryOp {
            op: BinOp::Concat, ..
        }
        | Expr::StringInterpolation { .. }
        | Expr::Rebound { .. }
        | Expr::Cast {
            target_type: HrType::Str,
            ..
        } => true,
        Expr::MethodCall { method, .. } => matches!(
            method.as_str(),
            "trim"
                | "to_upper"
                | "to_lower"
                | "replace"
                | "slice"
                | "repeat"
                | "reverse"
                | "pad_start"
                | "pad_end"
                | "join"
                | "to_string"
                | "flex"
                | "render"
                | "makeover"
                | "full_makeover"
        ),
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::PathExpr { segments, .. } => {
                let joined = segments.join("::");
                matches!(
                    joined.as_str(),
                    "fmt::format"
                        | "http::format_response"
                        | "http::req_method"
                        | "http::req_path"
                        | "http::req_body"
                        | "http::req_header"
                        | "io::read_file"
                        | "io::read_line"
                        | "process::command"
                        | "rx::makeover"
                        | "rx::full_makeover"
                        | "hr::performance_review"
                        | "hr::complaint"
                        | "hr::mandatory_fun"
                ) || joined.starts_with("str::")
                    && !matches!(
                        joined.as_str(),
                        "str::len"
                            | "str::contains"
                            | "str::starts_with"
                            | "str::ends_with"
                            | "str::index_of"
                            | "str::split"
                            | "str::chars"
                    )
            }
            _ => false,
        },
        _ => false,
    }
}

fn emit_single_join_chunk<'ctx>(
    cg: &Codegen<'ctx>,
    chunk: &[(BasicValueEnum<'ctx>, bool)],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    debug_assert!(!chunk.is_empty() && chunk.len() <= MAX_JOIN_CHUNK_PARTS);
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let i64_ty = cg.i64_type();
    if let Some(join_fn) = cg.module.get_function("hr_str_join_parts") {
        let arr_ty = ptr_ty.array_type(chunk.len() as u32);
        let buf_alloca = cg.create_entry_alloca(function, "join_parts_buf", arr_ty.into());
        let zero = i64_ty.const_int(0, false);
        let mut owned_mask = 0u64;
        for (idx, &(val, is_owned)) in chunk.iter().enumerate() {
            let str_ptr = super::coerce_to_str_ptr(cg, val)?.into_pointer_value();
            let idx_val = i64_ty.const_int(idx as u64, false);
            let slot_ptr = unsafe {
                cg.builder
                    .build_in_bounds_gep(arr_ty, buf_alloca, &[zero, idx_val], "join_slot")
                    .map_err(|e| expr_err(format!("join slot gep failed: {e}")))?
            };
            cg.builder
                .build_store(slot_ptr, str_ptr)
                .map_err(|e| expr_err(format!("join slot store failed: {e}")))?;
            if is_owned {
                owned_mask |= 1u64 << idx;
            }
        }
        let call = cg
            .builder
            .build_call(
                join_fn,
                &[
                    buf_alloca.into(),
                    i64_ty.const_int(owned_mask, false).into(),
                    i64_ty.const_int(chunk.len() as u64, false).into(),
                ],
                "str_join",
            )
            .map_err(|e| expr_err(format!("hr_str_join_parts call failed: {e}")))?;
        return Ok(call
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| ptr_ty.const_null().into()));
    }

    // Bare-metal M68k fallback when `hr_str_join_parts` is not declared.
    let mut acc = super::coerce_to_str_ptr(cg, chunk[0].0)?;
    if chunk.len() == 1 {
        if !chunk[0].1 {
            if let Some(dup_fn) = cg.module.get_function("hr_str_dup") {
                let c = cg
                    .builder
                    .build_call(dup_fn, &[acc.into()], "join1_dup")
                    .map_err(|e| expr_err(format!("hr_str_dup failed: {e}")))?;
                if let Some(v) = c.try_as_basic_value().basic() {
                    acc = v;
                }
            }
        }
        return Ok(acc);
    }
    for &(part, _) in &chunk[1..] {
        let rhs = super::coerce_to_str_ptr(cg, part)?;
        acc = concat_c_strings(cg, acc, rhs, "join_fallback_cat")?;
    }
    Ok(acc)
}

/// Joins an arbitrary slice of `(c_str_ptr, is_temp_owned)` parts into one owned `CString`,
/// chunking in groups of `<= 64` so every intermediate allocation is freed without quadratic copy.
pub(crate) fn emit_join_str_parts<'ctx>(
    cg: &Codegen<'ctx>,
    parts: &[(BasicValueEnum<'ctx>, bool)],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if parts.is_empty() {
        let empty = super::compile_string_lit(cg, "")?;
        return emit_single_join_chunk(cg, &[(empty, false)], function);
    }
    if parts.len() <= MAX_JOIN_CHUNK_PARTS {
        return emit_single_join_chunk(cg, parts, function);
    }
    let mut acc = emit_single_join_chunk(cg, &parts[..MAX_JOIN_CHUNK_PARTS], function)?;
    let mut cursor = MAX_JOIN_CHUNK_PARTS;
    let step = MAX_JOIN_CHUNK_PARTS - 1;
    let mut chunk_buf = Vec::with_capacity(MAX_JOIN_CHUNK_PARTS);
    while cursor < parts.len() {
        let end = (cursor + step).min(parts.len());
        chunk_buf.clear();
        chunk_buf.push((acc, true));
        chunk_buf.extend_from_slice(&parts[cursor..end]);
        acc = emit_single_join_chunk(cg, &chunk_buf, function)?;
        cursor = end;
    }
    Ok(acc)
}

/// Compiles `process::command(prog, arg1, arg2, ...)` via `hr_process_command_argv` (no shell).
pub(crate) fn compile_process_command_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    args: &[Expr],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let first = args
        .first()
        .ok_or_else(|| expr_err("process::command requires at least 1 argument".to_string()))?;
    let prog_ty = infer_hr_type(cg, first);
    let prog_raw = compile_expr(cg, first, function)?;
    let (prog_ptr, prog_temp) = coerce_typed_to_string_ptr_tracked(cg, prog_raw, prog_ty.as_ref())?;
    let prog_owned = prog_temp || expr_yields_fresh_temp_c_string(first);

    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let i64_ty = cg.i64_type();
    let extra = &args[1..];
    let mut owned_temps: Vec<inkwell::values::PointerValue<'ctx>> = Vec::new();
    if prog_owned && prog_ptr.is_pointer_value() {
        owned_temps.push(prog_ptr.into_pointer_value());
    }

    let argv_ptr = if extra.is_empty() {
        ptr_ty.const_null()
    } else {
        let arr_ty = ptr_ty.array_type(extra.len() as u32);
        let argv_alloca = cg.create_entry_alloca(function, "proc_argv", arr_ty.into());
        let zero = i64_ty.const_int(0, false);
        for (idx, arg) in extra.iter().enumerate() {
            let arg_ty = infer_hr_type(cg, arg);
            let raw_val = compile_expr(cg, arg, function)?;
            let (str_val, made_temp) =
                coerce_typed_to_string_ptr_tracked(cg, raw_val, arg_ty.as_ref())?;
            let arg_ptr = super::coerce_to_str_ptr(cg, str_val)?.into_pointer_value();
            if made_temp || expr_yields_fresh_temp_c_string(arg) {
                owned_temps.push(arg_ptr);
            }
            let slot = unsafe {
                cg.builder
                    .build_in_bounds_gep(
                        arr_ty,
                        argv_alloca,
                        &[zero, i64_ty.const_int(idx as u64, false)],
                        "argv_slot",
                    )
                    .map_err(|e| expr_err(format!("argv gep failed: {e}")))?
            };
            cg.builder
                .build_store(slot, arg_ptr)
                .map_err(|e| expr_err(format!("argv store failed: {e}")))?;
        }
        argv_alloca
    };

    let res = if let Some(argv_fn) = cg.module.get_function("hr_process_command_argv") {
        let call = cg
            .builder
            .build_call(
                argv_fn,
                &[
                    prog_ptr.into(),
                    argv_ptr.into(),
                    i64_ty.const_int(extra.len() as u64, false).into(),
                ],
                "proc_cmd_argv",
            )
            .map_err(|e| expr_err(format!("hr_process_command_argv failed: {e}")))?;
        call.try_as_basic_value()
            .basic()
            .unwrap_or_else(|| ptr_ty.const_null().into())
    } else {
        super::compile_direct_call_with_values(cg, "hr_process_command", &[prog_ptr])?
    };

    if let Some(free_fn) = cg.module.get_function("hr_str_free") {
        for tmp in owned_temps {
            cg.builder
                .build_call(free_fn, &[tmp.into()], "")
                .map_err(|e| expr_err(format!("free proc argv temp failed: {e}")))?;
        }
    }
    Ok(res)
}

/// Compiles `Expr::StringInterpolation` (`{{{ ... {{expr}} ... }}}`) via single-pass `hr_str_join_parts`.
pub(crate) fn compile_string_interpolation<'ctx>(
    cg: &mut Codegen<'ctx>,
    parts: &[crate::ast::StringPart],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if parts.is_empty() {
        return emit_join_str_parts(cg, &[], function);
    }
    let mut lowered = Vec::with_capacity(parts.len());
    for part in parts {
        match part {
            crate::ast::StringPart::Literal(s) => {
                if !s.is_empty() {
                    lowered.push((super::compile_string_lit(cg, s)?, false));
                }
            }
            crate::ast::StringPart::Expr(e) => {
                let hr_ty = infer_hr_type(cg, e);
                let val = compile_expr(cg, e, function)?;
                let (ptr, coerced_temp) =
                    coerce_typed_to_string_ptr_tracked(cg, val, hr_ty.as_ref())?;
                let is_temp = coerced_temp || expr_yields_fresh_temp_c_string(e);
                lowered.push((ptr, is_temp));
            }
        }
    }
    emit_join_str_parts(cg, &lowered, function)
}

fn concat_c_strings<'ctx>(
    cg: &Codegen<'ctx>,
    lhs: BasicValueEnum<'ctx>,
    rhs: BasicValueEnum<'ctx>,
    name: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let concat_fn = cg
        .module
        .get_function("hr_str_concat")
        .ok_or_else(|| expr_err("hr_str_concat not declared".to_string()))?;
    let call = cg
        .builder
        .build_call(concat_fn, &[lhs.into(), rhs.into()], name)
        .map_err(|e| expr_err(format!("hr_str_concat failed: {e}")))?;
    Ok(call.try_as_basic_value().basic().unwrap_or_else(|| {
        cg.context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into()
    }))
}

fn format_llvm_struct_to_string_ptr<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    sname: &str,
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    let Some(struct_ty) = cg.lookup_struct_type(sname) else {
        return Ok(None);
    };
    let Some(offsets) = cg.lookup_struct_field_offsets(sname).cloned() else {
        return Ok(None);
    };
    let field_types = cg
        .lookup_struct_field_types(sname)
        .cloned()
        .unwrap_or_else(Default::default);

    let sv = if val.is_struct_value() {
        val.into_struct_value()
    } else if val.is_pointer_value() {
        cg.builder
            .build_load(struct_ty, val.into_pointer_value(), "fmt_struct_load")
            .map_err(|e| expr_err(format!("struct format load failed: {e}")))?
            .into_struct_value()
    } else {
        return Ok(None);
    };

    let display_name = match sname
        .strip_prefix("hr_")
        .and_then(|rest| rest.rsplit_once('_').map(|(_, tail)| tail))
    {
        Some(tail) => tail,
        None => sname,
    };

    let mut sorted_fields: Vec<(String, u32)> = offsets.into_iter().collect();
    sorted_fields.sort_by(|(a, _), (b, _)| a.cmp(b));

    let cur_fn = cg
        .builder
        .get_insert_block()
        .and_then(|bb| bb.get_parent())
        .ok_or_else(|| expr_err("missing parent function for struct formatting".to_string()))?;

    let mut join_parts = Vec::with_capacity(sorted_fields.len() * 2 + 2);
    join_parts.push((
        super::compile_string_lit(cg, &format!("{display_name} {{| "))?,
        false,
    ));
    for (idx, (fname, field_idx)) in sorted_fields.iter().enumerate() {
        let label = if idx == 0 {
            format!("{fname}: ")
        } else {
            format!(", {fname}: ")
        };
        join_parts.push((super::compile_string_lit(cg, &label)?, false));

        let field_val = cg
            .builder
            .build_extract_value(sv, *field_idx, &format!("fmt_fld_{fname}"))
            .map_err(|e| expr_err(format!("extract struct field '{fname}' failed: {e}")))?;
        let fty = field_types.get(fname);
        let (field_str, field_owned) = coerce_typed_to_string_ptr_tracked(cg, field_val, fty)?;
        join_parts.push((field_str, field_owned));
    }
    join_parts.push((super::compile_string_lit(cg, " |}")?, false));
    Ok(Some(emit_join_str_parts(cg, &join_parts, cur_fn)?))
}

/// Coerces a compiled value with optional `HrType` metadata to a C string pointer.
/// Dereferences `&T` / `&jk T` references (including struct references) and formats
/// structs field-by-field so references and structs match the interpreter.
pub(crate) fn coerce_typed_to_string_ptr<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    hr_ty: Option<&HrType>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    Ok(coerce_typed_to_string_ptr_tracked(cg, val, hr_ty)?.0)
}

/// Coerces `val` to a C string pointer and reports whether this coercion itself allocated
/// a fresh temporary `CString` (safe to reclaim via `hr_str_free` after joining/printing).
pub(crate) fn coerce_typed_to_string_ptr_tracked<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    hr_ty: Option<&HrType>,
) -> Result<(BasicValueEnum<'ctx>, bool), Vec<HrError>> {
    let resolved_hr_ty = hr_ty.map(|t| resolve_codegen_alias(cg, t).clone());
    if matches!(resolved_hr_ty, Some(HrType::SizedInt(k)) if !k.is_signed()) && val.is_int_value() {
        let u64_val = super::super::coerce_to_i64(cg, val)?;
        return Ok((
            call_conversion_fn(cg, "hr_uint_to_str", u64_val.into())?,
            true,
        ));
    }
    if matches!(resolved_hr_ty, Some(HrType::Void)) {
        return Ok((
            super::compile_string_lit(cg, crate::lexer::token::LIT_TYPE_VOID)?,
            false,
        ));
    }
    if let Some(HrType::Ref(ref inner, _) | HrType::RefMut(ref inner, _)) = resolved_hr_ty {
        let is_mut = matches!(resolved_hr_ty, Some(HrType::RefMut(..)));
        let prefix = if is_mut { "&jk " } else { "&" };
        if val.is_pointer_value() {
            let pointee_llvm_ty = super::hr_type_to_llvm(cg, inner);
            let loaded = cg
                .builder
                .build_load(pointee_llvm_ty, val.into_pointer_value(), "fmt_ref_load")
                .map_err(|e| expr_err(format!("ref format load failed: {e}")))?;
            let (inner_str, inner_owned) =
                coerce_typed_to_string_ptr_tracked(cg, loaded, Some(inner))?;
            let pfx_ptr = super::compile_string_lit(cg, prefix)?;
            if let Some(cur_fn) = cg.builder.get_insert_block().and_then(|b| b.get_parent()) {
                let joined =
                    emit_join_str_parts(cg, &[(pfx_ptr, false), (inner_str, inner_owned)], cur_fn)?;
                return Ok((joined, true));
            }
            return Ok((concat_c_strings(cg, pfx_ptr, inner_str, "ref_fmt")?, true));
        }
    }
    if let Some(HrType::Named(ref sname)) = resolved_hr_ty {
        if let Some(formatted) = format_llvm_struct_to_string_ptr(cg, val, sname)? {
            return Ok((formatted, true));
        }
    }
    if is_c_string_value(cg, val, resolved_hr_ty.as_ref()) {
        return Ok((val, false));
    }
    if val.is_pointer_value() {
        let addr = cg
            .builder
            .build_ptr_to_int(val.into_pointer_value(), cg.i64_type(), "non_str_ptr_addr")
            .map_err(|e| expr_err(format!("ptrtoint failed: {e}")))?;
        return Ok((call_conversion_fn(cg, "hr_int_to_str", addr.into())?, true));
    }
    if matches!(resolved_hr_ty, Some(HrType::Bool))
        || (val.is_int_value() && val.into_int_value().get_type().get_bit_width() == 1)
    {
        let iv = val.into_int_value();
        let ext = if iv.get_type().get_bit_width() < 64 {
            cg.builder
                .build_int_z_extend(iv, cg.i64_type(), "bool2int")
                .map_err(|e| expr_err(format!("bool zext failed: {e}")))?
        } else {
            iv
        };
        return Ok((call_conversion_fn(cg, "hr_bool_to_str", ext.into())?, true));
    }
    if val.is_struct_value() {
        let sv = val.into_struct_value();
        if sv.get_type().count_fields() == 2 {
            let is_opt = match resolved_hr_ty.as_ref() {
                Some(HrType::Option(_)) => true,
                Some(HrType::Generic(name, _)) => name == "Option",
                _ => false,
            };
            let is_res = match resolved_hr_ty.as_ref() {
                Some(HrType::Result(_, _)) => true,
                Some(HrType::Generic(name, _)) => name == "Result",
                _ => false,
            };
            if is_opt || is_res {
                let tag = cg
                    .builder
                    .build_extract_value(sv, 0, "pair_tag")
                    .map_err(|e| expr_err(format!("extract pair tag failed: {e}")))?;
                let payload = cg
                    .builder
                    .build_extract_value(sv, 1, "pair_payload")
                    .map_err(|e| expr_err(format!("extract pair payload failed: {e}")))?;
                let fn_name = if is_opt {
                    "hr_option_to_str"
                } else {
                    "hr_result_to_str"
                };
                if let Some(conv_fn) = cg.module.get_function(fn_name) {
                    let call = cg
                        .builder
                        .build_call(conv_fn, &[tag.into(), payload.into()], "pair_str")
                        .map_err(|e| expr_err(format!("{fn_name} call failed: {e}")))?;
                    if let Some(v) = call.try_as_basic_value().basic() {
                        return Ok((v, true));
                    }
                }
            }
        }
    }
    Ok((coerce_scalar_to_string_ptr(cg, val)?, true))
}

fn coerce_scalar_to_string_ptr<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if val.is_int_value() {
        let iv = val.into_int_value();
        if iv.get_type().get_bit_width() == 1 {
            let ext = cg
                .builder
                .build_int_z_extend(iv, cg.i64_type(), "bool2int")
                .map_err(|e| expr_err(format!("bool zext failed: {e}")))?;
            call_conversion_fn(cg, "hr_bool_to_str", ext.into())
        } else {
            call_conversion_fn(cg, "hr_int_to_str", val)
        }
    } else if val.is_float_value() {
        call_conversion_fn(cg, "hr_float_to_str", val)
    } else if val.is_struct_value() {
        let sv = val.into_struct_value();
        let tag = cg
            .builder
            .build_extract_value(sv, 0, "enum_tag")
            .map_err(|e| expr_err(format!("failed to extract enum tag for coercion: {e}")))?;
        coerce_scalar_to_string_ptr(cg, tag)
    } else {
        call_conversion_fn(cg, "hr_int_to_str", val)
    }
}

/// Helper to call a unary conversion function.
pub(crate) fn call_conversion_fn<'ctx>(
    cg: &Codegen<'ctx>,
    fn_name: &str,
    val: BasicValueEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let conv_fn = cg
        .module
        .get_function(fn_name)
        .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
    let result = cg
        .builder
        .build_call(conv_fn, &[val.into()], "conv")
        .map_err(|e| expr_err(format!("{fn_name} call failed: {e}")))?;
    match result.try_as_basic_value().basic() {
        Some(v) => Ok(v),
        None => Ok(cg
            .context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into()),
    }
}

fn pack_tagged_result_value<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    is_err: bool,
    label: &str,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let val_hr_ty = infer_hr_type(cg, value);
    let mut inner = compile_expr(cg, value, function)?;
    let is_str_ptr = is_c_string_value(cg, inner, val_hr_ty.as_ref());
    if is_str_ptr {
        if let Expr::Ident { name, .. } = value {
            inner = cg.consume_ident_str_as_owned(name, inner, function)?;
        } else if !expr_yields_fresh_temp_c_string(value) {
            if let Some(dup_fn) = cg.module.get_function("hr_str_dup") {
                let call = cg
                    .builder
                    .build_call(dup_fn, &[inner.into()], "tagged_str_dup")
                    .map_err(|e| expr_err(format!("hr_str_dup failed: {e}")))?;
                if let Some(dup_val) = call.try_as_basic_value().basic() {
                    inner = dup_val;
                }
            }
        }
    } else {
        cg.check_and_emit_move_ghosting(value, function)?;
    }
    let tag_u64 = match (is_err, is_str_ptr) {
        (true, true) => 0,
        (true, false) => u64::MAX,
        (false, true) => 2,
        (false, false) => 1,
    };
    let rt = super::result_type(cg);
    let payload = crate::codegen::pack_llvm_word_value(cg, inner)?;
    let agg = rt.const_zero();
    let agg = cg
        .builder
        .build_insert_value(
            agg,
            cg.i64_type().const_int(tag_u64, false),
            0,
            &format!("{label}_tag"),
        )
        .map_err(|e| expr_err(format!("insertvalue tag failed: {e}")))?;
    let agg = cg
        .builder
        .build_insert_value(agg.into_struct_value(), payload, 1, &format!("{label}_val"))
        .map_err(|e| expr_err(format!("insertvalue payload failed: {e}")))?;
    Ok(agg.as_basic_value_enum())
}

/// Compiles `hr::performance_review(val)` by dereferencing any `&T`/`&jk T` reference
/// and dispatching to the type-specialized runtime helper.
pub(crate) fn compile_hr_performance_review<'ctx>(
    cg: &mut Codegen<'ctx>,
    args: &[Expr],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let first = args
        .first()
        .ok_or_else(|| expr_err("hr::performance_review expects 1 argument".to_string()))?;
    let raw_ty = infer_hr_type(cg, first);
    let raw_val = compile_expr(cg, first, function)?;
    let (val, deref_ty) = deref_refs_for_value(cg, raw_val, raw_ty)?;
    let (target, arg_val): (&str, BasicValueEnum<'ctx>) =
        if is_c_string_value(cg, val, deref_ty.as_ref()) {
            ("hr_hr_performance_review_str", val)
        } else if val.is_float_value() {
            ("hr_hr_performance_review_float", val)
        } else if matches!(deref_ty, Some(HrType::Bool))
            || (val.is_int_value() && val.into_int_value().get_type().get_bit_width() == 1)
        {
            let iv = val.into_int_value();
            let zext = if iv.get_type().get_bit_width() < 64 {
                cg.builder
                    .build_int_z_extend(iv, cg.i64_type(), "rev_bool_zext")
                    .map_err(|e| expr_err(format!("bool zext failed: {e}")))?
            } else {
                iv
            };
            ("hr_hr_performance_review_bool", zext.into())
        } else {
            let iv = super::coerce_to_i64(cg, val)?;
            ("hr_hr_performance_review_int", iv.into())
        };
    super::compile_direct_call_with_values(cg, target, &[arg_val])
}

/// Compiles `nice(expr)` → `{tag: 1|2, payload}`.
pub(crate) fn compile_ok<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    pack_tagged_result_value(cg, value, false, "ok", function)
}

/// Compiles `dang(expr)` → `{tag: 0, payload}`.
pub(crate) fn compile_err<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    pack_tagged_result_value(cg, value, true, "err", function)
}

/// Compiles `bet(expr)` → `{tag: 1|2, payload}`.
pub(crate) fn compile_some<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    pack_tagged_result_value(cg, value, false, "some", function)
}

/// Compiles `nope` → `{tag: 0, payload: 0}` (None uses tag=0).
pub(crate) fn compile_none<'ctx>(cg: &Codegen<'ctx>) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let rt = super::result_type(cg);
    Ok(rt.const_zero().into())
}

/// Emits saturating float-to-signed-i64 conversion via `@llvm.fptosi.sat.i64.f64`
/// (returning `0` on `NaN` and clamping `±Inf`/out-of-range values with zero LLVM poison).
pub(crate) fn emit_fptosi_sat_i64<'ctx>(
    cg: &Codegen<'ctx>,
    fv: inkwell::values::FloatValue<'ctx>,
    label: &str,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    let intrinsic = inkwell::intrinsics::Intrinsic::find("llvm.fptosi.sat")
        .ok_or_else(|| expr_err("missing LLVM intrinsic llvm.fptosi.sat".to_string()))?;
    let decl = intrinsic
        .get_declaration(&cg.module, &[cg.i64_type().into(), cg.f64_type().into()])
        .ok_or_else(|| expr_err("failed to declare llvm.fptosi.sat.i64.f64".to_string()))?;
    let call = cg
        .builder
        .build_call(decl, &[fv.into()], label)
        .map_err(|e| expr_err(format!("llvm.fptosi.sat call failed: {e}")))?;
    Ok(call
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err("llvm.fptosi.sat returned void".to_string()))?
        .into_int_value())
}

fn call_llvm_intrinsic<'ctx>(
    cg: &Codegen<'ctx>,
    name: &str,
    type_args: &[BasicTypeEnum<'ctx>],
    call_args: &[BasicMetadataValueEnum<'ctx>],
    label: &str,
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    let Some(intr) = inkwell::intrinsics::Intrinsic::find(name) else {
        return Ok(None);
    };
    let Some(decl) = intr.get_declaration(&cg.module, type_args) else {
        return Ok(None);
    };
    let call = cg
        .builder
        .build_call(decl, call_args, label)
        .map_err(|e| expr_err(format!("{name} call failed: {e}")))?;
    Ok(call.try_as_basic_value().basic())
}

/// Lowers `math::{abs, min, max, sqrt, floor, ceil}` directly to single-instruction LLVM
/// intrinsics on 64-bit targets (with exact `wrapping_abs` / `f64::min` / saturating cast parity).
pub(crate) fn try_compile_inline_math_intrinsic<'ctx>(
    cg: &Codegen<'ctx>,
    name: &str,
    args: &[BasicValueEnum<'ctx>],
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    if cg
        .module
        .get_triple()
        .as_str()
        .to_bytes()
        .starts_with(b"m68k")
    {
        return Ok(None);
    }
    let i64_ty: BasicTypeEnum<'ctx> = cg.i64_type().into();
    let f64_ty: BasicTypeEnum<'ctx> = cg.f64_type().into();
    match (name, args) {
        ("abs", [a]) if a.is_int_value() => {
            let iv = super::coerce_to_i64(cg, *a)?;
            let not_poison = cg.bool_type().const_int(0, false);
            call_llvm_intrinsic(
                cg,
                "llvm.abs",
                &[i64_ty],
                &[iv.into(), not_poison.into()],
                "iabs",
            )
        }
        ("abs", [a]) if a.is_float_value() => {
            call_llvm_intrinsic(cg, "llvm.fabs", &[f64_ty], &[(*a).into()], "fabs")
        }
        ("min", [a, b]) if a.is_int_value() && b.is_int_value() => {
            let la = super::coerce_to_i64(cg, *a)?;
            let rb = super::coerce_to_i64(cg, *b)?;
            call_llvm_intrinsic(cg, "llvm.smin", &[i64_ty], &[la.into(), rb.into()], "smin")
        }
        ("max", [a, b]) if a.is_int_value() && b.is_int_value() => {
            let la = super::coerce_to_i64(cg, *a)?;
            let rb = super::coerce_to_i64(cg, *b)?;
            call_llvm_intrinsic(cg, "llvm.smax", &[i64_ty], &[la.into(), rb.into()], "smax")
        }
        ("min", [a, b]) if a.is_float_value() && b.is_float_value() => call_llvm_intrinsic(
            cg,
            "llvm.minnum",
            &[f64_ty],
            &[(*a).into(), (*b).into()],
            "fmin",
        ),
        ("max", [a, b]) if a.is_float_value() && b.is_float_value() => call_llvm_intrinsic(
            cg,
            "llvm.maxnum",
            &[f64_ty],
            &[(*a).into(), (*b).into()],
            "fmax",
        ),
        ("sqrt", [a]) if a.is_float_value() => {
            call_llvm_intrinsic(cg, "llvm.sqrt", &[f64_ty], &[(*a).into()], "fsqrt")
        }
        ("sqrt", [a]) if a.is_int_value() => {
            let iv = super::coerce_to_i64(cg, *a)?;
            let fv = cg
                .builder
                .build_signed_int_to_float(iv, cg.f64_type(), "sqrt_i2f")
                .map_err(|e| expr_err(format!("sitofp for sqrt failed: {e}")))?;
            call_llvm_intrinsic(cg, "llvm.sqrt", &[f64_ty], &[fv.into()], "isqrt")
        }
        ("floor" | "ceil", [a]) if a.is_float_value() => {
            let intr = if name == "floor" {
                "llvm.floor"
            } else {
                "llvm.ceil"
            };
            let Some(rounded) = call_llvm_intrinsic(cg, intr, &[f64_ty], &[(*a).into()], name)?
            else {
                return Ok(None);
            };
            let sat = emit_fptosi_sat_i64(cg, rounded.into_float_value(), "round_to_i64")?;
            Ok(Some(sat.into()))
        }
        _ => Ok(None),
    }
}

/// Lowers a `math::{abs, min, max, sqrt, pow, floor, ceil}` call to LLVM intrinsics or runtime FFI.
pub(crate) fn compile_llvm_math_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    name: &str,
    args: &[Expr],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let mut compiled_args = Vec::with_capacity(args.len());
    for arg in args {
        let raw_ty = infer_hr_type(cg, arg);
        let raw_val = compile_expr(cg, arg, function)?;
        let (val, _) = deref_refs_for_value(cg, raw_val, raw_ty)?;
        compiled_args.push(val);
    }
    if let Some(inlined) = try_compile_inline_math_intrinsic(cg, name, &compiled_args)? {
        return Ok(inlined);
    }
    if matches!(name, "floor" | "ceil") {
        let resolved_name = format!("hr_math_{name}");
        return super::compile_direct_call_with_values(cg, &resolved_name, &compiled_args);
    }
    let first_arg = compiled_args
        .first()
        .ok_or_else(|| expr_err(format!("math::{name} expects at least 1 argument")))?;
    let first_ty = first_arg.get_type();
    let suffix = match first_ty {
        BasicTypeEnum::IntType(_) => "_int",
        BasicTypeEnum::FloatType(_) => "_float",
        _ => {
            return Err(expr_err(format!(
                "Unsupported argument type for math::{name}: {first_ty:?}"
            )))
        }
    };
    let resolved_name = format!("hr_math_{name}{suffix}");
    super::compile_direct_call_with_values(cg, &resolved_name, &compiled_args)
}

/// Infers the return type of a `math::*` stdlib call from its argument type.
pub(crate) fn infer_math_call_hr_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    name: &str,
    args: &[Expr],
) -> Option<HrType> {
    match name {
        "sqrt" => Some(HrType::Float),
        "floor" | "ceil" => Some(HrType::Int),
        "abs" | "min" | "max" | "pow" => {
            let first = args.first()?;
            let first_ty = infer_hr_type(cg, first).map_or(HrType::Int, |t| unwrap_ref_type(cg, t));
            if first_ty == HrType::Float {
                Some(HrType::Float)
            } else {
                Some(HrType::Int)
            }
        }
        _ => None,
    }
}

/// Compiles type cast: `expr ~~~> type`.
pub(crate) fn compile_cast<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    target_type: &HrType,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let src_hr_ty = infer_hr_type(cg, value);
    let raw_val = compile_expr(cg, value, function)?;
    let target = resolve_codegen_alias(cg, target_type).clone();
    if target == HrType::Str {
        return coerce_typed_to_string_ptr(cg, raw_val, src_hr_ty.as_ref());
    }
    let (val, deref_src_ty) = deref_refs_for_value(cg, raw_val, src_hr_ty)?;
    let freestanding_ptr_cast = !cg.standalone_exe && !cg.is_jit && cg.has_freestanding_mmio;
    let is_str_src = is_c_string_value(cg, val, deref_src_ty.as_ref());
    match target {
        HrType::SizedInt(kind) => super::super::types_abi::compile_cast_to_sized_int(
            cg,
            val,
            kind,
            is_str_src,
            freestanding_ptr_cast,
        ),
        HrType::Int | HrType::Char => {
            if val.is_float_value() {
                let result = emit_fptosi_sat_i64(cg, val.into_float_value(), "fptosi_sat")?;
                Ok(result.into())
            } else if val.is_int_value() {
                let iv = val.into_int_value();
                if iv.get_type().get_bit_width() < 64 {
                    let result = cg
                        .builder
                        .build_int_z_extend(iv, cg.i64_type(), "zext")
                        .map_err(|e| expr_err(format!("zext failed: {e}")))?;
                    Ok(result.into())
                } else {
                    Ok(val)
                }
            } else if is_str_src && !freestanding_ptr_cast {
                let str_to_int_fn = cg
                    .module
                    .get_function("hr_str_to_int")
                    .ok_or_else(|| expr_err("hr_str_to_int not declared".to_string()))?;
                let parsed = cg
                    .builder
                    .build_call(str_to_int_fn, &[val.into()], "cast_str_to_int")
                    .map_err(|e| expr_err(format!("hr_str_to_int call failed: {e}")))?
                    .try_as_basic_value()
                    .basic()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
                Ok(parsed)
            } else if val.is_pointer_value() {
                let result = cg
                    .builder
                    .build_ptr_to_int(val.into_pointer_value(), cg.i64_type(), "ptrtoint")
                    .map_err(|e| expr_err(format!("ptrtoint failed: {e}")))?;
                Ok(result.into())
            } else {
                Ok(val)
            }
        }
        HrType::Float => {
            if val.is_float_value() {
                Ok(val)
            } else if val.is_int_value() {
                let iv = val.into_int_value();
                let i64_val = if iv.get_type().get_bit_width() < 64 {
                    cg.builder
                        .build_int_z_extend(iv, cg.i64_type(), "bool_zext_f64")
                        .map_err(|e| expr_err(format!("zext before sitofp failed: {e}")))?
                } else {
                    iv
                };
                let is_unsigned_src = deref_src_ty
                    .as_ref()
                    .is_some_and(|t| resolve_codegen_alias(cg, t).is_unsigned_int());
                let result = if is_unsigned_src {
                    cg.builder
                        .build_unsigned_int_to_float(i64_val, cg.f64_type(), "uitofp")
                        .map_err(|e| expr_err(format!("uitofp failed: {e}")))?
                } else {
                    cg.builder
                        .build_signed_int_to_float(i64_val, cg.f64_type(), "sitofp")
                        .map_err(|e| expr_err(format!("sitofp failed: {e}")))?
                };
                Ok(result.into())
            } else if is_str_src && !freestanding_ptr_cast {
                let str_to_float_fn = cg
                    .module
                    .get_function("hr_str_to_float")
                    .ok_or_else(|| expr_err("hr_str_to_float not declared".to_string()))?;
                let parsed = cg
                    .builder
                    .build_call(str_to_float_fn, &[val.into()], "cast_str_to_float")
                    .map_err(|e| expr_err(format!("hr_str_to_float call failed: {e}")))?
                    .try_as_basic_value()
                    .basic()
                    .unwrap_or_else(|| cg.f64_type().const_float(0.0).into());
                Ok(parsed)
            } else {
                Ok(val)
            }
        }
        HrType::Bool if val.is_int_value() => {
            let iv = val.into_int_value();
            if iv.get_type().get_bit_width() == 1 {
                Ok(iv.into())
            } else {
                let cmp = cg
                    .builder
                    .build_int_compare(
                        IntPredicate::NE,
                        iv,
                        iv.get_type().const_int(0, false),
                        "i2b",
                    )
                    .map_err(|e| expr_err(format!("int-to-bool cast failed: {e}")))?;
                Ok(cmp.into())
            }
        }
        _ => Ok(val),
    }
}

const MAX_REBOUND_DEPTH: usize = 32;

fn llvm_type_needs_rebound(cg: &Codegen<'_>, raw_ty: &HrType, depth: usize) -> bool {
    if depth >= MAX_REBOUND_DEPTH {
        return false;
    }
    match resolve_codegen_alias(cg, raw_ty) {
        HrType::Str | HrType::Array(_) | HrType::HashMap(_, _) => true,
        HrType::Named(name) => cg.lookup_struct_field_types(name).is_some_and(|ft| {
            ft.values()
                .any(|t| llvm_type_needs_rebound(cg, t, depth + 1))
        }),
        _ => false,
    }
}

fn call_unary_clone<'ctx>(
    cg: &Codegen<'ctx>,
    fn_name: &str,
    val: BasicValueEnum<'ctx>,
    label: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let f = cg
        .module
        .get_function(fn_name)
        .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
    cg.builder
        .build_call(f, &[val.into()], label)
        .map_err(|e| expr_err(format!("{fn_name} call failed: {e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err(format!("{fn_name} did not return a value")))
}

fn clone_llvm_value_for_type<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    raw_ty: &HrType,
    depth: usize,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if depth >= MAX_REBOUND_DEPTH {
        return Ok(val);
    }
    match resolve_codegen_alias(cg, raw_ty).clone() {
        HrType::Str if val.is_pointer_value() => {
            call_unary_clone(cg, "hr_str_dup", val, "str_dup_call")
        }
        HrType::Array(_) | HrType::HashMap(_, _) if val.is_int_value() => {
            call_unary_clone(cg, "hr_clone", val, "clone_call")
        }
        HrType::Named(ref name)
            if val.is_struct_value() && cg.lookup_struct_type(name).is_some() =>
        {
            let (Some(offsets), Some(ftypes)) = (
                cg.lookup_struct_field_offsets(name),
                cg.lookup_struct_field_types(name),
            ) else {
                return Ok(val);
            };
            let mut fields: Vec<(u32, HrType)> = offsets
                .iter()
                .filter_map(|(fname, &idx)| {
                    let fty = ftypes.get(fname)?;
                    llvm_type_needs_rebound(cg, fty, depth + 1).then(|| (idx, fty.clone()))
                })
                .collect();
            if fields.is_empty() {
                return Ok(val);
            }
            fields.sort_by_key(|(idx, _)| *idx);
            let mut sv = val.into_struct_value();
            for (idx, fty) in fields {
                let fval = cg
                    .builder
                    .build_extract_value(sv, idx, "rebound_fld")
                    .map_err(|e| expr_err(format!("rebound extract field {idx} failed: {e}")))?;
                let cloned = clone_llvm_value_for_type(cg, fval, &fty, depth + 1)?;
                sv = cg
                    .builder
                    .build_insert_value(sv, cloned, idx, "rebound_set")
                    .map_err(|e| expr_err(format!("rebound insert field {idx} failed: {e}")))?
                    .into_struct_value();
            }
            Ok(sv.into())
        }
        HrType::Named(ref name) if val.is_int_value() && cg.lookup_struct_type(name).is_none() => {
            call_unary_clone(cg, "hr_clone", val, "clone_call")
        }
        _ => Ok(val),
    }
}

pub(crate) fn compile_rebound<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let val = compile_expr(cg, value, function)?;
    let Some(hr_ty) = infer_hr_type(cg, value) else {
        return Ok(val);
    };
    clone_llvm_value_for_type(cg, val, &hr_ty, 0)
}
