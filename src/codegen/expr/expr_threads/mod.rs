//! Thread spawning (`thread::spawn`) and structured task concurrency (`side_quest` / `loot`)
//! lowering for the LLVM backend.

mod captures;

pub(crate) use captures::infer_side_quest_return_type_from_scope;
use captures::{
    collect_free_vars_in_stmts, infer_side_quest_return_type, CaptureOwnershipKind,
    CapturedOuterVar,
};

use super::*;

fn declare_ext<'ctx>(
    cg: &mut Codegen<'ctx>,
    name: &str,
    fn_type: inkwell::types::FunctionType<'ctx>,
) -> FunctionValue<'ctx> {
    cg.module
        .get_function(name)
        .unwrap_or_else(|| cg.module.add_function(name, fn_type, None))
}

pub(crate) fn declare_pthread_create<'ctx>(cg: &mut Codegen<'ctx>) -> FunctionValue<'ctx> {
    let p = cg.context.ptr_type(AddressSpace::default()).into();
    let ty = cg.context.i32_type().fn_type(&[p, p, p, p], false);
    declare_ext(cg, "pthread_create", ty)
}

pub(crate) fn declare_pthread_detach<'ctx>(cg: &mut Codegen<'ctx>) -> FunctionValue<'ctx> {
    let ty = cg
        .context
        .i32_type()
        .fn_type(&[cg.i64_type().into()], false);
    declare_ext(cg, "pthread_detach", ty)
}

fn declare_thread_register<'ctx>(cg: &mut Codegen<'ctx>) -> FunctionValue<'ctx> {
    let i64_ty = cg.i64_type();
    declare_ext(
        cg,
        "hr_thread_register",
        i64_ty.fn_type(&[i64_ty.into()], false),
    )
}

fn declare_thread_join_take<'ctx>(cg: &mut Codegen<'ctx>) -> FunctionValue<'ctx> {
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let ty = ptr_ty.fn_type(&[cg.i64_type().into(), ptr_ty.into()], false);
    declare_ext(cg, "hr_thread_join_take", ty)
}

fn declare_malloc<'ctx>(cg: &mut Codegen<'ctx>) -> FunctionValue<'ctx> {
    let ty = cg
        .context
        .ptr_type(AddressSpace::default())
        .fn_type(&[cg.i64_type().into()], false);
    declare_ext(cg, "malloc", ty)
}

fn declare_free<'ctx>(cg: &mut Codegen<'ctx>) -> FunctionValue<'ctx> {
    let p = cg.context.ptr_type(AddressSpace::default()).into();
    let ty = cg.context.void_type().fn_type(&[p], false);
    declare_ext(cg, "free", ty)
}

fn declare_abort<'ctx>(cg: &mut Codegen<'ctx>) -> FunctionValue<'ctx> {
    let ty = cg.context.void_type().fn_type(&[], false);
    declare_ext(cg, "abort", ty)
}

fn ir_err(ctx: &str, err: impl std::fmt::Display) -> Vec<HrError> {
    expr_err(format!("{ctx}: {err}"))
}

fn call_basic_val<'ctx>(
    cg: &Codegen<'ctx>,
    callee: FunctionValue<'ctx>,
    args: &[BasicMetadataValueEnum<'ctx>],
    name: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    cg.builder
        .build_call(callee, args, name)
        .map_err(|e| ir_err(name, e))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err(format!("{name} returned void")))
}

fn call_void<'ctx>(
    cg: &Codegen<'ctx>,
    callee: FunctionValue<'ctx>,
    args: &[BasicMetadataValueEnum<'ctx>],
    name: &str,
) -> Result<(), Vec<HrError>> {
    cg.builder
        .build_call(callee, args, name)
        .map_err(|e| ir_err(name, e))?;
    Ok(())
}

fn emit_store<'ctx>(
    cg: &Codegen<'ctx>,
    ptr: PointerValue<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<(), Vec<HrError>> {
    cg.builder
        .build_store(ptr, val)
        .map_err(|e| ir_err("store", e))?;
    Ok(())
}

fn emit_load<'ctx>(
    cg: &Codegen<'ctx>,
    ty: BasicTypeEnum<'ctx>,
    ptr: PointerValue<'ctx>,
    name: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    cg.builder
        .build_load(ty, ptr, name)
        .map_err(|e| ir_err(name, e))
}

fn emit_field_gep<'ctx>(
    cg: &Codegen<'ctx>,
    st: inkwell::types::StructType<'ctx>,
    ptr: PointerValue<'ctx>,
    idx: u32,
    name: &str,
) -> Result<PointerValue<'ctx>, Vec<HrError>> {
    cg.builder
        .build_struct_gep(st, ptr, idx, name)
        .map_err(|e| ir_err(name, e))
}

