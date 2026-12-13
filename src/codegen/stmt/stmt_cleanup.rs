use super::*;

pub(crate) fn compile_enum_variant_pattern<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrut_val: BasicValueEnum<'ctx>,
    expected_tag: u64,
    fields: &[HrType],
    inline_arity: Option<usize>,
    bindings: &[Pattern],
    match_ctx: &mut MatchCompilationCtx<'_, 'ctx>,
) -> Result<(), Vec<HrError>> {
    let tag = extract_tag(cg, scrut_val)?;
    let tag_matches = cg
        .builder
        .build_int_compare(
            IntPredicate::EQ,
            tag,
            cg.i64_type().const_int(expected_tag, false),
            "tag_cmp",
        )
        .map_err(|e| stmt_err(format!("tag cmp failed: {e}")))?;

    let body_bb = cg.context.append_basic_block(
        match_ctx.function,
        &format!("enum_arm_{}_body", match_ctx.arm_idx),
    );
    let false_bb = if match_ctx.arm_idx + 1 < match_ctx.all_arms.len() {
        cg.context.append_basic_block(
            match_ctx.function,
            &format!("enum_arm_{}_next", match_ctx.arm_idx + 1),
        )
    } else {
        make_exhausted_false_bb(
            cg,
            match_ctx.function,
            match_ctx.exit_bb,
            match_ctx.collect_phi,
            match_ctx.incoming,
            "enum_arm_exhausted",
        )?
    };

    cg.builder
        .build_conditional_branch(tag_matches, body_bb, false_bb)
        .map_err(|e| stmt_err(format!("enum cond_br failed: {e}")))?;

    cg.builder.position_at_end(body_bb);
    cg.push_scope();
    bind_enum_variant_fields(
        cg,
        scrut_val,
        fields,
        inline_arity,
        bindings,
        match_ctx.function,
    )?;

    let last_val = compile_match_arm_body(
        cg,
        match_ctx.body,
        match_ctx.collect_phi,
        match_ctx.function,
    )?;
    let current_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| stmt_err("missing insert block after enum arm body".into()))?;
    if let Some(arm_locals) = cg.scope_stack.pop() {
        if current_bb.get_terminator().is_none() {
            emit_cleanups(cg, &arm_locals, match_ctx.function)?;
        }
        cg.pop_and_unwind_shadows();
    }
    let current_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| stmt_err("missing insert block after enum arm cleanup".into()))?;
    if current_bb.get_terminator().is_none() {
        cg.builder
            .build_unconditional_branch(match_ctx.exit_bb)
            .map_err(|e| stmt_err(format!("enum body br failed: {e}")))?;
        if match_ctx.collect_phi {
            match_ctx.incoming.push((Some(last_val), current_bb));
        }
    }

    // Continue with remaining arms
    if match_ctx.arm_idx + 1 < match_ctx.all_arms.len() {
        cg.builder.position_at_end(false_bb);
        compile_match_remaining(
            cg,
            MatchScrutinee {
                val: scrut_val,
                ty: match_ctx.scrutinee_ty,
                is_unmanaged_temp: match_ctx.scrutinee_is_unmanaged_temp,
            },
            &match_ctx.all_arms[match_ctx.arm_idx + 1..],
            match_ctx.function,
            match_ctx.exit_bb,
            match_ctx.collect_phi,
            match_ctx.incoming,
        )?;
    }

    Ok(())
}

/// Extracts the tag (index 0) from a {i64, i64} struct value.
pub(crate) fn extract_tag<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    if val.is_struct_value() {
        let sv = val.into_struct_value();
        let tag = cg
            .builder
            .build_extract_value(sv, 0, "tag")
            .map_err(|e| stmt_err(format!("extract tag failed: {e}")))?;
        Ok(tag.into_int_value())
    } else if val.is_int_value() {
        // Not a struct, but an IntValue — it must be a retrieved struct field (string pointer cast to i64).
        // Cast it back to pointer and call hr_str_to_int to parse the tag!
        let iv = val.into_int_value();
        let ptr_val = cg
            .builder
            .build_int_to_ptr(
                iv,
                cg.context.ptr_type(inkwell::AddressSpace::default()),
                "tag_ptr",
            )
            .map_err(|e| stmt_err(format!("int2ptr on tag failed: {e}")))?;

        let str_to_int_fn = cg
            .module
            .get_function("hr_str_to_int")
            .ok_or_else(|| stmt_err("hr_str_to_int not declared".to_string()))?;

        let parsed_tag = cg
            .builder
            .build_call(str_to_int_fn, &[ptr_val.into()], "parsed_tag")
            .map_err(|e| stmt_err(format!("hr_str_to_int call failed: {e}")))?
            .try_as_basic_value()
            .basic()
            .ok_or_else(|| stmt_err("hr_str_to_int returned void".to_string()))?
            .into_int_value();

        Ok(parsed_tag)
    } else {
        // Fallback
        Ok(cg.i64_type().const_int(0, false))
    }
}

