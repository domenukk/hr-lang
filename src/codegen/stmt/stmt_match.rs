//! Match (`vibe_check`) statement and expression code generation for LLVM.

use super::*;

/// Scrutinee value, optional inferred HR type, and temp-ownership flag passed across match arms.
#[derive(Clone, Copy)]
pub(crate) struct MatchScrutinee<'a, 'ctx> {
    pub(crate) val: BasicValueEnum<'ctx>,
    pub(crate) ty: Option<&'a HrType>,
    pub(crate) is_unmanaged_temp: bool,
}

/// Compiles a match/vibe_check statement.
pub(crate) fn compile_match<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrutinee: &Expr,
    arms: &[MatchArm],
    collect_phi: bool,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let scrutinee_ty = crate::codegen::expr::infer_hr_type(cg, scrutinee);
    let scrut_val = compile_expr(cg, scrutinee, function)?;
    let scrutinee_is_temp = !matches!(
        scrutinee,
        Expr::Ident { .. }
            | Expr::FieldAccess { .. }
            | Expr::Index { .. }
            | Expr::Deref { .. }
            | Expr::Ref { .. }
            | Expr::RefMut { .. }
    );
    let manage_temp_result = scrutinee_is_temp
        && scrut_val.is_struct_value()
        && scrutinee_ty
            .as_ref()
            .is_some_and(|t| result_or_option_str_err(cg, t).is_some());
    let scrutinee_is_unmanaged_temp = scrutinee_is_temp && scrutinee_ty.is_none();

    if manage_temp_result {
        cg.push_scope();
        let tmp_name = format!("__match_scrut_{}", cg.get_unique_id());
        bind_variable(cg, &tmp_name, scrut_val, function)?;
        if let Some(ref st) = scrutinee_ty {
            cg.var_hr_types.insert(tmp_name, st.clone());
        }
    }

    let exit_bb = cg.context.append_basic_block(function, "match_exit");
    let mut incoming = Vec::new();
    let scrut = MatchScrutinee {
        val: scrut_val,
        ty: scrutinee_ty.as_ref(),
        is_unmanaged_temp: scrutinee_is_unmanaged_temp,
    };

    if !arms.is_empty() {
        let entry_test_bb = cg.context.append_basic_block(function, "arm_0_test");
        if cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_none()
        {
            cg.builder
                .build_unconditional_branch(entry_test_bb)
                .map_err(|e| stmt_err(format!("match arm br failed: {e}")))?;
        }
        cg.builder.position_at_end(entry_test_bb);
        compile_match_remaining(
            cg,
            scrut,
            arms,
            function,
            exit_bb,
            collect_phi,
            &mut incoming,
        )?;
    }

    if cg.builder.get_insert_block() != Some(exit_bb) {
        if cg
            .builder
            .get_insert_block()
            .and_then(|b| b.get_terminator())
            .is_none()
        {
            cg.builder
                .build_unconditional_branch(exit_bb)
                .map_err(|e| stmt_err(format!("match fallthrough br failed: {e}")))?;
        }
        cg.builder.position_at_end(exit_bb);
    }

    // Build PHI at the top of `exit_bb` before emitting outer temp-scrutinee cleanup calls.
    let result = build_phi_or_default(cg, collect_phi, incoming)?;
    if manage_temp_result {
        if let Some(outer_locals) = cg.scope_stack.pop() {
            if exit_bb.get_terminator().is_none() {
                emit_cleanups(cg, &outer_locals, function)?;
            }
            cg.pop_and_unwind_shadows();
        }
    }
    Ok(result)
}

