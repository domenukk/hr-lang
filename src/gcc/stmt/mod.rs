//! Statement and function body code generation for the GCC (`libgccjit`) frontend.

mod assign;
mod loops;
mod match_loops;

use assign::compile_assignment;
pub(crate) use assign::{
    clone_gcc_result_pair_enum, compile_gcc_range_array, format_gcc_struct_to_str_ptr,
    prepare_gcc_aggregate_field_value,
};
use loops::{compile_break, compile_continue, compile_for, compile_loop, compile_while};
use match_loops::emit_unreachable_return;
pub(crate) use match_loops::{alloc_gcc_baggage_flag, compile_match, compile_try_propagate};

use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Stmt},
    error::{ErrorKind, HrError},
    gcc::{
        expr::{compile_expr, infer_hr_type},
        ffi::{GccJitFunction, GccJitFunctionKind},
        runtime::infer_ownership,
        GccCodegen, GccVal, GccValKind,
    },
    middle::OwnershipState,
};

pub(crate) fn stmt_err(msg: String) -> Vec<HrError> {
    vec![HrError::new(ErrorKind::Io, msg, None)]
}
pub(crate) fn register_function_with_name(
    cg: &mut GccCodegen,
    f: &FunctionDecl,
    name: &str,
) -> Result<(), Vec<HrError>> {
    let mut param_ptrs = Vec::with_capacity(f.params.len());
    let mut param_meta = Vec::with_capacity(f.params.len());

    for p in &f.params {
        let (pty, pkind) = cg.hr_type_to_gcc(&p.ty);
        let param = cg.new_param(pty, &p.name);
        param_ptrs.push(param);
        param_meta.push((pty, pkind));
    }

    let ret_hr = HrType::or_void(f.return_type.clone());
    let (ret_ty, _) = match &f.return_type {
        Some(ty) if *ty != HrType::Void => cg.hr_type_to_gcc(ty),
        _ => (cg.i64_ty, GccValKind::Int),
    };

    let fn_kind = if cg.whole_program {
        GccJitFunctionKind::Internal
    } else {
        GccJitFunctionKind::Exported
    };
    let sym_name = if cg.standalone_exe && name == "main" {
        "__hr_user_main"
    } else {
        name
    };
    let func = unsafe {
        let c_name = cg.c_str(sym_name);
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            fn_kind,
            ret_ty,
            c_name.as_ptr(),
            param_ptrs.len() as i32,
            param_ptrs.as_mut_ptr(),
            0,
        )
    };

    cg.functions.insert(name.to_string(), func);
    cg.function_return_types.insert(name.to_string(), ret_hr);
    cg.function_param_types.insert(name.to_string(), param_meta);
    Ok(())
}

/// Compiles a registered function's body.
pub(crate) fn compile_function_body_with_name(
    cg: &mut GccCodegen,
    f: &FunctionDecl,
    mangled_name: &str,
) -> Result<(), Vec<HrError>> {
    compile_function_body_with_param_ownership(cg, f, mangled_name, None)
}

/// Compiles a registered function's body with optional per-parameter ownership overrides
/// (used by `side_quest` workers that own duplicated strings, cloned handles, and moved values).
pub(crate) fn compile_function_body_with_param_ownership(
    cg: &mut GccCodegen,
    f: &FunctionDecl,
    mangled_name: &str,
    owned_params: Option<&[bool]>,
) -> Result<(), Vec<HrError>> {
    compile_function_body_with_captures(cg, f, mangled_name, owned_params, &[])
}