/// Extracts the payload from a result/option struct value.
/// `expected_tag`: >= 1 = success (Ok/nice), 0 = error (Err/dang).
/// For success:
///   - 2-3 field structs {tag, value[, error]}: extracts field 1 directly as i64.
///   - 4+ field structs {tag, f1, f2, ..., error}: returns the whole struct
///     so that tuple indexing (@0, @1, ...) can extract individual fields.
///
/// For error:
///   - 2-field structs {tag, value}: extracts field 1 and converts to pointer.
///   - 3+ field structs {tag, ..., error}: extracts the last field and converts.
pub(crate) fn extract_payload<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    expected_tag: u64,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if val.is_struct_value() {
        let sv = val.into_struct_value();
        let field_count = sv.get_type().count_fields();
        if expected_tag == 0 {
            // Error case — payload is a ptrtoint'd string pointer.
            let error_idx = field_count - 1;
            let payload = cg
                .builder
                .build_extract_value(sv, error_idx, "err_payload")
                .map_err(|e| stmt_err(format!("extract error payload failed: {e}")))?;
            convert_payload_to_ptr(cg, payload, "err_inttoptr")
        } else if field_count <= 3 {
            // Success — extract field 1 as-is (i64).
            // The payload could be a handle ID or a ptrtoint'd string pointer.
            // The print path handles distinguishing via runtime checks.
            let payload = cg
                .builder
                .build_extract_value(sv, 1, "payload")
                .map_err(|e| stmt_err(format!("extract payload failed: {e}")))?;
            Ok(payload)
        } else {
            // Success, multi-field struct — return whole struct for tuple indexing
            Ok(sv.into())
        }
    } else {
        Ok(val)
    }
}

/// Converts an extracted payload to a pointer if it's an i64 (ptrtoint'd value).
/// Leaves the value unchanged if it's already a pointer or other type.
pub(crate) fn convert_payload_to_ptr<'ctx>(
    cg: &Codegen<'ctx>,
    payload: BasicValueEnum<'ctx>,
    name: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if payload.is_int_value() {
        let ptr_ty = cg.context.ptr_type(inkwell::AddressSpace::default());
        let ptr_val = cg
            .builder
            .build_int_to_ptr(payload.into_int_value(), ptr_ty, name)
            .map_err(|e| stmt_err(format!("inttoptr failed: {e}")))?;
        Ok(ptr_val.into())
    } else {
        Ok(payload)
    }
}

/// Compiles an equality comparison between scrutinee and pattern literal.
pub(crate) fn compile_pattern_eq<'ctx>(
    cg: &Codegen<'ctx>,
    scrutinee: BasicValueEnum<'ctx>,
    pattern_val: BasicValueEnum<'ctx>,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    // If one is IntValue and the other is PointerValue, and the pattern is a pointer (string).
    // Cast the IntValue back to pointer to compare them as strings!
    let (s_val, p_val) = if scrutinee.is_int_value() && pattern_val.is_pointer_value() {
        let casted = cg
            .builder
            .build_int_to_ptr(
                scrutinee.into_int_value(),
                cg.context.ptr_type(inkwell::AddressSpace::default()),
                "scrut_ptr",
            )
            .map_err(|e| stmt_err(format!("int2ptr failed in pat_eq: {e}")))?;
        (casted.into(), pattern_val)
    } else {
        (scrutinee, pattern_val)
    };

    if s_val.is_pointer_value() && p_val.is_pointer_value() {
        // String comparison via hr_str_eq (returns i64: 0 or 1)
        let str_eq_fn = cg
            .module
            .get_function("hr_str_eq")
            .ok_or_else(|| stmt_err("hr_str_eq not declared".to_string()))?;
        let result = cg
            .builder
            .build_call(str_eq_fn, &[s_val.into(), p_val.into()], "pat_str_eq")
            .map_err(|e| stmt_err(format!("str_eq call failed: {e}")))?;
        match result.try_as_basic_value().basic() {
            Some(v) => {
                let iv = v.into_int_value();
                // hr_str_eq returns i64; truncate to i1 for branch conditions
                if iv.get_type().get_bit_width() == 1 {
                    Ok(iv)
                } else {
                    let zero = iv.get_type().const_int(0, false);
                    cg.builder
                        .build_int_compare(IntPredicate::NE, iv, zero, "str_eq_bool")
                        .map_err(|e| stmt_err(format!("str_eq bool coerce failed: {e}")))
                }
            }
            None => Ok(cg.bool_type().const_int(0, false)),
        }
    } else if s_val.is_int_value() && p_val.is_int_value() {
        cg.builder
            .build_int_compare(
                IntPredicate::EQ,
                s_val.into_int_value(),
                p_val.into_int_value(),
                "pat_eq",
            )
            .map_err(|e| stmt_err(format!("pattern icmp failed: {e}")))
    } else {
        // Fallback: always false
        Ok(cg.bool_type().const_int(0, false))
    }
}