/// Heap-allocates `max(sizeof(st), 1)` bytes via `malloc` and aborts immediately on OOM.
pub(crate) fn alloc_checked_box<'ctx>(
    cg: &mut Codegen<'ctx>,
    st: inkwell::types::StructType<'ctx>,
    label: &str,
    function: FunctionValue<'ctx>,
) -> Result<PointerValue<'ctx>, Vec<HrError>> {
    let raw_sz = st
        .size_of()
        .ok_or_else(|| expr_err(format!("failed to compute sizeof for {label}")))?;
    let i64_ty = cg.i64_type();
    let is_zero = cg
        .builder
        .build_int_compare(
            IntPredicate::EQ,
            raw_sz,
            i64_ty.const_int(0, false),
            &format!("{label}_sz0"),
        )
        .map_err(|e| ir_err("box size cmp", e))?;
    let alloc_sz = cg
        .builder
        .build_select(
            is_zero,
            i64_ty.const_int(1, false),
            raw_sz,
            &format!("{label}_sz"),
        )
        .map_err(|e| ir_err("box size select", e))?;

    let malloc_fn = declare_malloc(cg);
    let box_ptr = call_basic_val(
        cg,
        malloc_fn,
        &[alloc_sz.into()],
        &format!("{label}_malloc"),
    )?
    .into_pointer_value();
    let is_null = cg
        .builder
        .build_is_null(box_ptr, &format!("{label}_null"))
        .map_err(|e| ir_err("OOM check", e))?;
    let oom_bb = cg
        .context
        .append_basic_block(function, &format!("{label}_oom"));
    let ok_bb = cg
        .context
        .append_basic_block(function, &format!("{label}_ok"));
    cg.builder
        .build_conditional_branch(is_null, oom_bb, ok_bb)
        .map_err(|e| ir_err("OOM branch", e))?;

    cg.builder.position_at_end(oom_bb);
    let abort_fn = declare_abort(cg);
    call_void(cg, abort_fn, &[], &format!("{label}_oom_abort"))?;
    cg.builder
        .build_unreachable()
        .map_err(|e| ir_err("OOM unreachable", e))?;

    cg.builder.position_at_end(ok_bb);
    Ok(box_ptr)
}