pub(crate) fn compile_function_body_with_captures(
    cg: &mut GccCodegen,
    f: &FunctionDecl,
    mangled_name: &str,
    owned_params: Option<&[bool]>,
    captures: &[crate::gcc::expr_closures::GccClosureCapture],
) -> Result<(), Vec<HrError>> {
    let func = *cg
        .functions
        .get(mangled_name)
        .ok_or_else(|| stmt_err(format!("Function '{mangled_name}' not registered")))?;

    let prev_locals = std::mem::take(&mut cg.locals);
    let prev_local_types = std::mem::take(&mut cg.local_types);
    let prev_local_hr_types = std::mem::take(&mut cg.local_hr_types);
    let prev_baggage = std::mem::take(&mut cg.baggage_flags);
    let prev_cond_ghosted = std::mem::replace(
        &mut cg.cond_ghosted_vars,
        crate::middle::analyze_function_ghosting_with_enums(f, &cg.enums),
    );
    let prev_closure_caps = std::mem::replace(
        &mut cg.closure_captured_vars,
        crate::middle::ghosting::collect_stmts_closure_captured_names(&f.body, &cg.enums),
    );
    let prev_scope_stack = std::mem::replace(&mut cg.scope_stack, vec![Vec::new()]);
    let prev_shadow_stack = std::mem::replace(&mut cg.shadow_stack, vec![Vec::new()]);
    let prev_ownership = std::mem::take(&mut cg.static_ownership);
    let prev_loop_stack = std::mem::take(&mut cg.loop_stack);
    let prev_fn = cg.current_fn;
    let prev_bb = cg.current_block;
    let prev_term = cg.block_terminated;
    let prev_ret_ty = cg.current_fn_ret_ty.clone();
    let prev_fn_slob = cg.current_fn_slob.clone();
    let prev_cached_slices = std::mem::take(&mut cg.cached_int_slices);
    let prev_loop_mut = std::mem::take(&mut cg.loop_mut_caches);

    let ret_hr = HrType::or_void(f.return_type.clone());
    let (ret_gcc_ty, ret_kind) = match &f.return_type {
        Some(ty) if *ty != HrType::Void => cg.hr_type_to_gcc(ty),
        _ => (cg.i64_ty, GccValKind::Int),
    };
    cg.current_fn = Some(func);
    cg.current_fn_ret_ty = Some((ret_gcc_ty, ret_kind.clone(), ret_hr));

    let entry_bb = cg.new_block(func, "entry");
    cg.position_at(entry_bb);

    for cap in captures {
        let cap_local = cg.new_local(func, cap.ty, &cap.name);
        cg.emit_assign(cap_local, cg.lvalue_as_rvalue(cap.global_lval));
        cg.record_scoped_binding(
            cap.name.clone(),
            cap_local,
            (cap.ty, cap.kind.clone()),
            Some(cap.hr_ty.clone()),
            OwnershipState::Borrowed,
            false,
        );
    }

    for (i, param) in f.params.iter().enumerate() {
        let (pty, pkind) = cg.hr_type_to_gcc(&param.ty);
        let p_handle = unsafe { (cg.lib.gcc_jit_function_get_param)(func, i as i32) };
        let p_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_handle) };
        let resolved_pty = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, param.ty.clone());
        let owns_param = match owned_params {
            Some(flags) => flags.get(i).is_some_and(|&owned| owned),
            None => {
                f.name != crate::lexer::token::METHOD_ON_CRASHOUT
                    && param.name != crate::middle::PARAM_SELF
                    && matches!(&resolved_pty, HrType::Named(sname) if cg.crashout_types.contains(sname))
            }
        };
        bind_scoped_local(
            cg,
            func,
            &param.name,
            (pty, pkind),
            param.ty.clone(),
            p_rval,
            if owns_param {
                OwnershipState::Owned
            } else {
                OwnershipState::Ghosted
            },
        );
    }

    crate::gcc::slob::emit_slob_enter(cg, f, mangled_name, func)?;
    if captures.is_empty() {
        crate::gcc::fast_array::populate_gcc_fn_cached_slices(cg, f, func)?;
    }

    let is_void = matches!(f.return_type, Some(HrType::Void) | None);
    let has_value_tail = !is_void && matches!(f.body.last(), Some(Stmt::ExprStmt { .. }));
    let prefix_len = if has_value_tail {
        f.body.len().saturating_sub(1)
    } else {
        f.body.len()
    };
    let mut last_val = None;
    for stmt in &f.body[..prefix_len] {
        if cg.block_terminated {
            break;
        }
        last_val = Some(compile_stmt(cg, stmt, func)?);
    }

    if !cg.block_terminated {
        let tail_is_expr = matches!(f.body.last(), Some(Stmt::ExprStmt { .. }));
        if has_value_tail {
            if let Some(Stmt::ExprStmt { expr, .. }) = f.body.last() {
                last_val = Some(prepare_gcc_returned_value(cg, expr, None, func)?);
            }
        }
        for scope in cg.scope_stack.clone().iter().rev() {
            emit_cleanups(cg, scope, func)?;
        }
        crate::gcc::slob::emit_slob_exit(cg, func)?;
        let ret_rval = if is_void || (!tail_is_expr && matches!(ret_kind, GccValKind::Struct(_))) {
            cg.default_rvalue_for_type(ret_gcc_ty, &ret_kind)
        } else if let Some(val) = last_val {
            cg.coerce_to_type(val, ret_gcc_ty, &ret_kind)
        } else {
            cg.default_rvalue_for_type(ret_gcc_ty, &ret_kind)
        };
        cg.emit_return(ret_rval);
    }

    cg.locals = prev_locals;
    cg.local_types = prev_local_types;
    cg.local_hr_types = prev_local_hr_types;
    cg.baggage_flags = prev_baggage;
    cg.cond_ghosted_vars = prev_cond_ghosted;
    cg.closure_captured_vars = prev_closure_caps;
    cg.scope_stack = prev_scope_stack;
    cg.shadow_stack = prev_shadow_stack;
    cg.static_ownership = prev_ownership;
    cg.loop_stack = prev_loop_stack;
    cg.current_fn = prev_fn;
    cg.current_block = prev_bb;
    cg.block_terminated = prev_term;
    cg.current_fn_ret_ty = prev_ret_ty;
    cg.current_fn_slob = prev_fn_slob;
    cg.cached_int_slices = prev_cached_slices;
    cg.loop_mut_caches = prev_loop_mut;
    Ok(())
}

