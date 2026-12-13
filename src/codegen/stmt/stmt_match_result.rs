//! `Option` / `Result` arm compilation helpers for LLVM `vibe_check` statements.

use super::*;

/// Incoming PHI arm entry: `Some(val)` for an executed arm, `None` for a zero-typed fallthrough.
pub(crate) type MatchPhiIncoming<'ctx> = (
    Option<BasicValueEnum<'ctx>>,
    inkwell::basic_block::BasicBlock<'ctx>,
);

/// Shared context for compiling individual match arms.
pub(crate) struct MatchCompilationCtx<'a, 'ctx> {
    pub(crate) scrutinee_ty: Option<&'a HrType>,
    pub(crate) scrutinee_is_unmanaged_temp: bool,
    pub(crate) body: &'a [Stmt],
    pub(crate) all_arms: &'a [MatchArm],
    pub(crate) arm_idx: usize,
    pub(crate) function: FunctionValue<'ctx>,
    pub(crate) exit_bb: inkwell::basic_block::BasicBlock<'ctx>,
    pub(crate) collect_phi: bool,
    pub(crate) incoming: &'a mut Vec<MatchPhiIncoming<'ctx>>,
}

fn resolve_result_inner_type(scrutinee_ty: Option<&HrType>, expected_tag: u64) -> Option<HrType> {
    match scrutinee_ty? {
        HrType::Option(inner) if expected_tag >= 1 => Some(inner.as_ref().clone()),
        HrType::Result(ok, err) => {
            if expected_tag >= 1 {
                Some(ok.as_ref().clone())
            } else {
                Some(err.as_ref().clone())
            }
        }
        HrType::Generic(name, args) if name == "Option" && expected_tag >= 1 => {
            args.first().cloned()
        }
        HrType::Generic(name, args) if name == "Result" && args.len() == 2 => {
            if expected_tag >= 1 {
                Some(args[0].clone())
            } else {
                Some(args[1].clone())
            }
        }
        _ => None,
    }
}

fn is_crashout_struct_type(cg: &Codegen<'_>, hr_ty: Option<&HrType>) -> bool {
    let Some(ty) = hr_ty else {
        return false;
    };
    let resolved = super::super::expr::resolve_codegen_alias(cg, ty);
    let HrType::Named(sname) = resolved else {
        return false;
    };
    cg.crashout_types.contains(sname)
        || (!cg.current_namespace.is_empty()
            && cg
                .crashout_types
                .contains(&format!("hr_{}_{sname}", cg.current_namespace.join("_"))))
        || cg
            .crashout_types
            .iter()
            .any(|k| k.ends_with(&format!("_{sname}")))
}

/// Applies ownership metadata for a pattern-bound variable: `Crashout` structs stay `Owned`
/// (with optional `baggage_flag` when conditionally moved), whereas borrowed non-`Crashout`
/// bindings are marked `OwnershipState::Borrowed`.
pub(crate) fn apply_pattern_binding_ownership<'ctx>(
    cg: &mut Codegen<'ctx>,
    name: &str,
    resolved_ty: Option<&HrType>,
    default_borrowed: bool,
    function: FunctionValue<'ctx>,
) -> Result<bool, Vec<HrError>> {
    let is_crashout = is_crashout_struct_type(cg, resolved_ty);
    if is_crashout {
        if cg.cond_ghosted_vars.contains(name) {
            let flag_alloca = alloc_baggage_flag(cg, function, name)?;
            cg.builder
                .build_store(flag_alloca, cg.context.bool_type().const_int(1, false))
                .map_err(|e| stmt_err(format!("store crashout pattern baggage: {e}")))?;
            cg.baggage_flags.insert(name.to_string(), flag_alloca);
        }
    } else if default_borrowed {
        cg.static_ownership
            .insert(name.to_string(), OwnershipState::Borrowed);
    }
    Ok(is_crashout)
}

