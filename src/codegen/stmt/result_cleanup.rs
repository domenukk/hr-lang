//! Owned `Str` payload cleanup and clone helpers for LLVM `Option`/`Result` values.

use super::*;

const RESULT_TAG_ERR: u64 = 0;
const RESULT_TAG_OWNED_STR: u64 = 2;

/// Returns `Some(err_is_str)` when `hr_ty` resolves to an `Option` or `Result` aggregate.
pub(crate) fn result_or_option_str_err(cg: &Codegen<'_>, hr_ty: &HrType) -> Option<bool> {
    match crate::codegen::expr::resolve_codegen_alias(cg, hr_ty) {
        HrType::Option(_) => Some(false),
        HrType::Generic(g, _) if g == "Option" => Some(false),
        HrType::Result(_, err) => Some(matches!(
            crate::codegen::expr::resolve_codegen_alias(cg, err),
            HrType::Str
        )),
        HrType::Generic(g, args) if g == "Result" && args.len() == 2 => Some(matches!(
            crate::codegen::expr::resolve_codegen_alias(cg, &args[1]),
            HrType::Str
        )),
        _ => None,
    }
}

struct ResultStrFieldTarget<'a, 'ctx> {
    field_idx: u32,
    tag: inkwell::values::IntValue<'ctx>,
    expected_tag: u64,
    rt_fn: FunctionValue<'ctx>,
    label: &'a str,
}

fn emit_free_result_str_field<'ctx>(
    cg: &Codegen<'ctx>,
    sv: inkwell::values::StructValue<'ctx>,
    function: FunctionValue<'ctx>,
    target: &ResultStrFieldTarget<'_, 'ctx>,
) -> Result<(), Vec<HrError>> {
    let label = target.label;
    let matches_tag = cg
        .builder
        .build_int_compare(
            IntPredicate::EQ,
            target.tag,
            target.tag.get_type().const_int(target.expected_tag, false),
            &format!("{label}_cmp"),
        )
        .map_err(|e| stmt_err(format!("result cleanup tag cmp failed: {e}")))?;
    let free_bb = cg
        .context
        .append_basic_block(function, &format!("{label}_free"));
    let cont_bb = cg
        .context
        .append_basic_block(function, &format!("{label}_cont"));
    cg.builder
        .build_conditional_branch(matches_tag, free_bb, cont_bb)
        .map_err(|e| stmt_err(format!("result cleanup br failed: {e}")))?;
    cg.builder.position_at_end(free_bb);
    let field_val = cg
        .builder
        .build_extract_value(sv, target.field_idx, &format!("{label}_val"))
        .map_err(|e| stmt_err(format!("result cleanup extract failed: {e}")))?;
    let ptr_val = crate::codegen::expr::coerce_to_ptr(cg, field_val)?;
    cg.builder
        .build_call(target.rt_fn, &[ptr_val.into()], &format!("{label}_call"))
        .map_err(|e| stmt_err(format!("result cleanup hr_str_free failed: {e}")))?;
    cg.builder
        .build_unconditional_branch(cont_bb)
        .map_err(|e| stmt_err(format!("result cleanup cont br failed: {e}")))?;
    cg.builder.position_at_end(cont_bb);
    Ok(())
}