/// Compiles a single statement.
pub(crate) fn compile_stmt(
    cg: &mut GccCodegen,
    stmt: &Stmt,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    crate::gcc::slob::emit_slob_step(cg)?;
    match stmt {
        Stmt::VarDecl {
            name, ty, value, ..
        } => compile_var_decl(cg, name, ty, value, func),
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            span,
        } => {
            let mut last = cg.zero_val();
            for s in crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span) {
                last = compile_stmt(cg, &s, func)?;
            }
            Ok(last)
        }
        Stmt::ConstDecl {
            name, ty, value, ..
        } => compile_var_decl(cg, name, &Some(ty.clone()), value, func),
        Stmt::Assignment { target, value, .. } => compile_assignment(cg, target, value, func),
        Stmt::ExprStmt { expr, .. } => {
            let hr_ty = infer_hr_type(cg, expr);
            let val = compile_expr(cg, expr, func)?;
            emit_gcc_discarded_expr_cleanup(cg, expr, &val, hr_ty.as_ref(), func)?;
            Ok(val)
        }
        Stmt::Print { expr, .. } => compile_print(cg, expr, false, func),
        Stmt::PrintErr { expr, .. } => compile_print(cg, expr, true, func),
        Stmt::Return { value, .. } => compile_return(cg, value, func),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => compile_if(cg, condition, then_body, else_if_clauses, else_body, func),
        Stmt::While {
            condition, body, ..
        } => compile_while(cg, condition, body, func),
        Stmt::Loop { body, .. } => compile_loop(cg, body, func),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => compile_for(cg, variable, iterable, body, func),
        Stmt::Block { stmts, .. } => compile_block(cg, stmts, func),
        Stmt::Match {
            scrutinee, arms, ..
        } => compile_match(cg, scrutinee, arms, false, func),
        Stmt::Break { .. } => compile_break(cg, func),
        Stmt::Continue { .. } => compile_continue(cg, func),
        Stmt::Ghosted { name, .. } => {
            let flag_name = format!("{}{name}", crate::middle::STAN_ACTIVE_PREFIX);
            if let Some(&global_lval) = cg.globals.get(&flag_name) {
                cg.emit_assign(global_lval, cg.const_i64(1));
            }
            Ok(cg.zero_val())
        }
        Stmt::ReadIn { target, .. } => compile_read_in(cg, target, func),
    }
}