/// Binds a variable name to a value in the current scope.
pub(crate) fn bind_variable<'ctx>(
    cg: &mut Codegen<'ctx>,
    name: &str,
    val: BasicValueEnum<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let ty = val.get_type();
    let llvm_ty: BasicTypeEnum<'ctx> = match ty {
        inkwell::types::BasicTypeEnum::IntType(it) => it.into(),
        inkwell::types::BasicTypeEnum::FloatType(ft) => ft.into(),
        inkwell::types::BasicTypeEnum::PointerType(pt) => pt.into(),
        inkwell::types::BasicTypeEnum::StructType(st) => st.into(),
        _ => cg.i64_type().into(),
    };
    let alloca = cg.create_entry_alloca(function, name, llvm_ty);
    cg.builder
        .build_store(alloca, val)
        .map_err(|e| stmt_err(format!("bind var store failed: {e}")))?;

    // Infer HR type from LLVM type for proper cleanup tracking.
    // Note: we do NOT set HrType::Int for i64 values, because the payload
    // from a result pattern could be a ptrtoint'd string pointer or a handle ID.
    // Leaving it unset allows the print path to use hr_print_i64_smart.
    let hr_ty = match ty {
        inkwell::types::BasicTypeEnum::PointerType(_) => Some(HrType::Str),
        inkwell::types::BasicTypeEnum::IntType(it) if it.get_bit_width() == 1 => Some(HrType::Bool),
        inkwell::types::BasicTypeEnum::FloatType(_) => Some(HrType::Float),
        _ => None,
    };
    cg.record_scoped_binding(
        name.to_string(),
        alloca,
        llvm_ty,
        hr_ty,
        OwnershipState::Owned,
        true,
    );

    Ok(())
}

pub(crate) fn compile_block<'ctx>(
    cg: &mut Codegen<'ctx>,
    stmts: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    cg.push_scope();

    let mut last = cg.i64_type().const_int(0, false).into();
    for stmt in stmts {
        if cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_some()
        {
            break;
        }
        last = compile_stmt(cg, stmt, function)?;
    }

    if let Some(block_locals) = cg.scope_stack.pop() {
        if let Some(bb) = cg.builder.get_insert_block() {
            if bb.get_terminator().is_none() {
                emit_cleanups(cg, &block_locals, function)?;
            }
        }
        cg.pop_and_unwind_shadows();
    }

    Ok(last)
}

/// Coerces a value to an i1 boolean.
pub(crate) fn coerce_to_bool<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    if val.is_int_value() {
        let iv = val.into_int_value();
        if iv.get_type().get_bit_width() == 1 {
            Ok(iv)
        } else {
            let zero = iv.get_type().const_int(0, false);
            cg.builder
                .build_int_compare(IntPredicate::NE, iv, zero, "tobool")
                .map_err(|e| stmt_err(format!("bool coerce failed: {e}")))
        }
    } else if val.is_pointer_value() {
        // Pointer truthiness: non-null is true, use ptrtoint and compare to 0
        let ptr = val.into_pointer_value();
        let as_int = cg
            .builder
            .build_ptr_to_int(ptr, cg.i64_type(), "ptr2int")
            .map_err(|e| stmt_err(format!("ptr2int failed: {e}")))?;
        let zero = cg.i64_type().const_int(0, false);
        cg.builder
            .build_int_compare(IntPredicate::NE, as_int, zero, "ptr_tobool")
            .map_err(|e| stmt_err(format!("ptr bool coerce failed: {e}")))
    } else {
        // For non-int types, treat as truthy (non-zero)
        Ok(cg.bool_type().const_int(1, false))
    }
}

