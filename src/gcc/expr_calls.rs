//! Function calls, method calls, dynamic indexing (`Array`, `HashMap`, `Tuple`),
//! and struct/field access for the GCC frontend.

pub(crate) use crate::gcc::expr_stdlib::{
    compile_fmt_format, compile_handle_method, compile_math_call, compile_string_method,
    deref_gcc_refs, format_gcc_val_to_str_ptr,
};
use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
    gcc::{
        expr::{compile_expr, expr_err, infer_hr_type},
        ffi::{GccJitComparison, GccJitFunction, GccJitLValue, GccJitType},
        runtime::infer_runtime_return_type,
        GccCodegen, GccVal, GccValKind,
    },
};

/// Compiles a function, variant, or path call expression.
pub(crate) fn compile_call(
    cg: &mut GccCodegen,
    callee: &Expr,
    args: &[Expr],
    labels: &[Option<String>],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if args.is_empty() {
        if matches!(callee, Expr::TemplateLit { .. } | Expr::StringLit { .. }) {
            return compile_expr(cg, callee, func);
        }
        if let Expr::Ident { name, .. } = callee {
            let resolved_fn = cg
                .resolve_function_name(name, &cg.current_namespace)
                .unwrap_or_else(|| name.to_string());
            if !cg.functions.contains_key(&resolved_fn) {
                let resolved_var = cg.resolve_var_name(name);
                let is_fn_var = matches!(
                    cg.local_hr_types
                        .get(&resolved_var)
                        .cloned()
                        .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t)),
                    Some(HrType::Function(..))
                );
                if !is_fn_var
                    && (cg.locals.contains_key(&resolved_var)
                        || cg.globals.contains_key(&resolved_var)
                        || cg.global_const_ints.contains_key(&resolved_var))
                {
                    return compile_expr(cg, callee, func);
                }
            }
        }
    }

    let variant_info = match callee {
        Expr::Ident { name, .. } => cg.find_variant(std::slice::from_ref(name)),
        Expr::PathExpr { segments, .. } => cg.find_variant(segments),
        _ => None,
    };
    if let Some((ename, tag, field_tys)) = variant_info {
        if let Some(arity @ (2 | 3)) = cg.inline_scalar_enum_arity(&ename) {
            let mut words = Vec::with_capacity(args.len());
            for arg in args {
                let v = compile_expr(cg, arg, func)?;
                words.push(crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, v));
            }
            return Ok(cg.make_inline_enum_val(arity, cg.const_i64(tag as i64), &words, func));
        }
        let payload = if args.is_empty() {
            cg.const_i64(0)
        } else if args.len() == 1 && field_tys.len() <= 1 {
            let raw_v = compile_expr(cg, &args[0], func)?;
            let v = if raw_v.kind == GccValKind::Str
                && matches!(field_tys.first(), Some(HrType::Str))
                && cg.functions.contains_key("hr_str_dup")
                && cg.functions.contains_key("hr_str_free")
            {
                if let Expr::Ident { name, .. } = &args[0] {
                    cg.consume_gcc_str_as_owned(name, raw_v, func)?
                } else if crate::gcc::expr_stdlib::gcc_expr_yields_fresh_temp_str(&args[0]) {
                    raw_v
                } else {
                    let dup = cg.emit_call("hr_str_dup", &[raw_v.rval])?;
                    GccVal {
                        rval: dup,
                        ty: cg.const_char_ptr_ty,
                        kind: GccValKind::Str,
                    }
                }
            } else {
                crate::gcc::stmt::prepare_gcc_aggregate_field_value(cg, &args[0], raw_v, func)?
            };
            crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, v)
        } else {
            let tup = cg.emit_call("hr_tuple_new", &[])?;
            for arg in args {
                let raw_v = compile_expr(cg, arg, func)?;
                let v = crate::gcc::stmt::prepare_gcc_aggregate_field_value(cg, arg, raw_v, func)?;
                let vi = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, v);
                cg.emit_void_call("hr_tuple_push", &[tup, vi])?;
            }
            tup
        };
        return Ok(cg.make_result_pair(cg.const_i64(tag as i64), payload, func));
    }

    match callee {
        Expr::Ident { name, .. } => {
            let resolved_var = cg.resolve_var_name(name);
            let is_local_fn_var = cg.locals.contains_key(&resolved_var)
                && matches!(
                    cg.local_hr_types
                        .get(&resolved_var)
                        .cloned()
                        .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t)),
                    Some(HrType::Function(..))
                );
            let resolved_name = cg
                .resolve_function_name(name, &cg.current_namespace)
                .unwrap_or_else(|| name.to_string());
            if is_local_fn_var
                || (!cg.functions.contains_key(&resolved_name)
                    && cg.locals.contains_key(&resolved_var))
            {
                return crate::gcc::expr_closures::compile_gcc_indirect_call(
                    cg, callee, args, func,
                );
            }
            if !cg.functions.contains_key(&resolved_name) {
                if matches!(
                    name.as_str(),
                    "abs" | "min" | "max" | "sqrt" | "pow" | "floor" | "ceil"
                ) {
                    return compile_math_call(cg, name, args, func);
                }
                if name == "env_var" && cg.functions.contains_key("hr_io_env_var") {
                    return compile_direct_call(cg, "hr_io_env_var", args, labels, func);
                }
            }
            compile_direct_call(cg, &resolved_name, args, labels, func)
        }
        Expr::PathExpr { segments, .. } => {
            if segments.len() == 2 && segments[0] == "math" {
                return compile_math_call(cg, &segments[1], args, func);
            }
            if segments.len() == 2 && segments[0] == "fmt" && segments[1] == "format" {
                return compile_fmt_format(cg, args, func);
            }
            if segments.len() == 2 && segments[0] == "process" && segments[1] == "command" {
                return crate::gcc::expr_stdlib::compile_gcc_process_command(cg, args, func);
            }
            if segments.len() == 2 && segments[0] == "hr" && segments[1] == "performance_review" {
                let first = args.first().ok_or_else(|| {
                    expr_err("hr::performance_review expects 1 argument".to_string())
                })?;
                let raw_ty = infer_hr_type(cg, first);
                let raw_val = compile_expr(cg, first, func)?;
                let val = deref_gcc_refs(cg, raw_val, raw_ty);
                let (target, arg_val) = match val.kind {
                    GccValKind::Str => ("hr_hr_performance_review_str", val),
                    GccValKind::Float => ("hr_hr_performance_review_float", val),
                    GccValKind::Bool => (
                        "hr_hr_performance_review_bool",
                        GccVal {
                            rval: cg.coerce_to_i64(val),
                            ty: cg.i64_ty,
                            kind: GccValKind::Int,
                        },
                    ),
                    _ => (
                        "hr_hr_performance_review_int",
                        GccVal {
                            rval: cg.coerce_to_i64(val),
                            ty: cg.i64_ty,
                            kind: GccValKind::Int,
                        },
                    ),
                };
                return compile_direct_call_with_values(cg, target, &[arg_val]);
            }
            if segments.len() == 2
                && segments[0] == "rizz"
                && matches!(segments[1].as_str(), "put_on")
            {
                return compile_rizz_put_on_gcc(cg, args, func);
            }
            if segments.len() == 2 && segments[0] == "thread" && segments[1] == "spawn" {
                let Some(first) = args.first() else {
                    return Err(expr_err(
                        "thread::spawn expects at least 1 argument".to_string(),
                    ));
                };
                let target_fn_name = match first {
                    Expr::Ident { name, .. } => cg
                        .resolve_function_name(name, &cg.current_namespace)
                        .unwrap_or_else(|| name.clone()),
                    Expr::PathExpr { segments, .. } => cg
                        .resolve_path_call(segments)
                        .unwrap_or_else(|| format!("hr_{}", segments.join("_"))),
                    other => {
                        return Err(expr_err(format!(
                            "thread::spawn expects a function name, got {other:?}"
                        )))
                    }
                };
                return compile_direct_call(cg, &target_fn_name, &args[1..], &[], func);
            }
            let resolved_name = cg
                .resolve_path_call(segments)
                .unwrap_or_else(|| format!("hr_{}", segments.join("_")));
            compile_direct_call(cg, &resolved_name, args, labels, func)
        }
        Expr::FieldAccess { object, field, .. } => {
            if matches!(
                infer_hr_type(cg, callee)
                    .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t)),
                Some(HrType::Function(..))
            ) {
                return crate::gcc::expr_closures::compile_gcc_indirect_call(
                    cg, callee, args, func,
                );
            }
            compile_method_call(cg, object, field, args, labels, func)
        }
        _ => crate::gcc::expr_closures::compile_gcc_indirect_call(cg, callee, args, func),
    }
}