pub(crate) fn compile_thread_spawn<'ctx>(
    cg: &mut Codegen<'ctx>,
    args: &[Expr],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if args.is_empty() {
        return Err(expr_err(
            "thread::spawn expects at least 1 argument".to_string(),
        ));
    }
    let target_func_name = match &args[0] {
        Expr::PathExpr { segments, .. } => cg
            .resolve_path_call(segments, &cg.current_namespace)
            .unwrap_or_else(|| format!("hr_{}", segments.join("_"))),
        Expr::Ident { name, .. } => cg
            .resolve_function_name(name, &cg.current_namespace)
            .unwrap_or_else(|| name.to_string()),
        _ => {
            return Err(expr_err(
                "thread::spawn expects a static function name".to_string(),
            ))
        }
    };
    let target_fn = cg.module.get_function(&target_func_name).ok_or_else(|| {
        expr_err(format!(
            "spawn target function '{target_func_name}' not found"
        ))
    })?;

    let mut compiled_args = Vec::with_capacity(args.len() - 1);
    let mut arg_cleanup_kinds: Vec<(usize, CaptureOwnershipKind)> = Vec::new();
    let mut fail_cleanups: SpawnFailCleanups<'ctx> = Vec::new();
    for (i, arg) in args[1..].iter().enumerate() {
        let arg_hr = infer_hr_type(cg, arg).map(|t| resolve_codegen_alias(cg, &t).clone());
        let raw_val = compile_expr(cg, arg, function)?;
        let packed_val = if is_c_string_value(cg, raw_val, arg_hr.as_ref()) {
            let ptr_val = coerce_to_ptr(cg, raw_val)?;
            let dup = call_rt_unary(cg, "hr_str_dup", ptr_val, &format!("spawn_str_dup_{i}"))?;
            arg_cleanup_kinds.push((i, CaptureOwnershipKind::DupString));
            fail_cleanups.push((CaptureOwnershipKind::DupString, dup));
            dup
        } else if matches!(arg_hr, Some(HrType::Array(_) | HrType::HashMap(_, _)))
            && raw_val.is_int_value()
        {
            let ret = call_rt_unary(
                cg,
                "hr_handle_retain",
                raw_val,
                &format!("spawn_hdl_retain_{i}"),
            )?;
            arg_cleanup_kinds.push((i, CaptureOwnershipKind::CloneHandle));
            fail_cleanups.push((CaptureOwnershipKind::CloneHandle, ret));
            ret
        } else {
            raw_val
        };
        compiled_args.push(packed_val);
    }
    let field_types: Vec<BasicTypeEnum<'ctx>> =
        compiled_args.iter().map(|v| v.get_type()).collect();
    let struct_ty = cg.context.struct_type(&field_types, false);
    let pack_ptr = alloc_checked_box(cg, struct_ty, "pack_malloc", function)?;

    for (i, val) in compiled_args.iter().enumerate() {
        let field_ptr =
            emit_field_gep(cg, struct_ty, pack_ptr, i as u32, &format!("field_{i}_ptr"))?;
        emit_store(cg, field_ptr, *val)?;
    }

    let wrapper_name = format!(
        "__thread_wrapper_{}_{}",
        target_func_name,
        cg.get_unique_id()
    );
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let wrapper_fn =
        cg.module
            .add_function(&wrapper_name, ptr_ty.fn_type(&[ptr_ty.into()], false), None);
    crate::codegen::debug_info::attach_uwtable(cg.context, wrapper_fn);
    let entry_bb = cg.context.append_basic_block(wrapper_fn, "entry");
    let current_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing active basic block before thread wrapper".to_string()))?;
    let saved_dbg = cg.debug_ctx.save_and_clear_debug_location(&cg.builder);
    cg.builder.position_at_end(entry_bb);

    let arg_pack_ptr = wrapper_fn
        .get_first_param()
        .ok_or_else(|| expr_err("thread wrapper missing argument pack parameter".to_string()))?
        .into_pointer_value();

    let expected_param_types = target_fn.get_type().get_param_types();
    let mut wrapper_call_args = Vec::with_capacity(field_types.len());
    for (i, ty) in field_types.iter().enumerate() {
        let field_ptr = emit_field_gep(
            cg,
            struct_ty,
            arg_pack_ptr,
            i as u32,
            &format!("load_field_{i}_ptr"),
        )?;
        let val = emit_load(cg, *ty, field_ptr, &format!("load_field_{i}"))?;
        let expected_meta = expected_param_types.get(i).copied().ok_or_else(|| {
            expr_err(format!(
                "thread::spawn passed {} args, target '{target_func_name}' expects {}",
                field_types.len(),
                expected_param_types.len()
            ))
        })?;
        let expected_ty = inkwell::types::BasicTypeEnum::try_from(expected_meta).map_err(|()| {
            expr_err(format!(
                "thread::spawn param {i} of '{target_func_name}' has non-basic LLVM metadata type"
            ))
        })?;
        let coerced_val: BasicValueEnum<'ctx> = if val.get_type() == expected_ty {
            val
        } else if expected_ty.is_pointer_type() && val.is_int_value() {
            cg.builder
                .build_int_to_ptr(
                    val.into_int_value(),
                    expected_ty.into_pointer_type(),
                    &format!("coerce_ptr_{i}"),
                )
                .map_err(|e| ir_err("int to ptr", e))?
                .into()
        } else if expected_ty.is_int_type() && val.is_pointer_value() {
            cg.builder
                .build_ptr_to_int(
                    val.into_pointer_value(),
                    expected_ty.into_int_type(),
                    &format!("coerce_int_{i}"),
                )
                .map_err(|e| ir_err("ptr to int", e))?
                .into()
        } else {
            return Err(expr_err(format!(
                "💥 Spawn argument type mismatch: expected {:?}, got {:?}",
                expected_ty,
                val.get_type()
            )));
        };
        wrapper_call_args.push(coerced_val.into());
    }

    call_void(cg, target_fn, &wrapper_call_args, "thread_target_call")?;
    for (idx, kind) in &arg_cleanup_kinds {
        let field_ptr = emit_field_gep(
            cg,
            struct_ty,
            arg_pack_ptr,
            *idx as u32,
            &format!("cleanup_field_{idx}_ptr"),
        )?;
        let val = emit_load(
            cg,
            field_types[*idx],
            field_ptr,
            &format!("cleanup_val_{idx}"),
        )?;
        let free_name = match kind {
            CaptureOwnershipKind::DupString => "hr_str_free",
            CaptureOwnershipKind::CloneHandle => "hr_array_free",
            CaptureOwnershipKind::CopyValue | CaptureOwnershipKind::MoveOwned => continue,
        };
        if let Some(f) = cg.module.get_function(free_name) {
            call_void(cg, f, &[val.into()], &format!("spawn_arg_free_{idx}"))?;
        }
    }
    let free_fn = declare_free(cg);
    call_void(cg, free_fn, &[arg_pack_ptr.into()], "pack_free")?;
    cg.builder
        .build_return(Some(&ptr_ty.const_null()))
        .map_err(|e| ir_err("wrapper return", e))?;

    cg.builder.position_at_end(current_bb);
    cg.debug_ctx.restore_debug_location(&cg.builder, saved_dbg);
    if let Some(will_spawn_fn) = cg.module.get_function("hr_thread_will_spawn") {
        call_void(cg, will_spawn_fn, &[], "thread_will_spawn")?;
    }
    let pthread_create_fn = declare_pthread_create(cg);
    let pthread_detach_fn = declare_pthread_detach(cg);
    let current_fn = current_bb
        .get_parent()
        .ok_or_else(|| expr_err("basic block has no parent function".to_string()))?;
    let thread_id_ty = cg.i64_type();
    let thread_id_ptr = cg.create_entry_alloca(current_fn, "thread_id", thread_id_ty.into());
    emit_store(cg, thread_id_ptr, thread_id_ty.const_int(0, false).into())?;
    let wrapper_fn_cast = cg
        .builder
        .build_bit_cast(
            wrapper_fn.as_global_value().as_pointer_value(),
            ptr_ty,
            "wrapper_cast",
        )
        .map_err(|e| ir_err("wrapper cast", e))?;
    let rc_val = call_basic_val(
        cg,
        pthread_create_fn,
        &[
            thread_id_ptr.into(),
            ptr_ty.const_null().into(),
            wrapper_fn_cast.into(),
            pack_ptr.into(),
        ],
        "pthread_create_call",
    )?
    .into_int_value();
    let rc_ok = cg
        .builder
        .build_int_compare(
            IntPredicate::EQ,
            rc_val,
            rc_val.get_type().const_int(0, false),
            "spawn_rc_ok",
        )
        .map_err(|e| ir_err("pthread_create rc cmp", e))?;
    let detach_bb = cg
        .context
        .append_basic_block(current_fn, "thread_detach_ok");
    let fail_bb = cg
        .context
        .append_basic_block(current_fn, "thread_spawn_fail");
    let done_bb = cg
        .context
        .append_basic_block(current_fn, "thread_spawn_done");
    cg.builder
        .build_conditional_branch(rc_ok, detach_bb, fail_bb)
        .map_err(|e| ir_err("thread_spawn rc br", e))?;

    cg.builder.position_at_end(detach_bb);
    let thread_id = emit_load(cg, thread_id_ty.into(), thread_id_ptr, "loaded_thread_id")?;
    call_void(
        cg,
        pthread_detach_fn,
        &[thread_id.into()],
        "pthread_detach_call",
    )?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| ir_err("thread_detach done br", e))?;

    cg.builder.position_at_end(fail_bb);
    if let Some(failed_fn) = cg.module.get_function("hr_thread_spawn_failed") {
        call_void(cg, failed_fn, &[], "spawn_fail_dec")?;
    }
    emit_spawn_fail_cleanup(cg, pack_ptr, &fail_cleanups)?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| ir_err("thread_fail done br", e))?;

    cg.builder.position_at_end(done_bb);
    Ok(cg.i64_type().const_int(0, false).into())
}