pub(crate) fn stmt_err(msg: String) -> Vec<HrError> {
    vec![HrError::new(ErrorKind::Io, msg, None)]
}

fn prepare_value_expr_result<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    val: BasicValueEnum<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if let Expr::Ident { name, .. } = expr {
        let resolved = cg.resolve_var_name(name);
        let var_ty = cg
            .var_hr_types
            .get(&resolved)
            .map(|t| crate::codegen::expr::resolve_codegen_alias(cg, t).clone());
        if val.is_pointer_value() && matches!(var_ty, Some(HrType::Str)) {
            return cg.consume_ident_str_as_owned(name, val, function);
        }
        if matches!(var_ty, Some(HrType::Array(_) | HrType::HashMap(_, _))) && val.is_int_value() {
            return cg.consume_ident_handle_as_owned(name, val, function);
        }
        if let Some(err_is_str) = var_ty
            .as_ref()
            .and_then(|t| result_or_option_str_err(cg, t))
        {
            if val.is_struct_value() && consume_or_check_borrowed_result_source(cg, expr, function)?
            {
                return emit_clone_result_str_payload(
                    cg,
                    val.into_struct_value(),
                    err_is_str,
                    function,
                );
            }
            return Ok(val);
        }
        cg.check_and_emit_move_ghosting(expr, function)?;
        return Ok(val);
    }
    let expr_hr = crate::codegen::expr::infer_hr_type(cg, expr)
        .map(|t| crate::codegen::expr::resolve_codegen_alias(cg, &t).clone());
    if let Some(err_is_str) = expr_hr
        .as_ref()
        .and_then(|t| result_or_option_str_err(cg, t))
    {
        if val.is_struct_value()
            && matches!(
                expr,
                Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. }
            )
        {
            return emit_clone_result_str_payload(
                cg,
                val.into_struct_value(),
                err_is_str,
                function,
            );
        }
    }
    if val.is_pointer_value()
        && crate::codegen::expr::is_c_string_value(cg, val, expr_hr.as_ref())
        && matches!(
            crate::codegen::expr::infer_ownership(expr),
            OwnershipState::Borrowed | OwnershipState::Ghosted
        )
    {
        if let Some(dup_fn) = cg.module.get_function("hr_str_dup") {
            let dup_call = cg
                .builder
                .build_call(dup_fn, &[val.into()], "val_expr_str_dup")
                .map_err(|e| stmt_err(format!("hr_str_dup on value expr failed: {e}")))?;
            if let Some(dup_v) = dup_call.try_as_basic_value().basic() {
                return Ok(dup_v);
            }
        }
    }
    Ok(val)
}

/// Compiles a statement sequence whose final value-producing statement yields a value recursively
/// (never discarding its tail rvalue).
pub(crate) fn compile_value_stmts<'ctx>(
    cg: &mut Codegen<'ctx>,
    stmts: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let Some((last, prefix)) = stmts.split_last() else {
        return Ok(cg.i64_type().const_int(0, false).into());
    };
    for stmt in prefix {
        if cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_some()
        {
            return Ok(cg.i64_type().const_int(0, false).into());
        }
        compile_stmt(cg, stmt, function)?;
    }
    if cg
        .builder
        .get_insert_block()
        .and_then(|b| b.get_terminator())
        .is_some()
    {
        return Ok(cg.i64_type().const_int(0, false).into());
    }
    match last {
        Stmt::ExprStmt { expr, .. } => {
            let val = compile_expr(cg, expr, function)?;
            prepare_value_expr_result(cg, expr, val, function)
        }
        Stmt::Block { stmts: inner, .. } => {
            cg.push_scope();
            let val = compile_value_stmts(cg, inner, function)?;
            if let Some(locals) = cg.scope_stack.pop() {
                if cg
                    .builder
                    .get_insert_block()
                    .and_then(|b| b.get_terminator())
                    .is_none()
                {
                    emit_cleanups(cg, &locals, function)?;
                }
                cg.pop_and_unwind_shadows();
            }
            Ok(val)
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => compile_match(cg, scrutinee, arms, true, function),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body: Some(eb),
            span,
        } => {
            let mut folded_else = eb.clone();
            for (c, b) in else_if_clauses.iter().rev() {
                folded_else = vec![Stmt::ExprStmt {
                    expr: Expr::IfExpr {
                        condition: Box::new(c.clone()),
                        then_body: b.clone(),
                        else_body: folded_else,
                        span: *span,
                    },
                    span: *span,
                }];
            }
            crate::codegen::expr::compile_if_expr(cg, condition, then_body, &folded_else, function)
        }
        other => compile_stmt(cg, other, function),
    }
}

