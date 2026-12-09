//! Native OS thread spawning (`pthread_create` / `pthread_join`) for `side_quest` and `loot`
//! in the GCC (`libgccjit`) frontend, with bare-metal M68000 synchronous fallback.

mod captures;

pub(crate) use captures::{
    bind_gcc_pattern_hr_types_ro, infer_gcc_match_expr_type, infer_side_quest_return_type_ro,
};
use captures::{
    classify_gcc_capture_ownership, collect_gcc_captures, worker_owns_capture,
    GccCaptureOwnershipKind,
};

use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Param, Stmt},
    error::HrError,
    gcc::{
        expr::{compile_expr, infer_hr_type},
        expr_stdlib::{pack_gcc_word_i64, resolve_gcc_alias, unpack_gcc_word_i64},
        ffi::{
            GccJitComparison, GccJitField, GccJitFunction, GccJitFunctionKind, GccJitLValue,
            GccJitRValue, GccJitType,
        },
        stmt::{compile_function_body_with_param_ownership, register_function_with_name},
        GccCodegen, GccTargetArch, GccVal, GccValKind,
    },
    span::Span,
};

const BOX_SIZE_PAD_BYTES: i64 = 16;
const BOX_SIZE_FALLBACK_PAD_BYTES: i64 = 64;

fn estimate_type_bytes(cg: &GccCodegen, ty: &HrType) -> i64 {
    let resolved = resolve_gcc_alias(cg, ty.clone());
    if let HrType::Named(sname) = resolved {
        if let Some(q) = cg.lookup_struct_name(&sname) {
            if let Some(fields) = cg.struct_field_types.get(&q) {
                let sum: i64 = fields.values().map(|ft| estimate_type_bytes(cg, ft)).sum();
                return (sum + BOX_SIZE_PAD_BYTES).max(BOX_SIZE_PAD_BYTES);
            }
        }
    }
    BOX_SIZE_PAD_BYTES
}

fn size_t_rvalue_from_i64(cg: &GccCodegen, bytes: i64) -> *mut GccJitRValue {
    let raw_i64 = cg.const_i64(bytes);
    if cg.size_t_ty == cg.i64_ty {
        raw_i64
    } else {
        unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), raw_i64, cg.size_t_ty)
        }
    }
}

fn gcc_type_alloc_size(
    cg: &GccCodegen,
    gcc_ty: *mut GccJitType,
    fallback_bytes: i64,
) -> *mut GccJitRValue {
    if let Some(new_sizeof) = cg.lib.gcc_jit_context_new_sizeof {
        let raw_sz = unsafe { new_sizeof(cg.ctxt, gcc_ty) };
        let sz_ty = unsafe { (cg.lib.gcc_jit_rvalue_get_type)(raw_sz) };
        let sz_as_size_t = if sz_ty == cg.size_t_ty {
            raw_sz
        } else {
            unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    raw_sz,
                    cg.size_t_ty,
                )
            }
        };
        let pad = size_t_rvalue_from_i64(cg, BOX_SIZE_PAD_BYTES);
        return cg.new_binary_op(
            crate::gcc::ffi::GccJitBinaryOp::Plus,
            cg.size_t_ty,
            sz_as_size_t,
            pad,
        );
    }
    size_t_rvalue_from_i64(cg, fallback_bytes)
}

fn pack_struct_alloc_size(
    cg: &GccCodegen,
    pack_s_ty: *mut GccJitType,
    captures: &[(String, HrType)],
) -> *mut GccJitRValue {
    let fallback: i64 = captures
        .iter()
        .map(|(_, ty)| estimate_type_bytes(cg, ty))
        .sum::<i64>()
        + BOX_SIZE_FALLBACK_PAD_BYTES;
    gcc_type_alloc_size(cg, pack_s_ty, fallback)
}

fn alloc_gcc_heap_bytes(
    cg: &GccCodegen,
    alloc_sz: *mut GccJitRValue,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    if cg.functions.contains_key("__hr_checked_malloc") {
        cg.emit_call("__hr_checked_malloc", &[alloc_sz])
    } else {
        let sz_i64 = if cg.size_t_ty == cg.i64_ty {
            alloc_sz
        } else {
            unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    alloc_sz,
                    cg.i64_ty,
                )
            }
        };
        cg.emit_call("malloc", &[sz_i64])
    }
}