/// Compiles a match arm body either in value-yielding mode (`collect_phi == true`, preserving the
/// tail value without premature discarded-rvalue cleanup) or statement-discard mode.
pub(crate) fn compile_match_arm_body<'ctx>(
    cg: &mut Codegen<'ctx>,
    body: &[Stmt],
    collect_phi: bool,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let mut pre_arm_ownership = cg.static_ownership.clone();
    if let Some(arm_locals) = cg.scope_stack.last() {
        for local_name in arm_locals {
            pre_arm_ownership.remove(local_name);
        }
    }
    let res = if collect_phi {
        compile_value_stmts(cg, body, function)
    } else {
        let mut last_val = cg.i64_type().const_int(0, false).into();
        for stmt in body {
            if cg
                .builder
                .get_insert_block()
                .and_then(|b| b.get_terminator())
                .is_some()
            {
                break;
            }
            last_val = compile_stmt(cg, stmt, function)?;
        }
        Ok(last_val)
    };
    cg.restore_zero_iter_ownership(&pre_arm_ownership);
    res
}

/// Returns the LLVM `StructType` for any `HrType` whose value is heap-boxed when stored inside
/// an `i64` payload word (user `drip` structs, `mood` enums, and nested `Option`/`Result`).
pub(crate) fn lookup_boxed_aggregate_llvm_ty<'ctx>(
    cg: &Codegen<'ctx>,
    hr_ty: &HrType,
) -> Option<inkwell::types::StructType<'ctx>> {
    match super::super::expr::resolve_codegen_alias(cg, hr_ty) {
        HrType::Named(sname) => cg.lookup_struct_type(sname).or_else(|| {
            cg.is_enum(sname)
                .then(|| crate::codegen::enum_type_for(cg, sname))
        }),
        HrType::Option(_) | HrType::Result(_, _) => Some(super::super::expr::result_type(cg)),
        HrType::Generic(name, _) if name == "Option" || name == "Result" => {
            Some(super::super::expr::result_type(cg))
        }
        _ => None,
    }
}

