//! Statement code generation for HR-Lang.

use inkwell::{
    types::BasicTypeEnum,
    values::{BasicValueEnum, FunctionValue},
    AddressSpace, IntPredicate,
};

use super::{expr::compile_expr, hr_type_to_llvm, Codegen, LoopContext};
use crate::{
    ast::{types::HrType, Expr, FunctionDecl, MatchArm, Pattern, Stmt},
    consent::env::OwnershipState,
    error::{ErrorKind, HrError},
};

pub(crate) fn register_function_with_name<'ctx>(
    cg: &mut Codegen<'ctx>,
    f: &FunctionDecl,
    name: &str,
) -> Result<(), Vec<HrError>> {
    let param_types = build_param_types(cg, f);
    let ret_type = match &f.return_type {
        Some(ty) => hr_type_to_llvm(cg, ty),
        None => cg.i64_type().into(),
    };

    let fn_type = match ret_type {
        BasicTypeEnum::IntType(it) => it.fn_type(&param_types, false),
        BasicTypeEnum::FloatType(ft) => ft.fn_type(&param_types, false),
        BasicTypeEnum::PointerType(pt) => pt.fn_type(&param_types, false),
        BasicTypeEnum::StructType(st) => st.fn_type(&param_types, false),
        _ => cg.i64_type().fn_type(&param_types, false),
    };

    let llvm_sym = if cg.standalone_exe && name == "main" {
        "__hr_user_main"
    } else {
        name
    };
    let function = cg.module.add_function(llvm_sym, fn_type, None);
    super::debug_info::attach_uwtable(cg.context, function);
    cg.functions.insert(name.to_string(), function);
    cg.lookup_cache.invalidate();
    Ok(())
}

/// Builds LLVM parameter type metadata for a function declaration.
pub(crate) fn build_param_types<'ctx>(
    cg: &Codegen<'ctx>,
    f: &FunctionDecl,
) -> Vec<inkwell::types::BasicMetadataTypeEnum<'ctx>> {
    f.params
        .iter()
        .map(|p| {
            let llvm_ty = hr_type_to_llvm(cg, &p.ty);
            match llvm_ty {
                BasicTypeEnum::IntType(it) => it.into(),
                BasicTypeEnum::FloatType(ft) => ft.into(),
                BasicTypeEnum::PointerType(pt) => pt.into(),
                BasicTypeEnum::StructType(st) => st.into(),
                _ => cg.i64_type().into(),
            }
        })
        .collect()
}