/// Runs `Crashout` destructors (and frees untracked `loot` heap values) for a discarded rvalue
/// produced by a statement-position `Stmt::ExprStmt`.
pub(crate) fn emit_discarded_expr_cleanup<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    val: BasicValueEnum<'ctx>,
    hr_ty: Option<&HrType>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    if !crate::middle::expr_produces_discardable_rvalue(expr)
        && !matches!(expr, Expr::TryPropagate { .. })
    {
        return Ok(());
    }
    let Some(raw_ty) = hr_ty else {
        return Ok(());
    };
    let resolved_ty = crate::codegen::expr::resolve_codegen_alias(cg, raw_ty).clone();
    if let HrType::Named(ref name) = resolved_ty {
        if cg.crashout_types.contains(name) {
            let mangled = format!("{name}_{}", crate::lexer::token::METHOD_ON_CRASHOUT);
            if let Some(exit_fn) = cg.functions.get(&mangled).copied() {
                let first_arg = if exit_fn
                    .get_type()
                    .get_param_types()
                    .first()
                    .is_some_and(|t| t.is_pointer_type())
                {
                    let slot = cg.create_entry_alloca(function, "discard_crashout", val.get_type());
                    cg.builder
                        .build_store(slot, val)
                        .map_err(|e| stmt_err(format!("discard crashout store failed: {e}")))?;
                    slot.into()
                } else {
                    val.into()
                };
                cg.builder
                    .build_call(exit_fn, &[first_arg], "discard_crashout_call")
                    .map_err(|e| stmt_err(format!("discard crashout call failed: {e}")))?;
            }
        }
    }
    if !matches!(expr, Expr::Loot { .. }) {
        return Ok(());
    }
    match &resolved_ty {
        HrType::Str if val.is_pointer_value() => {
            if let Some(free_fn) = cg.module.get_function("hr_str_free") {
                cg.builder
                    .build_call(free_fn, &[val.into()], "discard_loot_str_free")
                    .map_err(|e| stmt_err(format!("discard loot str free failed: {e}")))?;
            }
        }
        HrType::Array(_) | HrType::HashMap(_, _) if val.is_int_value() => {
            if let Some(free_fn) = cg.module.get_function("hr_array_free") {
                cg.builder
                    .build_call(free_fn, &[val.into()], "discard_loot_handle_free")
                    .map_err(|e| stmt_err(format!("discard loot handle free failed: {e}")))?;
            }
        }
        HrType::Named(name)
            if cg.is_enum(name) && !cg.is_inline_scalar_enum(name) && val.is_struct_value() =>
        {
            let payload_ptr = cg
                .builder
                .build_extract_value(val.into_struct_value(), 1, "discard_enum_payload")
                .map_err(|e| stmt_err(format!("extract discarded enum payload failed: {e}")))?
                .into_pointer_value();
            let is_null = cg
                .builder
                .build_is_null(payload_ptr, "discard_enum_null")
                .map_err(|e| stmt_err(format!("discard enum is_null failed: {e}")))?;
            if let Some(free_fn) = cg.module.get_function("free") {
                let free_bb = cg.context.append_basic_block(function, "disc_enum_free");
                let cont_bb = cg.context.append_basic_block(function, "disc_enum_cont");
                cg.builder
                    .build_conditional_branch(is_null, cont_bb, free_bb)
                    .map_err(|e| stmt_err(format!("discard enum br failed: {e}")))?;
                cg.builder.position_at_end(free_bb);
                cg.builder
                    .build_call(free_fn, &[payload_ptr.into()], "disc_enum_free_call")
                    .map_err(|e| stmt_err(format!("discard enum free failed: {e}")))?;
                cg.builder
                    .build_unconditional_branch(cont_bb)
                    .map_err(|e| stmt_err(format!("discard enum cont br failed: {e}")))?;
                cg.builder.position_at_end(cont_bb);
            }
        }
        _ => {}
    }
    Ok(())
}