struct GccLocalInit {
    var_ty: *mut crate::gcc::ffi::GccJitType,
    var_kind: GccValKind,
    hr_ty: HrType,
    init_rval: *mut crate::gcc::ffi::GccJitRValue,
    ownership: OwnershipState,
    init_flag: *mut crate::gcc::ffi::GccJitRValue,
}

fn bind_scoped_local_init(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
    name: &str,
    spec: GccLocalInit,
) -> *mut crate::gcc::ffi::GccJitLValue {
    let local = cg.new_local(func, spec.var_ty, name);
    cg.emit_assign(local, spec.init_rval);
    cg.record_scoped_binding(
        name.to_string(),
        local,
        (spec.var_ty, spec.var_kind),
        Some(spec.hr_ty),
        spec.ownership,
        true,
    );
    if cg.cond_ghosted_vars.contains(name) {
        let fl = match_loops::alloc_gcc_baggage_flag(cg, func, name, spec.init_flag);
        cg.baggage_flags.insert(name.to_string(), fl);
    }
    local
}

fn bind_scoped_local(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
    name: &str,
    (var_ty, var_kind): (*mut crate::gcc::ffi::GccJitType, GccValKind),
    hr_ty: HrType,
    init_rval: *mut crate::gcc::ffi::GccJitRValue,
    ownership: OwnershipState,
) -> *mut crate::gcc::ffi::GccJitLValue {
    let init_flag = cg.const_bool(ownership == OwnershipState::Owned);
    bind_scoped_local_init(
        cg,
        func,
        name,
        GccLocalInit {
            var_ty,
            var_kind,
            hr_ty,
            init_rval,
            ownership,
            init_flag,
        },
    )
}

fn compile_read_in(
    cg: &mut GccCodegen,
    target: &str,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let line_ptr = cg.emit_call("hr_io_read_line", &[])?;
    let resolved = cg.resolve_var_name(target);
    if let Some(&existing) = cg.locals.get(&resolved) {
        if let Some(prev_hr) = cg.local_hr_types.get(&resolved).cloned() {
            if !crate::middle::has_plot_armor(&prev_hr) {
                emit_single_cleanup(cg, &resolved, &prev_hr, func)?;
            }
        }
        cg.emit_assign(existing, line_ptr);
        cg.static_ownership
            .insert(resolved.clone(), OwnershipState::Owned);
        if let Some(&flag) = cg.baggage_flags.get(&resolved) {
            cg.emit_assign(flag, cg.const_bool(true));
        }
    } else {
        bind_scoped_local(
            cg,
            func,
            &resolved,
            (cg.const_char_ptr_ty, GccValKind::Str),
            HrType::Str,
            line_ptr,
            OwnershipState::Owned,
        );
    }
    Ok(GccVal {
        rval: line_ptr,
        ty: cg.const_char_ptr_ty,
        kind: GccValKind::Str,
    })
}