pub(crate) fn compile_function_body_with_name<'ctx>(
    cg: &mut Codegen<'ctx>,
    f: &FunctionDecl,
    mangled_name: &str,
) -> Result<(), Vec<HrError>> {
    let function = *cg
        .functions
        .get(mangled_name)
        .ok_or_else(|| stmt_err(format!("Function '{}' not registered", mangled_name)))?;

    let param_hr_types: Vec<crate::ast::types::HrType> =
        f.params.iter().map(|p| p.ty.clone()).collect();
    cg.debug_ctx.create_function_debug_info(
        function,
        mangled_name,
        f.span.line.max(1) as u32,
        f.return_type.as_ref(),
        &param_hr_types,
    );

    let entry = cg.context.append_basic_block(function, "entry");
    cg.builder.position_at_end(entry);
    // Clear any debug location left over from the previously-compiled
    // function so prologue instructions (parameter stores, allocas) don't
    // inherit a !dbg that points at another function's subprogram, which
    // LLVM rejects with "!dbg attachment points at wrong subprogram".
    cg.debug_ctx.clear_debug_location(&cg.builder);

    // Save previous variables and create function-local scope without cloning full maps.
    let prev_vars = std::mem::take(&mut cg.variables);
    let prev_var_types = std::mem::take(&mut cg.var_types);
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
    let prev_static_ownership = std::mem::take(&mut cg.static_ownership);
    let prev_var_hr_types = std::mem::take(&mut cg.var_hr_types);
    let prev_fn_slob = cg.current_fn_slob.take();
    let prev_cached_slices = std::mem::take(&mut cg.cached_int_slices);
    let prev_loop_mut = std::mem::take(&mut cg.loop_mut_caches);

    // Allocate parameters.
    allocate_function_params(cg, f, function)?;
    let fn_line = f.span.line.max(1) as u32;
    let fn_col = f.span.col.max(1) as u32;
    cg.debug_ctx
        .set_debug_location(cg.context, &cg.builder, fn_line, fn_col, function);
    super::slob::emit_slob_enter(cg, f, mangled_name, function)?;
    super::expr::populate_fn_cached_slices(cg, f)?;

    // Compile body statements.
    let is_void_fn = matches!(f.return_type, Some(HrType::Void) | None);
    let has_value_tail = !is_void_fn && matches!(f.body.last(), Some(Stmt::ExprStmt { .. }));
    let prefix_len = if has_value_tail {
        f.body.len().saturating_sub(1)
    } else {
        f.body.len()
    };
    let mut last_val = None;
    for stmt in &f.body[..prefix_len] {
        last_val = Some(compile_stmt(cg, stmt, function)?);
    }

    if has_value_tail
        && cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_none()
    {
        if let Some(Stmt::ExprStmt { expr, .. }) = f.body.last() {
            last_val = Some(prepare_returned_value(cg, expr, None, function)?);
        }
    }

    // Ensure implicit epilogue drops (e.g. Crashout params in empty functions) carry a valid !dbg.
    cg.debug_ctx
        .set_debug_location(cg.context, &cg.builder, fn_line, fn_col, function);
    // If no explicit return, add one.
    ensure_function_terminated(cg, function, f.return_type.as_ref(), last_val)?;

    // Pop the root scope and emit cleanups
    if let Some(root_locals) = cg.scope_stack.pop() {
        if let Some(bb) = cg.builder.get_insert_block() {
            if bb.get_terminator().is_none() {
                emit_cleanups(cg, &root_locals, function)?;
            }
        }
    }

    cg.debug_ctx.clear_debug_location(&cg.builder);

    // Restore previous scope.
    cg.variables = prev_vars;
    cg.var_types = prev_var_types;
    cg.baggage_flags = prev_baggage;
    cg.cond_ghosted_vars = prev_cond_ghosted;
    cg.closure_captured_vars = prev_closure_caps;
    cg.scope_stack = prev_scope_stack;
    cg.shadow_stack = prev_shadow_stack;
    cg.static_ownership = prev_static_ownership;
    cg.var_hr_types = prev_var_hr_types;
    cg.current_fn_slob = prev_fn_slob;
    cg.cached_int_slices = prev_cached_slices;
    cg.loop_mut_caches = prev_loop_mut;
    Ok(())
}

/// Allocates alloca slots for function parameters and stores their initial values.
pub(crate) fn allocate_function_params<'ctx>(
    cg: &mut Codegen<'ctx>,
    f: &FunctionDecl,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    for (i, param) in f.params.iter().enumerate() {
        let llvm_ty = hr_type_to_llvm(cg, &param.ty);
        let alloca = cg.create_entry_alloca(function, &param.name, llvm_ty);
        let arg_val = function
            .get_nth_param(i as u32)
            .ok_or_else(|| stmt_err(format!("Missing parameter {} in function '{}'", i, f.name)))?;
        cg.builder
            .build_store(alloca, arg_val)
            .map_err(|e| stmt_err(format!("store param failed: {e}")))?;
        cg.variables.insert(param.name.clone(), alloca);
        cg.var_types.insert(param.name.clone(), llvm_ty);
        cg.var_hr_types.insert(param.name.clone(), param.ty.clone());
        // Parameters are borrowed by default — except by-value `Crashout` structs, whose caller
        // ghosts ownership on pass-by-value so the callee must run `on_crashout` unless returned.
        let resolved_pty = super::expr::resolve_codegen_alias(cg, &param.ty);
        let owns_crashout = f.name != crate::lexer::token::METHOD_ON_CRASHOUT
            && param.name != crate::middle::PARAM_SELF
            && matches!(resolved_pty, HrType::Named(sname) if cg.crashout_types.contains(sname));
        cg.static_ownership.insert(
            param.name.clone(),
            if owns_crashout {
                OwnershipState::Owned
            } else {
                OwnershipState::Ghosted
            },
        );

        // Push parameter to scope stack
        if let Some(scope) = cg.scope_stack.last_mut() {
            scope.push(param.name.clone());
        }

        // Baggage flag for parameter: initialized to 1 iff the callee owns a Crashout value
        // (borrowed `$_$` / handle parameters start at 0 so `.rodata`/caller buffers are never freed).
        if cg.cond_ghosted_vars.contains(&param.name) {
            let flag_alloca = alloc_baggage_flag(cg, function, &param.name)?;
            let init_flag = cg
                .context
                .bool_type()
                .const_int(u64::from(owns_crashout), false);
            cg.builder
                .build_store(flag_alloca, init_flag)
                .map_err(|e| stmt_err(format!("store param baggage flag failed: {e}")))?;
            cg.baggage_flags.insert(param.name.clone(), flag_alloca);
        }
    }
    Ok(())
}

