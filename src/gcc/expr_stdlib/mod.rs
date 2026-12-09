//! Stdlib math/format calls, reference dereferencing, and string/collection method lowering
//! for the GCC (`libgccjit`) frontend.

use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
    gcc::{
        expr::{compile_expr, expr_err, infer_hr_type},
        expr_calls::compile_direct_call_with_values,
        ffi::{GccJitComparison, GccJitFunction},
        GccCodegen, GccVal, GccValKind,
    },
};

/// Infers the HR-Lang return type of an overloaded `math::*` call in GCC codegen.
pub(crate) fn infer_gcc_math_ret(cg: &GccCodegen, name: &str, args: &[Expr]) -> Option<HrType> {
    match name {
        "sqrt" => Some(HrType::Float),
        "floor" | "ceil" => Some(HrType::Int),
        "abs" | "min" | "max" | "pow" => {
            let first = args.first()?;
            let first_ty =
                infer_hr_type(cg, first).map_or(HrType::Int, |t| unwrap_gcc_hr_type(cg, t));
            if first_ty == HrType::Float {
                Some(HrType::Float)
            } else {
                Some(HrType::Int)
            }
        }
        _ => None,
    }
}

pub(crate) fn compile_math_call(
    cg: &mut GccCodegen,
    name: &str,
    args: &[Expr],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let mut compiled_args = Vec::with_capacity(args.len());
    for arg in args {
        let arg_ty = infer_hr_type(cg, arg);
        let raw = compile_expr(cg, arg, func)?;
        compiled_args.push(deref_gcc_refs(cg, raw, arg_ty));
    }
    let first = compiled_args
        .first()
        .ok_or_else(|| expr_err(format!("math::{name} expects at least 1 argument")))?;
    let is_float = first.kind == GccValKind::Float;

    match name {
        "abs" if !is_float => {
            compile_direct_call_with_values(cg, "__hr_math_abs_int", &compiled_args)
        }
        "min" if !is_float => {
            compile_direct_call_with_values(cg, "__hr_math_min_int", &compiled_args)
        }
        "max" if !is_float => {
            compile_direct_call_with_values(cg, "__hr_math_max_int", &compiled_args)
        }
        "pow" if !is_float => {
            compile_direct_call_with_values(cg, "__hr_math_pow_int", &compiled_args)
        }
        "abs" | "min" | "max" | "sqrt" | "pow" => {
            let suffix = if is_float { "_float" } else { "_int" };
            let target = format!("hr_math_{name}{suffix}");
            compile_direct_call_with_values(cg, &target, &compiled_args)
        }
        "floor" | "ceil" => {
            let target = format!("hr_math_{name}");
            compile_direct_call_with_values(cg, &target, &compiled_args)
        }
        _ => {
            let target = format!("hr_math_{name}");
            compile_direct_call_with_values(cg, &target, &compiled_args)
        }
    }
}

pub(crate) fn compile_fmt_format(
    cg: &mut GccCodegen,
    args: &[Expr],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if args.is_empty() {
        return Err(expr_err(
            "fmt::format requires at least a template argument".to_string(),
        ));
    }
    let tmpl = compile_expr(cg, &args[0], func)?;
    let tmpl_str = cg.coerce_to_str_ptr(tmpl)?;
    if args.len() == 1 {
        return Ok(GccVal {
            rval: tmpl_str,
            ty: cg.const_char_ptr_ty,
            kind: GccValKind::Str,
        });
    }

    let arity = args.len() - 1;
    let fn_name = format!("hr_fmt_format_{arity}");
    if !cg.functions.contains_key(&fn_name) {
        return Err(expr_err(format!(
            "Format function '{fn_name}' not declared (arity {arity} not supported)"
        )));
    }

    let mut raw_args = Vec::with_capacity(args.len());
    raw_args.push(tmpl_str);
    for arg in &args[1..] {
        let arg_ty = infer_hr_type(cg, arg);
        let raw_v = compile_expr(cg, arg, func)?;
        raw_args.push(format_gcc_val_to_str_ptr(cg, raw_v, arg_ty.as_ref())?);
    }
    let res = cg.emit_call(&fn_name, &raw_args)?;
    Ok(GccVal {
        rval: res,
        ty: cg.const_char_ptr_ty,
        kind: GccValKind::Str,
    })
}

/// Returns `true` iff evaluating `expr` directly allocates a fresh temporary `CString`
/// not owned by any local variable, `.rodata` literal, or handle registry entry.
pub(crate) fn gcc_expr_yields_fresh_temp_str(expr: &Expr) -> bool {
    match expr {
        Expr::BinaryOp {
            op: crate::ast::BinOp::Concat,
            ..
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
                            | "str::split"
                            | "str::chars"
                    ))
            }
            _ => false,
        },
        _ => false,
    }
}

