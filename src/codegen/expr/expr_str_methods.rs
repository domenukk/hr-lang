//! String method call lowering for LLVM code generation.

use super::*;

fn coerce_str_method_ptr<'ctx>(
    cg: &Codegen<'ctx>,
    args: &[BasicValueEnum<'ctx>],
    idx: usize,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let Some(&val) = args.get(idx) else {
        return Ok(cg
            .context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into());
    };
    if val.is_pointer_value() {
        Ok(val)
    } else if val.is_int_value() {
        coerce_to_ptr(cg, val)
    } else {
        coerce_typed_to_string_ptr(cg, val, None)
    }
}

fn coerce_str_method_i64<'ctx>(
    cg: &Codegen<'ctx>,
    args: &[BasicValueEnum<'ctx>],
    idx: usize,
) -> Result<IntValue<'ctx>, Vec<HrError>> {
    let Some(&val) = args.get(idx) else {
        return Ok(cg.i64_type().const_int(0, false));
    };
    super::coerce_to_i64(cg, val)
}

fn call_str_pred<'ctx>(
    cg: &Codegen<'ctx>,
    fn_name: &str,
    string_ptr: BasicValueEnum<'ctx>,
    arg_ptr: BasicValueEnum<'ctx>,
    tag: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let callee = cg
        .module
        .get_function(fn_name)
        .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
    let call = cg
        .builder
        .build_call(callee, &[string_ptr.into(), arg_ptr.into()], tag)
        .map_err(|e| expr_err(format!("{fn_name} call failed: {e}")))?;
    let raw = call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
        .into_int_value();
    let zero = raw.get_type().const_int(0, false);
    let cmp = cg
        .builder
        .build_int_compare(IntPredicate::NE, raw, zero, &format!("{tag}_bool"))
        .map_err(|e| expr_err(format!("{fn_name} bool compare failed: {e}")))?;
    Ok(cmp.into())
}