fn compile_rizz_put_on_gcc(
    cg: &mut GccCodegen,
    args: &[Expr],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if args.len() < 3 {
        return Err(expr_err(
            "rizz::put_on requires 3 arguments (ctx, key, val)".to_string(),
        ));
    }
    let ctx_v = compile_expr(cg, &args[0], func)?;
    let ctx_i64 = cg.coerce_to_i64(ctx_v);
    let key_v = compile_expr(cg, &args[1], func)?;
    let key_ptr = cg.coerce_to_str_ptr(key_v)?;
    let raw_ty = infer_hr_type(cg, &args[2]);
    let raw_val = compile_expr(cg, &args[2], func)?;
    let val = deref_gcc_refs(cg, raw_val, raw_ty.clone());

    let res = if matches!(val.kind, GccValKind::Str | GccValKind::Float)
        || matches!(raw_ty, Some(HrType::Str))
    {
        let s_ptr = cg.coerce_to_str_ptr(val)?;
        cg.emit_call("hr_rizz_put_on_str", &[ctx_i64, key_ptr, s_ptr])?
    } else if val.kind == GccValKind::Bool || matches!(raw_ty, Some(HrType::Bool)) {
        let b_i64 = cg.coerce_to_i64(val);
        cg.emit_call("hr_rizz_put_on_bool", &[ctx_i64, key_ptr, b_i64])?
    } else {
        let v_i64 = cg.coerce_to_i64(val);
        cg.emit_call("hr_rizz_put_on_int", &[ctx_i64, key_ptr, v_i64])?
    };

    Ok(GccVal {
        rval: res,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

pub(crate) fn compile_direct_call(
    cg: &mut GccCodegen,
    func_name: &str,
    args: &[Expr],
    labels: &[Option<String>],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if func_name == "hr_rizz_put_on" {
        return compile_rizz_put_on_gcc(cg, args, func);
    }
    let reordered = crate::middle::reorder_kwargs_with_defaults(
        &cg.function_param_names,
        Some(&cg.function_defaults),
        func_name,
        args,
        labels,
    )?;
    let args = match reordered.as_deref() {
        Some(reordered_args) => reordered_args,
        None => args,
    };

    let mut compiled_args = Vec::new();
    if let Some(defaults) = cg.function_defaults.get(func_name).cloned() {
        for (i, opt_def) in defaults.iter().enumerate() {
            if let Some(arg) = args.get(i) {
                let v = compile_expr(cg, arg, func)?;
                compiled_args.push(v);
                cg.check_and_emit_call_arg_ghosting(arg);
            } else if let Some(def_expr) = opt_def {
                let v = compile_expr(cg, def_expr, func)?;
                compiled_args.push(v);
            } else {
                return Err(expr_err(format!(
                    "Missing argument {i} in call to '{func_name}'"
                )));
            }
        }
    } else {
        for arg in args {
            let v = compile_expr(cg, arg, func)?;
            compiled_args.push(v);
            cg.check_and_emit_call_arg_ghosting(arg);
        }
    }

    compile_direct_call_with_values(cg, func_name, &compiled_args)
}

pub(crate) fn compile_direct_call_with_values(
    cg: &mut GccCodegen,
    func_name: &str,
    compiled_args: &[GccVal],
) -> Result<GccVal, Vec<HrError>> {
    let param_types = cg.function_param_types.get(func_name).cloned();
    let mut raw_args = Vec::with_capacity(compiled_args.len());
    for (i, val) in compiled_args.iter().enumerate() {
        if let Some((expected_ty, expected_kind)) =
            param_types.as_deref().and_then(|pts| pts.get(i))
        {
            raw_args.push(cg.coerce_to_type(val.clone(), *expected_ty, expected_kind));
        } else {
            raw_args.push(val.rval);
        }
    }

    let ret_hr = HrType::or_int(
        cg.function_return_types
            .get(func_name)
            .cloned()
            .or_else(|| infer_runtime_return_type(func_name)),
    );

    if cg.void_return_functions.contains(func_name) {
        cg.emit_void_call(func_name, &raw_args)?;
        return Ok(cg.zero_val());
    }

    let call_rval = cg.emit_call(func_name, &raw_args)?;
    let (ret_ty, ret_kind) = match &ret_hr {
        HrType::Void => (cg.i64_ty, GccValKind::Int),
        other => cg.hr_type_to_gcc(other),
    };
    let actual_ty = unsafe { (cg.lib.gcc_jit_rvalue_get_type)(call_rval) };
    let coerced_rval = if ret_kind == GccValKind::Bool && actual_ty != cg.bool_ty {
        cg.new_comparison(GccJitComparison::Ne, call_rval, cg.const_i64(0))
    } else {
        call_rval
    };
    Ok(GccVal {
        rval: coerced_rval,
        ty: ret_ty,
        kind: ret_kind,
    })
}

/// Compiles float `BinOp::Div` or `BinOp::Mod` with runtime zero-divisor trap (`rf == 0.0`).
pub(crate) fn compile_checked_float_div_mod(
    cg: &mut GccCodegen,
    lf: *mut crate::gcc::GccJitRValue,
    rf: *mut crate::gcc::GccJitRValue,
    is_mod: bool,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let lhs_loc = cg.new_local(func, cg.f64_ty, &cg.unique_name("fdiv_lhs"));
    let rhs_loc = cg.new_local(func, cg.f64_ty, &cg.unique_name("fdiv_rhs"));
    cg.emit_assign(lhs_loc, lf);
    cg.emit_assign(rhs_loc, rf);

    if cg.target != crate::gcc::GccTargetArch::M68k
        && cg.functions.contains_key("hr_zero_div_panic")
    {
        let is_zero = cg.new_comparison(
            GccJitComparison::Eq,
            cg.lvalue_as_rvalue(rhs_loc),
            cg.const_f64(0.0),
        );
        let panic_bb = cg.new_block(func, &cg.unique_name("fdiv_zero"));
        let ok_bb = cg.new_block(func, &cg.unique_name("fdiv_ok"));
        cg.emit_cond_br(is_zero, panic_bb, ok_bb);
        cg.position_at(panic_bb);
        cg.emit_void_call("hr_zero_div_panic", &[])?;
        cg.emit_jump(ok_bb);
        cg.position_at(ok_bb);
    }

    let rval = if is_mod {
        cg.emit_call(
            "fmod",
            &[cg.lvalue_as_rvalue(lhs_loc), cg.lvalue_as_rvalue(rhs_loc)],
        )?
    } else {
        cg.new_binary_op(
            crate::gcc::ffi::GccJitBinaryOp::Divide,
            cg.f64_ty,
            cg.lvalue_as_rvalue(lhs_loc),
            cg.lvalue_as_rvalue(rhs_loc),
        )
    };
    Ok(GccVal {
        rval,
        ty: cg.f64_ty,
        kind: GccValKind::Float,
    })
}

/// Compiles a method call on a struct, string, array, or hashmap receiver.
pub(crate) fn compile_method_call(
    cg: &mut GccCodegen,
    receiver: &Expr,
    method: &str,
    args: &[Expr],
    labels: &[Option<String>],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let recv_hr_ty = infer_hr_type(cg, receiver);
    let unwrapped_recv = recv_hr_ty
        .as_ref()
        .map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t.clone()));
    let struct_name = match &unwrapped_recv {
        Some(HrType::Named(n)) => cg.lookup_impl_target_name(n).or_else(|| Some(n.clone())),
        _ => None,
    };

    if let Some(sname) = struct_name {
        let mangled = format!("{sname}_{method}");
        if cg.functions.contains_key(&mangled) {
            let reordered = crate::middle::reorder_kwargs_with_defaults(
                &cg.function_param_names,
                Some(&cg.function_defaults),
                &mangled,
                args,
                labels,
            )?;
            let args = match reordered.as_deref() {
                Some(reordered_args) => reordered_args,
                None => args,
            };

            let recv_arg = match resolve_lvalue(cg, receiver, func) {
                Ok((lval, ty, kind)) => match kind {
                    GccValKind::Struct(ref n) => {
                        let addr = cg.lvalue_address(lval);
                        let ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(ty) };
                        GccVal {
                            rval: addr,
                            ty: ptr_ty,
                            kind: GccValKind::Ptr(Some(n.clone())),
                        }
                    }
                    _ => GccVal {
                        rval: cg.lvalue_as_rvalue(lval),
                        ty,
                        kind,
                    },
                },
                Err(_not_lval) => {
                    let v = compile_expr(cg, receiver, func)?;
                    if matches!(v.kind, GccValKind::Ptr(_)) {
                        v
                    } else {
                        let tmp = cg.new_local(func, v.ty, &cg.unique_name("recv_tmp"));
                        cg.emit_assign(tmp, v.rval);
                        let addr = cg.lvalue_address(tmp);
                        let ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(v.ty) };
                        GccVal {
                            rval: addr,
                            ty: ptr_ty,
                            kind: GccValKind::Ptr(Some(sname)),
                        }
                    }
                }
            };

            let mut all_args = vec![recv_arg];
            for arg in args {
                let v = compile_expr(cg, arg, func)?;
                all_args.push(v);
                cg.check_and_emit_call_arg_ghosting(arg);
            }
            if let Some(defaults) = cg.function_defaults.get(&mangled).cloned() {
                for (idx, opt_default) in defaults.iter().enumerate().skip(all_args.len()) {
                    let Some(default_expr) = opt_default else {
                        return Err(expr_err(format!(
                            "Missing argument {idx} in call to '{mangled}'"
                        )));
                    };
                    all_args.push(compile_expr(cg, default_expr, func)?);
                }
            }
            return compile_direct_call_with_values(cg, &mangled, &all_args);
        }
    }

    let raw_recv = compile_expr(cg, receiver, func)?;
    if method == "to_string" {
        let s = format_gcc_val_to_str_ptr(cg, raw_recv, recv_hr_ty.as_ref())?;
        return Ok(GccVal {
            rval: s,
            ty: cg.const_char_ptr_ty,
            kind: GccValKind::Str,
        });
    }
    let recv_val = deref_gcc_refs(cg, raw_recv, recv_hr_ty);
    let mut deref_hr_ty = unwrapped_recv;
    let mut compiled_args = Vec::with_capacity(args.len());
    let mut arg_hr_tys = Vec::with_capacity(args.len());
    for arg in args {
        let a_ty = infer_hr_type(cg, arg);
        let raw_v = compile_expr(cg, arg, func)?;
        let dv = deref_gcc_refs(cg, raw_v, a_ty.clone());
        let unwrapped_ty = a_ty.map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t));
        compiled_args.push(dv);
        arg_hr_tys.push(unwrapped_ty);
        if !matches!(method, "insert") {
            cg.check_and_emit_call_arg_ghosting(arg);
        }
    }

    if matches!(method, "insert") && arg_hr_tys.len() >= 2 {
        if let Some(HrType::HashMap(ref k, ref v)) = deref_hr_ty {
            if **k == HrType::Void && **v == HrType::Void {
                if let (Some(kt), Some(vt)) = (arg_hr_tys[0].clone(), arg_hr_tys[1].clone()) {
                    let upgraded = HrType::HashMap(Box::new(kt), Box::new(vt));
                    if let Expr::Ident { name, .. } = receiver {
                        let resolved = cg.resolve_var_name(name);
                        cg.local_hr_types.insert(resolved, upgraded.clone());
                    }
                    deref_hr_ty = Some(upgraded);
                }
            }
        }
    }

    if recv_val.kind == GccValKind::Str || matches!(deref_hr_ty, Some(HrType::Str)) {
        return compile_string_method(cg, recv_val, method, &compiled_args);
    }

    compile_handle_method(
        cg,
        recv_val,
        &deref_hr_ty,
        method,
        &compiled_args,
        &arg_hr_tys,
    )
}