/// Helper to build a PHI node (substituting `first_ty.const_zero()` for non-exhaustive fallthrough
/// edges) or return a default value.
pub(crate) fn build_phi_or_default<'ctx>(
    cg: &Codegen<'ctx>,
    collect_phi: bool,
    incoming: Vec<MatchPhiIncoming<'ctx>>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if collect_phi && !incoming.is_empty() {
        let Some(first_ty) = incoming.iter().find_map(|(v, _)| v.map(|x| x.get_type())) else {
            return Ok(cg.i64_type().const_int(0, false).into());
        };
        let all_same = incoming
            .iter()
            .all(|(opt_v, _)| opt_v.is_none_or(|v| v.get_type() == first_ty));
        if all_same {
            let zero_val = first_ty.const_zero();
            let resolved: Vec<(BasicValueEnum<'ctx>, inkwell::basic_block::BasicBlock<'ctx>)> =
                incoming
                    .into_iter()
                    .map(|(opt_v, bb)| {
                        let resolved_v = match opt_v {
                            Some(v) => v,
                            None => zero_val,
                        };
                        (resolved_v, bb)
                    })
                    .collect();
            let phi = cg
                .builder
                .build_phi(first_ty, "match_result")
                .map_err(|e| stmt_err(format!("match phi creation failed: {e}")))?;
            let phi_entries: Vec<(&dyn inkwell::values::BasicValue<'ctx>, _)> = resolved
                .iter()
                .map(|(val, bb)| (val as &dyn inkwell::values::BasicValue<'ctx>, *bb))
                .collect();
            phi.add_incoming(&phi_entries);
            return Ok(phi.as_basic_value());
        }
    }
    Ok(cg.i64_type().const_int(0, false).into())
}

/// Compiles remaining match arms recursively.
pub(crate) fn compile_match_remaining<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrut: MatchScrutinee<'_, 'ctx>,
    arms: &[MatchArm],
    function: FunctionValue<'ctx>,
    exit_bb: inkwell::basic_block::BasicBlock<'ctx>,
    collect_phi: bool,
    incoming: &mut Vec<MatchPhiIncoming<'ctx>>,
) -> Result<(), Vec<HrError>> {
    for (i, arm) in arms.iter().enumerate() {
        match &arm.pattern {
            Pattern::Wildcard => {
                let arm_body_bb = cg
                    .context
                    .append_basic_block(function, &format!("rem_arm_{i}_body"));
                cg.builder
                    .build_unconditional_branch(arm_body_bb)
                    .map_err(|e| stmt_err(format!("wildcard br failed: {e}")))?;
                cg.builder.position_at_end(arm_body_bb);
                let last_val = compile_match_arm_body(cg, &arm.body, collect_phi, function)?;
                let current_bb = cg
                    .builder
                    .get_insert_block()
                    .ok_or_else(|| stmt_err("missing insert block after wildcard arm".into()))?;
                if current_bb.get_terminator().is_none() {
                    cg.builder
                        .build_unconditional_branch(exit_bb)
                        .map_err(|e| stmt_err(format!("wildcard body br failed: {e}")))?;
                    if collect_phi {
                        incoming.push((Some(last_val), current_bb));
                    }
                }
                return Ok(());
            }
            Pattern::Ident(name) => {
                let arm_body_bb = cg
                    .context
                    .append_basic_block(function, &format!("rem_arm_{i}_body"));
                cg.builder
                    .build_unconditional_branch(arm_body_bb)
                    .map_err(|e| stmt_err(format!("ident br failed: {e}")))?;
                cg.builder.position_at_end(arm_body_bb);
                cg.push_scope();
                bind_variable(cg, name, scrut.val, function)?;
                if let Some(st) = scrut.ty {
                    cg.var_hr_types.insert(name.clone(), st.clone());
                }
                cg.static_ownership
                    .insert(name.clone(), OwnershipState::Borrowed);
                let last_val = compile_match_arm_body(cg, &arm.body, collect_phi, function)?;
                if let Some(arm_locals) = cg.scope_stack.pop() {
                    if let Some(cur) = cg.builder.get_insert_block() {
                        if cur.get_terminator().is_none() {
                            emit_cleanups(cg, &arm_locals, function)?;
                        }
                    }
                    cg.pop_and_unwind_shadows();
                }
                let current_bb = cg
                    .builder
                    .get_insert_block()
                    .ok_or_else(|| stmt_err("missing insert block after ident arm".into()))?;
                if current_bb.get_terminator().is_none() {
                    cg.builder
                        .build_unconditional_branch(exit_bb)
                        .map_err(|e| stmt_err(format!("ident body br failed: {e}")))?;
                    if collect_phi {
                        incoming.push((Some(last_val), current_bb));
                    }
                }
                return Ok(());
            }
            Pattern::Literal(lit_expr) => {
                let arm_body_bb = cg
                    .context
                    .append_basic_block(function, &format!("rem_arm_{i}_body"));
                let lit_val = compile_expr(cg, lit_expr, function)?;
                let matches = compile_pattern_eq(cg, scrut.val, lit_val)?;
                let false_bb = if i + 1 < arms.len() {
                    cg.context
                        .append_basic_block(function, &format!("rem_arm_{}_next", i + 1))
                } else {
                    make_exhausted_false_bb(
                        cg,
                        function,
                        exit_bb,
                        collect_phi,
                        incoming,
                        "rem_lit_exhausted",
                    )?
                };
                cg.builder
                    .build_conditional_branch(matches, arm_body_bb, false_bb)
                    .map_err(|e| stmt_err(format!("literal cond_br failed: {e}")))?;

                cg.builder.position_at_end(arm_body_bb);
                let last_val = compile_match_arm_body(cg, &arm.body, collect_phi, function)?;
                let current_bb = cg
                    .builder
                    .get_insert_block()
                    .ok_or_else(|| stmt_err("missing insert block after literal arm".into()))?;
                if current_bb.get_terminator().is_none() {
                    cg.builder
                        .build_unconditional_branch(exit_bb)
                        .map_err(|e| stmt_err(format!("literal body br failed: {e}")))?;
                    if collect_phi {
                        incoming.push((Some(last_val), current_bb));
                    }
                }

                if i + 1 < arms.len() {
                    cg.builder.position_at_end(false_bb);
                }
            }
            Pattern::Ok(inner) | Pattern::Some(inner) => {
                let mut mctx = MatchCompilationCtx {
                    scrutinee_ty: scrut.ty,
                    scrutinee_is_unmanaged_temp: scrut.is_unmanaged_temp,
                    body: &arm.body,
                    all_arms: arms,
                    arm_idx: i,
                    function,
                    exit_bb,
                    collect_phi,
                    incoming,
                };
                compile_result_pattern(cg, scrut.val, inner, 1, &mut mctx)?;
                return Ok(());
            }
            Pattern::Err(inner) => {
                let mut mctx = MatchCompilationCtx {
                    scrutinee_ty: scrut.ty,
                    scrutinee_is_unmanaged_temp: scrut.is_unmanaged_temp,
                    body: &arm.body,
                    all_arms: arms,
                    arm_idx: i,
                    function,
                    exit_bb,
                    collect_phi,
                    incoming,
                };
                compile_result_pattern(cg, scrut.val, inner, 0, &mut mctx)?;
                return Ok(());
            }
            Pattern::None => {
                let mut mctx = MatchCompilationCtx {
                    scrutinee_ty: scrut.ty,
                    scrutinee_is_unmanaged_temp: scrut.is_unmanaged_temp,
                    body: &arm.body,
                    all_arms: arms,
                    arm_idx: i,
                    function,
                    exit_bb,
                    collect_phi,
                    incoming,
                };
                compile_result_pattern(cg, scrut.val, &Pattern::Wildcard, 0, &mut mctx)?;
                return Ok(());
            }
            Pattern::Tuple(elems) => {
                let mut mctx = MatchCompilationCtx {
                    scrutinee_ty: scrut.ty,
                    scrutinee_is_unmanaged_temp: scrut.is_unmanaged_temp,
                    body: &arm.body,
                    all_arms: arms,
                    arm_idx: i,
                    function,
                    exit_bb,
                    collect_phi,
                    incoming,
                };
                compile_tuple_pattern(cg, scrut.val, elems, &mut mctx)?;
                return Ok(());
            }
            Pattern::Struct { path, fields, .. } => {
                let mut mctx = MatchCompilationCtx {
                    scrutinee_ty: scrut.ty,
                    scrutinee_is_unmanaged_temp: scrut.is_unmanaged_temp,
                    body: &arm.body,
                    all_arms: arms,
                    arm_idx: i,
                    function,
                    exit_bb,
                    collect_phi,
                    incoming,
                };
                compile_struct_pattern(cg, scrut.val, path, fields, &mut mctx)?;
                return Ok(());
            }
            Pattern::Variant { path, bindings } => {
                let (enum_name, expected_tag, fields) = cg
                    .find_variant(path)
                    .ok_or_else(|| stmt_err(format!("Variant '{}' not found", path.join("::"))))?;
                let inline_scalar = cg.inline_scalar_enum_arity(&enum_name);
                let mut mctx = MatchCompilationCtx {
                    scrutinee_ty: scrut.ty,
                    scrutinee_is_unmanaged_temp: scrut.is_unmanaged_temp,
                    body: &arm.body,
                    all_arms: arms,
                    arm_idx: i,
                    function,
                    exit_bb,
                    collect_phi,
                    incoming,
                };
                compile_enum_variant_pattern(
                    cg,
                    scrut.val,
                    expected_tag as u64,
                    &fields,
                    inline_scalar,
                    bindings,
                    &mut mctx,
                )?;
                return Ok(());
            }
        }
    }
    Ok(())
}
