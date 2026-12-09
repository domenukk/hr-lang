//! Pattern matching (`vibe_check`) and `?` (`sep`) propagation lowering
//! with full `Tuple`, `Struct`, and multi-payload `Variant` destructuring for GCC.

use super::{compile_block, stmt_err};
use crate::{
    ast::{types::HrType, Expr, MatchArm, Pattern},
    error::HrError,
    gcc::{
        expr::{compile_expr, infer_hr_type},
        ffi::{GccJitBinaryOp, GccJitComparison, GccJitFunction, GccJitLValue, GccJitRValue},
        GccCodegen, GccVal, GccValKind,
    },
};

fn is_unit_variant_ident(cg: &GccCodegen, name: &String) -> Option<i64> {
    if !name.bytes().next().is_some_and(|b| b.is_ascii_uppercase()) {
        return None;
    }
    cg.find_variant(std::slice::from_ref(name))
        .and_then(|(_, tag, fields)| fields.is_empty().then_some(tag as i64))
}

fn is_irrefutable_pattern(cg: &GccCodegen, pat: &Pattern) -> bool {
    match pat {
        Pattern::Wildcard => true,
        Pattern::Ident(name) => is_unit_variant_ident(cg, name).is_none(),
        Pattern::Tuple(elems) => elems.iter().all(|p| is_irrefutable_pattern(cg, p)),
        Pattern::Struct { path, fields, .. } => {
            let is_enum_variant = cg.lookup_struct_name(&path.join("::")).is_none()
                && cg.find_variant(path).is_some();
            !is_enum_variant && fields.iter().all(|(_, p)| is_irrefutable_pattern(cg, p))
        }
        _ => false,
    }
}

/// Evaluates an optional refutable boolean check for a sub-pattern on an `i64` field/element.
fn emit_subpattern_condition(
    cg: &mut GccCodegen,
    raw_i64: *mut GccJitRValue,
    sub_pat: &Pattern,
    sub_ty: Option<&HrType>,
) -> Result<Option<*mut GccJitRValue>, Vec<HrError>> {
    match sub_pat {
        Pattern::Wildcard => Ok(None),
        Pattern::Ident(name) => {
            if let Some(vtag) = is_unit_variant_ident(cg, name) {
                let unboxed = cg.unbox_aggregate_word_i64(
                    raw_i64,
                    cg.result_struct_ty,
                    GccValKind::ResultPair,
                );
                let tag = cg.extract_result_tag(&unboxed);
                Ok(Some(cg.new_comparison(
                    GccJitComparison::Eq,
                    tag,
                    cg.const_i64(vtag),
                )))
            } else {
                Ok(None)
            }
        }
        Pattern::Literal(Expr::IntLit { value: n, .. }) => Ok(Some(cg.new_comparison(
            GccJitComparison::Eq,
            raw_i64,
            cg.const_i64(*n),
        ))),
        Pattern::Literal(Expr::CharLit { value: c, .. }) => Ok(Some(cg.new_comparison(
            GccJitComparison::Eq,
            raw_i64,
            cg.const_i64(*c as i64),
        ))),
        Pattern::Literal(Expr::BoolLit { value: b, .. }) => {
            let b_val = cg.new_comparison(GccJitComparison::Ne, raw_i64, cg.const_i64(0));
            Ok(Some(cg.new_comparison(
                GccJitComparison::Eq,
                b_val,
                cg.const_bool(*b),
            )))
        }
        Pattern::Literal(Expr::StringLit { value: s, .. }) => {
            let s_val = GccVal {
                rval: raw_i64,
                ty: cg.i64_ty,
                kind: GccValKind::Int,
            };
            let s_ptr = cg.coerce_to_type(s_val, cg.const_char_ptr_ty, &GccValKind::Str);
            let pat_lit = cg.const_str(s);
            let eq_rval = cg.emit_call("hr_str_eq", &[s_ptr, pat_lit])?;
            Ok(Some(cg.new_comparison(
                GccJitComparison::Ne,
                eq_rval,
                cg.const_i64(0),
            )))
        }
        Pattern::Tuple(elems) => {
            let elem_tys: &[HrType] = match sub_ty {
                Some(HrType::Tuple(ts)) => ts.as_slice(),
                _ => &[],
            };
            emit_tuple_condition(cg, raw_i64, elems, elem_tys)
        }
        other => Err(stmt_err(format!(
            "Unsupported nested pattern '{other}' in GCC frontend"
        ))),
    }
}