/// Ensures the current basic block is terminated with a return.
pub(crate) fn ensure_function_terminated<'ctx>(
    cg: &mut Codegen<'ctx>,
    function: FunctionValue<'ctx>,
    expected_ret_ty: Option<&HrType>,
    last_val: Option<BasicValueEnum<'ctx>>,
) -> Result<(), Vec<HrError>> {
    let current_bb = cg.builder.get_insert_block();
    if let Some(bb) = current_bb {
        if bb.get_terminator().is_none() {
            // Run cleanups for ALL active scopes in the scope stack before returning!
            for scope in cg.scope_stack.clone().iter().rev() {
                emit_cleanups(cg, scope, function)?;
            }
            super::slob::emit_slob_exit(cg)?;
            let ret_ty = function.get_type().get_return_type();
            match ret_ty {
                Some(target_ty) => {
                    let default_val = match target_ty {
                        BasicTypeEnum::FloatType(ft) => ft.const_float(0.0).into(),
                        BasicTypeEnum::PointerType(pt) => pt.const_null().into(),
                        BasicTypeEnum::IntType(it) => it.const_int(0, false).into(),
                        BasicTypeEnum::StructType(st) => st.const_zero().into(),
                        _ => cg.i64_type().const_int(0, false).into(),
                    };
                    let is_void = matches!(expected_ret_ty, Some(HrType::Void) | None);
                    let v = if is_void {
                        default_val
                    } else {
                        match last_val {
                            Some(val) => coerce_value_to_type(cg, val, target_ty)?,
                            None => default_val,
                        }
                    };
                    cg.builder
                        .build_return(Some(&v))
                        .map_err(|e| stmt_err(format!("return failed: {e}")))?;
                }
                None => {
                    cg.builder
                        .build_return(None)
                        .map_err(|e| stmt_err(format!("return void failed: {e}")))?;
                }
            }
        }
    }
    Ok(())
}

/// Compiles a single statement.
pub(crate) fn compile_stmt<'ctx>(
    cg: &mut Codegen<'ctx>,
    stmt: &Stmt,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if cg
        .builder
        .get_insert_block()
        .and_then(|b| b.get_terminator())
        .is_some()
    {
        return Ok(cg.i64_type().const_int(0, false).into());
    }
    let span = stmt.span();
    cg.debug_ctx.set_debug_location(
        cg.context,
        &cg.builder,
        span.line.max(1) as u32,
        span.col.max(1) as u32,
        function,
    );
    super::slob::emit_slob_step(cg)?;
    match stmt {
        Stmt::VarDecl {
            name, ty, value, ..
        } => compile_var_decl(cg, name, ty, value, function),
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            span,
        } => {
            let mut last = cg.i64_type().const_int(0, false).into();
            for s in crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span) {
                last = compile_stmt(cg, &s, function)?;
            }
            Ok(last)
        }
        Stmt::ConstDecl {
            name, ty, value, ..
        } => compile_var_decl(cg, name, &Some(ty.clone()), value, function),
        Stmt::Assignment { target, value, .. } => compile_assignment(cg, target, value, function),
        Stmt::ExprStmt { expr, .. } => {
            let hr_ty = super::expr::infer_hr_type(cg, expr);
            let val = compile_expr(cg, expr, function)?;
            emit_discarded_expr_cleanup(cg, expr, val, hr_ty.as_ref(), function)?;
            emit_temp_cleanup(cg)?;
            Ok(val)
        }
        Stmt::Print { expr, .. } => {
            let val = compile_print(cg, expr, function)?;
            emit_temp_cleanup(cg)?;
            Ok(val)
        }
        Stmt::PrintErr { expr, .. } => {
            let val = compile_print_err(cg, expr, function)?;
            emit_temp_cleanup(cg)?;
            Ok(val)
        }
        Stmt::Return { value, .. } => compile_return(cg, value, function),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => compile_if(
            cg,
            condition,
            then_body,
            else_if_clauses,
            else_body,
            function,
        ),
        Stmt::While {
            condition, body, ..
        } => compile_while(cg, condition, body, function),
        Stmt::Block { stmts, .. } => compile_block(cg, stmts, function),
        Stmt::Match {
            scrutinee, arms, ..
        } => compile_match(cg, scrutinee, arms, false, function),
        Stmt::Loop { body, .. } => compile_loop(cg, body, function),
        Stmt::Break { .. } => compile_break(cg),
        Stmt::Continue { .. } => compile_continue(cg),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => compile_for(cg, variable, iterable, body, function),
        Stmt::ReadIn { target, .. } => compile_read_in(cg, target, function),
        Stmt::Ghosted { name, .. } => {
            // ghosted disables a stan aspect at runtime by setting its flag to 1 (ghosted)
            let flag_name = format!("__hr_stan_active_{name}");
            if let Some(&global_ptr) = cg.globals.get(&flag_name) {
                let one = cg.context.i64_type().const_int(1, false);
                cg.builder
                    .build_store(global_ptr, one)
                    .map_err(|e| stmt_err(format!("ghosted flag store failed: {e}")))?;
            }
            Ok(cg.i64_type().const_int(0, false).into())
        }
    }
}