/// Unboxes an `i64` word back into its LLVM `StructValue` (`drip` struct, `mood` enum, or nested
/// `Option`/`Result`) with a NULL-pointer guard returning `const_zero` when `raw == 0`.
pub(crate) fn unbox_struct_word_if_needed<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    hr_ty: &HrType,
    function: FunctionValue<'ctx>,
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    let Some(struct_ty) = lookup_boxed_aggregate_llvm_ty(cg, hr_ty) else {
        return Ok(None);
    };
    if !val.is_int_value() {
        return Ok(None);
    }
    let raw_i64 = val.into_int_value();
    let zero = raw_i64.get_type().const_int(0, false);
    let is_null = cg
        .builder
        .build_int_compare(IntPredicate::EQ, raw_i64, zero, "unbox_is_null")
        .map_err(|e| stmt_err(format!("unbox null cmp failed: {e}")))?;
    let null_bb = cg.context.append_basic_block(function, "unbox_null");
    let load_bb = cg.context.append_basic_block(function, "unbox_load");
    let merge_bb = cg.context.append_basic_block(function, "unbox_merge");
    cg.builder
        .build_conditional_branch(is_null, null_bb, load_bb)
        .map_err(|e| stmt_err(format!("unbox cond br failed: {e}")))?;

    cg.builder.position_at_end(null_bb);
    let zero_val: BasicValueEnum<'ctx> = struct_ty.const_zero().into();
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| stmt_err(format!("unbox null br failed: {e}")))?;

    cg.builder.position_at_end(load_bb);
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let ptr = cg
        .builder
        .build_int_to_ptr(raw_i64, ptr_ty, "unbox_struct_ptr")
        .map_err(|e| stmt_err(format!("unbox inttoptr failed: {e}")))?;
    let loaded = cg
        .builder
        .build_load(struct_ty, ptr, "unbox_struct_val")
        .map_err(|e| stmt_err(format!("unbox load failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| stmt_err(format!("unbox load br failed: {e}")))?;

    cg.builder.position_at_end(merge_bb);
    let phi = cg
        .builder
        .build_phi(struct_ty, "unbox_struct_res")
        .map_err(|e| stmt_err(format!("unbox phi failed: {e}")))?;
    phi.add_incoming(&[(&zero_val, null_bb), (&loaded, load_bb)]);
    Ok(Some(phi.as_basic_value()))
}

fn compile_result_arm_body<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrut_val: BasicValueEnum<'ctx>,
    inner_pattern: &Pattern,
    expected_tag: u64,
    body: &[Stmt],
    match_ctx: &mut MatchCompilationCtx<'_, 'ctx>,
) -> Result<(), Vec<HrError>> {
    let function = match_ctx.function;
    let exit_bb = match_ctx.exit_bb;
    let collect_phi = match_ctx.collect_phi;
    let scrutinee_ty = match_ctx.scrutinee_ty;
    cg.push_scope();
    match inner_pattern {
        Pattern::Ident(name) => {
            let mut payload = extract_payload(cg, scrut_val, expected_tag)?;
            let inner_hr_ty = resolve_result_inner_type(scrutinee_ty, expected_tag)
                .map(|t| super::super::expr::resolve_codegen_alias(cg, &t).clone());
            if let Some(ref ity) = inner_hr_ty {
                if let Some(unboxed) = unbox_struct_word_if_needed(cg, payload, ity, function)? {
                    payload = unboxed;
                } else if matches!(ity, HrType::Str | HrType::Ref(..) | HrType::RefMut(..))
                    && payload.is_int_value()
                {
                    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
                    payload = cg
                        .builder
                        .build_int_to_ptr(payload.into_int_value(), ptr_ty, "match_ptr")
                        .map_err(|e| stmt_err(format!("match ptr inttoptr failed: {e}")))?
                        .into();
                } else if matches!(ity, HrType::Float) {
                    let raw_i64 = if payload.is_pointer_value() {
                        cg.builder
                            .build_ptr_to_int(
                                payload.into_pointer_value(),
                                cg.i64_type(),
                                "match_f_p2i",
                            )
                            .map_err(|e| stmt_err(format!("match float ptrtoint failed: {e}")))?
                    } else {
                        payload.into_int_value()
                    };
                    payload = cg
                        .builder
                        .build_bit_cast(raw_i64, cg.context.f64_type(), "match_f64")
                        .map_err(|e| stmt_err(format!("match float bitcast failed: {e}")))?;
                } else if matches!(ity, HrType::Bool) {
                    let raw_i64 = if payload.is_pointer_value() {
                        cg.builder
                            .build_ptr_to_int(
                                payload.into_pointer_value(),
                                cg.i64_type(),
                                "match_b_p2i",
                            )
                            .map_err(|e| stmt_err(format!("match bool ptrtoint failed: {e}")))?
                    } else {
                        payload.into_int_value()
                    };
                    payload = cg
                        .builder
                        .build_int_compare(
                            IntPredicate::NE,
                            raw_i64,
                            cg.i64_type().const_int(0, false),
                            "match_bool",
                        )
                        .map_err(|e| stmt_err(format!("match bool cmp failed: {e}")))?
                        .into();
                } else if matches!(
                    ity,
                    HrType::Int
                        | HrType::Char
                        | HrType::Array(_)
                        | HrType::HashMap(..)
                        | HrType::Tuple(_)
                ) && payload.is_pointer_value()
                {
                    payload = cg
                        .builder
                        .build_ptr_to_int(payload.into_pointer_value(), cg.i64_type(), "match_int")
                        .map_err(|e| stmt_err(format!("match int ptrtoint failed: {e}")))?
                        .into();
                }
            }
            let is_str_binding =
                super::super::expr::is_c_string_value(cg, payload, inner_hr_ty.as_ref());
            let is_borrowed_collection = matches!(
                inner_hr_ty,
                Some(HrType::Array(_) | HrType::HashMap(..) | HrType::Tuple(_))
            );
            let unmanaged_str_temp = is_str_binding && match_ctx.scrutinee_is_unmanaged_temp;
            bind_variable(cg, name, payload, function)?;
            if let Some(ref ity) = inner_hr_ty {
                cg.var_hr_types.insert(name.to_string(), ity.clone());
            }
            apply_pattern_binding_ownership(
                cg,
                name,
                inner_hr_ty.as_ref(),
                is_borrowed_collection || collect_phi || (is_str_binding && !unmanaged_str_temp),
                function,
            )?;

            if unmanaged_str_temp && !collect_phi {
                let flag_name = format!("{}_baggage_flag", name);
                let flag_alloca =
                    cg.create_entry_alloca(function, &flag_name, cg.context.bool_type().into());

                let actual_tag = extract_tag(cg, scrut_val)?;
                let expected_owned_tag = if expected_tag == 0 { 0 } else { 2 };
                let flag_val = cg
                    .builder
                    .build_int_compare(
                        IntPredicate::EQ,
                        actual_tag,
                        cg.i64_type().const_int(expected_owned_tag, false),
                        "is_owned_str",
                    )
                    .map_err(|e| stmt_err(format!("ownership tag cmp: {e}")))?;

                cg.builder
                    .build_store(flag_alloca, flag_val)
                    .map_err(|e| stmt_err(format!("store baggage: {e}")))?;
                cg.baggage_flags.insert(name.to_string(), flag_alloca);
            }
        }
        Pattern::Wildcard => {}
        _ => {
            cg.scope_stack.pop();
            cg.pop_and_unwind_shadows();
            return Err(stmt_err(
                "Nested result/option patterns (e.g. bet(bet(x))) are not supported in compiled mode."
                    .to_string(),
            ));
        }
    }

    let last_val = compile_match_arm_body(cg, body, collect_phi, function)?;
    if let Some(arm_locals) = cg.scope_stack.pop() {
        if let Some(bb) = cg.builder.get_insert_block() {
            if bb.get_terminator().is_none() {
                emit_cleanups(cg, &arm_locals, function)?;
            }
        }
        cg.pop_and_unwind_shadows();
    }
    let current_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| stmt_err("missing insert block after result pattern arm".into()))?;
    if current_bb.get_terminator().is_none() {
        cg.builder
            .build_unconditional_branch(exit_bb)
            .map_err(|e| stmt_err(format!("result body br failed: {e}")))?;
        if collect_phi {
            match_ctx.incoming.push((Some(last_val), current_bb));
        }
    }
    Ok(())
}