fn conjoin_bool(
    cg: &GccCodegen,
    acc: Option<*mut GccJitRValue>,
    next: *mut GccJitRValue,
) -> Option<*mut GccJitRValue> {
    Some(match acc {
        Some(prev) => cg.new_binary_op(GccJitBinaryOp::LogicalAnd, cg.bool_ty, prev, next),
        None => next,
    })
}

fn emit_tuple_condition(
    cg: &mut GccCodegen,
    tup_handle: *mut GccJitRValue,
    elems: &[Pattern],
    elem_tys: &[HrType],
) -> Result<Option<*mut GccJitRValue>, Vec<HrError>> {
    let mut combined: Option<*mut GccJitRValue> = None;
    for (idx, sub_pat) in elems.iter().enumerate() {
        if is_irrefutable_pattern(cg, sub_pat) {
            continue;
        }
        let elem_i64 = cg.emit_call("hr_tuple_get", &[tup_handle, cg.const_i64(idx as i64)])?;
        if let Some(cond) = emit_subpattern_condition(cg, elem_i64, sub_pat, elem_tys.get(idx))? {
            combined = conjoin_bool(cg, combined, cond);
        }
    }
    Ok(combined)
}

/// Binds variables inside a matched sub-pattern from a raw `i64` payload/element value.
fn bind_subpattern_from_i64(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
    raw_i64: *mut GccJitRValue,
    sub_pat: &Pattern,
    inner_hr_ty: Option<HrType>,
) -> Result<(), Vec<HrError>> {
    match sub_pat {
        Pattern::Wildcard | Pattern::Literal(_) => Ok(()),
        Pattern::Ident(bind_name) => {
            if is_unit_variant_ident(cg, bind_name).is_some() {
                return Ok(());
            }
            bind_raw_i64_local(cg, func, raw_i64, bind_name, inner_hr_ty);
            Ok(())
        }
        Pattern::Tuple(elems) => {
            let elem_tys: Vec<HrType> = match inner_hr_ty {
                Some(HrType::Tuple(ts)) => ts,
                _ => Vec::new(),
            };
            bind_tuple_elements(cg, func, raw_i64, elems, &elem_tys)
        }
        other => Err(stmt_err(format!(
            "Unsupported nested binding pattern '{other}' in GCC frontend"
        ))),
    }
}

fn emit_inline_enum_condition(
    cg: &mut GccCodegen,
    scrut_rval: *mut GccJitRValue,
    arity: u8,
    elems: &[Pattern],
    elem_tys: &[HrType],
) -> Result<Option<*mut GccJitRValue>, Vec<HrError>> {
    let mut combined: Option<*mut GccJitRValue> = None;
    for (idx, sub_pat) in elems.iter().enumerate() {
        if is_irrefutable_pattern(cg, sub_pat) {
            continue;
        }
        let elem_i64 = cg.extract_inline_enum_slot(scrut_rval, arity, 1 + idx);
        if let Some(cond) = emit_subpattern_condition(cg, elem_i64, sub_pat, elem_tys.get(idx))? {
            combined = conjoin_bool(cg, combined, cond);
        }
    }
    Ok(combined)
}

fn bind_inline_enum_elements(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
    scrut_rval: *mut GccJitRValue,
    arity: u8,
    elems: &[Pattern],
    elem_tys: &[HrType],
) -> Result<(), Vec<HrError>> {
    for (idx, sub_pat) in elems.iter().enumerate() {
        if matches!(sub_pat, Pattern::Wildcard | Pattern::Literal(_)) {
            continue;
        }
        let elem_i64 = cg.extract_inline_enum_slot(scrut_rval, arity, 1 + idx);
        bind_subpattern_from_i64(cg, func, elem_i64, sub_pat, elem_tys.get(idx).cloned())?;
    }
    Ok(())
}

fn bind_tuple_elements(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
    tup_handle: *mut GccJitRValue,
    elems: &[Pattern],
    elem_tys: &[HrType],
) -> Result<(), Vec<HrError>> {
    for (idx, sub_pat) in elems.iter().enumerate() {
        if matches!(sub_pat, Pattern::Wildcard | Pattern::Literal(_)) {
            continue;
        }
        let elem_i64 = cg.emit_call("hr_tuple_get", &[tup_handle, cg.const_i64(idx as i64)])?;
        bind_subpattern_from_i64(cg, func, elem_i64, sub_pat, elem_tys.get(idx).cloned())?;
    }
    Ok(())
}

