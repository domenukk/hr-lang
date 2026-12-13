//! Struct pattern (`Type {| field: pat, shorthand |}`) compilation for LLVM `vibe_check`.

use inkwell::{
    values::{BasicValueEnum, FunctionValue, IntValue, StructValue},
    IntPredicate,
};

use super::*;

pub(crate) fn bind_enum_variant_fields<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrut_val: BasicValueEnum<'ctx>,
    fields: &[HrType],
    inline_arity: Option<usize>,
    bindings: &[Pattern],
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    if fields.is_empty() {
        return Ok(());
    }
    let scrut_sv = scrut_val.into_struct_value();
    if matches!(inline_arity, Some(2 | 3)) {
        for (j, binding) in bindings.iter().enumerate() {
            match binding {
                Pattern::Ident(name) => {
                    let raw_word = cg
                        .builder
                        .build_extract_value(scrut_sv, (1 + j) as u32, &format!("inline_enum_f{j}"))
                        .map_err(|e| stmt_err(format!("extract inline enum field {j}: {e}")))?
                        .into_int_value();
                    let resolved_fty =
                        super::super::expr::resolve_codegen_alias(cg, &fields[j]).clone();
                    let field_val = super::super::expr::unpack_llvm_word_value(
                        cg,
                        raw_word,
                        Some(&resolved_fty),
                    )?;
                    bind_variable(cg, name, field_val, function)?;
                    cg.var_hr_types.insert(name.to_string(), resolved_fty);
                    cg.static_ownership
                        .insert(name.to_string(), OwnershipState::Borrowed);
                }
                Pattern::Wildcard => {}
                _ => {
                    return Err(stmt_err(
                        "Nested patterns inside enum variants are not supported yet".to_string(),
                    ));
                }
            }
        }
        return Ok(());
    }
    let payload_ptr = cg
        .builder
        .build_extract_value(scrut_sv, 1, "payload")
        .map_err(|e| stmt_err(format!("extract payload pointer failed: {e}")))?
        .into_pointer_value();
    if inline_arity.is_some() && fields.len() == 1 {
        match bindings.first() {
            Some(Pattern::Ident(name)) => {
                let raw_word = cg
                    .builder
                    .build_ptr_to_int(payload_ptr, cg.i64_type(), "inline_enum_word")
                    .map_err(|e| stmt_err(format!("inline enum ptrtoint failed: {e}")))?;
                let resolved_fty =
                    super::super::expr::resolve_codegen_alias(cg, &fields[0]).clone();
                let field_val =
                    super::super::expr::unpack_llvm_word_value(cg, raw_word, Some(&resolved_fty))?;
                bind_variable(cg, name, field_val, function)?;
                cg.var_hr_types.insert(name.to_string(), resolved_fty);
                cg.static_ownership
                    .insert(name.to_string(), OwnershipState::Borrowed);
            }
            Some(Pattern::Wildcard) | None => {}
            Some(_) => {
                return Err(stmt_err(
                    "Nested patterns inside enum variants are not supported yet".to_string(),
                ));
            }
        }
        return Ok(());
    }
    let field_tys: Vec<BasicTypeEnum<'ctx>> =
        fields.iter().map(|t| hr_type_to_llvm(cg, t)).collect();
    let payload_struct_ty = cg.context.struct_type(&field_tys, false);
    for (j, binding) in bindings.iter().enumerate() {
        match binding {
            Pattern::Ident(name) => {
                let field_ptr = cg
                    .builder
                    .build_struct_gep(
                        payload_struct_ty,
                        payload_ptr,
                        j as u32,
                        &format!("field_{j}_gep"),
                    )
                    .map_err(|e| stmt_err(format!("GEP to payload field {j} failed: {e}")))?;
                let field_val = cg
                    .builder
                    .build_load(field_tys[j], field_ptr, &format!("field_{j}_val"))
                    .map_err(|e| stmt_err(format!("load payload field {j} failed: {e}")))?;
                bind_variable(cg, name, field_val, function)?;
                let resolved_fty =
                    super::super::expr::resolve_codegen_alias(cg, &fields[j]).clone();
                cg.var_hr_types
                    .insert(name.to_string(), resolved_fty.clone());
                apply_pattern_binding_ownership(cg, name, Some(&resolved_fty), true, function)?;
            }
            Pattern::Wildcard => {}
            _ => {
                return Err(stmt_err(
                    "Nested patterns inside enum variants are not supported yet".to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Compiles a `Pattern::Struct` arm by matching named fields (never positional) and
/// binding extracted field values into the arm scope.
pub(crate) fn compile_struct_pattern<'ctx>(
    cg: &mut Codegen<'ctx>,
    scrut_val: BasicValueEnum<'ctx>,
    path: &[String],
    pat_fields: &[(String, Pattern)],
    match_ctx: &mut MatchCompilationCtx<'_, 'ctx>,
) -> Result<(), Vec<HrError>> {
    let function = match_ctx.function;
    let exit_bb = match_ctx.exit_bb;
    let collect_phi = match_ctx.collect_phi;

    let raw_name = path.join("::");
    let canonical = cg
        .lookup_struct_canonical_name(&raw_name)
        .or_else(|| {
            match_ctx.scrutinee_ty.and_then(|ty| {
                let mut r = super::super::expr::resolve_codegen_alias(cg, ty);
                while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = r {
                    r = super::super::expr::resolve_codegen_alias(cg, inner);
                }
                match r {
                    HrType::Named(n) => cg.lookup_struct_canonical_name(n),
                    _ => None,
                }
            })
        })
        .ok_or_else(|| stmt_err(format!("Struct '{raw_name}' not found in vibe_check")))?;

    let struct_ty = *cg
        .struct_types
        .get(&canonical)
        .ok_or_else(|| stmt_err(format!("Struct type '{canonical}' not declared")))?;
    let field_offsets = cg
        .struct_field_offsets
        .get(&canonical)
        .cloned()
        .ok_or_else(|| stmt_err(format!("Field offsets for '{canonical}' not found")))?;
    let field_types = cg
        .struct_field_types
        .get(&canonical)
        .cloned()
        .unwrap_or_else(Default::default);

    let sv: StructValue<'ctx> = if scrut_val.is_struct_value() {
        scrut_val.into_struct_value()
    } else if scrut_val.is_pointer_value() {
        cg.builder
            .build_load(struct_ty, scrut_val.into_pointer_value(), "struct_pat_load")
            .map_err(|e| stmt_err(format!("struct pattern load failed: {e}")))?
            .into_struct_value()
    } else {
        return Err(stmt_err(format!(
            "Cannot match struct pattern '{raw_name}' against non-struct LLVM value"
        )));
    };

    let mut extracted: Vec<(BasicValueEnum<'ctx>, Option<HrType>, &Pattern)> =
        Vec::with_capacity(pat_fields.len());
    for (fname, fpat) in pat_fields {
        let &offset = field_offsets.get(fname).ok_or_else(|| {
            stmt_err(format!(
                "Struct '{canonical}' has no field '{fname}' in vibe_check pattern"
            ))
        })?;
        let fval = cg
            .builder
            .build_extract_value(sv, offset, &format!("pat_{fname}"))
            .map_err(|e| stmt_err(format!("struct pattern extract '{fname}' failed: {e}")))?;
        let fty = field_types
            .get(fname)
            .map(|t| super::super::expr::resolve_codegen_alias(cg, t).clone());
        extracted.push((fval, fty, fpat));
    }

    let mut combined_cond: Option<IntValue<'ctx>> = None;
    for (fval, fty, fpat) in &extracted {
        if let Some(cond) = emit_struct_subpattern_cond(cg, *fval, fty.as_ref(), fpat)? {
            combined_cond = Some(match combined_cond {
                Some(prev) => cg
                    .builder
                    .build_and(prev, cond, "struct_pat_and")
                    .map_err(|e| stmt_err(format!("struct pattern and failed: {e}")))?,
                None => cond,
            });
        }
    }

    let body_bb = cg.context.append_basic_block(function, "struct_pat_body");
    let has_remaining = match_ctx.arm_idx + 1 < match_ctx.all_arms.len();
    let next_bb = if combined_cond.is_some() {
        if has_remaining {
            Some(cg.context.append_basic_block(function, "struct_pat_next"))
        } else {
            Some(exit_bb)
        }
    } else {
        None
    };

    if let (Some(cond), Some(miss_bb)) = (combined_cond, next_bb) {
        cg.builder
            .build_conditional_branch(cond, body_bb, miss_bb)
            .map_err(|e| stmt_err(format!("struct pattern cond br failed: {e}")))?;
    } else {
        cg.builder
            .build_unconditional_branch(body_bb)
            .map_err(|e| stmt_err(format!("struct pattern br failed: {e}")))?;
    }

    cg.builder.position_at_end(body_bb);
    cg.push_scope();
    for (fval, fty, fpat) in &extracted {
        bind_struct_subpattern(cg, *fval, fty.as_ref(), fpat, function)?;
    }
    let last_val = compile_match_arm_body(cg, match_ctx.body, collect_phi, function)?;
    if let Some(arm_locals) = cg.scope_stack.pop() {
        if let Some(bb) = cg.builder.get_insert_block() {
            if bb.get_terminator().is_none() {
                emit_cleanups(cg, &arm_locals, function)?;
            }
        }
        cg.pop_and_unwind_shadows();
    }
    let cur_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| stmt_err("missing insert block after struct pattern body".into()))?;
    if cur_bb.get_terminator().is_none() {
        cg.builder
            .build_unconditional_branch(exit_bb)
            .map_err(|e| stmt_err(format!("struct pattern exit br failed: {e}")))?;
        if collect_phi {
            match_ctx.incoming.push((Some(last_val), cur_bb));
        }
    }

    if let Some(miss_bb) = next_bb {
        if has_remaining {
            cg.builder.position_at_end(miss_bb);
            compile_match_remaining(
                cg,
                MatchScrutinee {
                    val: scrut_val,
                    ty: match_ctx.scrutinee_ty,
                    is_unmanaged_temp: match_ctx.scrutinee_is_unmanaged_temp,
                },
                &match_ctx.all_arms[match_ctx.arm_idx + 1..],
                function,
                exit_bb,
                collect_phi,
                match_ctx.incoming,
            )?;
            let after_bb = cg.builder.get_insert_block().ok_or_else(|| {
                stmt_err("missing insert block after remaining struct pattern arms".into())
            })?;
            if after_bb.get_terminator().is_none() {
                cg.builder
                    .build_unconditional_branch(exit_bb)
                    .map_err(|e| stmt_err(format!("struct pattern fallthrough br failed: {e}")))?;
                if collect_phi {
                    match_ctx.incoming.push((None, after_bb));
                }
            }
        } else if collect_phi {
            match_ctx.incoming.push((None, miss_bb));
        }
    }
    Ok(())
}

fn emit_struct_subpattern_cond<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    hr_ty: Option<&HrType>,
    pat: &Pattern,
) -> Result<Option<IntValue<'ctx>>, Vec<HrError>> {
    match pat {
        Pattern::Wildcard => Ok(None),
        Pattern::Ident(name) => {
            if name.bytes().next().is_some_and(|b| b.is_ascii_uppercase()) {
                if let Some((_, tag, fields)) = cg.find_variant(std::slice::from_ref(name)) {
                    if fields.is_empty() {
                        let actual_tag = if val.is_struct_value() {
                            cg.builder
                                .build_extract_value(val.into_struct_value(), 0, "pat_enum_tag")
                                .map_err(|e| stmt_err(format!("extract enum tag: {e}")))?
                                .into_int_value()
                        } else {
                            super::super::expr::coerce_to_i64(cg, val)?
                        };
                        let cmp = cg
                            .builder
                            .build_int_compare(
                                IntPredicate::EQ,
                                actual_tag,
                                actual_tag.get_type().const_int(tag as u64, false),
                                "pat_unit_cmp",
                            )
                            .map_err(|e| stmt_err(format!("unit variant cmp: {e}")))?;
                        return Ok(Some(cmp));
                    }
                }
            }
            Ok(None)
        }
        Pattern::Literal(Expr::IntLit { value, .. }) => {
            let iv = super::super::expr::coerce_to_i64(cg, val)?;
            let cmp = cg
                .builder
                .build_int_compare(
                    IntPredicate::EQ,
                    iv,
                    cg.i64_type().const_int(*value as u64, true),
                    "pat_int_eq",
                )
                .map_err(|e| stmt_err(format!("struct pat int cmp: {e}")))?;
            Ok(Some(cmp))
        }
        Pattern::Literal(Expr::CharLit { value, .. }) => {
            let iv = super::super::expr::coerce_to_i64(cg, val)?;
            let cmp = cg
                .builder
                .build_int_compare(
                    IntPredicate::EQ,
                    iv,
                    cg.i64_type().const_int(*value as u64, false),
                    "pat_char_eq",
                )
                .map_err(|e| stmt_err(format!("struct pat char cmp: {e}")))?;
            Ok(Some(cmp))
        }
        Pattern::Literal(Expr::BoolLit { value, .. }) => {
            let bv = if val.is_int_value() && val.into_int_value().get_type().get_bit_width() == 1 {
                val.into_int_value()
            } else {
                let iv = super::super::expr::coerce_to_i64(cg, val)?;
                cg.builder
                    .build_int_compare(
                        IntPredicate::NE,
                        iv,
                        cg.i64_type().const_int(0, false),
                        "pat_to_bool",
                    )
                    .map_err(|e| stmt_err(format!("struct pat bool conv: {e}")))?
            };
            let cmp = cg
                .builder
                .build_int_compare(
                    IntPredicate::EQ,
                    bv,
                    cg.bool_type().const_int(u64::from(*value), false),
                    "pat_bool_eq",
                )
                .map_err(|e| stmt_err(format!("struct pat bool cmp: {e}")))?;
            Ok(Some(cmp))
        }
        Pattern::Literal(Expr::StringLit { value, .. }) => {
            let eq_fn = cg
                .module
                .get_function("hr_str_eq")
                .ok_or_else(|| stmt_err("hr_str_eq not declared".to_string()))?;
            let pat_lit = super::super::expr::compile_string_lit(cg, value)?;
            let call = cg
                .builder
                .build_call(eq_fn, &[val.into(), pat_lit.into()], "pat_str_eq")
                .map_err(|e| stmt_err(format!("struct pat str eq: {e}")))?;
            let eq_i64 = call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
                .into_int_value();
            let cmp = cg
                .builder
                .build_int_compare(
                    IntPredicate::NE,
                    eq_i64,
                    cg.i64_type().const_int(0, false),
                    "pat_str_ne0",
                )
                .map_err(|e| stmt_err(format!("struct pat str ne0: {e}")))?;
            Ok(Some(cmp))
        }
        Pattern::Struct { path, fields, .. } => {
            let sname = cg
                .lookup_struct_canonical_name(&path.join("::"))
                .ok_or_else(|| {
                    stmt_err(format!("Nested struct '{}' not found", path.join("::")))
                })?;
            let offsets = cg
                .struct_field_offsets
                .get(&sname)
                .cloned()
                .ok_or_else(|| stmt_err(format!("Offsets for '{sname}' missing")))?;
            let ftypes = cg
                .struct_field_types
                .get(&sname)
                .cloned()
                .unwrap_or_else(Default::default);
            let sv = val.into_struct_value();
            let mut combined: Option<IntValue<'ctx>> = None;
            for (fname, sub_pat) in fields {
                let &off = offsets
                    .get(fname)
                    .ok_or_else(|| stmt_err(format!("Missing field '{fname}' on '{sname}'")))?;
                let fv = cg
                    .builder
                    .build_extract_value(sv, off, &format!("nested_{fname}"))
                    .map_err(|e| stmt_err(format!("nested struct extract: {e}")))?;
                let fty = ftypes
                    .get(fname)
                    .map(|t| super::super::expr::resolve_codegen_alias(cg, t).clone());
                if let Some(c) = emit_struct_subpattern_cond(cg, fv, fty.as_ref(), sub_pat)? {
                    combined = Some(match combined {
                        Some(prev) => cg
                            .builder
                            .build_and(prev, c, "nested_struct_and")
                            .map_err(|e| stmt_err(format!("nested struct and: {e}")))?,
                        None => c,
                    });
                }
            }
            Ok(combined)
        }
        Pattern::Tuple(elems) => {
            let elem_tys: &[HrType] = match hr_ty {
                Some(HrType::Tuple(ts)) => ts.as_slice(),
                _ => &[],
            };
            let tup_handle = super::super::expr::coerce_to_i64(cg, val)?;
            let get_fn = cg
                .module
                .get_function("hr_tuple_get")
                .ok_or_else(|| stmt_err("hr_tuple_get not declared".to_string()))?;
            let mut combined: Option<IntValue<'ctx>> = None;
            for (idx, sub_pat) in elems.iter().enumerate() {
                let call = cg
                    .builder
                    .build_call(
                        get_fn,
                        &[
                            tup_handle.into(),
                            cg.i64_type().const_int(idx as u64, false).into(),
                        ],
                        "pat_tup_elem",
                    )
                    .map_err(|e| stmt_err(format!("hr_tuple_get: {e}")))?;
                let elem_v = call
                    .try_as_basic_value()
                    .basic()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
                if let Some(c) =
                    emit_struct_subpattern_cond(cg, elem_v, elem_tys.get(idx), sub_pat)?
                {
                    combined = Some(match combined {
                        Some(prev) => cg
                            .builder
                            .build_and(prev, c, "nested_tup_and")
                            .map_err(|e| stmt_err(format!("nested tup and: {e}")))?,
                        None => c,
                    });
                }
            }
            Ok(combined)
        }
        other => Err(stmt_err(format!(
            "Unsupported sub-pattern '{other}' inside struct pattern in LLVM codegen"
        ))),
    }
}

fn bind_struct_subpattern<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    hr_ty: Option<&HrType>,
    pat: &Pattern,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    match pat {
        Pattern::Wildcard | Pattern::Literal(_) => Ok(()),
        Pattern::Ident(name) => {
            if name.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
                && cg
                    .find_variant(std::slice::from_ref(name))
                    .is_some_and(|(_, _, fs)| fs.is_empty())
            {
                return Ok(());
            }
            bind_variable(cg, name, val, function)?;
            if let Some(ty) = hr_ty {
                cg.var_hr_types.insert(name.clone(), ty.clone());
            }
            apply_pattern_binding_ownership(cg, name, hr_ty, true, function)?;
            Ok(())
        }
        Pattern::Struct { path, fields, .. } => {
            let sname = cg
                .lookup_struct_canonical_name(&path.join("::"))
                .ok_or_else(|| {
                    stmt_err(format!("Nested struct '{}' not found", path.join("::")))
                })?;
            let offsets = cg
                .struct_field_offsets
                .get(&sname)
                .cloned()
                .ok_or_else(|| stmt_err(format!("Offsets for '{sname}' missing")))?;
            let ftypes = cg
                .struct_field_types
                .get(&sname)
                .cloned()
                .unwrap_or_else(Default::default);
            let sv = val.into_struct_value();
            for (fname, sub_pat) in fields {
                let &off = offsets
                    .get(fname)
                    .ok_or_else(|| stmt_err(format!("Missing field '{fname}' on '{sname}'")))?;
                let fv = cg
                    .builder
                    .build_extract_value(sv, off, &format!("bind_{fname}"))
                    .map_err(|e| stmt_err(format!("nested struct bind extract: {e}")))?;
                let fty = ftypes
                    .get(fname)
                    .map(|t| super::super::expr::resolve_codegen_alias(cg, t).clone());
                bind_struct_subpattern(cg, fv, fty.as_ref(), sub_pat, function)?;
            }
            Ok(())
        }
        Pattern::Tuple(elems) => {
            let elem_tys: &[HrType] = match hr_ty {
                Some(HrType::Tuple(ts)) => ts.as_slice(),
                _ => &[],
            };
            let tup_handle = super::super::expr::coerce_to_i64(cg, val)?;
            let get_fn = cg
                .module
                .get_function("hr_tuple_get")
                .ok_or_else(|| stmt_err("hr_tuple_get not declared".to_string()))?;
            for (idx, sub_pat) in elems.iter().enumerate() {
                let call = cg
                    .builder
                    .build_call(
                        get_fn,
                        &[
                            tup_handle.into(),
                            cg.i64_type().const_int(idx as u64, false).into(),
                        ],
                        "bind_tup_elem",
                    )
                    .map_err(|e| stmt_err(format!("hr_tuple_get bind: {e}")))?;
                let elem_v = call
                    .try_as_basic_value()
                    .basic()
                    .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
                bind_struct_subpattern(cg, elem_v, elem_tys.get(idx), sub_pat, function)?;
            }
            Ok(())
        }
        other => Err(stmt_err(format!(
            "Unsupported nested binding pattern '{other}' inside struct pattern in LLVM codegen"
        ))),
    }
}