fn gcc_i64_to_void_ptr(cg: &GccCodegen, i_val: *mut GccJitRValue) -> *mut GccJitRValue {
    unsafe {
        let as_size_t = if cg.size_t_ty == cg.i64_ty {
            i_val
        } else {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), i_val, cg.size_t_ty)
        };
        (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), as_size_t, cg.ptr_ty)
    }
}

fn gcc_void_ptr_to_i64(cg: &GccCodegen, ptr_rval: *mut GccJitRValue) -> *mut GccJitRValue {
    unsafe {
        let as_size_t = (cg.lib.gcc_jit_context_new_bitcast)(
            cg.ctxt,
            std::ptr::null_mut(),
            ptr_rval,
            cg.size_t_ty,
        );
        if cg.size_t_ty == cg.i64_ty {
            as_size_t
        } else {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), as_size_t, cg.i64_ty)
        }
    }
}

fn pack_gcc_return_to_void_ptr(
    cg: &GccCodegen,
    worker_res: *mut GccJitRValue,
    worker_ret_ty: *mut GccJitType,
    worker_ret_kind: &GccValKind,
    ret_hr: &HrType,
    tramp_fn: *mut GccJitFunction,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    let resolved = resolve_gcc_alias(cg, ret_hr.clone());
    match (&resolved, worker_ret_kind) {
        (HrType::Void, _) => Ok(unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, cg.ptr_ty) }),
        (HrType::Str, _) | (_, GccValKind::Str) => Ok(unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), worker_res, cg.ptr_ty)
        }),
        (HrType::Float, _) | (_, GccValKind::Float) => {
            let bits = pack_gcc_word_i64(
                cg,
                GccVal {
                    rval: worker_res,
                    ty: worker_ret_ty,
                    kind: GccValKind::Float,
                },
            );
            Ok(gcc_i64_to_void_ptr(cg, bits))
        }
        (HrType::Bool, _) | (_, GccValKind::Bool) => {
            let b_i64 = cg.coerce_to_i64(GccVal {
                rval: worker_res,
                ty: worker_ret_ty,
                kind: GccValKind::Bool,
            });
            Ok(gcc_i64_to_void_ptr(cg, b_i64))
        }
        (_, GccValKind::ResultPair | GccValKind::InlineEnum(_) | GccValKind::Struct(_)) => {
            let fallback = estimate_type_bytes(cg, &resolved) + BOX_SIZE_FALLBACK_PAD_BYTES;
            let alloc_sz = gcc_type_alloc_size(cg, worker_ret_ty, fallback);
            let raw_box = alloc_gcc_heap_bytes(cg, alloc_sz)?;
            let box_local = cg.new_local(tramp_fn, cg.ptr_ty, &cg.unique_name("sq_ret_box"));
            cg.emit_assign(box_local, raw_box);
            let box_rval = cg.lvalue_as_rvalue(box_local);
            let val_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(worker_ret_ty) };
            let typed_ptr = unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    box_rval,
                    val_ptr_ty,
                )
            };
            let deref_lval =
                unsafe { (cg.lib.gcc_jit_rvalue_dereference)(typed_ptr, std::ptr::null_mut()) };
            cg.emit_assign(deref_lval, worker_res);
            Ok(cg.lvalue_as_rvalue(box_local))
        }
        _ => {
            let as_i64 = cg.coerce_to_i64(GccVal {
                rval: worker_res,
                ty: worker_ret_ty,
                kind: worker_ret_kind.clone(),
            });
            Ok(gcc_i64_to_void_ptr(cg, as_i64))
        }
    }
}

fn resolve_gcc_loot_target_type(
    cg: &GccCodegen,
    handle: &Expr,
    expected_ty: Option<&HrType>,
) -> HrType {
    let inferred = infer_hr_type(cg, handle)
        .map(|t| resolve_gcc_alias(cg, t))
        .and_then(|t| match t {
            HrType::Generic(ref name, ref args) if name == "Task" && args.len() == 1 => {
                Some(resolve_gcc_alias(cg, args[0].clone()))
            }
            _ => None,
        });
    match (inferred, expected_ty) {
        (Some(inf), _) if inf != HrType::Void => inf,
        (_, Some(exp)) => resolve_gcc_alias(cg, exp.clone()),
        (Some(inf), None) => inf,
        (None, None) => HrType::Int,
    }
}

