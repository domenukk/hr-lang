//! Deep `rebound` cloning and standalone value-position range (`a..b` / `a..=b`)
//! lowering for the LLVM 21 backend.

use inkwell::{
    values::{BasicValueEnum, FunctionValue},
    IntPredicate,
};

use super::{coerce_to_i64, compile_expr, expr_err, infer_hr_type, resolve_codegen_alias, Codegen};
use crate::{
    ast::{types::HrType, Expr},
    error::HrError,
};

const MAX_REBOUND_DEPTH: usize = 32;

fn llvm_type_needs_rebound(cg: &Codegen<'_>, raw_ty: &HrType, depth: usize) -> bool {
    if depth >= MAX_REBOUND_DEPTH {
        return false;
    }
    match resolve_codegen_alias(cg, raw_ty) {
        HrType::Str | HrType::Array(_) | HrType::HashMap(_, _) => true,
        HrType::Tuple(elems) => elems
            .iter()
            .any(|t| llvm_type_needs_rebound(cg, t, depth + 1)),
        HrType::Named(name) => {
            if let Some(ft) = cg.lookup_struct_field_types(name) {
                return ft
                    .values()
                    .any(|t| llvm_type_needs_rebound(cg, t, depth + 1));
            }
            lookup_llvm_enum_decl(cg, name).is_some_and(|ed| {
                cg.inline_scalar_enum_arity(name).is_none()
                    && ed.variants.iter().any(|v| !v.fields.is_empty())
            })
        }
        _ => false,
    }
}

fn lookup_llvm_enum_decl<'a>(cg: &'a Codegen<'_>, name: &str) -> Option<&'a crate::ast::EnumDecl> {
    cg.enums
        .get(name)
        .or_else(|| {
            cg.lookup_cache
                .mangled_in_namespace(&cg.current_namespace, name)
                .and_then(|q| cg.enums.get(&q))
        })
        .or_else(|| {
            name.contains("::")
                .then(|| format!("hr_{}", name.replace("::", "_")))
                .and_then(|m| cg.enums.get(&m))
        })
        .or_else(|| cg.enum_by_short.get(name).and_then(|q| cg.enums.get(q)))
}