/// Lowers `BinOp::Shl` / `BinOp::Shr` with shift count masked by `& 63` and unsigned `u64` left shift.
pub(crate) fn compile_gcc_masked_shift(
    cg: &GccCodegen,
    li: *mut crate::gcc::GccJitRValue,
    ri: *mut crate::gcc::GccJitRValue,
    is_shl: bool,
) -> GccVal {
    use crate::gcc::ffi::GccJitBinaryOp;
    let masked_r = cg.new_binary_op(GccJitBinaryOp::BitwiseAnd, cg.i64_ty, ri, cg.const_i64(63));
    let rval = if is_shl {
        let lu = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), li, cg.u64_ty)
        };
        let ru = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), masked_r, cg.u64_ty)
        };
        let shifted_u = cg.new_binary_op(GccJitBinaryOp::LShift, cg.u64_ty, lu, ru);
        unsafe {
            (cg.lib.gcc_jit_context_new_bitcast)(
                cg.ctxt,
                std::ptr::null_mut(),
                shifted_u,
                cg.i64_ty,
            )
        }
    } else {
        cg.new_binary_op(GccJitBinaryOp::RShift, cg.i64_ty, li, masked_r)
    };
    GccVal {
        rval,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    }
}

/// Compiles `process::command(prog, args...)` directly via `hr_process_command_argv` (no shell).
pub(crate) fn compile_gcc_process_command(
    cg: &mut GccCodegen,
    args: &[Expr],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let first = args
        .first()
        .ok_or_else(|| expr_err("process::command requires at least 1 argument".to_string()))?;
    let prog_ty = infer_hr_type(cg, first);
    let prog_raw = compile_expr(cg, first, func)?;
    let (prog_ptr, prog_temp) = format_gcc_val_to_str_ptr_tracked(cg, prog_raw, prog_ty.as_ref())?;
    let mut owned_temps = Vec::new();
    if prog_temp || gcc_expr_yields_fresh_temp_str(first) {
        owned_temps.push(prog_ptr);
    }

    let extra = &args[1..];
    let res = if cg.functions.contains_key("hr_process_command_argv") {
        let argv_void = if extra.is_empty() {
            unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, cg.ptr_ty) }
        } else {
            let arr_ty = unsafe {
                (cg.lib.gcc_jit_context_new_array_type)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    cg.const_char_ptr_ty,
                    extra.len() as std::ffi::c_ulong,
                )
            };
            let arr_local = cg.new_local(func, arr_ty, &cg.unique_name("proc_argv"));
            let arr_rval = cg.lvalue_as_rvalue(arr_local);
            for (idx, arg) in extra.iter().enumerate() {
                let a_ty = infer_hr_type(cg, arg);
                let a_raw = compile_expr(cg, arg, func)?;
                let (a_ptr, a_temp) = format_gcc_val_to_str_ptr_tracked(cg, a_raw, a_ty.as_ref())?;
                if a_temp || gcc_expr_yields_fresh_temp_str(arg) {
                    owned_temps.push(a_ptr);
                }
                let slot = unsafe {
                    (cg.lib.gcc_jit_context_new_array_access)(
                        cg.ctxt,
                        std::ptr::null_mut(),
                        arr_rval,
                        cg.const_i64(idx as i64),
                    )
                };
                cg.emit_assign(slot, a_ptr);
            }
            let addr = cg.lvalue_address(arr_local);
            unsafe {
                (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), addr, cg.ptr_ty)
            }
        };
        let argc_i64 = cg.const_i64(extra.len() as i64);
        let argc_sz = if cg.size_t_ty == cg.i64_ty {
            argc_i64
        } else {
            unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    argc_i64,
                    cg.size_t_ty,
                )
            }
        };
        cg.emit_call("hr_process_command_argv", &[prog_ptr, argv_void, argc_sz])?
    } else {
        cg.emit_call("hr_process_command", &[prog_ptr])?
    };

    if cg.functions.contains_key("hr_str_free") {
        for tmp in owned_temps {
            cg.emit_void_call("hr_str_free", &[tmp])?;
        }
    }

    Ok(GccVal {
        rval: res,
        ty: cg.const_char_ptr_ty,
        kind: GccValKind::Str,
    })
}

