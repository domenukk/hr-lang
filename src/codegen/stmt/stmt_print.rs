//! Print (`ngl`, `cope`) statement code generation for LLVM.

use super::*;

/// Compiles a print statement by calling the runtime `hr_print_*` function.
/// Uses HR-level type inference to correctly dispatch array handles,
/// booleans stored as i64, and other types.
pub(crate) fn compile_print<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let hr_ty = super::super::expr::infer_hr_type(cg, expr);
    let val = compile_expr(cg, expr, function)?;

    if let Some(ref ty) = hr_ty {
        compile_print_value(cg, val, ty, function)?;
    } else {
        compile_print_value_fallback(cg, val, hr_ty.as_ref(), function)?;
    }

    emit_temp_cleanup(cg)?;
    Ok(cg.i64_type().const_int(0, false).into())
}

pub(crate) fn compile_print_value<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    raw_ty: &HrType,
    _function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let ty = super::super::expr::resolve_codegen_alias(cg, raw_ty).clone();
    match &ty {
        HrType::Void => {
            if let Some(print_fn) = cg.module.get_function("hr_print_str") {
                let s =
                    super::super::expr::compile_string_lit(cg, crate::lexer::token::LIT_TYPE_VOID)?;
                cg.builder
                    .build_call(print_fn, &[s.into()], "print_void_call")
                    .map_err(|e| stmt_err(format!("print_void call failed: {e}")))?;
            }
        }
        HrType::Array(_) => {
            if let Some(print_fn) = cg.module.get_function("hr_print_array") {
                cg.builder
                    .build_call(print_fn, &[val.into()], "print_array_call")
                    .map_err(|e| stmt_err(format!("print_array call failed: {e}")))?;
            }
        }
        HrType::HashMap(_, _) => {
            compile_print_i64_with_array_check(cg, val, _function)?;
        }
        HrType::SizedInt(kind) if !kind.is_signed() => {
            if let Some(print_fn) = cg.module.get_function("hr_print_u64") {
                let u64_val = super::super::coerce_to_i64(cg, val)?;
                cg.builder
                    .build_call(print_fn, &[u64_val.into()], "print_u64_call")
                    .map_err(|e| stmt_err(format!("print_u64 call failed: {e}")))?;
            }
        }
        HrType::SizedInt(_) => {
            if let Some(print_fn) = cg.module.get_function("hr_print_int") {
                let i64_val = super::super::coerce_to_i64(cg, val)?;
                cg.builder
                    .build_call(print_fn, &[i64_val.into()], "print_sint_call")
                    .map_err(|e| stmt_err(format!("print_int call failed: {e}")))?;
            }
        }
        HrType::Bool => {
            let bool_val = if val.is_int_value() {
                let iv = val.into_int_value();
                if iv.get_type().get_bit_width() == 1 {
                    iv
                } else {
                    cg.builder
                        .build_int_compare(
                            inkwell::IntPredicate::NE,
                            iv,
                            iv.get_type().const_int(0, false),
                            "bool_cast",
                        )
                        .map_err(|e| stmt_err(format!("bool cast failed: {e}")))?
                }
            } else {
                cg.context.bool_type().const_int(0, false)
            };
            let bool_i64 = cg
                .builder
                .build_int_z_extend(bool_val, cg.i64_type(), "bool_zext")
                .map_err(|e| stmt_err(format!("bool zext failed: {e}")))?;
            if let Some(print_fn) = cg.module.get_function("hr_print_bool") {
                cg.builder
                    .build_call(print_fn, &[bool_i64.into()], "print_bool_call")
                    .map_err(|e| stmt_err(format!("print_bool call failed: {e}")))?;
            }
        }
        HrType::Ref(..) | HrType::RefMut(..) => {
            let formatted = super::super::expr::coerce_typed_to_string_ptr(cg, val, Some(&ty))?;
            if let Some(print_fn) = cg.module.get_function("hr_print_str") {
                cg.builder
                    .build_call(print_fn, &[formatted.into()], "print_ref_call")
                    .map_err(|e| stmt_err(format!("print_ref call failed: {e}")))?;
            }
        }
        HrType::Named(sname) if cg.lookup_struct_type(sname).is_some() => {
            let formatted = super::super::expr::coerce_typed_to_string_ptr(cg, val, Some(&ty))?;
            if let Some(print_fn) = cg.module.get_function("hr_print_str") {
                cg.builder
                    .build_call(print_fn, &[formatted.into()], "print_struct_call")
                    .map_err(|e| stmt_err(format!("print_struct call failed: {e}")))?;
            }
        }
        HrType::Option(_) if val.is_struct_value() => {
            let sv = val.into_struct_value();
            let tag = cg
                .builder
                .build_extract_value(sv, 0, "option_tag")
                .map_err(|e| stmt_err(format!("extract option tag failed: {e}")))?;
            let payload = cg
                .builder
                .build_extract_value(sv, 1, "option_payload")
                .map_err(|e| stmt_err(format!("extract option payload failed: {e}")))?;
            let fn_name = if cg.module.get_function("hr_print_option").is_some() {
                "hr_print_option"
            } else {
                "hr_print_result"
            };
            if let Some(print_fn) = cg.module.get_function(fn_name) {
                cg.builder
                    .build_call(print_fn, &[tag.into(), payload.into()], "print_option_call")
                    .map_err(|e| stmt_err(format!("{fn_name} call failed: {e}")))?;
            }
        }
        HrType::Result(_, _) if val.is_struct_value() => {
            let sv = val.into_struct_value();
            let tag = cg
                .builder
                .build_extract_value(sv, 0, "result_tag")
                .map_err(|e| stmt_err(format!("extract result tag failed: {e}")))?;
            let payload = cg
                .builder
                .build_extract_value(sv, 1, "result_payload")
                .map_err(|e| stmt_err(format!("extract result payload failed: {e}")))?;
            if let Some(print_fn) = cg.module.get_function("hr_print_result") {
                cg.builder
                    .build_call(print_fn, &[tag.into(), payload.into()], "print_result_call")
                    .map_err(|e| stmt_err(format!("print_result call failed: {e}")))?;
            }
        }
        HrType::Tuple(tys) if val.is_struct_value() => {
            let open_paren = cg
                .builder
                .build_global_string_ptr("(", "open_paren")
                .map_err(|e| stmt_err(format!("str failed: {e}")))?;
            if let Some(put_fn) = cg.module.get_function("hr_put_str") {
                cg.builder
                    .build_call(put_fn, &[open_paren.as_pointer_value().into()], "put_call")
                    .map_err(|e| stmt_err(format!("put open_paren failed: {e}")))?;
            }

            let sv = val.into_struct_value();
            for (i, elem_ty) in tys.iter().enumerate() {
                if i > 0 {
                    let comma = cg
                        .builder
                        .build_global_string_ptr(", ", "comma")
                        .map_err(|e| stmt_err(format!("comma str failed: {e}")))?;
                    if let Some(put_fn) = cg.module.get_function("hr_put_str") {
                        cg.builder
                            .build_call(put_fn, &[comma.as_pointer_value().into()], "put_call")
                            .map_err(|e| stmt_err(format!("put comma failed: {e}")))?;
                    }
                }
                let elem_val = cg
                    .builder
                    .build_extract_value(sv, i as u32, &format!("tuple_elem_{i}"))
                    .map_err(|e| stmt_err(format!("extract tuple elem {i} failed: {e}")))?;
                compile_put_value(cg, elem_val, elem_ty)?;
            }

            let close_paren = cg
                .builder
                .build_global_string_ptr(")", "close_paren")
                .map_err(|e| stmt_err(format!("close_paren str failed: {e}")))?;
            if let Some(print_fn) = cg.module.get_function("hr_print_str") {
                cg.builder
                    .build_call(
                        print_fn,
                        &[close_paren.as_pointer_value().into()],
                        "print_call",
                    )
                    .map_err(|e| stmt_err(format!("print close_paren failed: {e}")))?;
            }
        }
        _ => {
            let print_fn_name = if val.is_float_value() {
                "hr_print_float"
            } else if super::super::expr::is_c_string_value(cg, val, Some(&ty)) {
                "hr_print_str"
            } else if val.is_int_value() && val.into_int_value().get_type().get_bit_width() == 1 {
                "hr_print_bool"
            } else {
                "hr_print_int"
            };
            let arg_val = if (print_fn_name == "hr_print_int" && val.is_pointer_value())
                || print_fn_name == "hr_print_bool"
            {
                super::super::coerce_to_i64(cg, val)?.into()
            } else {
                val
            };
            if let Some(print_fn) = cg.module.get_function(print_fn_name) {
                cg.builder
                    .build_call(print_fn, &[arg_val.into()], "print_call")
                    .map_err(|e| stmt_err(format!("print call failed: {e}")))?;
            }
        }
    }
    Ok(())
}