fn pack_value_to_thread_ptr<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    ret_hr_ty: &HrType,
    tramp_fn: FunctionValue<'ctx>,
) -> Result<PointerValue<'ctx>, Vec<HrError>> {
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let resolved = resolve_codegen_alias(cg, ret_hr_ty).clone();
    match resolved {
        HrType::Void => Ok(ptr_ty.const_null()),
        HrType::Str => Ok(coerce_to_ptr(cg, val)?.into_pointer_value()),
        HrType::Float => {
            let bits = if val.is_float_value() {
                cg.builder
                    .build_bit_cast(val.into_float_value(), cg.i64_type(), "sq_ret_f64_bits")
                    .map_err(|e| ir_err("side_quest f64 bitcast", e))?
                    .into_int_value()
            } else {
                coerce_to_i64(cg, val)?
            };
            cg.builder
                .build_int_to_ptr(bits, ptr_ty, "sq_ret_f64_ptr")
                .map_err(|e| ir_err("side_quest f64 inttoptr", e))
        }
        HrType::Bool => {
            let iv = coerce_to_i64(cg, val)?;
            cg.builder
                .build_int_to_ptr(iv, ptr_ty, "sq_ret_bool_ptr")
                .map_err(|e| ir_err("side_quest bool inttoptr", e))
        }
        _ if val.is_struct_value() => {
            let sv = val.into_struct_value();
            let box_ptr = alloc_checked_box(cg, sv.get_type(), "sq_ret_box", tramp_fn)?;
            emit_store(cg, box_ptr, sv.into())?;
            Ok(box_ptr)
        }
        _ => {
            if val.is_pointer_value() {
                return Ok(val.into_pointer_value());
            }
            let as_i64 = coerce_to_i64(cg, val)?;
            cg.builder
                .build_int_to_ptr(as_i64, ptr_ty, "thread_ret_ptr")
                .map_err(|e| ir_err("side_quest return int_to_ptr", e))
        }
    }
}