/// Compiles `Expr::StringInterpolation` into a single-allocation `hr_str_join_parts` call.
pub(crate) fn compile_gcc_string_interpolation(
    cg: &mut GccCodegen,
    parts: &[crate::ast::StringPart],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let mut lowered = Vec::with_capacity(parts.len());
    for part in parts {
        match part {
            crate::ast::StringPart::Literal(s) => {
                if !s.is_empty() {
                    lowered.push((cg.const_str(s), false));
                }
            }
            crate::ast::StringPart::Expr(expr) => {
                let expr_ty = infer_hr_type(cg, expr);
                let raw_v = compile_expr(cg, expr, func)?;
                let (piece, coerced_temp) =
                    format_gcc_val_to_str_ptr_tracked(cg, raw_v, expr_ty.as_ref())?;
                let is_temp = coerced_temp || gcc_expr_yields_fresh_temp_str(expr);
                lowered.push((piece, is_temp));
            }
        }
    }
    let joined = cg.emit_gcc_join_str_parts(&lowered, func)?;
    Ok(GccVal {
        rval: joined,
        ty: cg.const_char_ptr_ty,
        kind: GccValKind::Str,
    })
}

pub(crate) fn format_gcc_val_to_str_ptr(
    cg: &GccCodegen,
    val: GccVal,
    hr_ty: Option<&HrType>,
) -> Result<*mut crate::gcc::GccJitRValue, Vec<HrError>> {
    Ok(format_gcc_val_to_str_ptr_tracked(cg, val, hr_ty)?.0)
}

/// Formats `val` to a C string pointer and returns `(ptr, allocated_fresh_temp)`.
pub(crate) fn format_gcc_val_to_str_ptr_tracked(
    cg: &GccCodegen,
    val: GccVal,
    hr_ty: Option<&HrType>,
) -> Result<(*mut crate::gcc::GccJitRValue, bool), Vec<HrError>> {
    let resolved_hr = hr_ty.map(|t| resolve_gcc_alias(cg, t.clone()));
    if matches!(resolved_hr, Some(HrType::Void)) {
        return Ok((cg.const_str(crate::lexer::token::LIT_TYPE_VOID), false));
    }
    if let Some(HrType::Ref(ref inner, _) | HrType::RefMut(ref inner, _)) = resolved_hr {
        if matches!(val.kind, GccValKind::Ptr(_)) {
            let prefix = if matches!(resolved_hr, Some(HrType::RefMut(..))) {
                "&jk "
            } else {
                "&"
            };
            let (target_ty, target_kind) = cg.hr_type_to_gcc(inner);
            let pointee_ptr = unsafe {
                let ptr_ty = (cg.lib.gcc_jit_type_get_pointer)(target_ty);
                (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), val.rval, ptr_ty)
            };
            let lval =
                unsafe { (cg.lib.gcc_jit_rvalue_dereference)(pointee_ptr, std::ptr::null_mut()) };
            let loaded = GccVal {
                rval: cg.lvalue_as_rvalue(lval),
                ty: target_ty,
                kind: target_kind,
            };
            let (inner_str, inner_temp) =
                format_gcc_val_to_str_ptr_tracked(cg, loaded, Some(inner))?;
            if let Some(func) = cg.current_fn {
                let joined = cg.emit_gcc_join_str_parts(
                    &[(cg.const_str(prefix), false), (inner_str, inner_temp)],
                    func,
                )?;
                return Ok((joined, true));
            }
            return Ok((
                cg.emit_call("hr_str_concat", &[cg.const_str(prefix), inner_str])?,
                true,
            ));
        }
    }
    if let Some(HrType::Named(ref sname)) = resolved_hr {
        if let Some(formatted) =
            crate::gcc::stmt::format_gcc_struct_to_str_ptr(cg, val.clone(), sname)?
        {
            return Ok((formatted, true));
        }
    }
    let was_str = val.kind == GccValKind::Str;
    let ptr = cg.coerce_to_str_ptr(val)?;
    Ok((ptr, !was_str))
}

pub(crate) fn deref_gcc_refs(
    cg: &GccCodegen,
    mut val: GccVal,
    mut hr_ty: Option<HrType>,
) -> GccVal {
    while let Some(resolved) = hr_ty.map(|t| resolve_gcc_alias(cg, t)) {
        let (HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = resolved else {
            break;
        };
        if !matches!(val.kind, GccValKind::Ptr(_)) {
            break;
        }
        let (target_ty, target_kind) = cg.hr_type_to_gcc(&inner);
        let pointee_ptr = unsafe {
            let ptr_ty = (cg.lib.gcc_jit_type_get_pointer)(target_ty);
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), val.rval, ptr_ty)
        };
        let lval =
            unsafe { (cg.lib.gcc_jit_rvalue_dereference)(pointee_ptr, std::ptr::null_mut()) };
        val = GccVal {
            rval: cg.lvalue_as_rvalue(lval),
            ty: target_ty,
            kind: target_kind,
        };
        hr_ty = Some(*inner);
    }
    val
}