/// Frees all temporary string pointers accumulated during expression evaluation,
/// then clears the temp list. Called after ExprStmt, Print, PrintErr, and Assignment
/// to prevent temporary expression leaks.
pub(crate) fn emit_temp_cleanup<'ctx>(cg: &mut Codegen<'ctx>) -> Result<(), Vec<HrError>> {
    let temps: Vec<_> = cg.temp_ptrs.borrow_mut().drain(..).collect();
    if temps.is_empty() {
        return Ok(());
    }
    if let Some(free_fn) = cg.module.get_function("hr_str_free") {
        for ptr in temps {
            cg.builder
                .build_call(free_fn, &[ptr.into()], "temp_free")
                .map_err(|e| stmt_err(format!("temp free failed: {e}")))?;
        }
    }
    Ok(())
}

// ── Ghosting Analysis and Cleanup Helper Functions ──────────────────

/// Ensures a returned expression yields an owned allocation when returning `Str`/`Array`/`HashMap`,
/// duplicating borrowed parameters/literals (`hr_str_dup` / `hr_clone`) while ghosting owned locals.
pub(crate) fn prepare_returned_value<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    precomputed: Option<BasicValueEnum<'ctx>>,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let fn_name = function.get_name().to_string_lossy().into_owned();
    let expected_ret_hr = cg.function_return_types.get(&fn_name).cloned();
    let mut val = match precomputed {
        Some(v) => v,
        None => crate::codegen::expr::compile_expr_with_expected(
            cg,
            expr,
            expected_ret_hr.as_ref(),
            function,
        )?,
    };
    let ret_is_ptr = function
        .get_type()
        .get_return_type()
        .is_some_and(|t| t.is_pointer_type());

    if let Expr::Ident { name, .. } = expr {
        let resolved = cg.resolve_var_name(name);
        let var_ty = cg
            .var_hr_types
            .get(&resolved)
            .map(|t| crate::codegen::expr::resolve_codegen_alias(cg, t).clone());
        if ret_is_ptr && matches!(var_ty, Some(HrType::Str) | None) {
            return cg.consume_ident_str_as_owned(name, val, function);
        }
        if matches!(var_ty, Some(HrType::Array(_) | HrType::HashMap(_, _))) && val.is_int_value() {
            return cg.consume_ident_handle_as_owned(name, val, function);
        }
        if let Some(err_is_str) = var_ty
            .as_ref()
            .and_then(|t| result_or_option_str_err(cg, t))
        {
            if val.is_struct_value() && consume_or_check_borrowed_result_source(cg, expr, function)?
            {
                return emit_clone_result_str_payload(
                    cg,
                    val.into_struct_value(),
                    err_is_str,
                    function,
                );
            }
            return Ok(val);
        }
        cg.check_and_emit_move_ghosting(expr, function)?;
        return Ok(val);
    }

    let ret_hr_ty = crate::codegen::expr::infer_hr_type(cg, expr)
        .map(|t| crate::codegen::expr::resolve_codegen_alias(cg, &t).clone());
    if let Some(err_is_str) = ret_hr_ty
        .as_ref()
        .and_then(|t| result_or_option_str_err(cg, t))
    {
        if val.is_struct_value()
            && matches!(
                expr,
                Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. }
            )
        {
            return emit_clone_result_str_payload(
                cg,
                val.into_struct_value(),
                err_is_str,
                function,
            );
        }
    }
    let was_owned = !crate::codegen::is_borrowed_tuple_index(cg, expr)
        && !matches!(
            crate::codegen::expr::infer_ownership(expr),
            OwnershipState::Borrowed | OwnershipState::Ghosted
        );

    if !was_owned {
        if ret_is_ptr && matches!(ret_hr_ty, Some(HrType::Str) | None) {
            if let Some(dup_fn) = cg.module.get_function("hr_str_dup") {
                let ptr_val = crate::codegen::expr::coerce_to_ptr(cg, val)?;
                let dup_call = cg
                    .builder
                    .build_call(dup_fn, &[ptr_val.into()], "ret_str_dup")
                    .map_err(|e| stmt_err(format!("hr_str_dup on return failed: {e}")))?;
                if let Some(dup_v) = dup_call.try_as_basic_value().basic() {
                    val = dup_v;
                }
            }
        } else if matches!(ret_hr_ty, Some(HrType::Array(_) | HrType::HashMap(_, _)))
            && val.is_int_value()
        {
            if let Some(clone_fn) = cg.module.get_function("hr_clone") {
                let clone_call = cg
                    .builder
                    .build_call(clone_fn, &[val.into()], "ret_handle_clone")
                    .map_err(|e| stmt_err(format!("hr_clone on return failed: {e}")))?;
                if let Some(cloned_v) = clone_call.try_as_basic_value().basic() {
                    val = cloned_v;
                }
            }
        }
    }

    Ok(val)
}