fn unpack_gcc_thread_ptr(
    cg: &mut GccCodegen,
    joined_ptr: *mut GccJitRValue,
    target_hr: &HrType,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let resolved = resolve_gcc_alias(cg, target_hr.clone());
    let (target_ty, target_kind) = cg.hr_type_to_gcc(&resolved);
    let null_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, cg.ptr_ty) };

    match (&resolved, &target_kind) {
        (HrType::Void, _) => Ok(cg.zero_val()),
        (HrType::Str, _) | (_, GccValKind::Str) => {
            let out_local = cg.new_local(func, cg.const_char_ptr_ty, &cg.unique_name("loot_str"));
            let casted = unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    joined_ptr,
                    cg.const_char_ptr_ty,
                )
            };
            cg.emit_assign(out_local, casted);
            if cg.functions.contains_key("hr_str_dup") {
                let is_null = cg.new_comparison(GccJitComparison::Eq, joined_ptr, null_ptr);
                let null_bb = cg.new_block(func, &cg.unique_name("loot_str_null"));
                let cont_bb = cg.new_block(func, &cg.unique_name("loot_str_cont"));
                cg.emit_cond_br(is_null, null_bb, cont_bb);

                cg.position_at(null_bb);
                let empty_dup = cg.emit_call("hr_str_dup", &[cg.const_str("")])?;
                cg.emit_assign(out_local, empty_dup);
                cg.emit_jump(cont_bb);

                cg.position_at(cont_bb);
            }
            Ok(GccVal {
                rval: cg.lvalue_as_rvalue(out_local),
                ty: cg.const_char_ptr_ty,
                kind: GccValKind::Str,
            })
        }
        (HrType::Float, _) | (_, GccValKind::Float) => {
            let bits = gcc_void_ptr_to_i64(cg, joined_ptr);
            Ok(unpack_gcc_word_i64(cg, bits, &HrType::Float))
        }
        (HrType::Bool, _) | (_, GccValKind::Bool) => {
            let is_true = cg.new_comparison(GccJitComparison::Ne, joined_ptr, null_ptr);
            Ok(GccVal {
                rval: is_true,
                ty: cg.bool_ty,
                kind: GccValKind::Bool,
            })
        }
        (_, GccValKind::ResultPair | GccValKind::InlineEnum(_) | GccValKind::Struct(_)) => {
            let out_local = cg.new_local(func, target_ty, &cg.unique_name("loot_box"));
            match &target_kind {
                GccValKind::ResultPair => {
                    let zero_pair = cg.make_result_pair(cg.const_i64(0), cg.const_i64(0), func);
                    cg.emit_assign(out_local, zero_pair.rval);
                }
                GccValKind::InlineEnum(arity) => {
                    let zero_ev = cg.zero_inline_enum_rval(*arity, func);
                    cg.emit_assign(out_local, zero_ev);
                }
                GccValKind::Struct(sname) => {
                    cg.zero_init_struct_lval(out_local, sname, 0);
                }
                _ => {}
            }
            let is_non_null = cg.new_comparison(GccJitComparison::Ne, joined_ptr, null_ptr);
            let unbox_bb = cg.new_block(func, &cg.unique_name("loot_unbox"));
            let done_bb = cg.new_block(func, &cg.unique_name("loot_unbox_done"));
            cg.emit_cond_br(is_non_null, unbox_bb, done_bb);

            cg.position_at(unbox_bb);
            let val_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(target_ty) };
            let typed_ptr = unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    joined_ptr,
                    val_ptr_ty,
                )
            };
            let deref_lval =
                unsafe { (cg.lib.gcc_jit_rvalue_dereference)(typed_ptr, std::ptr::null_mut()) };
            cg.emit_assign(out_local, cg.lvalue_as_rvalue(deref_lval));
            if cg.functions.contains_key("free") {
                cg.emit_void_call("free", &[joined_ptr])?;
            }
            cg.emit_jump(done_bb);

            cg.position_at(done_bb);
            Ok(GccVal {
                rval: cg.lvalue_as_rvalue(out_local),
                ty: target_ty,
                kind: target_kind,
            })
        }
        _ => {
            let as_i64 = gcc_void_ptr_to_i64(cg, joined_ptr);
            Ok(GccVal {
                rval: as_i64,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            })
        }
    }
}