/// Compiles a variable declaration.
pub(crate) fn compile_var_decl<'ctx>(
    cg: &mut Codegen<'ctx>,
    name: &str,
    ty_ann: &Option<HrType>,
    value: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let mut val = super::expr::compile_expr_with_expected(cg, value, ty_ann.as_ref(), function)?;
    let resolved_ann = ty_ann
        .as_ref()
        .map(|t| super::expr::resolve_codegen_alias(cg, t).clone());
    if let Some(ref resolved) = resolved_ann {
        if let Some(unboxed) = unbox_struct_word_if_needed(cg, val, resolved, function)? {
            val = unboxed;
        } else if matches!(ty_ann, Some(HrType::Int)) && val.is_struct_value() {
            val = super::coerce_to_i64(cg, val)?.into();
        }
    }
    // The value is being stored into a variable — remove it from the temp list
    // so it won't be freed prematurely. The variable now owns this allocation.
    if val.is_pointer_value() {
        let ptr = val.into_pointer_value();
        cg.temp_ptrs.borrow_mut().retain(|p| *p != ptr);
    }
    // Normalize initializers stored into explicit `HrType::SizedInt(kind)` bindings.
    let mut val = if let Some(kind) = ty_ann
        .as_ref()
        .and_then(|t| super::expr::resolve_codegen_alias(cg, t).sized_int_kind())
    {
        if val.is_int_value() {
            super::types_abi::emit_normalize_sized_int(cg, val.into_int_value(), kind)?.into()
        } else {
            val
        }
    } else {
        val
    };
    let ty = val.get_type();
    let llvm_ty: BasicTypeEnum<'ctx> = match ty {
        inkwell::types::BasicTypeEnum::IntType(it) => it.into(),
        inkwell::types::BasicTypeEnum::FloatType(ft) => ft.into(),
        inkwell::types::BasicTypeEnum::PointerType(pt) => pt.into(),
        inkwell::types::BasicTypeEnum::StructType(st) => st.into(),
        _ => cg.i64_type().into(),
    };
    let name_str = if function.get_name().to_string_lossy() == "__hr_main"
        && !cg.current_namespace.is_empty()
    {
        format!("hr_{}_{}", cg.current_namespace.join("_"), name)
    } else {
        name.to_string()
    };

    // Track AST type — prefer explicit annotation, then infer from initializer, then LLVM type.
    let hr_ty = if let Some(inferred) = super::expr::infer_hr_type(cg, value) {
        match ty_ann {
            Some(t) if *t != HrType::Int => t.clone(),
            _ => inferred,
        }
    } else {
        ty_ann.clone().unwrap_or_else(|| match ty {
            BasicTypeEnum::PointerType(_) => HrType::Str,
            BasicTypeEnum::IntType(it) if it.get_bit_width() == 1 => HrType::Bool,
            BasicTypeEnum::IntType(_) => HrType::Int,
            BasicTypeEnum::FloatType(_) => HrType::Float,
            _ => HrType::Void,
        })
    };

    let wants_baggage = cg.cond_ghosted_vars.contains(name);
    let src_dyn_flag = cg.load_source_baggage_flag(value)?;
    let mut consumed_str = false;
    if !wants_baggage
        && src_dyn_flag.is_some()
        && *super::expr::resolve_codegen_alias(cg, &hr_ty) == HrType::Str
    {
        if let Expr::Ident { name: src_name, .. } = value {
            val = cg.consume_ident_str_as_owned(src_name, val, function)?;
            consumed_str = true;
        }
    }

    let ownership = if consumed_str {
        OwnershipState::Owned
    } else {
        cg.infer_var_ownership(&hr_ty, value)
    };
    let init_flag = src_dyn_flag.unwrap_or_else(|| {
        cg.context
            .bool_type()
            .const_int(u64::from(ownership == OwnershipState::Owned), false)
    });

    if !consumed_str {
        cg.check_and_emit_move_ghosting(value, function)?;
    }

    if function.get_name().to_string_lossy() == "__hr_main"
        && cg.scope_stack.len() == 1
        && cg
            .module
            .get_global(&name_str)
            .is_some_and(|g| !g.is_constant())
    {
        if let Some(&global_ptr) = cg.globals.get(&name_str) {
            let g_ty = match cg.global_types.get(&name_str).copied() {
                Some(ty) => ty,
                None => llvm_ty,
            };
            let coerced = coerce_value_to_type(cg, val, g_ty)?;
            cg.builder
                .build_store(global_ptr, coerced)
                .map_err(|e| stmt_err(format!("global init store failed: {e}")))?;
            cg.var_hr_types.insert(name_str, hr_ty);
            return Ok(coerced);
        }
    }

    let alloca = cg.create_entry_alloca(function, &name_str, llvm_ty);
    cg.builder
        .build_store(alloca, val)
        .map_err(|e| stmt_err(format!("store failed: {e}")))?;
    cg.record_scoped_binding(
        name_str.clone(),
        alloca,
        llvm_ty,
        Some(hr_ty),
        ownership,
        true,
    );

    if wants_baggage {
        let flag_alloca = alloc_baggage_flag(cg, function, &name_str)?;
        cg.builder
            .build_store(flag_alloca, init_flag)
            .map_err(|e| stmt_err(format!("store baggage flag failed: {e}")))?;
        cg.baggage_flags.insert(name_str, flag_alloca);
    }

    Ok(val)
}