pub(crate) fn compile_string_method(
    cg: &mut GccCodegen,
    recv: GccVal,
    method: &str,
    args: &[GccVal],
) -> Result<GccVal, Vec<HrError>> {
    let s_ptr = cg.coerce_to_str_ptr(recv)?;
    match method {
        "len" => {
            let r = cg.emit_call("hr_str_len", &[s_ptr])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "trim" => {
            let r = cg.emit_call("hr_str_trim", &[s_ptr])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "to_upper" => {
            let r = cg.emit_call("hr_str_to_upper", &[s_ptr])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "to_lower" => {
            let r = cg.emit_call("hr_str_to_lower", &[s_ptr])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "reverse" => {
            let r = cg.emit_call("hr_str_reverse", &[s_ptr])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "chars" => {
            let r = cg.emit_call("hr_str_chars", &[s_ptr])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "contains" | "starts_with" | "ends_with" => {
            let arg0 = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err(format!("string.{method} requires 1 argument")))?;
            let sub = cg.coerce_to_str_ptr(arg0)?;
            let fn_name = format!("hr_str_{method}");
            let r = cg.emit_call(&fn_name, &[s_ptr, sub])?;
            let b = cg.new_comparison(GccJitComparison::Ne, r, cg.const_i64(0));
            Ok(GccVal {
                rval: b,
                ty: cg.bool_ty,
                kind: GccValKind::Bool,
            })
        }
        "split" => {
            let arg0 = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err("string.split requires 1 argument".to_string()))?;
            let delim = cg.coerce_to_str_ptr(arg0)?;
            let r = cg.emit_call("hr_str_split", &[s_ptr, delim])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "index_of" => {
            let arg0 = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err("string.index_of requires 1 argument".to_string()))?;
            let needle = cg.coerce_to_str_ptr(arg0)?;
            let r = cg.emit_call("hr_str_index_of", &[s_ptr, needle])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "char_code_at" => {
            let arg0 = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err("string.char_code_at requires 1 argument".to_string()))?;
            let idx = cg.coerce_to_i64(arg0);
            let r = cg.emit_call("hr_str_char_code_at", &[s_ptr, idx])?;
            Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "repeat" => {
            let arg0 = args
                .first()
                .cloned()
                .ok_or_else(|| expr_err("string.repeat requires 1 argument".to_string()))?;
            let count = cg.coerce_to_i64(arg0);
            let r = cg.emit_call("hr_str_repeat", &[s_ptr, count])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "replace" => {
            if args.len() < 2 {
                return Err(expr_err("string.replace requires 2 arguments".to_string()));
            }
            let from = cg.coerce_to_str_ptr(args[0].clone())?;
            let to = cg.coerce_to_str_ptr(args[1].clone())?;
            let r = cg.emit_call("hr_str_replace", &[s_ptr, from, to])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "slice" => {
            if args.len() < 2 {
                return Err(expr_err(format!("string.{method} requires 2 arguments")));
            }
            let start = cg.coerce_to_i64(args[0].clone());
            let end = cg.coerce_to_i64(args[1].clone());
            let r = cg.emit_call("hr_str_slice", &[s_ptr, start, end])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "pad_start" | "pad_end" => {
            if args.len() < 2 {
                return Err(expr_err(format!("string.{method} requires 2 arguments")));
            }
            let width = cg.coerce_to_i64(args[0].clone());
            let pad = cg.coerce_to_str_ptr(args[1].clone())?;
            let fn_name = format!("hr_str_{method}");
            let r = cg.emit_call(&fn_name, &[s_ptr, width, pad])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "blank" => {
            let tmpl_h = cg.emit_call("hr_template_parse", &[s_ptr])?;
            let ctx_h = cg.emit_call("hr_template_blank", &[tmpl_h])?;
            Ok(GccVal {
                rval: ctx_h,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
        "flex" => {
            let tmpl_h = cg.emit_call("hr_template_parse", &[s_ptr])?;
            let ctx_h = args
                .first()
                .cloned()
                .map(|v| cg.coerce_to_i64(v))
                .unwrap_or_else(|| cg.const_i64(0));
            let r = cg.emit_call("hr_template_flex", &[tmpl_h, ctx_h])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        "peek_at" | "dump" => {
            let tmpl_h = cg.emit_call("hr_template_parse", &[s_ptr])?;
            let r = cg.emit_call("hr_template_peek_at", &[tmpl_h])?;
            Ok(GccVal {
                rval: r,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        other => Err(expr_err(format!(
            "Unknown string method '{other}' in GCC frontend"
        ))),
    }
}

mod collections;
pub(crate) use collections::*;