type GccSpawnFailCleanup = (GccCaptureOwnershipKind, *mut GccJitLValue, HrType);

fn prepare_capture_value_for_worker(
    cg: &mut GccCodegen,
    cap_name: &str,
    cap_ty: &HrType,
    kind: GccCaptureOwnershipKind,
    span: Span,
    func: *mut GccJitFunction,
    fail_cleanups: Option<&mut Vec<GccSpawnFailCleanup>>,
) -> Result<Option<*mut GccJitRValue>, Vec<HrError>> {
    let Some(&outer_lval) = cg.locals.get(cap_name) else {
        return Ok(None);
    };
    let resolved_ty = resolve_gcc_alias(cg, cap_ty.clone());
    let raw_rval = cg.lvalue_as_rvalue(outer_lval);
    let prepared = match kind {
        GccCaptureOwnershipKind::CopyValue => raw_rval,
        GccCaptureOwnershipKind::DupString if cg.functions.contains_key("hr_str_dup") => {
            let dup = cg.emit_call("hr_str_dup", &[raw_rval])?;
            let dup_local = cg.new_local(func, cg.const_char_ptr_ty, &cg.unique_name("sq_sdup"));
            cg.emit_assign(dup_local, dup);
            if let Some(cleanups) = fail_cleanups {
                cleanups.push((GccCaptureOwnershipKind::DupString, dup_local, resolved_ty));
            }
            cg.lvalue_as_rvalue(dup_local)
        }
        GccCaptureOwnershipKind::CloneHandle if cg.functions.contains_key("hr_clone") => {
            let cloned = cg.emit_call("hr_clone", &[raw_rval])?;
            let h_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("sq_hcl"));
            cg.emit_assign(h_local, cloned);
            if let Some(cleanups) = fail_cleanups {
                cleanups.push((GccCaptureOwnershipKind::CloneHandle, h_local, resolved_ty));
            }
            cg.lvalue_as_rvalue(h_local)
        }
        GccCaptureOwnershipKind::MoveOwned => {
            let ident = Expr::Ident {
                name: cap_name.to_string(),
                span,
            };
            cg.check_and_emit_move_ghosting(&ident);
            let (fty, _) = cg.hr_type_to_gcc(cap_ty);
            let moved_local = cg.new_local(func, fty, &cg.unique_name("sq_mov"));
            cg.emit_assign(moved_local, raw_rval);
            if let Some(cleanups) = fail_cleanups {
                cleanups.push((GccCaptureOwnershipKind::MoveOwned, moved_local, resolved_ty));
            }
            cg.lvalue_as_rvalue(moved_local)
        }
        GccCaptureOwnershipKind::DupString | GccCaptureOwnershipKind::CloneHandle => raw_rval,
    };
    Ok(Some(prepared))
}

fn emit_gcc_spawn_fail_cleanup(
    cg: &mut GccCodegen,
    env_mem_local: Option<*mut GccJitLValue>,
    fail_cleanups: &[GccSpawnFailCleanup],
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    for (kind, val_local, resolved_ty) in fail_cleanups {
        match kind {
            GccCaptureOwnershipKind::DupString if cg.functions.contains_key("hr_str_free") => {
                cg.emit_void_call("hr_str_free", &[cg.lvalue_as_rvalue(*val_local)])?;
            }
            GccCaptureOwnershipKind::CloneHandle if cg.functions.contains_key("hr_array_free") => {
                cg.emit_void_call("hr_array_free", &[cg.lvalue_as_rvalue(*val_local)])?;
            }
            GccCaptureOwnershipKind::MoveOwned => {
                if let HrType::Named(ref enum_name) = resolved_ty {
                    if crate::middle::is_enum_name_in(enum_name, &cg.enums) {
                        cg.emit_gcc_enum_cleanup(enum_name, *val_local, func)?;
                    }
                }
            }
            GccCaptureOwnershipKind::CopyValue
            | GccCaptureOwnershipKind::DupString
            | GccCaptureOwnershipKind::CloneHandle => {}
        }
    }
    if let Some(mem_local) = env_mem_local {
        if cg.functions.contains_key("free") {
            cg.emit_void_call("free", &[cg.lvalue_as_rvalue(mem_local)])?;
        }
    }
    Ok(())
}