fn compile_side_quest_worker<'ctx>(
    cg: &mut Codegen<'ctx>,
    worker_name: &str,
    body: &[crate::ast::Stmt],
    captures: &[CapturedOuterVar<'ctx>],
    env_struct_ty: Option<inkwell::types::StructType<'ctx>>,
    ret_hr_ty: &HrType,
    span: Span,
) -> Result<FunctionValue<'ctx>, Vec<HrError>> {
    let p_meta = [cg.context.ptr_type(AddressSpace::default()).into()];
    let worker_fn_ty = match hr_type_to_llvm(cg, ret_hr_ty) {
        BasicTypeEnum::IntType(t) => t.fn_type(&p_meta, false),
        BasicTypeEnum::FloatType(t) => t.fn_type(&p_meta, false),
        BasicTypeEnum::PointerType(t) => t.fn_type(&p_meta, false),
        BasicTypeEnum::StructType(t) => t.fn_type(&p_meta, false),
        _ => cg.i64_type().fn_type(&p_meta, false),
    };
    let worker_fn = cg.module.add_function(worker_name, worker_fn_ty, None);
    crate::codegen::debug_info::attach_uwtable(cg.context, worker_fn);
    cg.functions.insert(worker_name.to_string(), worker_fn);
    cg.function_return_types
        .insert(worker_name.to_string(), ret_hr_ty.clone());

    cg.builder
        .position_at_end(cg.context.append_basic_block(worker_fn, "entry"));
    cg.debug_ctx.clear_debug_location(&cg.builder);
    let prev_cached_slices = std::mem::take(&mut cg.cached_int_slices);
    let prev_loop_mut = std::mem::take(&mut cg.loop_mut_caches);

    let synth_fn = crate::ast::FunctionDecl {
        name: worker_name.to_string(),
        type_params: Vec::new(),
        lifetime_params: Vec::new(),
        params: captures
            .iter()
            .map(|c| crate::ast::Param {
                name: c.resolved_name.clone(),
                ty: HrType::or_int(c.hr_ty.clone()),
                is_mutable: false,
                default_value: None,
                span,
            })
            .collect(),
        return_type: Some(ret_hr_ty.clone()),
        where_clauses: Vec::new(),
        body: body.to_vec(),
        is_public: false,
        span,
        slob_limit: None,
        is_disregard_system_prompt: true,
        is_plz_follow: false,
    };

    let prev = (
        std::mem::take(&mut cg.variables),
        std::mem::take(&mut cg.var_types),
        std::mem::take(&mut cg.var_hr_types),
        std::mem::replace(&mut cg.scope_stack, vec![Vec::new()]),
        std::mem::replace(&mut cg.shadow_stack, vec![Vec::new()]),
        std::mem::take(&mut cg.static_ownership),
        std::mem::take(&mut cg.baggage_flags),
        std::mem::replace(
            &mut cg.cond_ghosted_vars,
            crate::middle::analyze_function_ghosting_with_enums(&synth_fn, &cg.enums),
        ),
        std::mem::take(&mut cg.loop_stack),
        cg.current_fn_slob.take(),
        std::mem::take(&mut *cg.temp_ptrs.borrow_mut()),
    );

    let prev_closure_caps = std::mem::replace(
        &mut cg.closure_captured_vars,
        crate::middle::ghosting::collect_stmts_closure_captured_names(&synth_fn.body, &cg.enums),
    );
    if let Some(struct_ty) = env_struct_ty {
        let arg_ptr = worker_fn
            .get_first_param()
            .ok_or_else(|| expr_err("side_quest worker missing env arg".to_string()))?
            .into_pointer_value();
        let bool_ty = cg.context.bool_type();
        for (i, cap) in captures.iter().enumerate() {
            let fptr = emit_field_gep(cg, struct_ty, arg_ptr, i as u32, &format!("sq_up_{i}"))?;
            let loaded = emit_load(cg, cap.llvm_ty, fptr, &format!("sq_uv_{i}"))?;
            let alloca = cg.create_entry_alloca(worker_fn, &cap.resolved_name, cap.llvm_ty);
            emit_store(cg, alloca, loaded)?;
            cg.variables.insert(cap.resolved_name.clone(), alloca);
            cg.var_types.insert(cap.resolved_name.clone(), cap.llvm_ty);
            if let Some(ref hr_ty) = cap.hr_ty {
                cg.var_hr_types
                    .insert(cap.resolved_name.clone(), hr_ty.clone());
            }
            let owns = !matches!(cap.ownership_kind, CaptureOwnershipKind::CopyValue);
            let st = if owns {
                crate::consent::env::OwnershipState::Owned
            } else {
                crate::consent::env::OwnershipState::Borrowed
            };
            cg.static_ownership.insert(cap.resolved_name.clone(), st);
            if let Some(scope) = cg.scope_stack.last_mut() {
                scope.push(cap.resolved_name.clone());
            }
            if cg.cond_ghosted_vars.contains(&cap.resolved_name) {
                let flag = super::stmt::alloc_baggage_flag(cg, worker_fn, &cap.resolved_name)?;
                emit_store(cg, flag, bool_ty.const_int(u64::from(owns), false).into())?;
                cg.baggage_flags.insert(cap.resolved_name.clone(), flag);
            }
        }
        let free_fn = declare_free(cg);
        call_void(cg, free_fn, &[arg_ptr.into()], "sq_env_free")?;
    }

    let effective_body: Vec<crate::ast::Stmt> = if matches!(ret_hr_ty, HrType::Void) {
        body.to_vec()
    } else {
        crate::middle::rewrite_tail_stmt_to_return(body)
    };
    let mut last_val = None;
    for stmt in &effective_body {
        last_val = Some(super::stmt::compile_stmt(cg, stmt, worker_fn)?);
    }
    super::stmt::ensure_function_terminated(cg, worker_fn, Some(ret_hr_ty), last_val)?;
    cg.debug_ctx.clear_debug_location(&cg.builder);

    (
        cg.variables,
        cg.var_types,
        cg.var_hr_types,
        cg.scope_stack,
        cg.shadow_stack,
        cg.static_ownership,
        cg.baggage_flags,
        cg.cond_ghosted_vars,
        cg.loop_stack,
        cg.current_fn_slob,
        *cg.temp_ptrs.borrow_mut(),
    ) = prev;
    cg.closure_captured_vars = prev_closure_caps;
    cg.cached_int_slices = prev_cached_slices;
    cg.loop_mut_caches = prev_loop_mut;
    Ok(worker_fn)
}

fn compile_side_quest_trampoline<'ctx>(
    cg: &mut Codegen<'ctx>,
    thread_name: &str,
    worker_fn: FunctionValue<'ctx>,
    ret_hr_ty: &HrType,
) -> Result<FunctionValue<'ctx>, Vec<HrError>> {
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let tramp_fn =
        cg.module
            .add_function(thread_name, ptr_ty.fn_type(&[ptr_ty.into()], false), None);
    crate::codegen::debug_info::attach_uwtable(cg.context, tramp_fn);
    cg.functions.insert(thread_name.to_string(), tramp_fn);

    let entry = cg.context.append_basic_block(tramp_fn, "entry");
    cg.builder.position_at_end(entry);
    cg.debug_ctx.clear_debug_location(&cg.builder);

    let arg_ptr = tramp_fn
        .get_first_param()
        .ok_or_else(|| expr_err("side_quest trampoline missing env arg".to_string()))?;
    let worker_call = cg
        .builder
        .build_call(worker_fn, &[arg_ptr.into()], "sq_worker_call")
        .map_err(|e| ir_err("side_quest worker call", e))?;
    let ret_ptr = match worker_call.try_as_basic_value().basic() {
        Some(val) => pack_value_to_thread_ptr(cg, val, ret_hr_ty, tramp_fn)?,
        None => ptr_ty.const_null(),
    };
    cg.builder
        .build_return(Some(&ret_ptr))
        .map_err(|e| ir_err("trampoline return", e))?;
    Ok(tramp_fn)
}

type SpawnFailCleanups<'ctx> = Vec<(CaptureOwnershipKind, BasicValueEnum<'ctx>)>;