/// Compiles a `vibe_check` (`match`) statement or expression.
pub(crate) fn compile_match(
    cg: &mut GccCodegen,
    scrutinee: &Expr,
    arms: &[MatchArm],
    collect_value: bool,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let scrutinee_ty =
        infer_hr_type(cg, scrutinee).map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t));
    let scrut_val = compile_expr(cg, scrutinee, func)?;
    let exit_bb = cg.new_block(func, &cg.unique_name("match_exit"));
    let (res_ty, res_kind) = if collect_value {
        crate::gcc::side_quest::infer_gcc_match_expr_type(cg, scrutinee, arms)
            .filter(|t| *t != HrType::Void)
            .map_or((cg.i64_ty, GccValKind::Int), |t| cg.hr_type_to_gcc(&t))
    } else {
        (cg.i64_ty, GccValKind::Int)
    };
    let result_slot: Option<*mut GccJitLValue> = if collect_value {
        let slot = cg.new_local(func, res_ty, &cg.unique_name("match_res"));
        cg.emit_assign(slot, cg.default_rvalue_for_type(res_ty, &res_kind));
        Some(slot)
    } else {
        None
    };

    let pre_match_ownership = cg.static_ownership.clone();
    let mut any_reach_exit = false;

    for (idx, arm) in arms.iter().enumerate() {
        cg.restore_zero_iter_ownership(&pre_match_ownership);
        cg.push_scope();

        let is_catch_all = is_irrefutable_pattern(cg, &arm.pattern);
        let body_bb = cg.new_block(func, &cg.unique_name(&format!("match_arm_{idx}")));
        let next_bb = if !is_catch_all && idx + 1 < arms.len() {
            cg.new_block(func, &cg.unique_name(&format!("match_next_{}", idx + 1)))
        } else {
            exit_bb
        };

        let mut positioned_at_body = false;
        match &arm.pattern {
            Pattern::Wildcard => {
                cg.emit_jump(body_bb);
            }
            Pattern::Ident(bind_name) => {
                if let Some(expected_tag) = is_unit_variant_ident(cg, bind_name) {
                    let tag_rval = cg.extract_result_tag(&scrut_val);
                    let cmp = cg.new_comparison(
                        GccJitComparison::Eq,
                        tag_rval,
                        cg.const_i64(expected_tag),
                    );
                    cg.emit_cond_br(cmp, body_bb, next_bb);
                } else {
                    let local = cg.new_local(func, scrut_val.ty, bind_name);
                    cg.emit_assign(local, scrut_val.rval);
                    cg.record_scoped_binding(
                        bind_name.clone(),
                        local,
                        (scrut_val.ty, scrut_val.kind.clone()),
                        scrutinee_ty.clone(),
                        crate::middle::OwnershipState::Borrowed,
                        false,
                    );
                    cg.emit_jump(body_bb);
                }
            }
            Pattern::Literal(Expr::IntLit { value: n, .. }) => {
                let scrut_i64 = cg.coerce_to_i64(scrut_val.clone());
                let cmp = cg.new_comparison(GccJitComparison::Eq, scrut_i64, cg.const_i64(*n));
                cg.emit_cond_br(cmp, body_bb, next_bb);
            }
            Pattern::Literal(Expr::CharLit { value: c, .. }) => {
                let scrut_i64 = cg.coerce_to_i64(scrut_val.clone());
                let cmp =
                    cg.new_comparison(GccJitComparison::Eq, scrut_i64, cg.const_i64(*c as i64));
                cg.emit_cond_br(cmp, body_bb, next_bb);
            }
            Pattern::Literal(Expr::BoolLit { value: b, .. }) => {
                let scrut_b = cg.coerce_to_bool(scrut_val.clone());
                let cmp = cg.new_comparison(GccJitComparison::Eq, scrut_b, cg.const_bool(*b));
                cg.emit_cond_br(cmp, body_bb, next_bb);
            }
            Pattern::Literal(Expr::StringLit { value: s, .. }) => {
                let scrut_str =
                    cg.coerce_to_type(scrut_val.clone(), cg.const_char_ptr_ty, &GccValKind::Str);
                let pat_lit = cg.const_str(s);
                let eq_rval = cg.emit_call("hr_str_eq", &[scrut_str, pat_lit])?;
                let cmp = cg.new_comparison(GccJitComparison::Ne, eq_rval, cg.const_i64(0));
                cg.emit_cond_br(cmp, body_bb, next_bb);
            }
            Pattern::Some(inner_pat) | Pattern::Ok(inner_pat) => {
                let inner_hr_ty = match &scrutinee_ty {
                    Some(HrType::Option(inner)) => Some(inner.as_ref().clone()),
                    Some(HrType::Result(ok, _)) => Some(ok.as_ref().clone()),
                    Some(HrType::Generic(g, args)) if g == "Option" || g == "Result" => {
                        args.first().cloned()
                    }
                    _ => None,
                };
                let tag_rval = cg.extract_result_tag(&scrut_val);
                let mut cond = cg.new_comparison(GccJitComparison::Ge, tag_rval, cg.const_i64(1));
                let payload = cg.extract_result_payload(&scrut_val);
                if !is_irrefutable_pattern(cg, inner_pat) {
                    let check_bb = cg.new_block(func, &cg.unique_name("some_inner_chk"));
                    cg.emit_cond_br(cond, check_bb, next_bb);
                    cg.position_at(check_bb);
                    if let Some(sub_c) =
                        emit_subpattern_condition(cg, payload, inner_pat, inner_hr_ty.as_ref())?
                    {
                        cond = sub_c;
                    } else {
                        cond = cg.const_bool(true);
                    }
                }
                cg.emit_cond_br(cond, body_bb, next_bb);
                cg.position_at(body_bb);
                positioned_at_body = true;
                bind_subpattern_from_i64(cg, func, payload, inner_pat, inner_hr_ty.clone())?;
                if !collect_value {
                    if let (Pattern::Ident(bname), Some(ref ity)) =
                        (inner_pat.as_ref(), &inner_hr_ty)
                    {
                        if is_unit_variant_ident(cg, bname).is_none()
                            && crate::gcc::expr_stdlib::resolve_gcc_alias(cg, ity.clone())
                                == HrType::Str
                            && cg.functions.contains_key("hr_str_free")
                        {
                            let is_owned =
                                cg.new_comparison(GccJitComparison::Eq, tag_rval, cg.const_i64(2));
                            let resolved_b = cg.resolve_var_name(bname);
                            let flag = cg.new_local(
                                func,
                                cg.bool_ty,
                                &cg.unique_name(&format!("{resolved_b}_baggage_flag")),
                            );
                            cg.emit_assign(flag, is_owned);
                            cg.baggage_flags.insert(resolved_b, flag);
                        }
                    }
                }
            }
            Pattern::None => {
                let tag_rval = cg.extract_result_tag(&scrut_val);
                let cmp = cg.new_comparison(GccJitComparison::Eq, tag_rval, cg.const_i64(0));
                cg.emit_cond_br(cmp, body_bb, next_bb);
            }
            Pattern::Err(inner_pat) => {
                let inner_hr_ty = match &scrutinee_ty {
                    Some(HrType::Result(_, err)) => Some(err.as_ref().clone()),
                    Some(HrType::Generic(g, args)) if g == "Result" => args.get(1).cloned(),
                    _ => None,
                };
                let tag_rval = cg.extract_result_tag(&scrut_val);
                let mut cond = cg.new_comparison(GccJitComparison::Eq, tag_rval, cg.const_i64(0));
                let payload = cg.extract_result_payload(&scrut_val);
                if !is_irrefutable_pattern(cg, inner_pat) {
                    let check_bb = cg.new_block(func, &cg.unique_name("err_inner_chk"));
                    cg.emit_cond_br(cond, check_bb, next_bb);
                    cg.position_at(check_bb);
                    if let Some(sub_c) =
                        emit_subpattern_condition(cg, payload, inner_pat, inner_hr_ty.as_ref())?
                    {
                        cond = sub_c;
                    } else {
                        cond = cg.const_bool(true);
                    }
                }
                cg.emit_cond_br(cond, body_bb, next_bb);
                cg.position_at(body_bb);
                positioned_at_body = true;
                bind_subpattern_from_i64(cg, func, payload, inner_pat, inner_hr_ty.clone())?;
                if !collect_value {
                    if let (Pattern::Ident(bname), Some(ref ity)) =
                        (inner_pat.as_ref(), &inner_hr_ty)
                    {
                        if is_unit_variant_ident(cg, bname).is_none()
                            && crate::gcc::expr_stdlib::resolve_gcc_alias(cg, ity.clone())
                                == HrType::Str
                            && cg.functions.contains_key("hr_str_free")
                        {
                            let resolved_b = cg.resolve_var_name(bname);
                            let flag = cg.new_local(
                                func,
                                cg.bool_ty,
                                &cg.unique_name(&format!("{resolved_b}_baggage_flag")),
                            );
                            cg.emit_assign(flag, cg.const_bool(true));
                            cg.baggage_flags.insert(resolved_b, flag);
                        }
                    }
                }
            }
            Pattern::Tuple(elems) => {
                let tup_handle = cg.coerce_to_i64(scrut_val.clone());
                let elem_tys: Vec<HrType> = match &scrutinee_ty {
                    Some(HrType::Tuple(ts)) => ts.clone(),
                    _ => Vec::new(),
                };
                if let Some(cond) = emit_tuple_condition(cg, tup_handle, elems, &elem_tys)? {
                    cg.emit_cond_br(cond, body_bb, next_bb);
                } else {
                    cg.emit_jump(body_bb);
                }
                cg.position_at(body_bb);
                positioned_at_body = true;
                bind_tuple_elements(cg, func, tup_handle, elems, &elem_tys)?;
            }
            Pattern::Struct { path, fields, .. } => {
                let raw_name = path.join("::");
                if cg.lookup_struct_name(&raw_name).is_none() {
                    if let Some((_, tag_idx, field_tys)) = cg.find_variant(path) {
                        let bindings: Vec<Pattern> =
                            fields.iter().map(|(_, p)| p.clone()).collect();
                        let tag_rval = cg.extract_result_tag(&scrut_val);
                        let tag_cmp = cg.new_comparison(
                            GccJitComparison::Eq,
                            tag_rval,
                            cg.const_i64(tag_idx as i64),
                        );
                        let inline_arity = match scrut_val.kind {
                            GccValKind::InlineEnum(a @ (2 | 3)) => Some(a),
                            _ => None,
                        };
                        let is_multi = bindings.len() > 1 || field_tys.len() > 1;
                        let has_refutable = bindings.iter().any(|b| !is_irrefutable_pattern(cg, b));
                        if has_refutable {
                            let check_bb = cg.new_block(func, &cg.unique_name("var_fields_chk"));
                            cg.emit_cond_br(tag_cmp, check_bb, next_bb);
                            cg.position_at(check_bb);
                            let sub_cond = if let Some(arity) = inline_arity {
                                emit_inline_enum_condition(
                                    cg,
                                    scrut_val.rval,
                                    arity,
                                    &bindings,
                                    &field_tys,
                                )?
                            } else if is_multi {
                                emit_tuple_condition(
                                    cg,
                                    cg.extract_result_payload(&scrut_val),
                                    &bindings,
                                    &field_tys,
                                )?
                            } else if let Some(first_pat) = bindings.first() {
                                emit_subpattern_condition(
                                    cg,
                                    cg.extract_result_payload(&scrut_val),
                                    first_pat,
                                    field_tys.first(),
                                )?
                            } else {
                                None
                            };
                            if let Some(c) = sub_cond {
                                cg.emit_cond_br(c, body_bb, next_bb);
                            } else {
                                cg.emit_jump(body_bb);
                            }
                        } else {
                            cg.emit_cond_br(tag_cmp, body_bb, next_bb);
                        }
                        cg.position_at(body_bb);
                        positioned_at_body = true;
                        if let Some(arity) = inline_arity {
                            bind_inline_enum_elements(
                                cg,
                                func,
                                scrut_val.rval,
                                arity,
                                &bindings,
                                &field_tys,
                            )?;
                        } else if is_multi {
                            let payload = cg.extract_result_payload(&scrut_val);
                            bind_tuple_elements(cg, func, payload, &bindings, &field_tys)?;
                        } else if let Some(first_pat) = bindings.first() {
                            let payload = cg.extract_result_payload(&scrut_val);
                            bind_subpattern_from_i64(
                                cg,
                                func,
                                payload,
                                first_pat,
                                field_tys.first().cloned(),
                            )?;
                        }
                    }
                }
                if !positioned_at_body {
                    let deref_scrut = crate::gcc::expr_calls::deref_gcc_refs(
                        cg,
                        scrut_val.clone(),
                        scrutinee_ty.clone(),
                    );
                    let sname = cg
                        .lookup_struct_name(&raw_name)
                        .or_else(|| match &deref_scrut.kind {
                            GccValKind::Struct(n) => Some(n.clone()),
                            _ => None,
                        })
                        .ok_or_else(|| {
                            stmt_err(format!("Struct '{raw_name}' not found in GCC vibe_check"))
                        })?;
                    let mut extracted: Vec<(GccVal, Option<HrType>, &Pattern)> =
                        Vec::with_capacity(fields.len());
                    for (fname, fpat) in fields {
                        let (fptr, fty, fkind) =
                            cg.lookup_struct_field(&sname, fname).ok_or_else(|| {
                                stmt_err(format!(
                                    "Struct '{sname}' has no field '{fname}' in GCC vibe_check"
                                ))
                            })?;
                        let frval = unsafe {
                            (cg.lib.gcc_jit_rvalue_access_field)(
                                deref_scrut.rval,
                                std::ptr::null_mut(),
                                fptr,
                            )
                        };
                        let fhr = cg
                            .struct_field_types
                            .get(&sname)
                            .and_then(|m| m.get(fname))
                            .cloned()
                            .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t));
                        extracted.push((
                            GccVal {
                                rval: frval,
                                ty: fty,
                                kind: fkind,
                            },
                            fhr,
                            fpat,
                        ));
                    }
                    let mut combined: Option<*mut GccJitRValue> = None;
                    for (fval, fhr, fpat) in &extracted {
                        if is_irrefutable_pattern(cg, fpat) {
                            continue;
                        }
                        let word = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, fval.clone());
                        if let Some(cond) = emit_subpattern_condition(cg, word, fpat, fhr.as_ref())?
                        {
                            combined = conjoin_bool(cg, combined, cond);
                        }
                    }
                    if let Some(cond) = combined {
                        cg.emit_cond_br(cond, body_bb, next_bb);
                    } else {
                        cg.emit_jump(body_bb);
                    }
                    cg.position_at(body_bb);
                    positioned_at_body = true;
                    for (fval, fhr, fpat) in extracted {
                        match fpat {
                            Pattern::Wildcard | Pattern::Literal(_) => {}
                            Pattern::Ident(bind_name) => {
                                if is_unit_variant_ident(cg, bind_name).is_none() {
                                    let loc = cg.new_local(func, fval.ty, bind_name);
                                    cg.emit_assign(loc, fval.rval);
                                    cg.record_scoped_binding(
                                        bind_name.clone(),
                                        loc,
                                        (fval.ty, fval.kind.clone()),
                                        fhr,
                                        crate::middle::OwnershipState::Borrowed,
                                        false,
                                    );
                                }
                            }
                            other_pat => {
                                let word = crate::gcc::expr_stdlib::pack_gcc_word_i64(cg, fval);
                                bind_subpattern_from_i64(cg, func, word, other_pat, fhr)?;
                            }
                        }
                    }
                }
            }
            Pattern::Variant { path, bindings } => {
                let (_, tag_idx, field_tys) = cg.find_variant(path).ok_or_else(|| {
                    stmt_err(format!(
                        "Variant '{}' not found in GCC frontend",
                        path.join("::")
                    ))
                })?;
                let expected_tag = tag_idx as i64;
                let tag_rval = cg.extract_result_tag(&scrut_val);
                let tag_cmp =
                    cg.new_comparison(GccJitComparison::Eq, tag_rval, cg.const_i64(expected_tag));
                let inline_arity = match scrut_val.kind {
                    GccValKind::InlineEnum(a @ (2 | 3)) => Some(a),
                    _ => None,
                };
                let is_multi = bindings.len() > 1 || field_tys.len() > 1;
                let has_refutable = bindings.iter().any(|b| !is_irrefutable_pattern(cg, b));

                if has_refutable {
                    let check_bb = cg.new_block(func, &cg.unique_name("var_fields_chk"));
                    cg.emit_cond_br(tag_cmp, check_bb, next_bb);
                    cg.position_at(check_bb);
                    let sub_cond = if let Some(arity) = inline_arity {
                        emit_inline_enum_condition(cg, scrut_val.rval, arity, bindings, &field_tys)?
                    } else if is_multi {
                        let payload = cg.extract_result_payload(&scrut_val);
                        emit_tuple_condition(cg, payload, bindings, &field_tys)?
                    } else if let Some(first_pat) = bindings.first() {
                        let payload = cg.extract_result_payload(&scrut_val);
                        emit_subpattern_condition(cg, payload, first_pat, field_tys.first())?
                    } else {
                        None
                    };
                    if let Some(c) = sub_cond {
                        cg.emit_cond_br(c, body_bb, next_bb);
                    } else {
                        cg.emit_jump(body_bb);
                    }
                } else {
                    cg.emit_cond_br(tag_cmp, body_bb, next_bb);
                }

                cg.position_at(body_bb);
                positioned_at_body = true;
                if let Some(arity) = inline_arity {
                    bind_inline_enum_elements(
                        cg,
                        func,
                        scrut_val.rval,
                        arity,
                        bindings,
                        &field_tys,
                    )?;
                } else if is_multi {
                    let payload = cg.extract_result_payload(&scrut_val);
                    bind_tuple_elements(cg, func, payload, bindings, &field_tys)?;
                } else if let Some(first_pat) = bindings.first() {
                    let payload = cg.extract_result_payload(&scrut_val);
                    bind_subpattern_from_i64(
                        cg,
                        func,
                        payload,
                        first_pat,
                        field_tys.first().cloned(),
                    )?;
                }
            }
            Pattern::Literal(other) => {
                return Err(stmt_err(format!(
                    "Unsupported literal pattern '{other:?}' in GCC frontend"
                )));
            }
        }

        if !positioned_at_body {
            cg.position_at(body_bb);
        }
        let arm_val = if collect_value {
            super::compile_gcc_value_block(cg, &arm.body, func)?
        } else {
            compile_block(cg, &arm.body, func)?
        };
        if !cg.block_terminated {
            if let Some(slot) = result_slot {
                let arm_coerced = cg.coerce_to_type(arm_val, res_ty, &res_kind);
                cg.emit_assign(slot, arm_coerced);
            }
            if let Some(arm_locals) = cg.scope_stack.last().cloned() {
                super::emit_cleanups(cg, &arm_locals, func)?;
            }
            if !cg.block_terminated {
                any_reach_exit = true;
                cg.emit_jump(exit_bb);
            }
        }

        // Unwind pattern-bound locals registered in this arm's shadow log.
        cg.scope_stack.pop();
        cg.pop_and_unwind_shadows();

        if is_catch_all {
            break;
        }
        if idx + 1 < arms.len() {
            cg.position_at(next_bb);
        } else {
            any_reach_exit = true;
        }
    }

    cg.restore_zero_iter_ownership(&pre_match_ownership);
    cg.position_at(exit_bb);
    if !any_reach_exit {
        emit_unreachable_return(cg);
    }

    if let Some(slot) = result_slot {
        Ok(GccVal {
            rval: cg.lvalue_as_rvalue(slot),
            ty: res_ty,
            kind: res_kind,
        })
    } else {
        Ok(cg.zero_val())
    }
}