/// Emits tagged `Option[T]` `{ tag, payload }` for array pop/withdraw in GCC:
/// `{0, 0}` on empty, `{1, word}` on int/float/bool/handle arrays, `{2, str_ptr}` on string arrays.
pub(crate) fn emit_gcc_array_pop_option(
    cg: &mut GccCodegen,
    arr_i64: *mut crate::gcc::GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let tag_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("pop_tag"));
    let pay_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("pop_pay"));
    cg.emit_assign(tag_local, cg.const_i64(0));
    cg.emit_assign(pay_local, cg.const_i64(0));

    let len_rval = cg.emit_call("hr_array_len", &[arr_i64])?;
    let has_elem = cg.new_comparison(GccJitComparison::Gt, len_rval, cg.const_i64(0));
    let nonempty_bb = cg.new_block(func, &cg.unique_name("pop_nonempty"));
    let int_bb = cg.new_block(func, &cg.unique_name("pop_int"));
    let str_bb = cg.new_block(func, &cg.unique_name("pop_str"));
    let merge_bb = cg.new_block(func, &cg.unique_name("pop_merge"));

    cg.emit_cond_br(has_elem, nonempty_bb, merge_bb);

    cg.position_at(nonempty_bb);
    let is_int = cg.emit_call("hr_array_is_int", &[arr_i64])?;
    let is_int_b = cg.new_comparison(GccJitComparison::Ne, is_int, cg.const_i64(0));
    cg.emit_cond_br(is_int_b, int_bb, str_bb);

    cg.position_at(int_bb);
    let p_i64 = cg.emit_call("hr_array_pop_int", &[arr_i64])?;
    cg.emit_assign(tag_local, cg.const_i64(1));
    cg.emit_assign(pay_local, p_i64);
    cg.emit_jump(merge_bb);

    cg.position_at(str_bb);
    let s_ptr = cg.emit_call("hr_array_pop_str", &[arr_i64])?;
    let s_i64 = cg.coerce_to_i64(GccVal {
        rval: s_ptr,
        ty: cg.const_char_ptr_ty,
        kind: GccValKind::Str,
    });
    cg.emit_assign(tag_local, cg.const_i64(2));
    cg.emit_assign(pay_local, s_i64);
    cg.emit_jump(merge_bb);

    cg.position_at(merge_bb);
    Ok(cg.make_result_pair(
        cg.lvalue_as_rvalue(tag_local),
        cg.lvalue_as_rvalue(pay_local),
        func,
    ))
}