/// Compiles an assignment.
pub(crate) fn compile_assignment<'ctx>(
    cg: &mut Codegen<'ctx>,
    target: &Expr,
    value: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if let Some(appended) =
        super::expr::try_compile_llvm_str_append_assign(cg, target, value, function)?
    {
        return Ok(appended);
    }
    let expected_ty = super::expr::infer_hr_type(cg, target);
    let val = super::expr::compile_expr_with_expected(cg, value, expected_ty.as_ref(), function)?;
    // Remove the new value from temp list — it's now owned by the variable.
    if val.is_pointer_value() {
        let ptr = val.into_pointer_value();
        cg.temp_ptrs.borrow_mut().retain(|p| *p != ptr);
    }
    // Clean up any remaining temporaries from evaluating the RHS.
    emit_temp_cleanup(cg)?;
    match target {
        Expr::Ident { name, .. } => {
            let resolved_name = cg.resolve_var_name(name);
            if matches!(value, Expr::Ident { name: rhs_n, .. } if cg.resolve_var_name(rhs_n) == resolved_name)
            {
                return Ok(val);
            }
            let var_ptr = cg.variables.get(&resolved_name).copied();
            let cleanup_ty = cg.var_hr_types.get(&resolved_name).cloned();
            if let Some(ptr) = var_ptr {
                if let Some(ref hr_ty) = cleanup_ty {
                    if !crate::types::has_plot_armor(hr_ty) {
                        emit_single_cleanup(cg, &resolved_name, hr_ty, function)?;
                    }
                }
                let dst_flag_ptr = cg.baggage_flags.get(&resolved_name).copied();
                let src_dyn_flag = cg.load_source_baggage_flag(value)?;
                let mut store_val = val;
                let mut consumed_str = false;
                if dst_flag_ptr.is_none()
                    && src_dyn_flag.is_some()
                    && matches!(
                        cleanup_ty
                            .as_ref()
                            .map(|t| super::expr::resolve_codegen_alias(cg, t)),
                        Some(HrType::Str)
                    )
                {
                    if let Expr::Ident { name: src_name, .. } = value {
                        store_val = cg.consume_ident_str_as_owned(src_name, store_val, function)?;
                        consumed_str = true;
                    }
                }
                cg.builder
                    .build_store(ptr, store_val)
                    .map_err(|e| stmt_err(format!("assign store failed: {e}")))?;

                let new_ownership = if consumed_str {
                    OwnershipState::Owned
                } else {
                    cleanup_ty
                        .as_ref()
                        .map_or(OwnershipState::Owned, |t| cg.infer_var_ownership(t, value))
                };
                let next_flag = src_dyn_flag.unwrap_or_else(|| {
                    cg.context
                        .bool_type()
                        .const_int(u64::from(new_ownership == OwnershipState::Owned), false)
                });
                cg.static_ownership
                    .insert(resolved_name.clone(), new_ownership);
                if !consumed_str {
                    cg.check_and_emit_move_ghosting(value, function)?;
                }
                if let Some(flag_ptr) = dst_flag_ptr {
                    cg.builder.build_store(flag_ptr, next_flag).map_err(|e| {
                        stmt_err(format!("Failed to reset baggage flag for {name}: {e}"))
                    })?;
                }
            } else if let Some(&global_ptr) = cg.globals.get(&resolved_name) {
                let g_ty = cg
                    .global_types
                    .get(&resolved_name)
                    .copied()
                    .unwrap_or_else(|| val.get_type());
                let coerced = coerce_value_to_type(cg, val, g_ty)?;
                cg.builder
                    .build_store(global_ptr, coerced)
                    .map_err(|e| stmt_err(format!("global assign store failed: {e}")))?;
            } else {
                return Err(stmt_err(format!(
                    "Assignment target '{name}' not found in scope"
                )));
            }
        }
        Expr::Deref { .. } | Expr::FieldAccess { .. } => {
            match super::expr::resolve_place(cg, target, function) {
                Ok(place) => {
                    let prepared = cg.prepare_aggregate_field_value(value, val, None, function)?;
                    let val_to_store = coerce_value_to_type(cg, prepared, place.llvm_ty)?;
                    cg.builder
                        .build_store(place.ptr, val_to_store)
                        .map_err(|e| stmt_err(format!("place store failed: {e}")))?;
                    return Ok(prepared);
                }
                Err(_not_place) => {
                    if let Expr::FieldAccess { object, field, .. } = target {
                        let handle_val = compile_expr(cg, object, function)?;
                        let prepared =
                            cg.prepare_aggregate_field_value(value, val, None, function)?;
                        // Store the raw i64 value directly — don't convert to string pointer.
                        // This preserves integer values (e.g. port numbers) so they can be
                        // read back and used directly in I/O operations.
                        let val_i64 = super::coerce_to_i64(cg, prepared)?;
                        let struct_set_field_fn = cg
                            .module
                            .get_function("hr_struct_set_field")
                            .ok_or_else(|| {
                                stmt_err("hr_struct_set_field not declared".to_string())
                            })?;
                        let field_name_ptr = cg
                            .builder
                            .build_global_string_ptr(field, &format!("struct_field_{field}"))
                            .map_err(|e| {
                                stmt_err(format!("Failed to build field name string: {e}"))
                            })?
                            .as_pointer_value();

                        cg.builder
                            .build_call(
                                struct_set_field_fn,
                                &[handle_val.into(), field_name_ptr.into(), val_i64.into()],
                                "",
                            )
                            .map_err(|e| {
                                stmt_err(format!("hr_struct_set_field call failed: {e}"))
                            })?;
                    } else {
                        return Err(stmt_err(format!(
                            "failed to resolve dereference assignment target: {target:?}"
                        )));
                    }
                }
            }
        }
        Expr::Index {
            object,
            index,
            span,
        } => {
            let obj_hr_ty =
                super::expr::infer_hr_type(cg, object).map(|t| super::expr::unwrap_ref_type(cg, t));
            if matches!(obj_hr_ty, Some(HrType::Tuple(_))) {
                let effective_index = match index.as_ref() {
                    Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                    other => other,
                };
                if let Some(k) = Codegen::eval_const_int(effective_index).filter(|&k| k >= 0) {
                    let synth_target = Expr::FieldAccess {
                        object: object.clone(),
                        field: k.to_string(),
                        span: *span,
                    };
                    let place = super::expr::resolve_place(cg, &synth_target, function)?;
                    let prepared = cg.prepare_aggregate_field_value(value, val, None, function)?;
                    let val_to_store = coerce_value_to_type(cg, prepared, place.llvm_ty)?;
                    cg.builder
                        .build_store(place.ptr, val_to_store)
                        .map_err(|e| stmt_err(format!("tuple index store failed: {e}")))?;
                    return Ok(prepared);
                }
            }
            if let Some(name) = crate::middle::peel_deref_ident(object) {
                if let Some(&cached) = cg.cached_int_slices.get(name) {
                    let effective_index = match index.as_ref() {
                        Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                        other => other,
                    };
                    let idx = compile_expr(cg, effective_index, function)?;
                    let idx_i64 = super::coerce_to_i64(cg, idx)?;
                    if val.is_struct_value() {
                        let cached_elem = cg
                            .var_hr_types
                            .get(name)
                            .map(|t| super::expr::unwrap_ref_type(cg, t.clone()))
                            .and_then(|t| match t {
                                HrType::Array(inner) => Some(*inner),
                                _ => None,
                            });
                        if let Some(ref et) = cached_elem {
                            if lookup_boxed_aggregate_llvm_ty(cg, et).is_some() {
                                cg.check_and_emit_move_ghosting(value, function)?;
                                super::expr::emit_inplace_boxed_array_set(
                                    cg,
                                    Ok(cached),
                                    idx_i64,
                                    val.into_struct_value(),
                                    et,
                                    function,
                                )?;
                                return Ok(val);
                            }
                        }
                    }
                    let val_word = crate::codegen::pack_llvm_word_value(cg, val)?;
                    cg.check_and_emit_move_ghosting(value, function)?;
                    super::expr::emit_cached_int_array_set(
                        cg, cached, idx_i64, val_word, function,
                    )?;
                    return Ok(val);
                }
            }
            let obj_ty = super::expr::infer_hr_type(cg, object);
            let raw_obj = compile_expr(cg, object, function)?;
            let (raw_handle, deref_obj_ty) =
                super::expr::deref_refs_for_value(cg, raw_obj, obj_ty)?;
            let handle = if raw_handle.is_pointer_value() {
                super::coerce_to_i64(cg, raw_handle)?.into()
            } else {
                raw_handle
            };
            let effective_index = match index.as_ref() {
                Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                other => other,
            };
            let idx_ty = super::expr::infer_hr_type(cg, effective_index);
            let idx = compile_expr(cg, effective_index, function)?;
            let val_ty = super::expr::infer_hr_type(cg, value);

            if let Some(HrType::HashMap(ref k_ty, ref v_ty)) = deref_obj_ty {
                let eff_k = if **k_ty == HrType::Void {
                    idx_ty.clone()
                } else {
                    Some((**k_ty).clone())
                };
                let eff_v = if **v_ty == HrType::Void {
                    val_ty.clone()
                } else {
                    Some((**v_ty).clone())
                };
                if **k_ty == HrType::Void && **v_ty == HrType::Void {
                    if let (Expr::Ident { name, .. }, Some(ref kt), Some(ref vt)) =
                        (object.as_ref(), &eff_k, &eff_v)
                    {
                        let resolved = cg.resolve_var_name(name);
                        cg.var_hr_types.insert(
                            resolved,
                            HrType::HashMap(
                                Box::new(super::expr::unwrap_ref_type(cg, kt.clone())),
                                Box::new(super::expr::unwrap_ref_type(cg, vt.clone())),
                            ),
                        );
                    }
                }
                let retain = matches!(value, Expr::Ident { .. });
                super::expr::emit_llvm_hashmap_insert(cg, handle, idx, eff_k, val, eff_v, retain)?;
            } else if super::expr::is_c_string_value(cg, idx, idx_ty.as_ref()) {
                let retain = matches!(value, Expr::Ident { .. });
                super::expr::emit_llvm_hashmap_insert(
                    cg, handle, idx, idx_ty, val, val_ty, retain,
                )?;
            } else if super::expr::is_c_string_value(cg, val, val_ty.as_ref()) {
                let set_fn = cg
                    .module
                    .get_function("hr_array_set_str")
                    .ok_or_else(|| stmt_err("hr_array_set_str not declared".to_string()))?;
                cg.builder
                    .build_call(
                        set_fn,
                        &[handle.into(), idx.into(), val.into()],
                        "arr_set_str",
                    )
                    .map_err(|e| stmt_err(format!("array set_str call failed: {e}")))?;
            } else {
                let handle_i64 = super::coerce_to_i64(cg, handle)?;
                let idx_i64 = super::coerce_to_i64(cg, idx)?;
                if val.is_struct_value() {
                    if let Some(HrType::Array(ref inner)) = deref_obj_ty {
                        if lookup_boxed_aggregate_llvm_ty(cg, inner).is_some() {
                            cg.check_and_emit_move_ghosting(value, function)?;
                            super::expr::emit_inplace_boxed_array_set(
                                cg,
                                Err(handle_i64),
                                idx_i64,
                                val.into_struct_value(),
                                inner,
                                function,
                            )?;
                            return Ok(val);
                        }
                    }
                }
                let val_word = crate::codegen::pack_llvm_word_value(cg, val)?;
                cg.check_and_emit_move_ghosting(value, function)?;
                super::expr::emit_fast_int_array_set(cg, handle_i64, idx_i64, val_word, function)?;
            }
        }
        _ => {
            return Err(stmt_err(format!(
                "unsupported assignment target in codegen: {target:?}"
            )));
        }
    }
    Ok(val)
}