fn compile_put_value<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    raw_ty: &HrType,
) -> Result<(), Vec<HrError>> {
    let ty = super::super::expr::resolve_codegen_alias(cg, raw_ty).clone();
    match &ty {
        HrType::Void => {
            if let Some(f) = cg.module.get_function("hr_put_str") {
                let s =
                    super::super::expr::compile_string_lit(cg, crate::lexer::token::LIT_TYPE_VOID)?;
                cg.builder
                    .build_call(f, &[s.into()], "put_void_call")
                    .map_err(|e| stmt_err(format!("put void call failed: {e}")))?;
            }
        }
        HrType::Int | HrType::Char => {
            if let Some(f) = cg.module.get_function("hr_put_int") {
                cg.builder
                    .build_call(f, &[val.into()], "put_int_call")
                    .map_err(|e| stmt_err(format!("put call failed: {e}")))?;
            }
        }
        HrType::SizedInt(kind) if !kind.is_signed() => {
            if let Some(put_fn) = cg.module.get_function("hr_put_u64") {
                let u64_val = super::super::coerce_to_i64(cg, val)?;
                cg.builder
                    .build_call(put_fn, &[u64_val.into()], "put_u64_call")
                    .map_err(|e| stmt_err(format!("put_u64 call failed: {e}")))?;
            }
        }
        HrType::SizedInt(_) => {
            if let Some(put_fn) = cg.module.get_function("hr_put_int") {
                let i64_val = super::super::coerce_to_i64(cg, val)?;
                cg.builder
                    .build_call(put_fn, &[i64_val.into()], "put_sint_call")
                    .map_err(|e| stmt_err(format!("put_int call failed: {e}")))?;
            }
        }
        HrType::Bool => {
            if let Some(f) = cg.module.get_function("hr_put_bool") {
                let bool_i64 = super::super::coerce_to_i64(cg, val)?;
                cg.builder
                    .build_call(f, &[bool_i64.into()], "put_bool_call")
                    .map_err(|e| stmt_err(format!("put call failed: {e}")))?;
            }
        }
        HrType::Str => {
            if let Some(f) = cg.module.get_function("hr_put_str") {
                cg.builder
                    .build_call(f, &[val.into()], "put_str_call")
                    .map_err(|e| stmt_err(format!("put call failed: {e}")))?;
            }
        }
        other => {
            let formatted = super::super::expr::coerce_typed_to_string_ptr(cg, val, Some(other))?;
            if let Some(f) = cg.module.get_function("hr_put_str") {
                cg.builder
                    .build_call(f, &[formatted.into()], "put_fmt_call")
                    .map_err(|e| stmt_err(format!("put call failed: {e}")))?;
            }
        }
    }
    Ok(())
}