fn compile_var_decl(
    cg: &mut GccCodegen,
    name: &str,
    ty_ann: &Option<HrType>,
    value: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let mut val = crate::gcc::expr::compile_expr_with_expected(cg, value, ty_ann.as_ref(), func)?;
    let hr_ty = if let Some(inferred) = infer_hr_type(cg, value) {
        match ty_ann {
            Some(t) if *t != HrType::Int => t.clone(),
            _ => inferred,
        }
    } else {
        ty_ann.clone().unwrap_or_else(|| match &val.kind {
            GccValKind::Str => HrType::Str,
            GccValKind::Bool => HrType::Bool,
            GccValKind::Float => HrType::Float,
            GccValKind::Struct(s) => HrType::Named(s.clone()),
            GccValKind::ResultPair => HrType::Result(Box::new(HrType::Int), Box::new(HrType::Int)),
            _ => HrType::Int,
        })
    };

    let (var_ty, var_kind) = match &hr_ty {
        HrType::Void => (val.ty, val.kind.clone()),
        other => cg.hr_type_to_gcc(other),
    };
    let wants_baggage = cg.cond_ghosted_vars.contains(name);
    let src_dyn_flag = cg.load_gcc_source_baggage_flag(value, func);
    let mut consumed_str = false;
    if !wants_baggage
        && src_dyn_flag.is_some()
        && crate::gcc::expr_stdlib::resolve_gcc_alias(cg, hr_ty.clone()) == HrType::Str
    {
        if let Expr::Ident { name: src_name, .. } = value {
            val = cg.consume_gcc_str_as_owned(src_name, val, func)?;
            consumed_str = true;
        }
    }

    let coerced_rval = cg.coerce_to_type(val, var_ty, &var_kind);
    let ownership = if consumed_str {
        OwnershipState::Owned
    } else {
        cg.infer_var_ownership(&hr_ty, value)
    };
    let init_flag =
        src_dyn_flag.unwrap_or_else(|| cg.const_bool(ownership == OwnershipState::Owned));
    if !consumed_str {
        cg.check_and_emit_move_ghosting(value);
    }
    let is_top_main = cg.functions.get("__hr_main").copied() == Some(func);
    if is_top_main && cg.scope_stack.len() == 1 {
        let gname = if cg.current_namespace.is_empty() {
            name.to_string()
        } else {
            format!("hr_{}_{}", cg.current_namespace.join("_"), name)
        };
        if let Some(&glob) = cg.globals.get(&gname) {
            let (g_ty, g_kind) = match cg.global_types.get(&gname).cloned() {
                Some(pair) => pair,
                None => (var_ty, var_kind.clone()),
            };
            let g_rval = cg.coerce_to_type(
                GccVal {
                    rval: coerced_rval,
                    ty: var_ty,
                    kind: var_kind,
                },
                g_ty,
                &g_kind,
            );
            cg.emit_assign(glob, g_rval);
            cg.local_hr_types.insert(gname, hr_ty);
            return Ok(GccVal {
                rval: cg.lvalue_as_rvalue(glob),
                ty: g_ty,
                kind: g_kind,
            });
        }
    }
    let local = bind_scoped_local_init(
        cg,
        func,
        name,
        GccLocalInit {
            var_ty,
            var_kind: var_kind.clone(),
            hr_ty,
            init_rval: coerced_rval,
            ownership,
            init_flag,
        },
    );

    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(local),
        ty: var_ty,
        kind: var_kind,
    })
}

pub(crate) fn coerce_gcc_tuple_elem(
    cg: &mut GccCodegen,
    raw_elem: *mut crate::gcc::ffi::GccJitRValue,
    tuple_ty: &Option<HrType>,
    index_expr: &Expr,
) -> GccVal {
    let raw_val = GccVal {
        rval: raw_elem,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    };
    if let (Some(HrType::Tuple(elems)), Some(k)) =
        (tuple_ty, crate::middle::eval_const_int(index_expr))
    {
        if k >= 0 {
            if let Some(elem_hr_ty) = elems.get(k as usize) {
                return crate::gcc::expr_stdlib::unpack_gcc_word_i64(cg, raw_elem, elem_hr_ty);
            }
        }
    }
    raw_val
}