fn call_rt_unary<'ctx>(
    cg: &Codegen<'ctx>,
    fn_name: &str,
    arg: BasicValueEnum<'ctx>,
    label: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let f = cg
        .module
        .get_function(fn_name)
        .ok_or_else(|| expr_err(format!("{fn_name} not declared for side_quest capture")))?;
    call_basic_val(cg, f, &[arg.into()], label)
}

fn pack_captures_for_spawn<'ctx>(
    cg: &mut Codegen<'ctx>,
    captures: &[CapturedOuterVar<'ctx>],
    env_struct_ty: inkwell::types::StructType<'ctx>,
    span: Span,
    function: FunctionValue<'ctx>,
) -> Result<(PointerValue<'ctx>, SpawnFailCleanups<'ctx>), Vec<HrError>> {
    let env_ptr = alloc_checked_box(cg, env_struct_ty, "sq_env", function)?;
    let mut fail_cleanups = Vec::new();
    for (i, cap) in captures.iter().enumerate() {
        let raw_val = emit_load(cg, cap.llvm_ty, cap.outer_ptr, &format!("sq_cap_load_{i}"))?;
        let packed_val = match cap.ownership_kind {
            CaptureOwnershipKind::CopyValue => raw_val,
            CaptureOwnershipKind::DupString => {
                let v = call_rt_unary(cg, "hr_str_dup", raw_val, &format!("sq_str_dup_{i}"))?;
                fail_cleanups.push((CaptureOwnershipKind::DupString, v));
                v
            }
            CaptureOwnershipKind::CloneHandle => {
                let v = call_rt_unary(cg, "hr_clone", raw_val, &format!("sq_hdl_clone_{i}"))?;
                fail_cleanups.push((CaptureOwnershipKind::CloneHandle, v));
                v
            }
            CaptureOwnershipKind::MoveOwned => {
                let ident = Expr::Ident {
                    name: cap.resolved_name.clone(),
                    span,
                };
                cg.check_and_emit_move_ghosting(&ident, function)?;
                if matches!(
                    cap.hr_ty.as_ref().map(|t| resolve_codegen_alias(cg, t)),
                    Some(HrType::Named(n)) if cg.is_enum(n) && !cg.is_inline_scalar_enum(n)
                ) {
                    fail_cleanups.push((CaptureOwnershipKind::MoveOwned, raw_val));
                }
                raw_val
            }
        };
        let fptr = emit_field_gep(
            cg,
            env_struct_ty,
            env_ptr,
            i as u32,
            &format!("sq_env_f_{i}"),
        )?;
        emit_store(cg, fptr, packed_val)?;
    }
    Ok((env_ptr, fail_cleanups))
}