pub(crate) fn compile_print_value_fallback<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    hr_ty: Option<&HrType>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let print_fn_name = if val.is_float_value() {
        "hr_print_float"
    } else if super::super::expr::is_c_string_value(cg, val, hr_ty) {
        "hr_print_str"
    } else if val.is_int_value() && val.into_int_value().get_type().get_bit_width() == 1 {
        "hr_print_bool"
    } else if val.is_struct_value() {
        let sv = val.into_struct_value();
        let payload = cg
            .builder
            .build_extract_value(sv, 1, "struct_payload")
            .map_err(|e| stmt_err(format!("extract struct payload failed: {e}")))?;
        compile_print_i64_with_array_check(cg, payload, function)?;
        return Ok(());
    } else {
        let int_val = if val.is_pointer_value() {
            super::super::coerce_to_i64(cg, val)?.into()
        } else {
            val
        };
        compile_print_i64_with_array_check(cg, int_val, function)?;
        return Ok(());
    };

    let arg_val: BasicValueEnum<'ctx> = if print_fn_name == "hr_print_bool" {
        super::super::coerce_to_i64(cg, val)?.into()
    } else {
        val
    };
    if let Some(print_fn) = cg.module.get_function(print_fn_name) {
        cg.builder
            .build_call(print_fn, &[arg_val.into()], "print_call")
            .map_err(|e| stmt_err(format!("print call failed: {e}")))?;
    }
    Ok(())
}