/// Frees any owned heap `Str` payload stored in an `Option`/`Result` struct (`tag == 2`, or
/// `tag == 0` when the error arm is `Str` or the 3-field runtime ABI is used).
pub(crate) fn emit_free_result_str_payload<'ctx>(
    cg: &Codegen<'ctx>,
    sv: inkwell::values::StructValue<'ctx>,
    err_is_str: bool,
) -> Result<(), Vec<HrError>> {
    let field_count = sv.get_type().count_fields();
    if field_count < 2
        || !sv
            .get_type()
            .get_field_type_at_index(0)
            .is_some_and(|t| t.is_int_type())
    {
        return Ok(());
    }
    let Some(free_fn) = cg.module.get_function("hr_str_free") else {
        return Ok(());
    };
    let function = cg
        .builder
        .get_insert_block()
        .and_then(|bb| bb.get_parent())
        .ok_or_else(|| stmt_err("no current function for result cleanup".to_string()))?;
    let tag = cg
        .builder
        .build_extract_value(sv, 0, "res_free_tag")
        .map_err(|e| stmt_err(format!("result cleanup extract tag failed: {e}")))?
        .into_int_value();
    if sv
        .get_type()
        .get_field_type_at_index(1)
        .is_some_and(|t| t.is_int_type() || t.is_pointer_type())
    {
        emit_free_result_str_field(
            cg,
            sv,
            function,
            &ResultStrFieldTarget {
                field_idx: 1,
                tag,
                expected_tag: RESULT_TAG_OWNED_STR,
                rt_fn: free_fn,
                label: "res_ok_drop",
            },
        )?;
    }
    if err_is_str || field_count == 3 {
        let err_idx = field_count - 1;
        if sv
            .get_type()
            .get_field_type_at_index(err_idx)
            .is_some_and(|t| t.is_int_type() || t.is_pointer_type())
        {
            emit_free_result_str_field(
                cg,
                sv,
                function,
                &ResultStrFieldTarget {
                    field_idx: err_idx,
                    tag,
                    expected_tag: RESULT_TAG_ERR,
                    rt_fn: free_fn,
                    label: "res_err_drop",
                },
            )?;
        }
    }
    Ok(())
}

fn emit_clone_result_str_field<'ctx>(
    cg: &Codegen<'ctx>,
    sv: inkwell::values::StructValue<'ctx>,
    function: FunctionValue<'ctx>,
    target: &ResultStrFieldTarget<'_, 'ctx>,
) -> Result<inkwell::values::StructValue<'ctx>, Vec<HrError>> {
    let label = target.label;
    let start_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| stmt_err("missing insert block cloning result payload".to_string()))?;
    let matches_tag = cg
        .builder
        .build_int_compare(
            IntPredicate::EQ,
            target.tag,
            target.tag.get_type().const_int(target.expected_tag, false),
            &format!("{label}_cmp"),
        )
        .map_err(|e| stmt_err(format!("result clone tag cmp failed: {e}")))?;
    let dup_bb = cg
        .context
        .append_basic_block(function, &format!("{label}_dup"));
    let merge_bb = cg
        .context
        .append_basic_block(function, &format!("{label}_merge"));
    cg.builder
        .build_conditional_branch(matches_tag, dup_bb, merge_bb)
        .map_err(|e| stmt_err(format!("result clone br failed: {e}")))?;
    cg.builder.position_at_end(dup_bb);
    let orig_field = cg
        .builder
        .build_extract_value(sv, target.field_idx, &format!("{label}_orig"))
        .map_err(|e| stmt_err(format!("result clone extract failed: {e}")))?;
    let ptr_val = crate::codegen::expr::coerce_to_ptr(cg, orig_field)?;
    let dup_call = cg
        .builder
        .build_call(target.rt_fn, &[ptr_val.into()], &format!("{label}_call"))
        .map_err(|e| stmt_err(format!("result clone hr_str_dup failed: {e}")))?;
    let updated_sv = match dup_call.try_as_basic_value().basic() {
        Some(dup_ptr) => {
            let packed = coerce_value_to_type(cg, dup_ptr, orig_field.get_type())?;
            cg.builder
                .build_insert_value(sv, packed, target.field_idx, &format!("{label}_ins"))
                .map_err(|e| stmt_err(format!("result clone insert failed: {e}")))?
                .into_struct_value()
        }
        None => sv,
    };
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| stmt_err(format!("result clone merge br failed: {e}")))?;
    cg.builder.position_at_end(merge_bb);
    let phi = cg
        .builder
        .build_phi(sv.get_type(), &format!("{label}_phi"))
        .map_err(|e| stmt_err(format!("result clone phi failed: {e}")))?;
    let sv_b: BasicValueEnum<'ctx> = sv.into();
    let upd_b: BasicValueEnum<'ctx> = updated_sv.into();
    phi.add_incoming(&[(&sv_b, start_bb), (&upd_b, dup_bb)]);
    Ok(phi.as_basic_value().into_struct_value())
}