pub(crate) fn emit_destructor_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    var: &str,
    hr_ty: &HrType,
) -> Result<(), Vec<HrError>> {
    let ptr_val = *cg
        .variables
        .get(var)
        .ok_or_else(|| stmt_err(format!("Variable '{var}' not found in variables map")))?;

    let llvm_ty = cg.var_types.get(var).copied().ok_or_else(|| {
        stmt_err(format!(
            "Variable '{var}' missing LLVM type in var_types map"
        ))
    })?;
    let val = cg
        .builder
        .build_load(llvm_ty, ptr_val, &format!("load_to_drop_{var}"))
        .map_err(|e| stmt_err(format!("Failed to load variable to drop: {e}")))?;

    let resolved_ty = crate::codegen::expr::resolve_codegen_alias(cg, hr_ty).clone();

    // Crashout: if this type implements the Crashout trait, call
    // on_crashout before freeing.
    if let HrType::Named(ref name) = resolved_ty {
        if cg.crashout_types.contains(name) {
            let mangled_crashout = format!("{name}_{}", crate::lexer::token::METHOD_ON_CRASHOUT);
            if let Some(exit_fn) = cg.functions.get(&mangled_crashout).copied() {
                let first_arg = if exit_fn
                    .get_type()
                    .get_param_types()
                    .first()
                    .is_some_and(|t| t.is_pointer_type())
                {
                    ptr_val.into()
                } else {
                    val.into()
                };
                cg.builder
                    .build_call(exit_fn, &[first_arg], "crashout_exit")
                    .map_err(|e| {
                        stmt_err(format!(
                            "Failed to call {} for {name}: {e}",
                            crate::lexer::token::METHOD_ON_CRASHOUT
                        ))
                    })?;
            }
        }
    }

    match &resolved_ty {
        HrType::Str => {
            let free_fn = cg
                .module
                .get_function("hr_str_free")
                .ok_or_else(|| stmt_err("string free function not declared".to_string()))?;
            let val_ptr = crate::codegen::expr::coerce_to_ptr(cg, val)?;
            cg.builder
                .build_call(free_fn, &[val_ptr.into()], "free_call")
                .map_err(|e| stmt_err(format!("Failed to build free call: {e}")))?;
        }
        HrType::Array(_) => {
            let free_fn = cg
                .module
                .get_function("hr_array_free")
                .ok_or_else(|| stmt_err("hr_array_free not declared in runtime".to_string()))?;
            cg.builder
                .build_call(free_fn, &[val.into()], "free_call")
                .map_err(|e| stmt_err(format!("Failed to build free call: {e}")))?;
        }
        HrType::HashMap(_, _) => {
            // Handle-based types use the registry removal function.
            if let Some(free_fn) = cg.module.get_function("hr_array_free") {
                cg.builder
                    .build_call(free_fn, &[val.into()], "handle_free_call")
                    .map_err(|e| stmt_err(format!("Failed to build handle free call: {e}")))?;
            }
        }
        _ if val.is_struct_value() && result_or_option_str_err(cg, &resolved_ty).is_some() => {
            if let Some(err_is_str) = result_or_option_str_err(cg, &resolved_ty) {
                emit_free_result_str_payload(cg, val.into_struct_value(), err_is_str)?;
            }
        }
        HrType::Named(name) if cg.is_enum(name) && !cg.is_inline_scalar_enum(name) => {
            // Enums are {i64 tag, ptr payload} structs. The payload pointer
            // is malloc'd and must be freed. Extract the pointer and call free().
            let payload_ptr = cg
                .builder
                .build_extract_value(val.into_struct_value(), 1, "enum_payload_ptr")
                .map_err(|e| stmt_err(format!("extract enum payload for free failed: {e}")))?
                .into_pointer_value();
            // Only free non-null payloads (unit variants have null payload).
            let is_null = cg
                .builder
                .build_is_null(payload_ptr, "payload_is_null")
                .map_err(|e| stmt_err(format!("is_null check failed: {e}")))?;
            let free_fn = cg
                .module
                .get_function("free")
                .ok_or_else(|| stmt_err("free function not declared".to_string()))?;
            let function = cg
                .builder
                .get_insert_block()
                .and_then(|bb| bb.get_parent())
                .ok_or_else(|| stmt_err("no current function for enum cleanup".to_string()))?;
            let free_bb = cg.context.append_basic_block(function, "enum_free");
            let cont_bb = cg.context.append_basic_block(function, "enum_free_cont");
            cg.builder
                .build_conditional_branch(is_null, cont_bb, free_bb)
                .map_err(|e| stmt_err(format!("enum free branch failed: {e}")))?;
            cg.builder.position_at_end(free_bb);
            cg.builder
                .build_call(free_fn, &[payload_ptr.into()], "free_enum_payload")
                .map_err(|e| stmt_err(format!("free enum payload failed: {e}")))?;
            cg.builder
                .build_unconditional_branch(cont_bb)
                .map_err(|e| stmt_err(format!("enum free cont branch failed: {e}")))?;
            cg.builder.position_at_end(cont_bb);
        }
        _ => {}
    }
    Ok(())
}