/// Prints an i64 value that may be an array handle, string pointer, or integer.
/// Delegates to the runtime's `hr_print_i64_smart` for smart dispatch.
pub(crate) fn compile_print_i64_with_array_check<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    _function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let smart_fn = cg
        .module
        .get_function("hr_print_i64_smart")
        .ok_or_else(|| stmt_err("hr_print_i64_smart not declared".to_string()))?;
    cg.builder
        .build_call(smart_fn, &[val.into()], "smart_print_call")
        .map_err(|e| stmt_err(format!("hr_print_i64_smart call failed: {e}")))?;
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles a print to stderr statement (`cope`).
pub(crate) fn compile_print_err<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let raw_ty = super::super::expr::infer_hr_type(cg, expr)
        .map(|t| super::super::expr::resolve_codegen_alias(cg, &t).clone());
    let raw_val = compile_expr(cg, expr, function)?;
    if matches!(raw_ty, Some(HrType::Void)) {
        if let Some(print_fn) = cg.module.get_function("hr_eprint_str") {
            let s = super::super::expr::compile_string_lit(cg, crate::lexer::token::LIT_TYPE_VOID)?;
            cg.builder
                .build_call(print_fn, &[s.into()], "eprint_void_call")
                .map_err(|e| stmt_err(format!("eprint void call failed: {e}")))?;
        }
        return Ok(cg.i64_type().const_int(0, false).into());
    }
    if matches!(raw_ty, Some(HrType::Ref(..) | HrType::RefMut(..))) {
        let formatted =
            super::super::expr::coerce_typed_to_string_ptr(cg, raw_val, raw_ty.as_ref())?;
        if let Some(print_fn) = cg.module.get_function("hr_eprint_str") {
            cg.builder
                .build_call(print_fn, &[formatted.into()], "eprint_ref_call")
                .map_err(|e| stmt_err(format!("eprint call failed: {e}")))?;
        }
        return Ok(cg.i64_type().const_int(0, false).into());
    }
    let val = raw_val;

    let print_fn_name = if val.is_float_value() {
        "hr_eprint_float"
    } else if super::super::expr::is_c_string_value(cg, val, raw_ty.as_ref()) {
        "hr_eprint_str"
    } else if matches!(raw_ty, Some(HrType::Bool))
        || (val.is_int_value() && val.into_int_value().get_type().get_bit_width() == 1)
    {
        "hr_eprint_bool"
    } else if matches!(raw_ty, Some(HrType::SizedInt(k)) if !k.is_signed()) {
        "hr_eprint_u64"
    } else {
        "hr_eprint_int"
    };

    let arg_val: BasicValueEnum<'ctx> = if print_fn_name == "hr_eprint_bool" {
        super::super::coerce_to_i64(cg, val)?.into()
    } else {
        val
    };
    if let Some(print_fn) = cg.module.get_function(print_fn_name) {
        cg.builder
            .build_call(print_fn, &[arg_val.into()], "eprint_call")
            .map_err(|e| stmt_err(format!("eprint call failed: {e}")))?;
    }

    Ok(cg.i64_type().const_int(0, false).into())
}