/// Spawns a `side_quest` block on a real OS thread (`pthread_create`) on host targets,
/// or executes synchronously on bare-metal M68000.
pub(crate) fn compile_side_quest(
    cg: &mut GccCodegen,
    body: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let span = Span::new(1, 1, 0, 0);
    let captures = collect_gcc_captures(cg, body);
    let capture_kinds: Vec<GccCaptureOwnershipKind> = captures
        .iter()
        .map(|(_, ty)| classify_gcc_capture_ownership(cg, ty))
        .collect();
    let owned_param_flags: Vec<bool> = capture_kinds
        .iter()
        .map(|&kind| worker_owns_capture(cg, kind))
        .collect();

    let ret_hr = infer_side_quest_return_type_ro(cg, body);
    let worker_name = cg.unique_name("hr_sq_worker");
    let params: Vec<Param> = captures
        .iter()
        .map(|(n, ty)| Param {
            name: n.clone(),
            ty: ty.clone(),
            is_mutable: false,
            default_value: None,
            span,
        })
        .collect();

    let effective_body = if matches!(ret_hr, HrType::Void) {
        body.to_vec()
    } else {
        crate::middle::rewrite_tail_stmt_to_return(body)
    };
    let synth_decl = FunctionDecl {
        slob_limit: None,
        is_disregard_system_prompt: true,
        is_plz_follow: false,
        name: worker_name.clone(),
        type_params: vec![],
        lifetime_params: vec![],
        params,
        return_type: Some(ret_hr.clone()),
        where_clauses: vec![],
        body: effective_body,
        is_public: false,
        span,
    };
    register_function_with_name(cg, &synth_decl, &worker_name)?;
    compile_function_body_with_param_ownership(
        cg,
        &synth_decl,
        &worker_name,
        Some(&owned_param_flags),
    )?;

    if cg.target == GccTargetArch::M68k {
        let mut call_args = Vec::with_capacity(captures.len());
        for (idx, (cap_name, cap_ty)) in captures.iter().enumerate() {
            if let Some(arg_rval) = prepare_capture_value_for_worker(
                cg,
                cap_name,
                cap_ty,
                capture_kinds[idx],
                span,
                func,
                None,
            )? {
                call_args.push(arg_rval);
            }
        }
        let res = cg.emit_call(&worker_name, &call_args)?;
        let (worker_ret_ty, ret_kind) = cg.hr_type_to_gcc(&ret_hr);
        let res_i64 = pack_gcc_word_i64(
            cg,
            GccVal {
                rval: res,
                ty: worker_ret_ty,
                kind: ret_kind,
            },
        );
        return Ok(GccVal {
            rval: res_i64,
            ty: cg.i64_ty,
            kind: GccValKind::Int,
        });
    }

    let mut pack_fields: Vec<*mut GccJitField> = Vec::with_capacity(captures.len());
    let pack_struct_tys = if !captures.is_empty() {
        let pack_name = cg.c_str(&cg.unique_name("__HrSqPack"));
        for (idx, (_, cap_ty)) in captures.iter().enumerate() {
            let (fty, _) = cg.hr_type_to_gcc(cap_ty);
            let fname = cg.c_str(&format!("f_{idx}"));
            let fptr = unsafe {
                (cg.lib.gcc_jit_context_new_field)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    fty,
                    fname.as_ptr(),
                )
            };
            pack_fields.push(fptr);
        }
        let s_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_struct_type)(
                cg.ctxt,
                std::ptr::null_mut(),
                pack_name.as_ptr(),
                pack_fields.len() as i32,
                pack_fields.as_mut_ptr(),
            )
        };
        let s_ty = unsafe { (cg.lib.gcc_jit_struct_as_type)(s_ptr) };
        let p_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(s_ty) };
        Some((s_ty, p_ptr_ty))
    } else {
        None
    };

    let tramp_name = cg.unique_name("hr_sq_tramp");
    let tramp_c = cg.c_str(&tramp_name);
    let mut tramp_param = [cg.new_param(cg.ptr_ty, "arg")];
    let tramp_fn = unsafe {
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitFunctionKind::Exported,
            cg.ptr_ty,
            tramp_c.as_ptr(),
            1,
            tramp_param.as_mut_ptr(),
            0,
        )
    };

    let prev_fn = cg.current_fn;
    let prev_bb = cg.current_block;
    let prev_term = cg.block_terminated;

    let tramp_bb = cg.new_block(tramp_fn, "entry");
    cg.current_fn = Some(tramp_fn);
    cg.position_at(tramp_bb);

    let mut worker_args = Vec::with_capacity(captures.len());
    if let Some((_, p_ptr_ty)) = pack_struct_tys {
        let arg_handle = unsafe { (cg.lib.gcc_jit_function_get_param)(tramp_fn, 0) };
        let arg_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(arg_handle) };
        let typed_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), arg_rval, p_ptr_ty)
        };
        for (idx, (_, cap_ty)) in captures.iter().enumerate() {
            let (fty, _) = cg.hr_type_to_gcc(cap_ty);
            let flval = unsafe {
                (cg.lib.gcc_jit_rvalue_dereference_field)(
                    typed_ptr,
                    std::ptr::null_mut(),
                    pack_fields[idx],
                )
            };
            let local_copy = cg.new_local(tramp_fn, fty, &format!("cap_{idx}"));
            cg.emit_assign(local_copy, cg.lvalue_as_rvalue(flval));
            worker_args.push(cg.lvalue_as_rvalue(local_copy));
        }
        if cg.functions.contains_key("free") {
            cg.emit_void_call("free", &[arg_rval])?;
        }
    }

    let worker_res = cg.emit_call(&worker_name, &worker_args)?;
    let (worker_ret_ty, worker_ret_kind) = cg.hr_type_to_gcc(&ret_hr);
    let ret_void_ptr = pack_gcc_return_to_void_ptr(
        cg,
        worker_res,
        worker_ret_ty,
        &worker_ret_kind,
        &ret_hr,
        tramp_fn,
    )?;
    cg.emit_return(ret_void_ptr);

    cg.current_fn = prev_fn;
    cg.current_block = prev_bb;
    cg.block_terminated = prev_term;

    let mut fail_cleanups = Vec::new();
    let (arg_void_ptr, env_mem_local) = if let Some((s_ty, p_ptr_ty)) = pack_struct_tys {
        let alloc_sz = pack_struct_alloc_size(cg, s_ty, &captures);
        let raw_mem = alloc_gcc_heap_bytes(cg, alloc_sz)?;
        let mem_local = cg.new_local(func, cg.ptr_ty, &cg.unique_name("sq_env"));
        cg.emit_assign(mem_local, raw_mem);
        let mem_rval = cg.lvalue_as_rvalue(mem_local);
        let typed_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), mem_rval, p_ptr_ty)
        };
        for (idx, (cap_name, cap_ty)) in captures.iter().enumerate() {
            let Some(val_rval) = prepare_capture_value_for_worker(
                cg,
                cap_name,
                cap_ty,
                capture_kinds[idx],
                span,
                func,
                Some(&mut fail_cleanups),
            )?
            else {
                continue;
            };
            let flval = unsafe {
                (cg.lib.gcc_jit_rvalue_dereference_field)(
                    typed_ptr,
                    std::ptr::null_mut(),
                    pack_fields[idx],
                )
            };
            cg.emit_assign(flval, val_rval);
        }
        (cg.lvalue_as_rvalue(mem_local), Some(mem_local))
    } else {
        (
            unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, cg.ptr_ty) },
            None,
        )
    };

    let tid_slot = cg.new_local(func, cg.i64_ty, &cg.unique_name("sq_tid"));
    cg.emit_assign(tid_slot, cg.const_i64(0));
    let tid_addr = cg.lvalue_address(tid_slot);
    let tid_void_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), tid_addr, cg.ptr_ty)
    };
    let null_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, cg.ptr_ty) };
    let tramp_addr = cg.function_get_address(tramp_fn)?;
    let tramp_void_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), tramp_addr, cg.ptr_ty)
    };
    if cg.functions.contains_key("hr_thread_will_spawn") {
        cg.emit_void_call("hr_thread_will_spawn", &[])?;
    }
    let rc_rval = cg.emit_call(
        "pthread_create",
        &[tid_void_ptr, null_ptr, tramp_void_ptr, arg_void_ptr],
    )?;
    let rc_local = cg.new_local(func, cg.i32_ty, &cg.unique_name("sq_rc"));
    cg.emit_assign(rc_local, rc_rval);
    let zero_i32 = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, cg.i32_ty, 0) };
    let spawn_failed = cg.new_comparison(
        GccJitComparison::Ne,
        cg.lvalue_as_rvalue(rc_local),
        zero_i32,
    );
    let fail_bb = cg.new_block(func, &cg.unique_name("sq_spawn_fail"));
    let ok_bb = cg.new_block(func, &cg.unique_name("sq_spawn_ok"));
    let done_bb = cg.new_block(func, &cg.unique_name("sq_spawn_done"));
    cg.emit_cond_br(spawn_failed, fail_bb, ok_bb);

    cg.position_at(fail_bb);
    if cg.functions.contains_key("hr_thread_spawn_failed") {
        cg.emit_void_call("hr_thread_spawn_failed", &[])?;
    }
    emit_gcc_spawn_fail_cleanup(cg, env_mem_local, &fail_cleanups, func)?;
    cg.emit_assign(tid_slot, cg.const_i64(0));
    cg.emit_jump(done_bb);

    cg.position_at(ok_bb);
    let raw_tid_u64 = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(
            cg.ctxt,
            std::ptr::null_mut(),
            cg.lvalue_as_rvalue(tid_slot),
            cg.u64_ty,
        )
    };
    let reg_handle = cg.emit_call("hr_thread_register", &[raw_tid_u64])?;
    cg.emit_assign(tid_slot, reg_handle);
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(GccVal {
        rval: cg.lvalue_as_rvalue(tid_slot),
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}

/// Joins a spawned `side_quest` OS thread via `hr_thread_join_take` and unpacks its typed return value.
pub(crate) fn compile_loot_with_expected(
    cg: &mut GccCodegen,
    handle: &Expr,
    expected_ty: Option<&HrType>,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let target_hr = resolve_gcc_loot_target_type(cg, handle, expected_ty);
    let handle_val = compile_expr(cg, handle, func)?;
    if cg.target == GccTargetArch::M68k {
        let tid_i64 = cg.coerce_to_i64(handle_val);
        return Ok(unpack_gcc_word_i64(cg, tid_i64, &target_hr));
    }

    let handle_i64 = cg.coerce_to_i64(handle_val);
    let ok_slot = cg.new_local(func, cg.i64_ty, &cg.unique_name("loot_ok"));
    cg.emit_assign(ok_slot, cg.const_i64(0));
    let ok_addr = cg.lvalue_address(ok_slot);
    let ok_void_ptr = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), ok_addr, cg.ptr_ty)
    };
    let raw_ret = cg.emit_call("hr_thread_join_take", &[handle_i64, ok_void_ptr])?;
    let ret_slot = cg.new_local(func, cg.ptr_ty, &cg.unique_name("sq_ret"));
    cg.emit_assign(ret_slot, raw_ret);

    let is_ok = cg.new_comparison(
        GccJitComparison::Ne,
        cg.lvalue_as_rvalue(ok_slot),
        cg.const_i64(0),
    );
    let ok_bb = cg.new_block(func, &cg.unique_name("loot_ok_bb"));
    let bad_bb = cg.new_block(func, &cg.unique_name("loot_bad_handle"));
    cg.emit_cond_br(is_ok, ok_bb, bad_bb);

    cg.position_at(bad_bb);
    if cg.functions.contains_key("hr_eprint_str") {
        cg.emit_void_call(
            "hr_eprint_str",
            &[cg.const_str("💥 Invalid delegate handle. This contractor doesn't exist! 👻")],
        )?;
    }
    if cg.functions.contains_key("hr_process_exit") {
        cg.emit_void_call("hr_process_exit", &[cg.const_i64(1)])?;
    } else if cg.functions.contains_key("abort") {
        cg.emit_void_call("abort", &[])?;
    }
    cg.emit_jump(ok_bb);

    cg.position_at(ok_bb);
    let joined_ptr = cg.lvalue_as_rvalue(ret_slot);
    unpack_gcc_thread_ptr(cg, joined_ptr, &target_hr, func)
}