fn call_unary_clone<'ctx>(
    cg: &Codegen<'ctx>,
    fn_name: &str,
    val: BasicValueEnum<'ctx>,
    label: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let f = cg
        .module
        .get_function(fn_name)
        .ok_or_else(|| expr_err(format!("{fn_name} not declared")))?;
    cg.builder
        .build_call(f, &[val.into()], label)
        .map_err(|e| expr_err(format!("{fn_name} call failed: {e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err(format!("{fn_name} did not return a value")))
}

fn clone_llvm_boxed_enum_value<'ctx>(
    cg: &mut Codegen<'ctx>,
    sv: inkwell::values::StructValue<'ctx>,
    decl: &crate::ast::EnumDecl,
    function: FunctionValue<'ctx>,
    depth: usize,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let enum_llvm_ty = sv.get_type();
    let res_alloca = cg.create_entry_alloca(function, "rebound_enum", enum_llvm_ty.into());
    cg.builder
        .build_store(res_alloca, sv)
        .map_err(|e| expr_err(format!("rebound enum init store failed: {e}")))?;

    let tag_val = cg
        .builder
        .build_extract_value(sv, 0, "rebound_enum_tag")
        .map_err(|e| expr_err(format!("rebound enum tag extract failed: {e}")))?
        .into_int_value();
    let old_ptr = cg
        .builder
        .build_extract_value(sv, 1, "rebound_enum_ptr")
        .map_err(|e| expr_err(format!("rebound enum ptr extract failed: {e}")))?
        .into_pointer_value();

    let merge_bb = cg.context.append_basic_block(function, "rebound_enum_done");
    let mut cases = Vec::new();
    let mut arms = Vec::new();
    for (idx, variant) in decl.variants.iter().enumerate() {
        if !variant.fields.is_empty() {
            let arm_bb = cg
                .context
                .append_basic_block(function, &format!("rebound_enum_v{idx}"));
            cases.push((cg.i64_type().const_int(idx as u64, false), arm_bb));
            arms.push((arm_bb, variant.fields.clone()));
        }
    }
    cg.builder
        .build_switch(tag_val, merge_bb, &cases)
        .map_err(|e| expr_err(format!("rebound enum switch failed: {e}")))?;

    for (arm_bb, fields) in arms {
        cg.builder.position_at_end(arm_bb);
        let field_tys: Vec<inkwell::types::BasicTypeEnum<'ctx>> = fields
            .iter()
            .map(|t| super::hr_type_to_llvm(cg, t))
            .collect();
        let payload_struct_ty = cg.context.struct_type(&field_tys, false);
        let new_ptr = super::expr_threads::alloc_checked_box(
            cg,
            payload_struct_ty,
            "rebound_enum_box",
            function,
        )?;
        for (fidx, fty) in fields.iter().enumerate() {
            let u_idx = fidx as u32;
            let src_gep = cg
                .builder
                .build_struct_gep(payload_struct_ty, old_ptr, u_idx, "rebound_enum_src_gep")
                .map_err(|e| expr_err(format!("rebound enum src gep failed: {e}")))?;
            let loaded = cg
                .builder
                .build_load(field_tys[fidx], src_gep, "rebound_enum_fld")
                .map_err(|e| expr_err(format!("rebound enum load failed: {e}")))?;
            let cloned = clone_llvm_value_for_type(cg, loaded, fty, function, depth + 1)?;
            let dst_gep = cg
                .builder
                .build_struct_gep(payload_struct_ty, new_ptr, u_idx, "rebound_enum_dst_gep")
                .map_err(|e| expr_err(format!("rebound enum dst gep failed: {e}")))?;
            cg.builder
                .build_store(dst_gep, cloned)
                .map_err(|e| expr_err(format!("rebound enum dst store failed: {e}")))?;
        }
        let updated_sv = cg
            .builder
            .build_insert_value(sv, new_ptr, 1, "rebound_enum_set_ptr")
            .map_err(|e| expr_err(format!("rebound enum insert ptr failed: {e}")))?
            .into_struct_value();
        cg.builder
            .build_store(res_alloca, updated_sv)
            .map_err(|e| expr_err(format!("rebound enum final store failed: {e}")))?;
        cg.builder
            .build_unconditional_branch(merge_bb)
            .map_err(|e| expr_err(format!("rebound enum br merge failed: {e}")))?;
    }

    cg.builder.position_at_end(merge_bb);
    cg.builder
        .build_load(enum_llvm_ty, res_alloca, "rebound_enum_out")
        .map_err(|e| expr_err(format!("rebound enum out load failed: {e}")))
}

fn clone_llvm_value_for_type<'ctx>(
    cg: &mut Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    raw_ty: &HrType,
    function: FunctionValue<'ctx>,
    depth: usize,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if depth >= MAX_REBOUND_DEPTH {
        return Ok(val);
    }
    match resolve_codegen_alias(cg, raw_ty).clone() {
        HrType::Str if val.is_pointer_value() => {
            call_unary_clone(cg, "hr_str_dup", val, "str_dup_call")
        }
        HrType::Array(_) | HrType::HashMap(_, _) if val.is_int_value() => {
            call_unary_clone(cg, "hr_clone", val, "clone_call")
        }
        HrType::Tuple(ref elems) if val.is_struct_value() => {
            if !elems
                .iter()
                .any(|t| llvm_type_needs_rebound(cg, t, depth + 1))
            {
                return Ok(val);
            }
            let mut sv = val.into_struct_value();
            for (idx, ety) in elems.iter().enumerate() {
                if llvm_type_needs_rebound(cg, ety, depth + 1) {
                    let u_idx = idx as u32;
                    let fval = cg
                        .builder
                        .build_extract_value(sv, u_idx, "rebound_tup_el")
                        .map_err(|e| {
                            expr_err(format!("rebound extract tuple {u_idx} failed: {e}"))
                        })?;
                    let cloned = clone_llvm_value_for_type(cg, fval, ety, function, depth + 1)?;
                    sv = cg
                        .builder
                        .build_insert_value(sv, cloned, u_idx, "rebound_tup_set")
                        .map_err(|e| expr_err(format!("rebound insert tuple {u_idx} failed: {e}")))?
                        .into_struct_value();
                }
            }
            Ok(sv.into())
        }
        HrType::Named(ref name)
            if val.is_struct_value() && cg.lookup_struct_type(name).is_some() =>
        {
            let (Some(offsets), Some(ftypes)) = (
                cg.lookup_struct_field_offsets(name),
                cg.lookup_struct_field_types(name),
            ) else {
                return Ok(val);
            };
            let mut fields: Vec<(u32, HrType)> = offsets
                .iter()
                .filter_map(|(fname, &idx)| {
                    let fty = ftypes.get(fname)?;
                    llvm_type_needs_rebound(cg, fty, depth + 1).then(|| (idx, fty.clone()))
                })
                .collect();
            if fields.is_empty() {
                return Ok(val);
            }
            fields.sort_by_key(|(idx, _)| *idx);
            let mut sv = val.into_struct_value();
            for (idx, fty) in fields {
                let fval = cg
                    .builder
                    .build_extract_value(sv, idx, "rebound_fld")
                    .map_err(|e| expr_err(format!("rebound extract field {idx} failed: {e}")))?;
                let cloned = clone_llvm_value_for_type(cg, fval, &fty, function, depth + 1)?;
                sv = cg
                    .builder
                    .build_insert_value(sv, cloned, idx, "rebound_set")
                    .map_err(|e| expr_err(format!("rebound insert field {idx} failed: {e}")))?
                    .into_struct_value();
            }
            Ok(sv.into())
        }
        HrType::Named(ref name)
            if val.is_struct_value()
                && cg.lookup_struct_type(name).is_none()
                && cg.inline_scalar_enum_arity(name).is_none() =>
        {
            let Some(decl) = lookup_llvm_enum_decl(cg, name).cloned() else {
                return Ok(val);
            };
            if !decl.variants.iter().any(|v| !v.fields.is_empty()) {
                return Ok(val);
            }
            clone_llvm_boxed_enum_value(cg, val.into_struct_value(), &decl, function, depth)
        }
        HrType::Named(ref name) if val.is_int_value() && cg.lookup_struct_type(name).is_none() => {
            call_unary_clone(cg, "hr_clone", val, "clone_call")
        }
        _ => Ok(val),
    }
}