/// Returns a deterministic fallthrough `false_bb` for the final arm of a `vibe_check`: when
/// `collect_phi` is true, branches to `exit_bb` and records a zero-typed incoming PHI predecessor
/// (never `unreachable`, keeping direct `parse -> jit_run` tests deterministic under `-O3`).
pub(crate) fn make_exhausted_false_bb<'ctx>(
    cg: &Codegen<'ctx>,
    function: FunctionValue<'ctx>,
    exit_bb: inkwell::basic_block::BasicBlock<'ctx>,
    collect_phi: bool,
    incoming: &mut Vec<MatchPhiIncoming<'ctx>>,
    label: &str,
) -> Result<inkwell::basic_block::BasicBlock<'ctx>, Vec<HrError>> {
    if !collect_phi {
        return Ok(exit_bb);
    }
    let saved = cg.builder.get_insert_block();
    let fallthrough_bb = cg.context.append_basic_block(function, label);
    cg.builder.position_at_end(fallthrough_bb);
    cg.builder
        .build_unconditional_branch(exit_bb)
        .map_err(|e| stmt_err(format!("match exhausted fallthrough br failed: {e}")))?;
    incoming.push((None, fallthrough_bb));
    if let Some(bb) = saved {
        cg.builder.position_at_end(bb);
    }
    Ok(fallthrough_bb)
}