/// Duplicates any owned heap `Str` payload inside a borrowed `Option`/`Result` struct value.
pub(crate) fn emit_clone_result_str_payload<'ctx>(
    cg: &Codegen<'ctx>,
    mut sv: inkwell::values::StructValue<'ctx>,
    err_is_str: bool,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let field_count = sv.get_type().count_fields();
    if field_count < 2
        || !sv
            .get_type()
            .get_field_type_at_index(0)
            .is_some_and(|t| t.is_int_type())
    {
        return Ok(sv.into());
    }
    let Some(dup_fn) = cg.module.get_function("hr_str_dup") else {
        return Ok(sv.into());
    };
    let tag = cg
        .builder
        .build_extract_value(sv, 0, "res_clone_tag")
        .map_err(|e| stmt_err(format!("result clone extract tag failed: {e}")))?
        .into_int_value();
    if sv
        .get_type()
        .get_field_type_at_index(1)
        .is_some_and(|t| t.is_int_type() || t.is_pointer_type())
    {
        sv = emit_clone_result_str_field(
            cg,
            sv,
            function,
            &ResultStrFieldTarget {
                field_idx: 1,
                tag,
                expected_tag: RESULT_TAG_OWNED_STR,
                rt_fn: dup_fn,
                label: "res_ok_str",
            },
        )?;
    }
    if err_is_str || field_count == 3 {
        let err_idx = field_count - 1;
        if sv
            .get_type()
            .get_field_type_at_index(err_idx)
            .is_some_and(|t| t.is_int_type() || t.is_pointer_type())
        {
            sv = emit_clone_result_str_field(
                cg,
                sv,
                function,
                &ResultStrFieldTarget {
                    field_idx: err_idx,
                    tag,
                    expected_tag: RESULT_TAG_ERR,
                    rt_fn: dup_fn,
                    label: "res_err_str",
                },
            )?;
        }
    }
    Ok(sv.into())
}

/// Resolves `(inner_ok_ty, err_is_str)` for an `Option`/`Result` expression type.
pub(crate) fn unwrap_try_propagate_types(
    cg: &Codegen<'_>,
    src_ty: Option<HrType>,
) -> (Option<HrType>, bool) {
    let Some(ty) = src_ty else {
        return (None, false);
    };
    let err_is_str = matches!(result_or_option_str_err(cg, &ty), Some(true));
    let inner = match crate::codegen::expr::resolve_codegen_alias(cg, &ty) {
        HrType::Option(inner) | HrType::Result(inner, _) => {
            Some(crate::codegen::expr::resolve_codegen_alias(cg, inner).clone())
        }
        HrType::Generic(g, args) if g == "Option" || g == "Result" => args
            .first()
            .map(|a| crate::codegen::expr::resolve_codegen_alias(cg, a).clone()),
        _ => None,
    };
    (inner, err_is_str)
}

/// Allocates a `bool` baggage flag slot on the stack, or on the heap via `alloc_checked_box`
/// when `name` is captured by a closure so an escaping closure never writes to a dead stack frame.
pub(crate) fn alloc_baggage_flag<'ctx>(
    cg: &mut Codegen<'ctx>,
    function: FunctionValue<'ctx>,
    name: &str,
) -> Result<inkwell::values::PointerValue<'ctx>, Vec<HrError>> {
    let bool_ty = cg.context.bool_type();
    if cg.closure_captured_vars.contains(name) {
        let box_ty = cg.context.struct_type(&[bool_ty.into()], false);
        crate::codegen::expr::expr_threads::alloc_checked_box(
            cg,
            box_ty,
            &format!("{name}_baggage_box"),
            function,
        )
    } else {
        Ok(cg.create_entry_alloca(function, &format!("{name}_baggage_flag"), bool_ty.into()))
    }
}

/// Ghosts an owned `Option`/`Result` ident when consumed, or returns `true` when the source
/// is borrowed so callers clone its string payload instead of aliasing ownership.
pub(crate) fn consume_or_check_borrowed_result_source<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<bool, Vec<HrError>> {
    match value {
        Expr::Ident { name, .. } => {
            let resolved = cg.resolve_var_name(name);
            let is_owned_local = cg.variables.contains_key(&resolved)
                && (cg.baggage_flags.contains_key(&resolved)
                    || matches!(
                        cg.static_ownership.get(&resolved),
                        None | Some(OwnershipState::Owned)
                    ));
            if is_owned_local {
                cg.check_and_emit_move_ghosting(value, function)?;
                Ok(false)
            } else {
                Ok(true)
            }
        }
        Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => Ok(true),
        _ => Ok(false),
    }
}