pub(crate) fn emit_single_cleanup<'ctx>(
    cg: &mut Codegen<'ctx>,
    var: &str,
    hr_ty: &HrType,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    if let Some(&flag_ptr) = cg.baggage_flags.get(var) {
        let flag_val = cg
            .builder
            .build_load(cg.context.bool_type(), flag_ptr, "load_baggage")
            .map_err(|e| stmt_err(format!("load baggage failed: {e}")))?;

        let drop_bb = cg.context.append_basic_block(function, "drop");
        let merge_bb = cg.context.append_basic_block(function, "drop_merge");

        cg.builder
            .build_conditional_branch(flag_val.into_int_value(), drop_bb, merge_bb)
            .map_err(|e| stmt_err(format!("cond branch failed: {e}")))?;

        cg.builder.position_at_end(drop_bb);
        emit_destructor_call(cg, var, hr_ty)?;
        cg.builder
            .build_unconditional_branch(merge_bb)
            .map_err(|e| stmt_err(format!("branch failed: {e}")))?;

        cg.builder.position_at_end(merge_bb);
    } else {
        let state = match cg.static_ownership.get(var).cloned() {
            Some(st) => st,
            None => OwnershipState::Owned,
        };
        if state == OwnershipState::Owned {
            emit_destructor_call(cg, var, hr_ty)?;
        }
    }
    Ok(())
}

pub(crate) fn emit_cleanups<'ctx>(
    cg: &mut Codegen<'ctx>,
    vars: &[String],
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    for var in vars.iter().rev() {
        if let Some(hr_ty) = cg.var_hr_types.get(var).cloned() {
            if !crate::types::has_plot_armor(&hr_ty) {
                emit_single_cleanup(cg, var, &hr_ty, function)?;
            }
        }
    }
    Ok(())
}

/// Coerces a value to the expected LLVM type (matching int bitwidth, ptr-to-int, int-to-ptr, etc.).
pub(crate) fn coerce_value_to_type<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    target_ty: BasicTypeEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    match target_ty {
        BasicTypeEnum::FloatType(ft) => {
            if val.is_float_value() {
                Ok(val)
            } else {
                Ok(ft.const_float(0.0).into())
            }
        }
        BasicTypeEnum::PointerType(pt) => {
            if val.is_pointer_value() {
                Ok(val)
            } else if val.is_int_value() {
                let ptr = cg
                    .builder
                    .build_int_to_ptr(val.into_int_value(), pt, "cast_itp")
                    .map_err(|e| stmt_err(format!("inttoptr failed: {e}")))?;
                Ok(ptr.into())
            } else {
                Ok(pt.const_null().into())
            }
        }
        BasicTypeEnum::IntType(it) => {
            if val.is_int_value() {
                let iv = val.into_int_value();
                if iv.get_type().get_bit_width() == it.get_bit_width() {
                    Ok(val)
                } else {
                    let is_signed = iv.get_type().get_bit_width() != 1;
                    let cast = cg
                        .builder
                        .build_int_cast_sign_flag(iv, it, is_signed, "cast_int")
                        .map_err(|e| stmt_err(format!("intcast failed: {e}")))?;
                    Ok(cast.into())
                }
            } else if val.is_pointer_value() {
                let iv = cg
                    .builder
                    .build_ptr_to_int(val.into_pointer_value(), it, "cast_pti")
                    .map_err(|e| stmt_err(format!("ptrtoint failed: {e}")))?;
                Ok(iv.into())
            } else {
                Ok(it.const_int(0, false).into())
            }
        }
        BasicTypeEnum::StructType(st) => {
            if val.is_struct_value() {
                Ok(val)
            } else {
                Ok(st.const_zero().into())
            }
        }
        _ => Ok(val),
    }
}