/// Compiles a struct literal expression.
pub(crate) fn compile_struct_lit(
    cg: &mut GccCodegen,
    raw_name: &str,
    fields: &[(String, Expr)],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let resolved =
        crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, HrType::Named(raw_name.to_string()));
    let name = match &resolved {
        HrType::Named(s) => s.as_str(),
        _ => raw_name,
    };
    let qualified = cg
        .lookup_struct_name(name)
        .ok_or_else(|| expr_err(format!("Struct '{raw_name}' not declared")))?;
    let struct_ty = *cg.struct_types.get(&qualified).unwrap();
    let tmp = cg.new_local(func, struct_ty, &cg.unique_name("struct_lit"));

    for (fname, fexpr) in fields {
        let expected_ty = cg
            .struct_field_types
            .get(&qualified)
            .and_then(|m| m.get(fname))
            .cloned();
        let raw_fval =
            crate::gcc::expr::compile_expr_with_expected(cg, fexpr, expected_ty.as_ref(), func)?;
        let fval = crate::gcc::stmt::prepare_gcc_aggregate_field_value(cg, fexpr, raw_fval, func)?;
        let (field_ptr, field_ty, field_kind) = cg
            .lookup_struct_field(&qualified, fname)
            .ok_or_else(|| expr_err(format!("Field '{fname}' not found on struct '{name}'")))?;
        let coerced = cg.coerce_to_type(fval, field_ty, &field_kind);
        let field_lval =
            unsafe { (cg.lib.gcc_jit_lvalue_access_field)(tmp, std::ptr::null_mut(), field_ptr) };
        cg.emit_assign(field_lval, coerced);
    }

    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(tmp),
        ty: struct_ty,
        kind: GccValKind::Struct(qualified),
    })
}