/// Records inferred `HrType` bindings for match pattern variables (used by match-expression
/// return type inference in `expr_closures.rs`).
pub(crate) fn bind_codegen_pattern_hr_types<'ctx>(
    cg: &mut Codegen<'ctx>,
    pat: &Pattern,
    scrut_ty: Option<&HrType>,
) {
    let resolved = scrut_ty.map(|t| super::super::expr::unwrap_ref_type(cg, t.clone()));
    match pat {
        Pattern::Ident(name) => {
            if let Some(t) = scrut_ty {
                cg.var_hr_types.insert(
                    name.clone(),
                    super::super::expr::resolve_codegen_alias(cg, t).clone(),
                );
            }
        }
        Pattern::Some(inner) => {
            let elem = match &resolved {
                Some(HrType::Option(e)) => {
                    Some(super::super::expr::resolve_codegen_alias(cg, e).clone())
                }
                _ => None,
            };
            bind_codegen_pattern_hr_types(cg, inner, elem.as_ref());
        }
        Pattern::Ok(inner) => {
            let ok = match &resolved {
                Some(HrType::Result(ok, _)) => {
                    Some(super::super::expr::resolve_codegen_alias(cg, ok).clone())
                }
                _ => None,
            };
            bind_codegen_pattern_hr_types(cg, inner, ok.as_ref());
        }
        Pattern::Err(inner) => {
            let err = match &resolved {
                Some(HrType::Result(_, err)) => {
                    Some(super::super::expr::resolve_codegen_alias(cg, err).clone())
                }
                _ => None,
            };
            bind_codegen_pattern_hr_types(cg, inner, err.as_ref());
        }
        Pattern::Tuple(elems) => {
            let elem_tys = match &resolved {
                Some(HrType::Tuple(ts)) => Some(ts.as_slice()),
                _ => None,
            };
            for (i, p) in elems.iter().enumerate() {
                bind_codegen_pattern_hr_types(cg, p, elem_tys.and_then(|ts| ts.get(i)));
            }
        }
        Pattern::Struct { path, fields, .. } => {
            if let Some(ftypes) = cg.lookup_struct_field_types(&path.join("::")).cloned() {
                for (fname, p) in fields {
                    bind_codegen_pattern_hr_types(cg, p, ftypes.get(fname));
                }
            } else if let Some((_, _, vfields)) = cg.find_variant(path) {
                for (i, (_, p)) in fields.iter().enumerate() {
                    bind_codegen_pattern_hr_types(cg, p, vfields.get(i));
                }
            }
        }
        Pattern::Variant { path, bindings } => {
            let fields = cg.find_variant(path).map(|(_, _, fs)| fs);
            for (i, p) in bindings.iter().enumerate() {
                bind_codegen_pattern_hr_types(cg, p, fields.as_ref().and_then(|fs| fs.get(i)));
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}