fn is_gcc_crashout_struct(cg: &GccCodegen, hr_ty: Option<&HrType>) -> bool {
    let Some(ty) = hr_ty else {
        return false;
    };
    let resolved = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, ty.clone());
    let HrType::Named(ref sname) = resolved else {
        return false;
    };
    cg.crashout_types.contains(sname)
        || cg
            .lookup_struct_name(sname)
            .is_some_and(|q| cg.crashout_types.contains(&q))
}

fn bind_raw_i64_local(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
    payload: *mut GccJitRValue,
    bind_name: &str,
    inner_hr_ty: Option<HrType>,
) {
    let resolved_inner = inner_hr_ty
        .as_ref()
        .map(|t| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t.clone()));
    let unpacked = match &resolved_inner {
        Some(ty) if *ty != HrType::Void => {
            crate::gcc::expr_stdlib::unpack_gcc_word_i64(cg, payload, ty)
        }
        _ => GccVal {
            rval: payload,
            ty: cg.i64_ty,
            kind: GccValKind::Int,
        },
    };
    let owns_crashout = is_gcc_crashout_struct(cg, resolved_inner.as_ref());
    let local = cg.new_local(func, unpacked.ty, bind_name);
    cg.emit_assign(local, unpacked.rval);
    cg.record_scoped_binding(
        bind_name.to_string(),
        local,
        (unpacked.ty, unpacked.kind),
        resolved_inner,
        if owns_crashout {
            crate::middle::OwnershipState::Owned
        } else {
            crate::middle::OwnershipState::Borrowed
        },
        owns_crashout,
    );
    if owns_crashout && cg.cond_ghosted_vars.contains(bind_name) {
        let flag_local = alloc_gcc_baggage_flag(cg, func, bind_name, cg.const_bool(true));
        cg.baggage_flags.insert(bind_name.to_string(), flag_local);
    }
}