fn compile_print(
    cg: &mut GccCodegen,
    expr: &Expr,
    is_err: bool,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let hr_ty = infer_hr_type(cg, expr).map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t));
    let val = compile_expr(cg, expr, func)?;
    let prefix = if is_err { "hr_eprint" } else { "hr_print" };
    if matches!(hr_ty, Some(HrType::Void)) {
        cg.emit_void_call(
            &format!("{prefix}_str"),
            &[cg.const_str(crate::lexer::token::LIT_TYPE_VOID)],
        )?;
        return Ok(cg.zero_val());
    }
    if matches!(hr_ty, Some(HrType::RefMut(..) | HrType::Ref(..)))
        || matches!(val.kind, GccValKind::Struct(_))
    {
        let formatted = crate::gcc::expr_calls::format_gcc_val_to_str_ptr(cg, val, hr_ty.as_ref())?;
        cg.emit_void_call(&format!("{prefix}_str"), &[formatted])?;
        return Ok(cg.zero_val());
    }
    if !is_err {
        if let Some(HrType::Tuple(ref tys)) = hr_ty {
            cg.emit_void_call("hr_put_str", &[cg.const_str("(")])?;
            let h = cg.coerce_to_i64(val);
            for (i, ty) in tys.iter().enumerate() {
                if i > 0 {
                    cg.emit_void_call("hr_put_str", &[cg.const_str(", ")])?;
                }
                let elem_rval = cg.emit_call("hr_tuple_get", &[h, cg.const_i64(i as i64)])?;
                let elem_val = GccVal {
                    rval: elem_rval,
                    ty: cg.i64_ty,
                    kind: GccValKind::Int,
                };
                let elem_hr = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, ty.clone());
                match &elem_hr {
                    HrType::Void => cg.emit_void_call(
                        "hr_put_str",
                        &[cg.const_str(crate::lexer::token::LIT_TYPE_VOID)],
                    )?,
                    HrType::Str => {
                        let s_ptr =
                            cg.coerce_to_type(elem_val, cg.const_char_ptr_ty, &GccValKind::Str);
                        cg.emit_void_call("hr_put_str", &[s_ptr])?;
                    }
                    HrType::Bool => {
                        let b_i64 = cg.coerce_to_i64(elem_val);
                        cg.emit_void_call("hr_put_bool", &[b_i64])?;
                    }
                    HrType::Ref(..) | HrType::RefMut(..) => {
                        let ptr_rval =
                            cg.coerce_to_type(elem_val, cg.ptr_ty, &GccValKind::Ptr(None));
                        let ptr_val = GccVal {
                            rval: ptr_rval,
                            ty: cg.ptr_ty,
                            kind: GccValKind::Ptr(None),
                        };
                        let s_ptr = crate::gcc::expr_calls::format_gcc_val_to_str_ptr(
                            cg,
                            ptr_val,
                            Some(&elem_hr),
                        )?;
                        cg.emit_void_call("hr_put_str", &[s_ptr])?;
                    }
                    _ => cg.emit_void_call("hr_put_int", &[elem_rval])?,
                }
            }
            cg.emit_void_call("hr_print_str", &[cg.const_str(")")])?;
            return Ok(cg.zero_val());
        }
        if matches!(hr_ty, Some(HrType::Array(_))) {
            let h = cg.coerce_to_i64(val);
            cg.emit_void_call("hr_print_array", &[h])?;
            return Ok(cg.zero_val());
        }
    }
    match val.kind {
        GccValKind::Str => cg.emit_void_call(&format!("{prefix}_str"), &[val.rval])?,
        GccValKind::Bool => {
            let b_i64 = cg.coerce_to_i64(val);
            cg.emit_void_call(&format!("{prefix}_bool"), &[b_i64])?;
        }
        GccValKind::Float => cg.emit_void_call(&format!("{prefix}_float"), &[val.rval])?,
        GccValKind::ResultPair if !is_err => {
            let tag = cg.extract_result_tag(&val);
            let payload = cg.extract_result_payload(&val);
            let fn_name = match hr_ty {
                Some(HrType::Option(_)) => "hr_print_option",
                Some(HrType::Generic(ref n, _)) if n == "Option" => "hr_print_option",
                _ => "hr_print_result",
            };
            cg.emit_void_call(fn_name, &[tag, payload])?;
        }
        _ => {
            let i_val = cg.coerce_to_i64(val);
            if !is_err {
                cg.emit_void_call("hr_print_i64_smart", &[i_val])?;
            } else {
                cg.emit_void_call(&format!("{prefix}_int"), &[i_val])?;
            }
        }
    }
    Ok(cg.zero_val())
}