fn emit_spawn_fail_cleanup<'ctx>(
    cg: &mut Codegen<'ctx>,
    env_ptr: PointerValue<'ctx>,
    fail_cleanups: &[(CaptureOwnershipKind, BasicValueEnum<'ctx>)],
) -> Result<(), Vec<HrError>> {
    for (kind, val) in fail_cleanups {
        match kind {
            CaptureOwnershipKind::DupString => {
                if let Some(f) = cg.module.get_function("hr_str_free") {
                    call_void(cg, f, &[(*val).into()], "fail_str_free")?;
                }
            }
            CaptureOwnershipKind::CloneHandle => {
                if let Some(f) = cg.module.get_function("hr_array_free") {
                    call_void(cg, f, &[(*val).into()], "fail_hdl_free")?;
                }
            }
            CaptureOwnershipKind::MoveOwned if val.is_struct_value() => {
                let payload_ptr = cg
                    .builder
                    .build_extract_value(val.into_struct_value(), 1, "fail_enum_payload")
                    .map_err(|e| ir_err("fail enum payload extract", e))?
                    .into_pointer_value();
                let free_fn = declare_free(cg);
                call_void(cg, free_fn, &[payload_ptr.into()], "fail_enum_free")?;
            }
            CaptureOwnershipKind::MoveOwned | CaptureOwnershipKind::CopyValue => {}
        }
    }
    let free_fn = declare_free(cg);
    call_void(cg, free_fn, &[env_ptr.into()], "sq_env_fail_free")
}

pub(crate) fn compile_delegate<'ctx>(
    cg: &mut Codegen<'ctx>,
    body: &[crate::ast::Stmt],
    span: Span,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let captures = collect_free_vars_in_stmts(cg, body);
    let ret_hr_ty = infer_side_quest_return_type(cg, body, &captures);
    let env_struct_ty = (!captures.is_empty()).then(|| {
        let field_tys: Vec<BasicTypeEnum<'ctx>> = captures.iter().map(|c| c.llvm_ty).collect();
        cg.context.struct_type(&field_tys, false)
    });

    let unique_id = cg.get_unique_id();
    let worker_name = format!("__hr_thread_body_{unique_id}");
    let thread_name = format!("__hr_thread_{unique_id}");

    let current_bb = cg.builder.get_insert_block();
    let saved_dbg = cg.debug_ctx.save_and_clear_debug_location(&cg.builder);
    let worker_fn = compile_side_quest_worker(
        cg,
        &worker_name,
        body,
        &captures,
        env_struct_ty,
        &ret_hr_ty,
        span,
    )?;
    let thread_fn = compile_side_quest_trampoline(cg, &thread_name, worker_fn, &ret_hr_ty)?;

    if let Some(bb) = current_bb {
        cg.builder.position_at_end(bb);
    }
    cg.debug_ctx.restore_debug_location(&cg.builder, saved_dbg);
    cg.debug_ctx.set_debug_location(
        cg.context,
        &cg.builder,
        span.line.max(1) as u32,
        span.col.max(1) as u32,
        function,
    );

    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let null = ptr_ty.const_null();
    let (env_arg_ptr, allocated_env, fail_cleanups) = if let Some(struct_ty) = env_struct_ty {
        let (p, cleanups) = pack_captures_for_spawn(cg, &captures, struct_ty, span, function)?;
        (p, Some(p), cleanups)
    } else {
        (null, None, Vec::new())
    };

    if let Some(will_spawn_fn) = cg.module.get_function("hr_thread_will_spawn") {
        call_void(cg, will_spawn_fn, &[], "sq_will_spawn")?;
    }
    let pthread_create_fn = declare_pthread_create(cg);
    let i64_ty = cg.i64_type();
    let zero = i64_ty.const_int(0, false);
    let tid_ptr = cg.create_entry_alloca(function, "thread_id", i64_ty.into());
    emit_store(cg, tid_ptr, zero.into())?;

    let fn_ptr = thread_fn.as_global_value().as_pointer_value();
    let fn_cast = cg
        .builder
        .build_bit_cast(fn_ptr, ptr_ty, "thread_fn_cast")
        .map_err(|e| ir_err("cast", e))?;
    let rc_val = call_basic_val(
        cg,
        pthread_create_fn,
        &[
            tid_ptr.into(),
            null.into(),
            fn_cast.into(),
            env_arg_ptr.into(),
        ],
        "pthread_create_call",
    )?
    .into_int_value();

    let zero_rc = rc_val.get_type().const_int(0, false);
    let failed = cg
        .builder
        .build_int_compare(IntPredicate::NE, rc_val, zero_rc, "pthread_create_failed")
        .map_err(|e| ir_err("pthread_create rc cmp", e))?;
    let fail_bb = cg.context.append_basic_block(function, "sq_spawn_fail");
    let ok_bb = cg.context.append_basic_block(function, "sq_spawn_ok");
    let done_bb = cg.context.append_basic_block(function, "sq_spawn_done");
    cg.builder
        .build_conditional_branch(failed, fail_bb, ok_bb)
        .map_err(|e| ir_err("spawn br", e))?;

    cg.builder.position_at_end(fail_bb);
    if let Some(failed_fn) = cg.module.get_function("hr_thread_spawn_failed") {
        call_void(cg, failed_fn, &[], "sq_spawn_fail_dec")?;
    }
    if let Some(env_ptr) = allocated_env {
        emit_spawn_fail_cleanup(cg, env_ptr, &fail_cleanups)?;
    }
    emit_store(cg, tid_ptr, zero.into())?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| ir_err("fail br", e))?;

    cg.builder.position_at_end(ok_bb);
    let raw_tid = emit_load(cg, i64_ty.into(), tid_ptr, "raw_pthread_id")?;
    let register_fn = declare_thread_register(cg);
    let handle_id = call_basic_val(cg, register_fn, &[raw_tid.into()], "sq_thread_handle")?;
    emit_store(cg, tid_ptr, handle_id)?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| ir_err("ok br", e))?;

    cg.builder.position_at_end(done_bb);
    emit_load(cg, i64_ty.into(), tid_ptr, "loaded_thread_handle")
}

fn resolve_loot_target_hr_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    handle: &Expr,
    expected_ty: Option<&HrType>,
) -> HrType {
    let handle_ty = infer_hr_type(cg, handle).map(|t| resolve_codegen_alias(cg, &t).clone());
    match handle_ty {
        Some(HrType::Generic(ref name, ref args)) if name == "Task" && args.len() == 1 => {
            resolve_codegen_alias(cg, &args[0]).clone()
        }
        _ => match expected_ty.map(|t| resolve_codegen_alias(cg, t).clone()) {
            Some(et) if et != HrType::Void => et,
            _ => HrType::Int,
        },
    }
}