/// Compiles a Result/Option pattern match (Ok/Err/Some/None with inner binding).
pub(crate) fn compile_result_pattern<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrut_val: BasicValueEnum<'ctx>,
    inner_pattern: &Pattern,
    expected_tag: u64,
    match_ctx: &mut MatchCompilationCtx<'_, 'ctx>,
) -> Result<(), Vec<HrError>> {
    let tag = extract_tag(cg, scrut_val)?;
    let tag_matches = if expected_tag >= 1 {
        cg.builder
            .build_int_compare(
                IntPredicate::SGE,
                tag,
                cg.i64_type().const_int(1, false),
                "tag_cmp",
            )
            .map_err(|e| stmt_err(format!("tag cmp failed: {e}")))?
    } else {
        cg.builder
            .build_int_compare(
                IntPredicate::SLE,
                tag,
                cg.i64_type().const_int(0, false),
                "tag_cmp",
            )
            .map_err(|e| stmt_err(format!("tag cmp failed: {e}")))?
    };

    let body_bb = cg.context.append_basic_block(
        match_ctx.function,
        &format!("result_arm_{}_body", match_ctx.arm_idx),
    );
    let false_bb = if match_ctx.arm_idx + 1 < match_ctx.all_arms.len() {
        cg.context.append_basic_block(
            match_ctx.function,
            &format!("result_arm_{}_next", match_ctx.arm_idx + 1),
        )
    } else {
        make_exhausted_false_bb(
            cg,
            match_ctx.function,
            match_ctx.exit_bb,
            match_ctx.collect_phi,
            match_ctx.incoming,
            "result_arm_exhausted",
        )?
    };

    cg.builder
        .build_conditional_branch(tag_matches, body_bb, false_bb)
        .map_err(|e| stmt_err(format!("result cond_br failed: {e}")))?;

    cg.builder.position_at_end(body_bb);
    let body_slice = match_ctx.body;
    compile_result_arm_body(
        cg,
        scrut_val,
        inner_pattern,
        expected_tag,
        body_slice,
        match_ctx,
    )?;

    if match_ctx.arm_idx + 1 < match_ctx.all_arms.len() {
        cg.builder.position_at_end(false_bb);
        let remaining = &match_ctx.all_arms[match_ctx.arm_idx + 1..];
        if remaining.len() == 1 {
            let next_arm = &remaining[0];
            let complementary = match (&next_arm.pattern, expected_tag >= 1) {
                (Pattern::Err(inner), true)
                    if matches!(**inner, Pattern::Ident(_) | Pattern::Wildcard) =>
                {
                    Some((inner.as_ref(), 0u64))
                }
                (Pattern::None, true) => Some((&Pattern::Wildcard, 0u64)),
                (Pattern::Ok(inner), false) | (Pattern::Some(inner), false)
                    if matches!(**inner, Pattern::Ident(_) | Pattern::Wildcard) =>
                {
                    Some((inner.as_ref(), 1u64))
                }
                _ => None,
            };
            if let Some((comp_inner, comp_tag)) = complementary {
                compile_result_arm_body(
                    cg,
                    scrut_val,
                    comp_inner,
                    comp_tag,
                    &next_arm.body,
                    match_ctx,
                )?;
                return Ok(());
            }
        }
        compile_match_remaining(
            cg,
            MatchScrutinee {
                val: scrut_val,
                ty: match_ctx.scrutinee_ty,
                is_unmanaged_temp: match_ctx.scrutinee_is_unmanaged_temp,
            },
            remaining,
            match_ctx.function,
            match_ctx.exit_bb,
            match_ctx.collect_phi,
            match_ctx.incoming,
        )?;
    }

    Ok(())
}

fn unpack_tuple_elem_word<'ctx>(
    cg: &Codegen<'ctx>,
    raw_i64: inkwell::values::IntValue<'ctx>,
    elem_hr_ty: Option<&HrType>,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let resolved = elem_hr_ty.map(|t| super::super::expr::resolve_codegen_alias(cg, t).clone());
    if let Some(ref ty) = resolved {
        if let Some(unboxed) = unbox_struct_word_if_needed(cg, raw_i64.into(), ty, function)? {
            return Ok(unboxed);
        }
    }
    match resolved.as_ref() {
        Some(HrType::Str | HrType::Ref(..) | HrType::RefMut(..)) => {
            let ptr_ty = cg.context.ptr_type(AddressSpace::default());
            Ok(cg
                .builder
                .build_int_to_ptr(raw_i64, ptr_ty, "tup_elem_ptr")
                .map_err(|e| stmt_err(format!("tuple elem inttoptr failed: {e}")))?
                .into())
        }
        Some(HrType::Float) => cg
            .builder
            .build_bit_cast(raw_i64, cg.context.f64_type(), "tup_elem_f64")
            .map_err(|e| stmt_err(format!("tuple elem f64 bitcast failed: {e}"))),
        Some(HrType::Bool) => Ok(cg
            .builder
            .build_int_compare(
                IntPredicate::NE,
                raw_i64,
                cg.i64_type().const_int(0, false),
                "tup_elem_bool",
            )
            .map_err(|e| stmt_err(format!("tuple elem bool cmp failed: {e}")))?
            .into()),
        _ => Ok(raw_i64.into()),
    }
}