/// Allocates a `bool` baggage flag local, or a 1-byte heap-boxed cell when `name` is captured by
/// a closure in the current function so escaping closures never write into a dead stack frame.
pub(crate) fn alloc_gcc_baggage_flag(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
    name: &str,
    init: *mut crate::gcc::ffi::GccJitRValue,
) -> *mut crate::gcc::ffi::GccJitLValue {
    if cg.closure_captured_vars.contains(name) {
        let alloc_opt = if cg.functions.contains_key("__hr_checked_malloc") {
            let one = unsafe {
                (cg.lib.gcc_jit_context_new_cast)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    cg.const_i64(1),
                    cg.size_t_ty,
                )
            };
            Some(cg.emit_call("__hr_checked_malloc", &[one]))
        } else if cg.functions.contains_key("malloc") {
            Some(cg.emit_call("malloc", &[cg.const_i64(1)]))
        } else {
            None
        };
        if let Some(res) = alloc_opt {
            match res {
                Ok(raw_ptr) => {
                    let bool_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(cg.bool_ty) };
                    let typed_ptr = unsafe {
                        (cg.lib.gcc_jit_context_new_cast)(
                            cg.ctxt,
                            std::ptr::null_mut(),
                            raw_ptr,
                            bool_ptr_ty,
                        )
                    };
                    let ptr_local =
                        cg.new_local(func, bool_ptr_ty, &cg.unique_name(&format!("{name}_flp")));
                    cg.emit_assign(ptr_local, typed_ptr);
                    let deref = unsafe {
                        (cg.lib.gcc_jit_rvalue_dereference)(
                            cg.lvalue_as_rvalue(ptr_local),
                            std::ptr::null_mut(),
                        )
                    };
                    cg.emit_assign(deref, init);
                    return deref;
                }
                Err(errs) => {
                    eprintln!(
                        "hr-lang gcc warning: failed to heap-box baggage flag for '{name}': {errs:?}"
                    );
                }
            }
        }
    }
    let flag_local = cg.new_local(func, cg.bool_ty, &format!("{name}_baggage_flag"));
    cg.emit_assign(flag_local, init);
    flag_local
}