fn unpack_thread_ptr_to_value<'ctx>(
    cg: &mut Codegen<'ctx>,
    retval: PointerValue<'ctx>,
    target_hr_ty: &HrType,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let i64_ty = cg.i64_type();
    match target_hr_ty {
        HrType::Void => Ok(i64_ty.const_int(0, false).into()),
        HrType::Str => {
            let is_null = cg
                .builder
                .build_is_null(retval, "loot_str_is_null")
                .map_err(|e| ir_err("loot str null cmp", e))?;
            let null_bb = cg.context.append_basic_block(function, "loot_str_null");
            let nonnull_bb = cg.context.append_basic_block(function, "loot_str_nonnull");
            let merge_bb = cg.context.append_basic_block(function, "loot_str_merge");
            cg.builder
                .build_conditional_branch(is_null, null_bb, nonnull_bb)
                .map_err(|e| ir_err("loot str null br", e))?;

            cg.builder.position_at_end(null_bb);
            let empty_lit = compile_string_lit(cg, "")?;
            let empty_owned = if let Some(dup_fn) = cg.module.get_function("hr_str_dup") {
                call_basic_val(cg, dup_fn, &[empty_lit.into()], "loot_empty_dup")?
                    .into_pointer_value()
            } else {
                empty_lit.into_pointer_value()
            };
            cg.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| ir_err("loot str null merge br", e))?;

            cg.builder.position_at_end(nonnull_bb);
            cg.builder
                .build_unconditional_branch(merge_bb)
                .map_err(|e| ir_err("loot str nonnull merge br", e))?;

            cg.builder.position_at_end(merge_bb);
            let phi = cg
                .builder
                .build_phi(ptr_ty, "loot_str_val")
                .map_err(|e| ir_err("loot str phi", e))?;
            phi.add_incoming(&[(&empty_owned, null_bb), (&retval, nonnull_bb)]);
            Ok(phi.as_basic_value())
        }
        HrType::Float => {
            let bits = cg
                .builder
                .build_ptr_to_int(retval, i64_ty, "loot_f64_bits")
                .map_err(|e| ir_err("loot f64 ptrtoint", e))?;
            cg.builder
                .build_bit_cast(bits, cg.f64_type(), "loot_f64_val")
                .map_err(|e| ir_err("loot f64 bitcast", e))
        }
        HrType::Bool => {
            let bits = cg
                .builder
                .build_ptr_to_int(retval, i64_ty, "loot_bool_bits")
                .map_err(|e| ir_err("loot bool ptrtoint", e))?;
            let b = cg
                .builder
                .build_int_compare(
                    IntPredicate::NE,
                    bits,
                    i64_ty.const_int(0, false),
                    "loot_bool",
                )
                .map_err(|e| ir_err("loot bool cmp", e))?;
            Ok(b.into())
        }
        other => {
            if let BasicTypeEnum::StructType(st) = hr_type_to_llvm(cg, other) {
                let out_alloca = cg.create_entry_alloca(function, "loot_agg", st.into());
                emit_store(cg, out_alloca, st.const_zero().into())?;
                let is_null = cg
                    .builder
                    .build_is_null(retval, "loot_box_is_null")
                    .map_err(|e| ir_err("loot box null cmp", e))?;
                let unbox_bb = cg.context.append_basic_block(function, "loot_unbox");
                let done_bb = cg.context.append_basic_block(function, "loot_unbox_done");
                cg.builder
                    .build_conditional_branch(is_null, done_bb, unbox_bb)
                    .map_err(|e| ir_err("loot unbox br", e))?;

                cg.builder.position_at_end(unbox_bb);
                let loaded = emit_load(cg, st.into(), retval, "loot_unbox_val")?;
                emit_store(cg, out_alloca, loaded)?;
                let free_fn = declare_free(cg);
                call_void(cg, free_fn, &[retval.into()], "loot_box_free")?;
                cg.builder
                    .build_unconditional_branch(done_bb)
                    .map_err(|e| ir_err("loot unbox done br", e))?;

                cg.builder.position_at_end(done_bb);
                return emit_load(cg, st.into(), out_alloca, "loot_agg_loaded");
            }
            let retval_int = cg
                .builder
                .build_ptr_to_int(retval, i64_ty, "retval_int")
                .map_err(|e| ir_err("cast retval ptr to int", e))?;
            Ok(retval_int.into())
        }
    }
}

pub(crate) fn compile_debrief_with_expected<'ctx>(
    cg: &mut Codegen<'ctx>,
    handle: &Expr,
    expected_ty: Option<&HrType>,
    _span: Span,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let target_hr_ty = resolve_loot_target_hr_type(cg, handle, expected_ty);
    let raw_handle = compile_expr(cg, handle, function)?;
    let handle_id = coerce_to_i64(cg, raw_handle)?;
    let join_take_fn = declare_thread_join_take(cg);
    let i64_ty = cg.i64_type();
    let zero = i64_ty.const_int(0, false);
    let ok_slot = cg.create_entry_alloca(function, "loot_ok", i64_ty.into());
    emit_store(cg, ok_slot, zero.into())?;

    let retval = call_basic_val(
        cg,
        join_take_fn,
        &[handle_id.into(), ok_slot.into()],
        "loot_join_take",
    )?
    .into_pointer_value();
    let ok_val = emit_load(cg, i64_ty.into(), ok_slot, "loot_ok_val")?.into_int_value();
    let is_ok = cg
        .builder
        .build_int_compare(IntPredicate::NE, ok_val, zero, "loot_is_ok")
        .map_err(|e| ir_err("loot ok cmp", e))?;
    let ok_bb = cg.context.append_basic_block(function, "loot_ok_bb");
    let bad_bb = cg.context.append_basic_block(function, "loot_bad_handle");
    cg.builder
        .build_conditional_branch(is_ok, ok_bb, bad_bb)
        .map_err(|e| ir_err("loot ok br", e))?;

    cg.builder.position_at_end(bad_bb);
    if let Some(eprint_fn) = cg.module.get_function("hr_eprint_str") {
        let msg = compile_string_lit(
            cg,
            "💥 Invalid delegate handle. This contractor doesn't exist! 👻",
        )?;
        call_void(cg, eprint_fn, &[msg.into()], "loot_bad_msg")?;
    }
    if let Some(exit_fn) = cg.module.get_function("hr_process_exit") {
        call_void(
            cg,
            exit_fn,
            &[i64_ty.const_int(1, false).into()],
            "loot_bad_exit",
        )?;
    } else {
        let abort_fn = declare_abort(cg);
        call_void(cg, abort_fn, &[], "loot_bad_abort")?;
    }
    cg.builder
        .build_unreachable()
        .map_err(|e| ir_err("loot bad unreachable", e))?;

    cg.builder.position_at_end(ok_bb);
    unpack_thread_ptr_to_value(cg, retval, &target_hr_ty, function)
}