/// Compiles field access on a static struct or dynamic handle.
pub(crate) fn compile_field_access(
    cg: &mut GccCodegen,
    object: &Expr,
    field: &str,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let place_expr = Expr::FieldAccess {
        object: Box::new(object.clone()),
        field: field.to_string(),
        span: object.span(),
    };
    match resolve_lvalue(cg, &place_expr, func) {
        Ok((lval, ty, kind)) => Ok(GccVal {
            rval: cg.lvalue_as_rvalue(lval),
            ty,
            kind,
        }),
        Err(_not_lval) => {
            let obj = compile_expr(cg, object, func)?;
            if let GccValKind::Struct(ref sname) = obj.kind {
                if let Some((field_ptr, field_ty, field_kind)) =
                    cg.lookup_struct_field(sname, field)
                {
                    let rval = unsafe {
                        (cg.lib.gcc_jit_rvalue_access_field)(
                            obj.rval,
                            std::ptr::null_mut(),
                            field_ptr,
                        )
                    };
                    return Ok(GccVal {
                        rval,
                        ty: field_ty,
                        kind: field_kind,
                    });
                }
                return Err(expr_err(format!(
                    "Field '{field}' not found on struct '{sname}'"
                )));
            }

            let obj_raw_ty = infer_hr_type(cg, object);
            let obj = if matches!(obj.kind, GccValKind::Ptr(None)) {
                deref_gcc_refs(cg, obj, obj_raw_ty.clone())
            } else {
                obj
            };
            if obj.kind == GccValKind::Int {
                let handle_i64 = cg.coerce_to_i64(obj);
                return match field.parse::<i64>() {
                    Ok(tuple_idx) => {
                        let elem =
                            cg.emit_call("hr_tuple_get", &[handle_i64, cg.const_i64(tuple_idx)])?;
                        let obj_ty =
                            obj_raw_ty.map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t));
                        let idx_lit = Expr::IntLit {
                            value: tuple_idx,
                            span: object.span(),
                        };
                        Ok(crate::gcc::stmt::coerce_gcc_tuple_elem(
                            cg, elem, &obj_ty, &idx_lit,
                        ))
                    }
                    Err(_non_numeric) => {
                        let field_str = cg.const_str(field);
                        let r = cg.emit_call("hr_struct_get_field", &[handle_i64, field_str])?;
                        Ok(GccVal {
                            rval: r,
                            ty: cg.i64_ty,
                            kind: GccValKind::Int,
                        })
                    }
                };
            }

            Err(expr_err(format!(
                "Cannot access field '{field}' on expression of kind {:?}",
                obj.kind
            )))
        }
    }
}