/// Compiles a method call on a C string pointer (`$_$`).
pub(crate) fn compile_string_method<'ctx>(
    cg: &Codegen<'ctx>,
    string_ptr: BasicValueEnum<'ctx>,
    method: &str,
    args: &[BasicValueEnum<'ctx>],
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    match method {
        "blank" => {
            let parse_fn = cg
                .module
                .get_function("hr_template_parse")
                .ok_or_else(|| expr_err("hr_template_parse not declared".to_string()))?;
            let tmpl_handle = cg
                .builder
                .build_call(parse_fn, &[string_ptr.into()], "tmpl_parse")
                .map_err(|e| expr_err(format!("tmpl_parse call failed: {e}")))?
                .try_as_basic_value()
                .basic()
                .ok_or_else(|| expr_err("hr_template_parse returned void".to_string()))?;
            let blank_fn = cg
                .module
                .get_function("hr_template_blank")
                .ok_or_else(|| expr_err("hr_template_blank not declared".to_string()))?;
            let ctx_handle = cg
                .builder
                .build_call(blank_fn, &[tmpl_handle.into()], "tmpl_blank")
                .map_err(|e| expr_err(format!("tmpl_blank call failed: {e}")))?
                .try_as_basic_value()
                .basic()
                .ok_or_else(|| expr_err("hr_template_blank returned void".to_string()))?;
            Ok(ctx_handle)
        }
        "flex" => {
            let parse_fn = cg
                .module
                .get_function("hr_template_parse")
                .ok_or_else(|| expr_err("hr_template_parse not declared".to_string()))?;
            let tmpl_handle = cg
                .builder
                .build_call(parse_fn, &[string_ptr.into()], "tmpl_parse")
                .map_err(|e| expr_err(format!("tmpl_parse call failed: {e}")))?
                .try_as_basic_value()
                .basic()
                .ok_or_else(|| expr_err("hr_template_parse returned void".to_string()))?;
            let flex_fn = cg
                .module
                .get_function("hr_template_flex")
                .ok_or_else(|| expr_err("hr_template_flex not declared".to_string()))?;
            let ctx_handle = coerce_str_method_i64(cg, args, 0)?;
            let call = cg
                .builder
                .build_call(
                    flex_fn,
                    &[tmpl_handle.into(), ctx_handle.into()],
                    "tmpl_flex",
                )
                .map_err(|e| expr_err(format!("tmpl_flex call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "peek_at" | "dump" => {
            let parse_fn = cg
                .module
                .get_function("hr_template_parse")
                .ok_or_else(|| expr_err("hr_template_parse not declared".to_string()))?;
            let tmpl_handle = cg
                .builder
                .build_call(parse_fn, &[string_ptr.into()], "tmpl_parse")
                .map_err(|e| expr_err(format!("tmpl_parse call failed: {e}")))?
                .try_as_basic_value()
                .basic()
                .ok_or_else(|| expr_err("hr_template_parse returned void".to_string()))?;
            let peek_fn = cg
                .module
                .get_function("hr_template_peek_at")
                .ok_or_else(|| expr_err("hr_template_peek_at not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(peek_fn, &[tmpl_handle.into()], "tmpl_peek")
                .map_err(|e| expr_err(format!("tmpl_peek call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "len" => {
            let len_fn = cg
                .module
                .get_function("hr_str_len")
                .ok_or_else(|| expr_err("hr_str_len not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(len_fn, &[string_ptr.into()], "str_len")
                .map_err(|e| expr_err(format!("str_len call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
        "trim" => {
            let trim_fn = cg
                .module
                .get_function("hr_str_trim")
                .ok_or_else(|| expr_err("hr_str_trim not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(trim_fn, &[string_ptr.into()], "str_trim")
                .map_err(|e| expr_err(format!("str_trim call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "contains" => {
            let needle = coerce_str_method_ptr(cg, args, 0)?;
            call_str_pred(cg, "hr_str_contains", string_ptr, needle, "str_contains")
        }
        "starts_with" => {
            let prefix = coerce_str_method_ptr(cg, args, 0)?;
            call_str_pred(cg, "hr_str_starts_with", string_ptr, prefix, "str_starts")
        }
        "ends_with" => {
            let suffix = coerce_str_method_ptr(cg, args, 0)?;
            call_str_pred(cg, "hr_str_ends_with", string_ptr, suffix, "str_ends")
        }
        "chars" => {
            let chars_fn = cg
                .module
                .get_function("hr_str_chars")
                .ok_or_else(|| expr_err("hr_str_chars not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(chars_fn, &[string_ptr.into()], "str_chars")
                .map_err(|e| expr_err(format!("str_chars call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
        "char_code_at" => {
            let code_fn = cg
                .module
                .get_function("hr_str_char_code_at")
                .ok_or_else(|| expr_err("hr_str_char_code_at not declared".to_string()))?;
            let idx = coerce_str_method_i64(cg, args, 0)?;
            let call = cg
                .builder
                .build_call(code_fn, &[string_ptr.into(), idx.into()], "str_char_code")
                .map_err(|e| expr_err(format!("str_char_code_at call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
        "slice" => {
            let slice_fn = cg
                .module
                .get_function("hr_str_slice")
                .ok_or_else(|| expr_err("hr_str_slice not declared".to_string()))?;
            let start = coerce_str_method_i64(cg, args, 0)?;
            let end = coerce_str_method_i64(cg, args, 1)?;
            let call = cg
                .builder
                .build_call(
                    slice_fn,
                    &[string_ptr.into(), start.into(), end.into()],
                    "str_slice",
                )
                .map_err(|e| expr_err(format!("str_slice call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "index_of" => {
            let index_fn = cg
                .module
                .get_function("hr_str_index_of")
                .ok_or_else(|| expr_err("hr_str_index_of not declared".to_string()))?;
            let needle = coerce_str_method_ptr(cg, args, 0)?;
            let call = cg
                .builder
                .build_call(index_fn, &[string_ptr.into(), needle.into()], "str_idx")
                .map_err(|e| expr_err(format!("str_index_of call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(-1_i64 as u64, true).into()),
            }
        }
        "repeat" => {
            let repeat_fn = cg
                .module
                .get_function("hr_str_repeat")
                .ok_or_else(|| expr_err("hr_str_repeat not declared".to_string()))?;
            let count = coerce_str_method_i64(cg, args, 0)?;
            let call = cg
                .builder
                .build_call(repeat_fn, &[string_ptr.into(), count.into()], "str_repeat")
                .map_err(|e| expr_err(format!("str_repeat call failed: {e}")))?;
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
                .get_function("hr_str_reverse")
                .ok_or_else(|| expr_err("hr_str_reverse not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(rev_fn, &[string_ptr.into()], "str_reverse")
                .map_err(|e| expr_err(format!("str_reverse call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "pad_start" | "pad_end" => {
            let fn_name = format!("hr_str_{method}");
            let pad_fn = cg
                .module
                .get_function(&fn_name)
                .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
            let width = coerce_str_method_i64(cg, args, 0)?;
            let pad_str = coerce_str_method_ptr(cg, args, 1)?;
            let call = cg
                .builder
                .build_call(
                    pad_fn,
                    &[string_ptr.into(), width.into(), pad_str.into()],
                    &fn_name,
                )
                .map_err(|e| expr_err(format!("{fn_name} call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "split" => {
            let split_fn = cg
                .module
                .get_function("hr_str_split")
                .ok_or_else(|| expr_err("hr_str_split not declared".to_string()))?;
            let delim = coerce_str_method_ptr(cg, args, 0)?;
            let call = cg
                .builder
                .build_call(split_fn, &[string_ptr.into(), delim.into()], "str_split")
                .map_err(|e| expr_err(format!("str_split call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg.i64_type().const_int(0, false).into()),
            }
        }
        "to_upper" => {
            let upper_fn = cg
                .module
                .get_function("hr_str_to_upper")
                .ok_or_else(|| expr_err("hr_str_to_upper not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(upper_fn, &[string_ptr.into()], "str_to_upper")
                .map_err(|e| expr_err(format!("str_to_upper call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "to_lower" => {
            let lower_fn = cg
                .module
                .get_function("hr_str_to_lower")
                .ok_or_else(|| expr_err("hr_str_to_lower not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(lower_fn, &[string_ptr.into()], "str_to_lower")
                .map_err(|e| expr_err(format!("str_to_lower call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        "replace" => {
            let replace_fn = cg
                .module
                .get_function("hr_str_replace")
                .ok_or_else(|| expr_err("hr_str_replace not declared".to_string()))?;
            let from_arg = coerce_str_method_ptr(cg, args, 0)?;
            let to_arg = coerce_str_method_ptr(cg, args, 1)?;
            let call = cg
                .builder
                .build_call(
                    replace_fn,
                    &[string_ptr.into(), from_arg.into(), to_arg.into()],
                    "str_replace",
                )
                .map_err(|e| expr_err(format!("str_replace call failed: {e}")))?;
            match call.try_as_basic_value().basic() {
                Some(val) => Ok(val),
                None => Ok(cg
                    .context
                    .ptr_type(AddressSpace::default())
                    .const_null()
                    .into()),
            }
        }
        other => Err(expr_err(format!(
            "Unsupported string method '{other}' in LLVM codegen"
        ))),
    }
}

fn flatten_concat_leaves<'a>(expr: &'a Expr, out: &mut Vec<&'a Expr>) {
    if let Expr::BinaryOp {
        left,
        op: BinOp::Concat,
        right,
        ..
    } = expr
    {
        flatten_concat_leaves(left, out);
        flatten_concat_leaves(right, out);
    } else {
        out.push(expr);
    }
}

/// Returns `true` iff `compile_expr(expr)` yields a freshly allocated owned temporary `CString`
/// not referenced by any local binding, `.rodata` global, or runtime handle.
fn llvm_expr_yields_fresh_temp_str(expr: &Expr) -> bool {
    match expr {
        Expr::StringInterpolation { .. }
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
                ) || (joined.starts_with("str::")
                    && !matches!(
                        joined.as_str(),
                        "str::len"
                            | "str::contains"
                            | "str::starts_with"
                            | "str::ends_with"
                            | "str::index_of"
                            | "str::char_code_at"
                            | "str::split"
                            | "str::chars"
                    ))
            }
            _ => false,
        },
        _ => false,
    }
}

/// Emits a single-allocation `hr_str_join_parts(ptrs, owned_mask, count)` call for `parts`,
/// detaching any owned temporary pointers from `cg.temp_ptrs` so `hr_str_join_parts` frees them
/// exactly once after copying.
pub(crate) fn emit_join_str_parts<'ctx>(
    cg: &Codegen<'ctx>,
    parts: &[(inkwell::values::PointerValue<'ctx>, bool)],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let i64_ty = cg.i64_type();
    let join_fn = cg
        .module
        .get_function("hr_str_join_parts")
        .ok_or_else(|| expr_err("hr_str_join_parts not declared".to_string()))?;
    if parts.is_empty() {
        let null = ptr_ty.const_null();
        let zero = i64_ty.const_int(0, false);
        let call = cg
            .builder
            .build_call(
                join_fn,
                &[null.into(), zero.into(), zero.into()],
                "join_empty",
            )
            .map_err(|e| expr_err(format!("hr_str_join_parts failed: {e}")))?;
        return Ok(call
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| null.into()));
    }

    let arr_ty = ptr_ty.array_type(parts.len() as u32);
    let buf = cg.create_entry_alloca(function, "str_join_ptrs", arr_ty.into());
    let zero = i64_ty.const_int(0, false);
    let mut owned_mask: u64 = 0;

    for (idx, &(ptr, is_owned_temp)) in parts.iter().enumerate() {
        let idx_val = i64_ty.const_int(idx as u64, false);
        let slot = unsafe {
            cg.builder
                .build_in_bounds_gep(arr_ty, buf, &[zero, idx_val], "join_part_slot")
        }
        .map_err(|e| expr_err(format!("str_join GEP failed: {e}")))?;
        cg.builder
            .build_store(slot, ptr)
            .map_err(|e| expr_err(format!("str_join store failed: {e}")))?;
        if is_owned_temp && idx < u64::BITS as usize {
            owned_mask |= 1u64 << idx;
            cg.temp_ptrs.borrow_mut().retain(|p| *p != ptr);
        }
    }

    let mask_val = i64_ty.const_int(owned_mask, false);
    let count_val = i64_ty.const_int(parts.len() as u64, false);
    let call = cg
        .builder
        .build_call(
            join_fn,
            &[buf.into(), mask_val.into(), count_val.into()],
            "str_join",
        )
        .map_err(|e| expr_err(format!("hr_str_join_parts failed: {e}")))?;
    Ok(call
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| ptr_ty.const_null().into()))
}

/// Flattens a multi-part `a o_o b o_o c ...` chain into a single `hr_str_join_parts` call when
/// available (excluding bare-metal M68k targets which link minimal C runtime helpers).
pub(crate) fn try_compile_flattened_concat<'ctx>(
    cg: &mut Codegen<'ctx>,
    left: &Expr,
    right: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    let is_chained = matches!(
        left,
        Expr::BinaryOp {
            op: BinOp::Concat,
            ..
        }
    ) || matches!(
        right,
        Expr::BinaryOp {
            op: BinOp::Concat,
            ..
        }
    );
    if !is_chained
        || cg.module.get_function("hr_str_join_parts").is_none()
        || cg
            .module
            .get_triple()
            .as_str()
            .to_bytes()
            .starts_with(b"m68k")
    {
        return Ok(None);
    }

    let mut leaves = Vec::with_capacity(4);
    flatten_concat_leaves(left, &mut leaves);
    flatten_concat_leaves(right, &mut leaves);

    let mut lowered = Vec::with_capacity(leaves.len());
    for leaf in leaves {
        if let Expr::StringLit { value, .. } = leaf {
            if value.is_empty() {
                continue;
            }
        }
        let lty = infer_hr_type(cg, leaf);
        let raw = compile_expr(cg, leaf, function)?;
        let (deref_v, _) = deref_refs_for_value(cg, raw, lty)?;
        let ptr = coerce_to_str_ptr(cg, deref_v)?.into_pointer_value();
        let is_temp = llvm_expr_yields_fresh_temp_str(leaf);
        lowered.push((ptr, is_temp));
    }
    emit_join_str_parts(cg, &lowered, function).map(Some)
}

pub(crate) fn compile_checked_float_div_mod<'ctx>(
    cg: &Codegen<'ctx>,
    l: inkwell::values::FloatValue<'ctx>,
    r: inkwell::values::FloatValue<'ctx>,
    is_mod: bool,
) -> Result<inkwell::values::FloatValue<'ctx>, inkwell::builder::BuilderError> {
    if let Some(parent_fn) = cg.builder.get_insert_block().and_then(|bb| bb.get_parent()) {
        let zero_f = r.get_type().const_float(0.0);
        let is_zero = cg
            .builder
            .build_float_compare(FloatPredicate::OEQ, r, zero_f, "is_fzero")?;
        let panic_bb = cg.context.append_basic_block(parent_fn, "fzero_panic");
        let safe_bb = cg.context.append_basic_block(parent_fn, "fzero_safe");
        cg.builder
            .build_conditional_branch(is_zero, panic_bb, safe_bb)?;
        cg.builder.position_at_end(panic_bb);
        let panic_fn = match cg.module.get_function("hr_zero_div_panic") {
            Some(f) => f,
            None => cg.module.add_function(
                "hr_zero_div_panic",
                cg.context.void_type().fn_type(&[], false),
                None,
            ),
        };
        cg.builder.build_call(panic_fn, &[], "")?;
        cg.builder.build_unreachable()?;
        cg.builder.position_at_end(safe_bb);
    }
    if is_mod {
        cg.builder.build_float_rem(l, r, "frem")
    } else {
        cg.builder.build_float_div(l, r, "fdiv")
    }
}

/// Dispatches `rizz's put_on(ctx, key, val)` to the typed runtime FFI symbol
/// (`hr_rizz_put_on_str`, `hr_rizz_put_on_int`, or `hr_rizz_put_on_bool`) based on `val`'s static `HrType`.
pub(crate) fn compile_rizz_put_on_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    args: &[Expr],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if args.len() < 3 {
        return Err(expr_err(
            "rizz::put_on expects 3 arguments (ctx, key, val)".to_string(),
        ));
    }
    let ctx_val = compile_expr(cg, &args[0], function)?;
    let key_ty = infer_hr_type(cg, &args[1]);
    let raw_key = compile_expr(cg, &args[1], function)?;
    let (key_d, _) = deref_refs_for_value(cg, raw_key, key_ty)?;
    let key_ptr = coerce_to_str_ptr(cg, key_d)?;

    let raw_v_ty = infer_hr_type(cg, &args[2]);
    let raw_v = compile_expr(cg, &args[2], function)?;
    let (v_d, v_ty) = deref_refs_for_value(cg, raw_v, raw_v_ty)?;
    let resolved_v_ty = v_ty.map(|t| resolve_codegen_alias(cg, &t).clone());

    if is_c_string_value(cg, v_d, resolved_v_ty.as_ref()) {
        let str_ptr = coerce_to_str_ptr(cg, v_d)?;
        return compile_direct_call_with_values(
            cg,
            "hr_rizz_put_on_str",
            &[ctx_val, key_ptr, str_ptr],
        );
    }
    if matches!(resolved_v_ty, Some(HrType::Float)) || v_d.is_float_value() {
        let str_ptr = coerce_typed_to_string_ptr(cg, v_d, Some(&HrType::Float))?;
        return compile_direct_call_with_values(
            cg,
            "hr_rizz_put_on_str",
            &[ctx_val, key_ptr, str_ptr],
        );
    }
    if matches!(resolved_v_ty, Some(HrType::Bool))
        || (v_d.is_int_value() && v_d.into_int_value().get_type().get_bit_width() == 1)
    {
        let b_i64 = super::coerce_to_i64(cg, v_d)?.into();
        return compile_direct_call_with_values(
            cg,
            "hr_rizz_put_on_bool",
            &[ctx_val, key_ptr, b_i64],
        );
    }
    let i_val = super::coerce_to_i64(cg, v_d)?.into();
    compile_direct_call_with_values(cg, "hr_rizz_put_on_int", &[ctx_val, key_ptr, i_val])
}