fn prepare_gcc_returned_value(
    cg: &mut GccCodegen,
    expr: &Expr,
    precomputed: Option<GccVal>,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let expected_ret_hr = cg
        .current_fn_ret_ty
        .as_ref()
        .map_or(HrType::Void, |(_, _, h)| {
            crate::gcc::expr_stdlib::resolve_gcc_alias(cg, h.clone())
        });
    let mut v = match precomputed {
        Some(existing) => existing,
        None => {
            crate::gcc::expr::compile_expr_with_expected(cg, expr, Some(&expected_ret_hr), func)?
        }
    };

    if let Expr::Ident { name, .. } = expr {
        let resolved = cg.resolve_var_name(name);
        let var_ty = cg
            .local_hr_types
            .get(&resolved)
            .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t.clone()));
        let effective_ty = match var_ty.as_ref() {
            Some(ty) => ty,
            None => &expected_ret_hr,
        };
        if matches!(effective_ty, HrType::Str) && matches!(expected_ret_hr, HrType::Str) {
            return cg.consume_gcc_str_as_owned(name, v, func);
        }
        if matches!(effective_ty, HrType::Array(_) | HrType::HashMap(_, _)) {
            return cg.consume_gcc_handle_as_owned(name, v, func);
        }
        cg.check_and_emit_move_ghosting(expr);
        return Ok(v);
    }

    let ret_hr_ty =
        infer_hr_type(cg, expr).map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t));
    let was_owned =
        cg.functions.contains_key("hr_str_free") && infer_ownership(expr) == OwnershipState::Owned;

    if !was_owned {
        let effective_ty = match ret_hr_ty.as_ref() {
            Some(ty) => ty,
            None => &expected_ret_hr,
        };
        if matches!(effective_ty, HrType::Str)
            && matches!(expected_ret_hr, HrType::Str)
            && cg.functions.contains_key("hr_str_dup")
        {
            let s_ptr = cg.coerce_to_type(v, cg.const_char_ptr_ty, &GccValKind::Str);
            let dup = cg.emit_call("hr_str_dup", &[s_ptr])?;
            v = GccVal {
                rval: dup,
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            };
        } else if matches!(effective_ty, HrType::Array(_) | HrType::HashMap(_, _))
            && cg.functions.contains_key("hr_clone")
        {
            let h = cg.coerce_to_i64(v);
            let cloned = cg.emit_call("hr_clone", &[h])?;
            v = GccVal {
                rval: cloned,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            };
        }
    }
    Ok(v)
}

fn compile_return(
    cg: &mut GccCodegen,
    value: &Option<Expr>,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let compiled = match value {
        Some(expr) => Some(prepare_gcc_returned_value(cg, expr, None, func)?),
        None => None,
    };
    for scope in cg.scope_stack.clone().iter().rev() {
        emit_cleanups(cg, scope, func)?;
    }
    crate::gcc::slob::emit_slob_exit(cg, func)?;

    let (ret_ty, ret_kind, _) = match cg.current_fn_ret_ty.clone() {
        Some(ty) => ty,
        None => (cg.i64_ty, GccValKind::Int, HrType::Int),
    };
    let ret_rval = match compiled {
        Some(v) => cg.coerce_to_type(v, ret_ty, &ret_kind),
        None => cg.default_rvalue_for_type(ret_ty, &ret_kind),
    };
    cg.emit_return(ret_rval);
    Ok(cg.zero_val())
}