/// Compiles a return statement.
pub(crate) fn compile_return<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Option<Expr>,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    // 1. Evaluate return value expression, duplicating borrowed Str/Array/HashMap returns
    //    and ghosting owned locals so scope-exit cleanups do not free the returned allocation.
    let ret_val = match value {
        Some(expr) => Some(prepare_returned_value(cg, expr, None, function)?),
        None => None,
    };

    // 2. Emit cleanups for ALL active scopes in the scope stack before returning!
    for scope in cg.scope_stack.clone().iter().rev() {
        emit_cleanups(cg, scope, function)?;
    }
    super::slob::emit_slob_exit(cg)?;

    // 4. Build return instruction
    let ret_ty = function.get_type().get_return_type();
    match ret_ty {
        Some(target_ty) => {
            let default_val = match target_ty {
                BasicTypeEnum::FloatType(ft) => ft.const_float(0.0).into(),
                BasicTypeEnum::PointerType(pt) => pt.const_null().into(),
                BasicTypeEnum::IntType(it) => it.const_int(0, false).into(),
                BasicTypeEnum::StructType(st) => st.const_zero().into(),
                _ => cg.i64_type().const_int(0, false).into(),
            };
            let v = match ret_val {
                Some(val) => coerce_value_to_type(cg, val, target_ty)?,
                None => default_val,
            };
            cg.builder
                .build_return(Some(&v))
                .map_err(|e| stmt_err(format!("return failed: {e}")))?;
            Ok(v)
        }
        None => {
            cg.builder
                .build_return(None)
                .map_err(|e| stmt_err(format!("return void failed: {e}")))?;
            Ok(cg.i64_type().const_int(0, false).into())
        }
    }
}

mod stmt_control;
pub(crate) use stmt_control::*;

mod stmt_loops_match;
pub(crate) use stmt_loops_match::*;

mod stmt_match;
pub(crate) use stmt_match::*;

mod stmt_match_result;
pub(crate) use stmt_match_result::*;

mod stmt_match_struct;
pub(crate) use stmt_match_struct::*;

mod stmt_print;
pub(crate) use stmt_print::*;

mod result_cleanup;
pub(crate) use result_cleanup::*;

mod stmt_cleanup;
pub(crate) use stmt_cleanup::*;