/// Resolves an expression (`Ident`, `SelfRef`, `FieldAccess`, `Deref`) to a mutable `GccJitLValue`.
pub(crate) fn resolve_lvalue(
    cg: &mut GccCodegen,
    expr: &Expr,
    func: *mut GccJitFunction,
) -> Result<(*mut GccJitLValue, *mut GccJitType, GccValKind), Vec<HrError>> {
    match expr {
        Expr::Ident { name, .. } => {
            let resolved = cg.resolve_var_name(name);
            if let Some(&local) = cg.locals.get(&resolved) {
                let (ty, kind) = match cg.local_types.get(&resolved).cloned() {
                    Some(pair) => pair,
                    None => (cg.i64_ty, GccValKind::Int),
                };
                return Ok((local, ty, kind));
            }
            if let Some(&glob) = cg.globals.get(&resolved) {
                let (ty, kind) = match cg.global_types.get(&resolved).cloned() {
                    Some(pair) => pair,
                    None => (cg.i64_ty, GccValKind::Int),
                };
                return Ok((glob, ty, kind));
            }
            Err(expr_err(format!("Place '{name}' not found")))
        }
        Expr::SelfRef { .. } => {
            for candidate in [crate::middle::PARAM_SELF, crate::middle::PARAM_ME] {
                let resolved = cg.resolve_var_name(candidate);
                if let Some(&local) = cg.locals.get(&resolved) {
                    let (ty, kind) = match cg.local_types.get(&resolved).cloned() {
                        Some(pair) => pair,
                        None => (cg.ptr_ty, GccValKind::Ptr(None)),
                    };
                    return Ok((local, ty, kind));
                }
            }
            Err(expr_err("'me'/'self' not in scope".to_string()))
        }
        Expr::Deref { value, .. } => {
            let ptr_val = compile_expr(cg, value, func)?;
            let (inner_ty, inner_kind) = match &ptr_val.kind {
                GccValKind::Ptr(Some(sname)) => {
                    let sty = match cg.struct_types.get(sname).copied() {
                        Some(ty) => ty,
                        None => cg.i64_ty,
                    };
                    (sty, GccValKind::Struct(sname.clone()))
                }
                _ => {
                    let pointee_hr = infer_hr_type(cg, value).and_then(|raw_ty| {
                        let resolved = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, raw_ty);
                        match resolved {
                            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                                Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner))
                            }
                            _ => None,
                        }
                    });
                    match pointee_hr {
                        Some(ref ty) => cg.hr_type_to_gcc(ty),
                        None => (cg.i64_ty, GccValKind::Int),
                    }
                }
            };
            let expected_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(inner_ty) };
            let typed_ptr = if ptr_val.ty == expected_ptr_ty {
                ptr_val.rval
            } else {
                cg.coerce_to_type(ptr_val, expected_ptr_ty, &GccValKind::Ptr(None))
            };
            let deref_lval =
                unsafe { (cg.lib.gcc_jit_rvalue_dereference)(typed_ptr, std::ptr::null_mut()) };
            Ok((deref_lval, inner_ty, inner_kind))
        }
        Expr::FieldAccess { object, field, .. } => {
            let (base_lval, _base_ty, base_kind) = resolve_lvalue(cg, object, func)?;
            match base_kind {
                GccValKind::Struct(ref sname) => {
                    let (field_ptr, field_ty, field_kind) = cg
                        .lookup_struct_field(sname, field)
                        .ok_or_else(|| expr_err(format!("Field '{field}' not found on {sname}")))?;
                    let flval = unsafe {
                        (cg.lib.gcc_jit_lvalue_access_field)(
                            base_lval,
                            std::ptr::null_mut(),
                            field_ptr,
                        )
                    };
                    Ok((flval, field_ty, field_kind))
                }
                GccValKind::Ptr(Some(ref sname)) => {
                    let (field_ptr, field_ty, field_kind) = cg
                        .lookup_struct_field(sname, field)
                        .ok_or_else(|| expr_err(format!("Field '{field}' not found on {sname}")))?;
                    let ptr_rval = cg.lvalue_as_rvalue(base_lval);
                    let flval = unsafe {
                        (cg.lib.gcc_jit_rvalue_dereference_field)(
                            ptr_rval,
                            std::ptr::null_mut(),
                            field_ptr,
                        )
                    };
                    Ok((flval, field_ty, field_kind))
                }
                other => Err(expr_err(format!(
                    "Cannot access field '{field}' on kind {other:?}"
                ))),
            }
        }
        other => Err(expr_err(format!("Not an lvalue place: {other:?}"))),
    }
}