pub(super) fn emit_unreachable_return(cg: &mut GccCodegen) {
    let (ret_gcc_ty, ret_kind) = match &cg.current_fn_ret_ty {
        Some((ty, kind, _)) => (*ty, kind.clone()),
        None => (cg.i64_ty, GccValKind::Int),
    };
    let ret_rval = cg.default_rvalue_for_type(ret_gcc_ty, &ret_kind);
    cg.emit_return(ret_rval);
}

pub(crate) fn compile_try_propagate(
    cg: &mut GccCodegen,
    value: &Expr,
    func: *mut GccJitFunction,
) -> Result<GccVal, Vec<HrError>> {
    let inner_hr_ty = infer_hr_type(cg, value).and_then(|t| {
        match crate::gcc::expr_stdlib::resolve_gcc_alias(cg, t) {
            HrType::Option(inner) | HrType::Result(inner, _) => {
                Some(crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner))
            }
            HrType::Generic(g, args) if g == "Option" || g == "Result" => args
                .first()
                .cloned()
                .map(|a| crate::gcc::expr_stdlib::resolve_gcc_alias(cg, a)),
            _ => None,
        }
    });
    let res_val = compile_expr(cg, value, func)?;
    let tag = cg.extract_result_tag(&res_val);
    let payload = cg.extract_result_payload(&res_val);

    let is_ok = cg.new_comparison(GccJitComparison::Ge, tag, cg.const_i64(1));
    let ok_bb = cg.new_block(func, &cg.unique_name("try_ok"));
    let err_bb = cg.new_block(func, &cg.unique_name("try_err"));

    cg.emit_cond_br(is_ok, ok_bb, err_bb);

    cg.position_at(err_bb);
    for scope in cg.scope_stack.clone().iter().rev() {
        super::emit_cleanups(cg, scope, func)?;
    }
    let (ret_ty, ret_kind, _) = match cg.current_fn_ret_ty.clone() {
        Some(ty) => ty,
        None => (cg.i64_ty, GccValKind::Int, HrType::Int),
    };
    let early_ret = cg.coerce_to_type(res_val, ret_ty, &ret_kind);
    cg.emit_return(early_ret);

    cg.position_at(ok_bb);
    if let Some(ref ty) = inner_hr_ty {
        if *ty != HrType::Void {
            return Ok(crate::gcc::expr_stdlib::unpack_gcc_word_i64(
                cg, payload, ty,
            ));
        }
    }
    Ok(GccVal {
        rval: payload,
        ty: cg.i64_ty,
        kind: GccValKind::Int,
    })
}