pub(crate) fn compile_rebound<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let val = compile_expr(cg, value, function)?;
    let Some(hr_ty) = infer_hr_type(cg, value) else {
        return Ok(val);
    };
    clone_llvm_value_for_type(cg, val, &hr_ty, function, 0)
}

/// Materializes a standalone value-position range (`start..end` or `start..=end`)
/// into an owned `[d-_-b]` runtime array handle.
pub(crate) fn compile_llvm_range_array<'ctx>(
    cg: &mut Codegen<'ctx>,
    start: &Expr,
    end: &Expr,
    inclusive: bool,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let start_raw = compile_expr(cg, start, function)?;
    let end_raw = compile_expr(cg, end, function)?;
    let start_i64 = coerce_to_i64(cg, start_raw)?;
    let end_i64 = coerce_to_i64(cg, end_raw)?;

    let new_fn = cg
        .module
        .get_function("hr_array_new_int")
        .ok_or_else(|| expr_err("hr_array_new_int not declared".to_string()))?;
    let push_fn = cg
        .module
        .get_function("hr_array_push_int")
        .ok_or_else(|| expr_err("hr_array_push_int not declared".to_string()))?;

    let arr_handle = cg
        .builder
        .build_call(new_fn, &[], "range_arr")
        .map_err(|e| expr_err(format!("hr_array_new_int call failed: {e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err("hr_array_new_int returned void".to_string()))?;

    let i64_ty = cg.i64_type();
    let cur_alloca = cg.create_entry_alloca(function, "range_cur", i64_ty.into());
    cg.builder
        .build_store(cur_alloca, start_i64)
        .map_err(|e| expr_err(format!("range cur store failed: {e}")))?;

    let cond_bb = cg.context.append_basic_block(function, "range_cond");
    let body_bb = cg.context.append_basic_block(function, "range_body");
    let exit_bb = cg.context.append_basic_block(function, "range_exit");
    cg.builder
        .build_unconditional_branch(cond_bb)
        .map_err(|e| expr_err(format!("range br cond failed: {e}")))?;

    cg.builder.position_at_end(cond_bb);
    let cur_val = cg
        .builder
        .build_load(i64_ty, cur_alloca, "range_cur_v")
        .map_err(|e| expr_err(format!("range cur load failed: {e}")))?
        .into_int_value();
    let pred = if inclusive {
        IntPredicate::SLE
    } else {
        IntPredicate::SLT
    };
    let cmp = cg
        .builder
        .build_int_compare(pred, cur_val, end_i64, "range_cmp")
        .map_err(|e| expr_err(format!("range cmp failed: {e}")))?;
    cg.builder
        .build_conditional_branch(cmp, body_bb, exit_bb)
        .map_err(|e| expr_err(format!("range cond br failed: {e}")))?;

    cg.builder.position_at_end(body_bb);
    cg.builder
        .build_call(push_fn, &[arr_handle.into(), cur_val.into()], "")
        .map_err(|e| expr_err(format!("hr_array_push_int call failed: {e}")))?;
    let next_val = cg
        .builder
        .build_int_add(cur_val, i64_ty.const_int(1, false), "range_next")
        .map_err(|e| expr_err(format!("range add failed: {e}")))?;
    cg.builder
        .build_store(cur_alloca, next_val)
        .map_err(|e| expr_err(format!("range next store failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(cond_bb)
        .map_err(|e| expr_err(format!("range loop br failed: {e}")))?;

    cg.builder.position_at_end(exit_bb);
    Ok(arr_handle)
}