/// Compiles index access (`obj@idx`) on HashMaps, String Arrays, Int Arrays, and Tuples.
pub(crate) fn compile_index(
    cg: &mut GccCodegen,
    object: &Expr,
    index: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if let Some(name) = crate::middle::peel_deref_ident(object) {
        if let Some(&cached) = cg.cached_int_slices.get(name) {
            let effective_index = match index {
                Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                other => other,
            };
            let idx_val = compile_expr(cg, effective_index, func)?;
            let idx_i64 = cg.coerce_to_i64(idx_val);
            let res =
                crate::gcc::fast_array::emit_gcc_cached_int_array_get(cg, cached, idx_i64, func)?;
            let elem_ty = cg
                .local_hr_types
                .get(name)
                .map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t.clone()))
                .and_then(|t| match t {
                    HrType::Array(inner) => {
                        Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner))
                    }
                    _ => None,
                });
            if let Some(re) = elem_ty.filter(|t| *t != HrType::Void) {
                return Ok(crate::gcc::expr_stdlib::unpack_gcc_word_i64(cg, res, &re));
            }
            return Ok(GccVal {
                rval: res,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            });
        }
    }
    let raw_obj_ty = infer_hr_type(cg, object);
    let raw_obj_val = compile_expr(cg, object, func)?;
    let obj_val = deref_gcc_refs(cg, raw_obj_val, raw_obj_ty.clone());
    let obj_hr_ty = raw_obj_ty.map(|t| crate::gcc::expr_stdlib::unwrap_gcc_hr_type(cg, t));
    let effective_index = match index {
        Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
        other => other,
    };
    let idx_ty = infer_hr_type(cg, effective_index);
    let raw_idx = compile_expr(cg, effective_index, func)?;
    let idx_val = deref_gcc_refs(cg, raw_idx, idx_ty);
    if (obj_val.kind == GccValKind::Str || matches!(obj_hr_ty, Some(HrType::Str)))
        && idx_val.kind != GccValKind::Str
    {
        let s_ptr = cg.coerce_to_str_ptr(obj_val)?;
        let idx_i64 = cg.coerce_to_i64(idx_val);
        let res = cg.emit_call("hr_str_char_code_at", &[s_ptr, idx_i64])?;
        return Ok(GccVal {
            rval: res,
            ty: cg.i64_ty,
            kind: GccValKind::Int,
        });
    }
    let handle_i64 = cg.coerce_to_i64(obj_val);

    // Typed HashMap lookup (`hm@k`) across both string and integer/word keys and values.
    if let Some(HrType::HashMap(ref k_ty, ref v_ty)) = obj_hr_ty {
        return crate::gcc::expr_stdlib::emit_gcc_hashmap_index_get(
            cg,
            handle_i64,
            idx_val,
            Some(k_ty.as_ref()),
            Some(v_ty.as_ref()),
        );
    }

    // Untyped handle with string key index -> `hr_hashmap_get` (e.g. `HttpRequest`)
    if idx_val.kind == GccValKind::Str {
        let res = cg.emit_call("hr_hashmap_get", &[handle_i64, idx_val.rval])?;
        return Ok(GccVal {
            rval: res,
            ty: cg.const_char_ptr_ty,
            kind: GccValKind::Str,
        });
    }

    let idx_i64 = cg.coerce_to_i64(idx_val);

    // Statically known String Array -> `hr_array_get_str`
    if matches!(
        obj_hr_ty,
        Some(HrType::Array(ref elem))
            if crate::gcc::expr_stdlib::resolve_gcc_alias(cg, (**elem).clone()) == HrType::Str
    ) {
        let res = cg.emit_call("hr_array_get_str", &[handle_i64, idx_i64])?;
        return Ok(GccVal {
            rval: res,
            ty: cg.const_char_ptr_ty,
            kind: GccValKind::Str,
        });
    }

    // Statically known Tuple -> `hr_tuple_get` with typed element coercion
    if matches!(obj_hr_ty, Some(HrType::Tuple(_))) {
        let res = cg.emit_call("hr_tuple_get", &[handle_i64, idx_i64])?;
        return Ok(crate::gcc::stmt::coerce_gcc_tuple_elem(
            cg,
            res,
            &obj_hr_ty,
            effective_index,
        ));
    }

    // Statically known non-Str Array -> fast TLS slice load unpacked to element type
    if let Some(HrType::Array(ref elem)) = obj_hr_ty {
        let resolved_elem = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, (**elem).clone());
        let res = if resolved_elem != HrType::Void {
            crate::gcc::fast_array::emit_gcc_fast_int_array_get(cg, handle_i64, idx_i64, func)?
        } else {
            cg.emit_call("hr_array_get_int", &[handle_i64, idx_i64])?
        };
        if resolved_elem != HrType::Void {
            return Ok(crate::gcc::expr_stdlib::unpack_gcc_word_i64(
                cg,
                res,
                &resolved_elem,
            ));
        }
        return Ok(GccVal {
            rval: res,
            ty: cg.i64_ty,
            kind: GccValKind::Int,
        });
    }

    // Dynamic handle: check `hr_is_tuple`, then `hr_array_is_int`
    let res_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("idx_res"));
    cg.emit_assign(res_local, cg.const_i64(0));

    let is_tup = cg.emit_call("hr_is_tuple", &[handle_i64])?;
    let is_tup_b = cg.new_comparison(GccJitComparison::Ne, is_tup, cg.const_i64(0));
    let tup_bb = cg.new_block(func, &cg.unique_name("idx_tup"));
    let arr_bb = cg.new_block(func, &cg.unique_name("idx_arr"));
    let int_bb = cg.new_block(func, &cg.unique_name("idx_int"));
    let str_bb = cg.new_block(func, &cg.unique_name("idx_str"));
    let merge_bb = cg.new_block(func, &cg.unique_name("idx_merge"));

    cg.emit_cond_br(is_tup_b, tup_bb, arr_bb);

    cg.position_at(tup_bb);
    let t_val = cg.emit_call("hr_tuple_get", &[handle_i64, idx_i64])?;
    cg.emit_assign(res_local, t_val);
    cg.emit_jump(merge_bb);

    cg.position_at(arr_bb);
    let is_int = cg.emit_call("hr_array_is_int", &[handle_i64])?;
    let is_int_b = cg.new_comparison(GccJitComparison::Ne, is_int, cg.const_i64(0));
    cg.emit_cond_br(is_int_b, int_bb, str_bb);

    cg.position_at(int_bb);
    let i_val = cg.emit_call("hr_array_get_int", &[handle_i64, idx_i64])?;
    cg.emit_assign(res_local, i_val);
    cg.emit_jump(merge_bb);

    cg.position_at(str_bb);
    let s_val = cg.emit_call("hr_array_get_str", &[handle_i64, idx_i64])?;
    let s_as_i64 = cg.coerce_to_i64(GccVal {
        rval: s_val,
        ty: cg.const_char_ptr_ty,
        kind: GccValKind::Str,
    });
    cg.emit_assign(res_local, s_as_i64);
    cg.emit_jump(merge_bb);

    cg.position_at(merge_bb);
    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(res_local),
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Compiles a HashMap literal (`{| key: val, ... |}`).
pub(crate) fn compile_hashmap_lit(
    cg: &mut GccCodegen,
    entries: &[(Expr, Expr)],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let handle = cg.emit_call("hr_hashmap_new", &[])?;
    for (k, v) in entries {
        let k_ty = infer_hr_type(cg, k);
        let v_ty = infer_hr_type(cg, v);
        let raw_k = compile_expr(cg, k, func)?;
        let raw_v = compile_expr(cg, v, func)?;
        let kv = deref_gcc_refs(cg, raw_k, k_ty.clone());
        let vv = deref_gcc_refs(cg, raw_v, v_ty.clone());
        let retain = matches!(v, Expr::Ident { .. });
        crate::gcc::expr_stdlib::emit_gcc_hashmap_insert(
            cg,
            handle,
            kv,
            k_ty.as_ref(),
            vv,
            v_ty.as_ref(),
            retain,
        )?;
    }
    Ok(GccVal {
        rval: handle,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Compiles a Tuple literal (`(a, b, c)`).
pub(crate) fn compile_tuple_lit(
    cg: &mut GccCodegen,
    elements: &[Expr],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let handle = cg.emit_call("hr_tuple_new", &[])?;
    for elem in elements {
        let raw_v = compile_expr(cg, elem, func)?;
        let v = crate::gcc::stmt::prepare_gcc_aggregate_field_value(cg, elem, raw_v, func)?;
        let vi = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, v);
        cg.emit_void_call("hr_tuple_push", &[handle, vi])?;
    }
    Ok(GccVal {
        rval: handle,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Compiles an array literal (`[e1, e2, ...]`), honoring `expected_ty` when empty (`[]`).
pub(crate) fn compile_array_lit(
    cg: &mut GccCodegen,
    elements: &[Expr],
    expected_ty: Option<&HrType>,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let mut compiled = Vec::with_capacity(elements.len());
    for elem in elements {
        compiled.push(compile_expr(cg, elem, func)?);
    }
    let is_str = if let Some(first) = compiled.first() {
        first.kind == GccValKind::Str
    } else {
        expected_ty.is_some_and(|et| {
            matches!(
                crate::gcc::expr_stdlib::resolve_gcc_alias(cg, et.clone()),
                HrType::Array(ref inner)
                    if crate::gcc::expr_stdlib::resolve_gcc_alias(cg, (**inner).clone())
                        == HrType::Str
            )
        })
    };
    if !is_str && cg.functions.contains_key("hr_array_from_ints") {
        let inferred_elem = elements
            .first()
            .and_then(|e| infer_hr_type(cg, e))
            .or_else(|| {
                expected_ty.and_then(|et| {
                    match crate::gcc::expr_stdlib::resolve_gcc_alias(cg, et.clone()) {
                        HrType::Array(inner) => {
                            Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner))
                        }
                        _ => None,
                    }
                })
            });
        let boxed_sz =
            crate::gcc::fast_array::compute_gcc_boxed_elem_size(cg, inferred_elem.as_ref(), func);
        let mut words = Vec::with_capacity(elements.len());
        for (elem, v) in elements.iter().zip(compiled) {
            let vi = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, v);
            cg.check_and_emit_move_ghosting(elem);
            words.push(vi);
        }
        return crate::gcc::fast_array::emit_gcc_bulk_int_array(cg, &words, boxed_sz, func);
    }
    let handle = if is_str {
        cg.emit_call("hr_array_new_str", &[])?
    } else {
        cg.emit_call("hr_array_new_int", &[])?
    };
    for (elem, v) in elements.iter().zip(compiled) {
        if is_str || v.kind == GccValKind::Str {
            let s = cg.coerce_to_str_ptr(v)?;
            cg.emit_void_call("hr_array_push_str", &[handle, s])?;
        } else {
            let vi = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, v);
            cg.check_and_emit_move_ghosting(elem);
            cg.emit_void_call("hr_array_push_int", &[handle, vi])?;
        }
    }
    Ok(GccVal {
        rval: handle,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Compiles `#expr` (`Expr::Length`), dereferencing `&T`/`&jk T` references first.
pub(crate) fn compile_length(
    cg: &mut GccCodegen,
    value: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    if let Some(name) = crate::middle::peel_deref_ident(value) {
        if let Some(&cached) = cg.cached_int_slices.get(name) {
            let r = crate::gcc::fast_array::emit_gcc_cached_int_array_len(cg, cached, func)?;
            return Ok(GccVal {
                rval: r,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            });
        }
    }
    let val_ty = infer_hr_type(cg, value);
    let is_fast_int = crate::gcc::fast_array::is_gcc_static_int_array(cg, val_ty.as_ref());
    let raw_val = compile_expr(cg, value, func)?;
    let val = deref_gcc_refs(cg, raw_val, val_ty);
    let len_rval = if val.kind == GccValKind::Str {
        cg.emit_call("hr_str_len", &[val.rval])?
    } else if is_fast_int {
        let h = cg.coerce_to_i64(val);
        crate::gcc::fast_array::emit_gcc_fast_int_array_len(cg, h, func)?
    } else {
        let h = cg.coerce_to_i64(val);
        cg.emit_call("hr_array_len", &[h])?
    };
    Ok(GccVal {
        rval: len_rval,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}