pub(super) fn compile_block(
    cg: &mut GccCodegen,
    stmts: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    cg.push_scope();
    let mut last_val = cg.zero_val();
    for s in stmts {
        if cg.block_terminated {
            break;
        }
        last_val = compile_stmt(cg, s, func)?;
    }
    if let Some(locals) = cg.scope_stack.pop() {
        if !cg.block_terminated {
            emit_cleanups(cg, &locals, func)?;
        }
        cg.pop_and_unwind_shadows();
    }
    Ok(last_val)
}

fn compile_if(
    cg: &mut GccCodegen,
    condition: &Expr,
    then_body: &[Stmt],
    else_if_clauses: &[(Expr, Vec<Stmt>)],
    else_body: &Option<Vec<Stmt>>,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let cond_val = compile_expr(cg, condition, func)?;
    let cond_bool = cg.coerce_to_bool(cond_val);

    let then_bb = cg.new_block(func, &cg.unique_name("if_then"));
    let merge_bb = cg.new_block(func, &cg.unique_name("if_merge"));
    let first_else_bb = if !else_if_clauses.is_empty() || else_body.is_some() {
        cg.new_block(func, &cg.unique_name("if_else"))
    } else {
        merge_bb
    };

    cg.emit_cond_br(cond_bool, then_bb, first_else_bb);

    let pre_if_ownership = cg.static_ownership.clone();
    cg.position_at(then_bb);
    compile_block(cg, then_body, func)?;
    let mut any_fallthrough = !cg.block_terminated;
    if !cg.block_terminated {
        cg.emit_jump(merge_bb);
    }

    let mut cur_else_bb = first_else_bb;
    for (idx, (eif_cond, eif_body)) in else_if_clauses.iter().enumerate() {
        cg.restore_zero_iter_ownership(&pre_if_ownership);
        cg.position_at(cur_else_bb);
        let econd = compile_expr(cg, eif_cond, func)?;
        let ebool = cg.coerce_to_bool(econd);
        let ethen_bb = cg.new_block(func, &cg.unique_name("elseif_then"));
        let next_else_bb = if idx + 1 < else_if_clauses.len() || else_body.is_some() {
            cg.new_block(func, &cg.unique_name("elseif_else"))
        } else {
            merge_bb
        };
        cg.emit_cond_br(ebool, ethen_bb, next_else_bb);

        cg.position_at(ethen_bb);
        compile_block(cg, eif_body, func)?;
        if !cg.block_terminated {
            any_fallthrough = true;
            cg.emit_jump(merge_bb);
        }
        cur_else_bb = next_else_bb;
    }

    if let Some(eb) = else_body {
        cg.restore_zero_iter_ownership(&pre_if_ownership);
        cg.position_at(cur_else_bb);
        compile_block(cg, eb, func)?;
        if !cg.block_terminated {
            any_fallthrough = true;
            cg.emit_jump(merge_bb);
        }
    } else {
        any_fallthrough = true;
    }

    cg.restore_zero_iter_ownership(&pre_if_ownership);
    cg.position_at(merge_bb);
    if !any_fallthrough {
        emit_unreachable_return(cg);
    }
    Ok(cg.zero_val())
}

mod cleanup;
use cleanup::emit_gcc_discarded_expr_cleanup;
pub(crate) use cleanup::{
    compile_gcc_value_block, emit_cleanups, emit_single_cleanup, infer_gcc_stmts_tail_type,
};