/// Compiles a tuple destructuring pattern arm `(p0, p1, ...)` for LLVM `vibe_check`.
pub(crate) fn compile_tuple_pattern<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrut_val: BasicValueEnum<'ctx>,
    elems: &[Pattern],
    match_ctx: &mut MatchCompilationCtx<'_, 'ctx>,
) -> Result<(), Vec<HrError>> {
    let function = match_ctx.function;
    let resolved_scrut = match_ctx
        .scrutinee_ty
        .map(|t| super::super::expr::unwrap_ref_type(cg, t.clone()));
    let elem_tys: Vec<HrType> = match resolved_scrut {
        Some(HrType::Tuple(ts)) => ts,
        _ => Vec::new(),
    };
    let mut extracted = Vec::with_capacity(elems.len());
    let mut cond: Option<inkwell::values::IntValue<'ctx>> = None;
    for (idx, sub_pat) in elems.iter().enumerate() {
        let val = if scrut_val.is_struct_value() {
            let sv = scrut_val.into_struct_value();
            cg.builder
                .build_extract_value(sv, idx as u32, &format!("tup_pat_{idx}"))
                .map_err(|e| stmt_err(format!("tuple struct extract {idx} failed: {e}")))?
        } else {
            let tup_handle = super::super::coerce_to_i64(cg, scrut_val)?;
            let tuple_get_fn = cg
                .module
                .get_function("hr_tuple_get")
                .ok_or_else(|| stmt_err("hr_tuple_get not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(
                    tuple_get_fn,
                    &[
                        tup_handle.into(),
                        cg.i64_type().const_int(idx as u64, false).into(),
                    ],
                    &format!("tup_pat_{idx}"),
                )
                .map_err(|e| stmt_err(format!("hr_tuple_get in pattern failed: {e}")))?;
            let raw_i64 = call
                .try_as_basic_value()
                .basic()
                .map(|v| v.into_int_value())
                .unwrap_or_else(|| cg.i64_type().const_int(0, false));
            unpack_tuple_elem_word(cg, raw_i64, elem_tys.get(idx), function)?
        };
        if let Pattern::Literal(lit_expr) = sub_pat {
            let lit_val = compile_expr(cg, lit_expr, function)?;
            let eq = compile_pattern_eq(cg, val, lit_val)?;
            cond = Some(match cond {
                Some(prev) => cg
                    .builder
                    .build_and(prev, eq, "tup_pat_and")
                    .map_err(|e| stmt_err(format!("tuple pattern and failed: {e}")))?,
                None => eq,
            });
        }
        extracted.push(val);
    }

    let body_bb = cg
        .context
        .append_basic_block(function, &format!("tup_arm_{}_body", match_ctx.arm_idx));
    let false_bb = if match_ctx.arm_idx + 1 < match_ctx.all_arms.len() {
        cg.context
            .append_basic_block(function, &format!("tup_arm_{}_next", match_ctx.arm_idx + 1))
    } else {
        make_exhausted_false_bb(
            cg,
            match_ctx.function,
            match_ctx.exit_bb,
            match_ctx.collect_phi,
            match_ctx.incoming,
            "result_arm_exhausted",
        )?
    };

    if let Some(c) = cond {
        cg.builder
            .build_conditional_branch(c, body_bb, false_bb)
            .map_err(|e| stmt_err(format!("tuple cond_br failed: {e}")))?;
    } else {
        cg.builder
            .build_unconditional_branch(body_bb)
            .map_err(|e| stmt_err(format!("tuple br failed: {e}")))?;
    }

    cg.builder.position_at_end(body_bb);
    cg.push_scope();
    for (idx, (sub_pat, val)) in elems.iter().zip(extracted).enumerate() {
        if let Pattern::Ident(name) = sub_pat {
            bind_variable(cg, name, val, function)?;
            let resolved_et = elem_tys
                .get(idx)
                .map(|et| super::super::expr::resolve_codegen_alias(cg, et).clone());
            if let Some(ref et) = resolved_et {
                cg.var_hr_types.insert(name.clone(), et.clone());
            }
            apply_pattern_binding_ownership(cg, name, resolved_et.as_ref(), true, function)?;
        }
    }

    let last_val = compile_match_arm_body(cg, match_ctx.body, match_ctx.collect_phi, function)?;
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
        .ok_or_else(|| stmt_err("missing insert block after result pattern arm".into()))?;
    if current_bb.get_terminator().is_none() {
        cg.builder
            .build_unconditional_branch(match_ctx.exit_bb)
            .map_err(|e| stmt_err(format!("tuple body br failed: {e}")))?;
        if match_ctx.collect_phi {
            match_ctx.incoming.push((Some(last_val), current_bb));
        }
    }

    if cond.is_some() && match_ctx.arm_idx + 1 < match_ctx.all_arms.len() {
        cg.builder.position_at_end(false_bb);
        compile_match_remaining(
            cg,
            MatchScrutinee {
                val: scrut_val,
                ty: match_ctx.scrutinee_ty,
                is_unmanaged_temp: match_ctx.scrutinee_is_unmanaged_temp,
            },
            &match_ctx.all_arms[match_ctx.arm_idx + 1..],
            function,
            match_ctx.exit_bb,
            match_ctx.collect_phi,
            match_ctx.incoming,
        )?;
    }
    Ok(())
}

/// Compiles a `ReadIn` statement (`<<< target`).
///
/// Calls `hr_io_read_line()` to read a line from stdin (returns a `*mut c_char`),
/// then stores the pointer as the target variable. The variable is registered as a
/// mutable, owned string.
pub(crate) fn compile_read_in<'ctx>(
    cg: &mut Codegen<'ctx>,
    target: &str,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let read_fn = cg
        .module
        .get_function("hr_io_read_line")
        .ok_or_else(|| stmt_err("hr_io_read_line not declared".to_string()))?;

    let call_val = cg
        .builder
        .build_call(read_fn, &[], "read_line_call")
        .map_err(|e| stmt_err(format!("hr_io_read_line call failed: {e}")))?;

    let str_ptr = call_val
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| stmt_err("hr_io_read_line returned void".to_string()))?;

    let resolved = cg.resolve_var_name(target);
    if let Some(&existing_ptr) = cg.variables.get(&resolved) {
        if let Some(prev_ty) = cg.var_hr_types.get(&resolved).cloned() {
            if !crate::types::has_plot_armor(&prev_ty) {
                emit_single_cleanup(cg, &resolved, &prev_ty, function)?;
            }
        }
        let coerced = match cg.var_types.get(&resolved).copied() {
            Some(slot_ty) => coerce_value_to_type(cg, str_ptr, slot_ty)?,
            None => str_ptr,
        };
        cg.builder
            .build_store(existing_ptr, coerced)
            .map_err(|e| stmt_err(format!("ReadIn store failed: {e}")))?;
        cg.static_ownership
            .insert(resolved.clone(), OwnershipState::Owned);
        if let Some(&flag_ptr) = cg.baggage_flags.get(&resolved) {
            let one = cg.context.bool_type().const_int(1, false);
            cg.builder
                .build_store(flag_ptr, one)
                .map_err(|e| stmt_err(format!("ReadIn baggage store failed: {e}")))?;
        }
        return Ok(str_ptr);
    }

    let ptr_ty: BasicTypeEnum = cg.context.ptr_type(AddressSpace::default()).into();
    let alloca = cg.create_entry_alloca(function, target, ptr_ty);
    cg.builder
        .build_store(alloca, str_ptr)
        .map_err(|e| stmt_err(format!("ReadIn store failed: {e}")))?;
    cg.record_scoped_binding(
        target.to_string(),
        alloca,
        ptr_ty,
        Some(HrType::Str),
        OwnershipState::Owned,
        true,
    );
    if cg.cond_ghosted_vars.contains(target) {
        let flag_name = format!("{target}_baggage_flag");
        let flag_alloca =
            cg.create_entry_alloca(function, &flag_name, cg.context.bool_type().into());
        let one = cg.context.bool_type().const_int(1, false);
        cg.builder
            .build_store(flag_alloca, one)
            .map_err(|e| stmt_err(format!("ReadIn baggage init failed: {e}")))?;
        cg.baggage_flags.insert(target.to_string(), flag_alloca);
    }
    Ok(str_ptr)
}
