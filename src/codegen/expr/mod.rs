//! Expression code generation for HR-Lang.

use inkwell::{
    types::BasicTypeEnum,
    values::{
        BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue, IntValue, PointerValue,
    },
    AddressSpace, FloatPredicate, IntPredicate,
};

pub(crate) use super::{coerce_to_i64, hr_type_to_llvm, result_type, stmt, Codegen};
use crate::{
    ast::{types::HrType, BinOp, Expr, UnaryOp},
    error::{ErrorKind, HrError},
    span::Span,
};

/// Compiles an expression with an optional expected target `HrType` (used e.g. for empty `[]` literals).
pub(crate) fn compile_expr_with_expected<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    expected_ty: Option<&HrType>,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if let Expr::ArrayLit { elements, .. } = expr {
        return compile_array_lit_with_expected(cg, elements, expected_ty, function);
    }
    if let Expr::Loot { handle, span } = expr {
        return compile_debrief_with_expected(cg, handle, expected_ty, *span, function);
    }
    compile_expr(cg, expr, function)
}

/// Compiles an expression and returns the resulting LLVM value.
pub(crate) fn compile_expr<'ctx>(
    cg: &mut Codegen<'ctx>,
    expr: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    match expr {
        Expr::IntLit { value, .. } => compile_int_lit(cg, *value),
        Expr::FloatLit { value, .. } => compile_float_lit(cg, value),
        Expr::BoolLit { value, .. } => compile_bool_lit(cg, *value),
        Expr::StringLit { value, .. } => compile_string_lit(cg, value),
        Expr::TemplateLit { source, .. } => compile_string_lit(cg, source),
        Expr::StringInterpolation { parts, .. } => {
            compile_string_interpolation(cg, parts, function)
        }
        Expr::Ident { name, .. } => {
            if !cg.variables.contains_key(name) {
                if let Some((ename, tag, fields)) = cg.find_variant(std::slice::from_ref(name)) {
                    let inl = cg.inline_scalar_enum_arity(&ename);
                    return compile_enum_val(cg, tag, &[], &fields, inl, function);
                }
            }
            compile_ident(cg, name)
        }
        Expr::BinaryOp {
            left, op, right, ..
        } => compile_binop(cg, left, *op, right, function),
        Expr::UnaryOp { op, operand, .. } => compile_unaryop(cg, *op, operand, function),
        Expr::Call {
            callee,
            args,
            labels,
            ..
        } => compile_call(cg, callee, args, labels, function),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => compile_if_expr(cg, condition, then_body, else_body, function),
        Expr::Ok { value, .. } => compile_ok(cg, value, function),
        Expr::Err { value, .. } => compile_err(cg, value, function),
        Expr::Some { value, .. } => compile_some(cg, value, function),
        Expr::None { .. } => compile_none(cg),
        Expr::Cast {
            value, target_type, ..
        } => compile_cast(cg, value, target_type, function),
        Expr::FieldAccess { object, field, .. } => {
            compile_field_access(cg, object, field, function)
        }
        Expr::Index { object, index, .. } => compile_index(cg, object, index, function),
        Expr::PathExpr { segments, .. } => {
            if let Some((ename, tag, fields)) = cg.find_variant(segments) {
                let inl = cg.inline_scalar_enum_arity(&ename);
                compile_enum_val(cg, tag, &[], &fields, inl, function)
            } else {
                compile_path_expr(cg, segments)
            }
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            labels,
            ..
        } => compile_method_call(cg, receiver, method, args, labels, function),
        Expr::HashMapLit { entries, .. } => compile_hashmap_lit(cg, entries, function),
        Expr::ArrayLit { elements, .. } => {
            compile_array_lit_with_expected(cg, elements, None, function)
        }
        Expr::Length { value, .. } => compile_length(cg, value, function),
        Expr::Yeet {
            collection, value, ..
        } => compile_yeet(cg, collection, value, function),
        Expr::Withdraw { collection, .. } => compile_withdraw(cg, collection, function),
        Expr::StructLit { name, fields, .. } => compile_struct_lit(cg, name, fields, function),
        Expr::TupleLit { elements, .. } => compile_tuple_lit(cg, elements, function),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => super::stmt::compile_match(cg, scrutinee, arms, true, function),
        Expr::Rebound { value, .. } => compile_rebound(cg, value, function),
        Expr::CharLit { value, .. } => compile_char_lit(cg, *value),
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            if is_place(value) {
                match resolve_place(cg, value, function) {
                    Ok(place) => return Ok(place.ptr.into()),
                    Err(_not_place) => return compile_rvalue_ref_tmp(cg, value, function),
                }
            }
            compile_rvalue_ref_tmp(cg, value, function)
        }
        Expr::Deref { .. } => {
            let place = resolve_place(cg, expr, function)?;
            let val = cg
                .builder
                .build_load(place.llvm_ty, place.ptr, "deref_load")
                .map_err(|e| expr_err(format!("deref load failed: {e}")))?;
            Ok(val)
        }
        Expr::SelfRef { .. } => {
            let self_key = if cg.variables.contains_key(&cg.resolve_var_name("self")) {
                "self"
            } else {
                "me"
            };
            compile_ident(cg, self_key)
        }
        Expr::Range { span, .. } | Expr::RangeInclusive { span, .. } => {
            // Range expressions used in for-loop headers are destructured by
            // compile_for directly. Standalone range values are not yet
            // supported in compiled mode.
            Err(vec![HrError::new(
                ErrorKind::Io,
                "range expressions are only supported inside for-loop headers in compiled mode",
                Some(*span),
            )])
        }
        Expr::TryPropagate { value, span } => compile_try_propagate(cg, value, *span, function),
        Expr::Closure { params, body, span } => {
            compile_closure_like(cg, params, Some(body), None, *span, function)
        }
        Expr::Lambda { params, body, span } => {
            compile_closure_like(cg, params, None, Some(body), *span, function)
        }
        Expr::SideQuest { body, span } => compile_delegate(cg, body, *span, function),
        Expr::Loot { handle, span } => {
            compile_debrief_with_expected(cg, handle, None, *span, function)
        }
    }
}

fn compile_rvalue_ref_tmp<'ctx>(
    cg: &mut Codegen<'ctx>,
    value: &Expr,
    function: FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let val = compile_expr(cg, value, function)?;
    let temp_alloca = cg.create_entry_alloca(function, "rvalue_ref_tmp", val.get_type());
    cg.builder
        .build_store(temp_alloca, val)
        .map_err(|e| expr_err(format!("store temp ref failed: {e}")))?;
    Ok(temp_alloca.into())
}

pub(crate) fn compile_int_lit<'ctx>(
    cg: &Codegen<'ctx>,
    value: i64,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    Ok(cg.i64_type().const_int(value as u64, true).into())
}

/// Compiles a char literal to its Unicode codepoint as i64.
pub(crate) fn compile_char_lit<'ctx>(
    cg: &Codegen<'ctx>,
    value: char,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    Ok(cg.i64_type().const_int(value as u64, false).into())
}

pub(crate) fn compile_float_lit<'ctx>(
    cg: &Codegen<'ctx>,
    value: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let f: f64 = value.parse().map_err(|e| {
        vec![HrError::new(
            ErrorKind::Io,
            format!("Invalid float literal '{value}': {e}"),
            None,
        )]
    })?;
    Ok(cg.f64_type().const_float(f).into())
}

pub(crate) fn compile_bool_lit<'ctx>(
    cg: &Codegen<'ctx>,
    value: bool,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    Ok(cg.bool_type().const_int(value as u64, false).into())
}

pub(crate) fn compile_string_lit<'ctx>(
    cg: &Codegen<'ctx>,
    value: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let global = cg
        .builder
        .build_global_string_ptr(value, "str")
        .map_err(|e| expr_err(format!("Failed to build string: {e}")))?;

    Ok(global.as_pointer_value().into())
}

pub(crate) fn compile_ident<'ctx>(
    cg: &Codegen<'ctx>,
    name: &str,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let resolved_name = cg.resolve_var_name(name);

    // Check local variables first.
    if let Some(ptr) = cg.variables.get(&resolved_name) {
        let load_ty = cg
            .var_types
            .get(&resolved_name)
            .copied()
            .unwrap_or_else(|| cg.i64_type().into());
        let val = cg
            .builder
            .build_load(load_ty, *ptr, &resolved_name)
            .map_err(|e| expr_err(format!("Failed to load variable '{name}': {e}")))?;
        return Ok(val);
    }

    // Fall back to global constants.
    if let Some(ptr) = cg.globals.get(&resolved_name) {
        let global_ty = cg
            .global_types
            .get(&resolved_name)
            .copied()
            .unwrap_or_else(|| cg.i64_type().into());
        // For string literal constants in .rodata, the global pointer IS the string pointer.
        if matches!(global_ty, BasicTypeEnum::PointerType(_)) {
            let is_const = cg
                .module
                .get_global(&resolved_name)
                .or_else(|| cg.module.get_global(&format!(".str.{resolved_name}")))
                .is_some_and(|g| g.is_constant());
            if is_const {
                return Ok((*ptr).into());
            }
        }
        // For variable globals, load the value from memory.
        let val = cg
            .builder
            .build_load(global_ty, *ptr, &resolved_name)
            .map_err(|e| expr_err(format!("Failed to load global '{name}': {e}")))?;
        return Ok(val);
    }

    let resolved_fn = cg
        .resolve_function_name(name, &cg.current_namespace)
        .unwrap_or_else(|| name.to_string());
    if let Some(&fn_val) = cg.functions.get(&resolved_fn) {
        let callable = match fn_val.get_type().get_return_type() {
            Some(BasicTypeEnum::IntType(it)) if it.get_bit_width() == 1 => {
                get_or_create_bool_fn_thunk(cg, &resolved_fn, fn_val)?
            }
            _ => fn_val,
        };
        let fn_ptr = callable.as_global_value().as_pointer_value();
        let fn_ptr_int = cg
            .builder
            .build_ptr_to_int(fn_ptr, cg.i64_type(), "fn_val_ptr")
            .map_err(|e| expr_err(format!("Failed to cast function '{name}' to int: {e}")))?;
        return Ok(fn_ptr_int.into());
    }

    Err(expr_err(format!(
        "Variable '{name}' not found in codegen scope"
    )))
}

pub(crate) fn compile_binop<'ctx>(
    cg: &mut Codegen<'ctx>,
    left: &Expr,
    op: BinOp,
    right: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    // Handle Concat before general dispatch — it operates on strings (pointers)
    if op == BinOp::Concat {
        return compile_concat(cg, left, right, function);
    }

    // Handle short-circuit logical operators with proper branching
    if op == BinOp::And {
        return compile_short_circuit_and(cg, left, right, function);
    }
    if op == BinOp::Or {
        return compile_short_circuit_or(cg, left, right, function);
    }

    let lhs_raw_ty = infer_hr_type(cg, left);
    let rhs_raw_ty = infer_hr_type(cg, right);
    let raw_lhs = compile_expr(cg, left, function)?;
    let raw_rhs = compile_expr(cg, right, function)?;
    let (lhs, lhs_ty, rhs, rhs_ty) = if op == BinOp::Eq || op == BinOp::Ne {
        let (l, lt) = deref_refs_for_value(cg, raw_lhs, lhs_raw_ty)?;
        let (r, rt) = deref_refs_for_value(cg, raw_rhs, rhs_raw_ty)?;
        (l, lt, r, rt)
    } else {
        (raw_lhs, lhs_raw_ty, raw_rhs, rhs_raw_ty)
    };

    let lhs_is_str = is_c_string_value(cg, lhs, lhs_ty.as_ref());
    let rhs_is_str = is_c_string_value(cg, rhs, rhs_ty.as_ref());

    // String comparison: if both sides are C strings, use hr_str_eq
    if (op == BinOp::Eq || op == BinOp::Ne) && lhs_is_str && rhs_is_str {
        return compile_str_compare(cg, lhs, op, rhs);
    }

    // Mixed string/int equality — one side is a ptrtoint'd string (i64),
    // the other is a C string pointer.
    if (op == BinOp::Eq || op == BinOp::Ne)
        && (lhs_is_str || rhs_is_str)
        && (lhs.is_int_value() || rhs.is_int_value())
    {
        let ptr_ty = cg.context.ptr_type(inkwell::AddressSpace::default());
        let coerced_lhs = if lhs.is_int_value() {
            cg.builder
                .build_int_to_ptr(lhs.into_int_value(), ptr_ty, "lhs_itp")
                .map_err(|e| expr_err(format!("inttoptr failed: {e}")))?
                .into()
        } else {
            lhs
        };
        let coerced_rhs = if rhs.is_int_value() {
            cg.builder
                .build_int_to_ptr(rhs.into_int_value(), ptr_ty, "rhs_itp")
                .map_err(|e| expr_err(format!("inttoptr failed: {e}")))?
                .into()
        } else {
            rhs
        };
        return compile_str_compare(cg, coerced_lhs, op, coerced_rhs);
    }

    // Check if both are floats
    if lhs.is_float_value() && rhs.is_float_value() {
        return compile_float_binop(cg, lhs, op, rhs);
    }

    let sized_kind = if matches!(op, BinOp::Shl | BinOp::Shr) {
        lhs_ty
            .as_ref()
            .and_then(|t| resolve_codegen_alias(cg, t).sized_int_kind())
    } else {
        lhs_ty
            .as_ref()
            .and_then(|t| resolve_codegen_alias(cg, t).sized_int_kind())
            .or_else(|| {
                rhs_ty
                    .as_ref()
                    .and_then(|t| resolve_codegen_alias(cg, t).sized_int_kind())
            })
    };
    if let Some(kind) = sized_kind {
        return super::types_abi::compile_sized_int_binop(cg, lhs, op, rhs, kind);
    }

    compile_int_binop(cg, lhs, op, rhs)
}

/// Short-circuit And: if left is false, result is false; otherwise evaluate right.
pub(crate) fn compile_short_circuit_and<'ctx>(
    cg: &mut Codegen<'ctx>,
    left: &Expr,
    right: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let lhs = compile_expr(cg, left, function)?;
    let lhs_bool = to_i1(cg, lhs)?;

    let rhs_bb = cg.context.append_basic_block(function, "and_rhs");
    let merge_bb = cg.context.append_basic_block(function, "and_merge");

    let entry_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing insert block for and".to_string()))?;
    cg.builder
        .build_conditional_branch(lhs_bool, rhs_bb, merge_bb)
        .map_err(|e| expr_err(format!("and cond_br failed: {e}")))?;

    // Evaluate right-hand side
    cg.builder.position_at_end(rhs_bb);
    let rhs = compile_expr(cg, right, function)?;
    let rhs_bool = to_i1(cg, rhs)?;
    let rhs_end_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing rhs end block for and".to_string()))?;
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("and branch failed: {e}")))?;

    // Merge with PHI
    cg.builder.position_at_end(merge_bb);
    let phi = cg
        .builder
        .build_phi(cg.bool_type(), "and_result")
        .map_err(|e| expr_err(format!("and phi failed: {e}")))?;
    let false_val = cg.bool_type().const_int(0, false);
    phi.add_incoming(&[(&false_val, entry_bb), (&rhs_bool, rhs_end_bb)]);
    Ok(phi.as_basic_value())
}

/// Short-circuit Or: if left is true, result is true; otherwise evaluate right.
pub(crate) fn compile_short_circuit_or<'ctx>(
    cg: &mut Codegen<'ctx>,
    left: &Expr,
    right: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let lhs = compile_expr(cg, left, function)?;
    let lhs_bool = to_i1(cg, lhs)?;

    let rhs_bb = cg.context.append_basic_block(function, "or_rhs");
    let merge_bb = cg.context.append_basic_block(function, "or_merge");

    let entry_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing insert block for or".to_string()))?;
    cg.builder
        .build_conditional_branch(lhs_bool, merge_bb, rhs_bb)
        .map_err(|e| expr_err(format!("or cond_br failed: {e}")))?;

    // Evaluate right-hand side
    cg.builder.position_at_end(rhs_bb);
    let rhs = compile_expr(cg, right, function)?;
    let rhs_bool = to_i1(cg, rhs)?;
    let rhs_end_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing rhs end block for or".to_string()))?;
    cg.builder
        .build_unconditional_branch(merge_bb)
        .map_err(|e| expr_err(format!("or branch failed: {e}")))?;

    // Merge with PHI
    cg.builder.position_at_end(merge_bb);
    let phi = cg
        .builder
        .build_phi(cg.bool_type(), "or_result")
        .map_err(|e| expr_err(format!("or phi failed: {e}")))?;
    let true_val = cg.bool_type().const_int(1, false);
    phi.add_incoming(&[(&true_val, entry_bb), (&rhs_bool, rhs_end_bb)]);
    Ok(phi.as_basic_value())
}

/// Convert any value to i1 boolean for conditional branching.
pub(crate) fn to_i1<'ctx>(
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
                .map_err(|e| expr_err(format!("to_i1 compare failed: {e}")))
        }
    } else if val.is_float_value() {
        let fv = val.into_float_value();
        let zero = fv.get_type().const_float(0.0);
        cg.builder
            .build_float_compare(FloatPredicate::ONE, fv, zero, "ftobool")
            .map_err(|e| expr_err(format!("to_i1 float compare failed: {e}")))
    } else if val.is_pointer_value() {
        let pv = val.into_pointer_value();
        let null = pv.get_type().const_null();
        cg.builder
            .build_int_compare(
                IntPredicate::NE,
                cg.builder
                    .build_ptr_to_int(pv, cg.i64_type(), "ptr2int")
                    .map_err(|e| expr_err(format!("to_i1 ptrtoint failed: {e}")))?,
                cg.builder
                    .build_ptr_to_int(null, cg.i64_type(), "null2int")
                    .map_err(|e| expr_err(format!("to_i1 ptrtoint null failed: {e}")))?,
                "ptobool",
            )
            .map_err(|e| expr_err(format!("to_i1 ptr compare failed: {e}")))
    } else {
        Err(expr_err(format!(
            "to_i1: unsupported value type: {:?}",
            val.get_type()
        )))
    }
}

/// Compiles string concatenation via `hr_str_concat`.
pub(crate) fn compile_concat<'ctx>(
    cg: &mut Codegen<'ctx>,
    left: &Expr,
    right: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if let Some(joined) = try_compile_flattened_concat(cg, left, right, function)? {
        return Ok(joined);
    }
    let lhs_ty = infer_hr_type(cg, left);
    let rhs_ty = infer_hr_type(cg, right);
    let raw_lhs = compile_expr(cg, left, function)?;
    let raw_rhs = compile_expr(cg, right, function)?;
    let (lhs, _) = deref_refs_for_value(cg, raw_lhs, lhs_ty)?;
    let (rhs, _) = deref_refs_for_value(cg, raw_rhs, rhs_ty)?;
    let concat_fn = cg
        .module
        .get_function("hr_str_concat")
        .ok_or_else(|| expr_err("hr_str_concat not declared".to_string()))?;

    // Coerce both operands to pointers (hr_str_concat expects ptr, ptr)
    let lhs_ptr = coerce_to_str_ptr(cg, lhs)?;
    let rhs_ptr = coerce_to_str_ptr(cg, rhs)?;

    let result = cg
        .builder
        .build_call(concat_fn, &[lhs_ptr.into(), rhs_ptr.into()], "concat")
        .map_err(|e| expr_err(format!("concat call failed: {e}")))?;
    let val = match result.try_as_basic_value().basic() {
        Some(v) => v,
        None => cg
            .context
            .ptr_type(AddressSpace::default())
            .const_null()
            .into(),
    };
    // NOTE: We intentionally do NOT track concat results as temp_ptrs here.
    // In complex programs with concat chains inside conditionals/loops,
    // the temp cleanup can free values that don't dominate the free point
    // in LLVM IR, causing "Instruction does not dominate all uses" errors.
    // Proper temporary lifetime tracking requires control-flow analysis.
    Ok(val)
}

/// Coerces a value to a string pointer for concat/comparison operations.
/// If the value is already a pointer, returns it unchanged.
/// If the value is an integer, converts it to ptr via inttoptr (assumes
/// ptrtoint'd string pointer from match payloads).
pub(crate) fn coerce_to_str_ptr<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if val.is_pointer_value() {
        Ok(val)
    } else if val.is_int_value() {
        let ptr_ty = cg.context.ptr_type(inkwell::AddressSpace::default());
        let ptr = cg
            .builder
            .build_int_to_ptr(val.into_int_value(), ptr_ty, "concat_itp")
            .map_err(|e| expr_err(format!("inttoptr for concat failed: {e}")))?;
        Ok(ptr.into())
    } else {
        Ok(val)
    }
}

/// Compiles string Eq/Ne comparison via `hr_str_eq`.
pub(crate) fn compile_str_compare<'ctx>(
    cg: &Codegen<'ctx>,
    lhs: BasicValueEnum<'ctx>,
    op: BinOp,
    rhs: BasicValueEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let str_eq_fn = cg
        .module
        .get_function("hr_str_eq")
        .ok_or_else(|| expr_err("hr_str_eq not declared".to_string()))?;
    let result = cg
        .builder
        .build_call(str_eq_fn, &[lhs.into(), rhs.into()], "str_eq")
        .map_err(|e| expr_err(format!("str_eq call failed: {e}")))?;
    let eq_val = result
        .try_as_basic_value()
        .basic()
        .unwrap_or_else(|| cg.bool_type().const_int(0, false).into());
    let eq_int = eq_val.into_int_value();
    let zero = eq_int.get_type().const_int(0, false);
    let pred = if op == BinOp::Ne {
        IntPredicate::EQ
    } else {
        IntPredicate::NE
    };
    let cmp = cg
        .builder
        .build_int_compare(pred, eq_int, zero, "str_cmp")
        .map_err(|e| expr_err(format!("str_cmp failed: {e}")))?;
    Ok(cmp.into())
}

pub(crate) fn compile_int_binop<'ctx>(
    cg: &Codegen<'ctx>,
    lhs: BasicValueEnum<'ctx>,
    op: BinOp,
    rhs: BasicValueEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let mut l = if lhs.is_pointer_value() {
        cg.builder
            .build_ptr_to_int(lhs.into_pointer_value(), cg.i64_type(), "lhs_pti")
            .map_err(|e| expr_err(format!("ptrtoint failed: {e}")))?
    } else {
        lhs.into_int_value()
    };
    let mut r = if rhs.is_pointer_value() {
        cg.builder
            .build_ptr_to_int(rhs.into_pointer_value(), cg.i64_type(), "rhs_pti")
            .map_err(|e| expr_err(format!("ptrtoint failed: {e}")))?
    } else {
        rhs.into_int_value()
    };

    // Normalize bitwidths: if one operand is narrower (e.g. i1 vs i64),
    // zero-extend the narrower to match the wider type.
    let lw = l.get_type().get_bit_width();
    let rw = r.get_type().get_bit_width();
    if lw < rw {
        l = cg
            .builder
            .build_int_z_extend(l, r.get_type(), "zext_lhs")
            .map_err(|e| expr_err(format!("zext lhs failed: {e}")))?;
    } else if rw < lw {
        r = cg
            .builder
            .build_int_z_extend(r, l.get_type(), "zext_rhs")
            .map_err(|e| expr_err(format!("zext rhs failed: {e}")))?;
    }
    let get_power_of_two = |val: IntValue<'ctx>| -> Option<(u32, u64)> {
        let const_val = val.get_zero_extended_constant()?;
        if const_val > 0 && (const_val & (const_val - 1)) == 0 {
            Some((const_val.trailing_zeros(), const_val))
        } else {
            None
        }
    };

    let emit_zero_guard =
        |cg: &Codegen<'ctx>, divisor: IntValue<'ctx>, op_name: &str| -> Result<(), Vec<HrError>> {
            let current_bb = cg
                .builder
                .get_insert_block()
                .ok_or_else(|| expr_err(format!("missing insert block for {op_name}")))?;
            let parent_fn = current_bb
                .get_parent()
                .ok_or_else(|| expr_err(format!("missing parent function for {op_name}")))?;
            let zero = divisor.get_type().const_int(0, false);
            let is_zero = cg
                .builder
                .build_int_compare(
                    IntPredicate::EQ,
                    divisor,
                    zero,
                    &format!("is_zero_{op_name}"),
                )
                .map_err(|e| expr_err(format!("zero cmp failed: {e}")))?;

            let panic_bb = cg
                .context
                .append_basic_block(parent_fn, &format!("zero_{op_name}_panic"));
            let safe_bb = cg
                .context
                .append_basic_block(parent_fn, &format!("safe_{op_name}"));

            cg.builder
                .build_conditional_branch(is_zero, panic_bb, safe_bb)
                .map_err(|e| expr_err(format!("zero_{op_name} cond br failed: {e}")))?;

            // Emit panic block
            cg.builder.position_at_end(panic_bb);
            let panic_fn = match cg.module.get_function("hr_zero_div_panic") {
                Some(f) => f,
                None => {
                    let void_ty = cg.context.void_type();
                    let fn_ty = void_ty.fn_type(&[], false);
                    cg.module.add_function("hr_zero_div_panic", fn_ty, None)
                }
            };
            cg.builder
                .build_call(panic_fn, &[], "")
                .map_err(|e| expr_err(format!("panic call failed: {e}")))?;
            cg.builder
                .build_unreachable()
                .map_err(|e| expr_err(format!("unreachable failed: {e}")))?;

            // Position at safe_bb for the actual operation
            cg.builder.position_at_end(safe_bb);
            Ok(())
        };

    if let Some(checked_val) = checked_arith::try_emit_checked_i64_binop(cg, op, l, r)? {
        return Ok(checked_val);
    }

    let result = match op {
        BinOp::Add => cg.builder.build_int_add(l, r, "add"),
        BinOp::Sub => cg.builder.build_int_sub(l, r, "sub"),
        BinOp::Mul => {
            if let Some((shift, _)) = get_power_of_two(r) {
                let shift_val = l.get_type().const_int(shift as u64, false);
                cg.builder.build_left_shift(l, shift_val, "shl")
            } else if let Some((shift, _)) = get_power_of_two(l) {
                let shift_val = r.get_type().const_int(shift as u64, false);
                cg.builder.build_left_shift(r, shift_val, "shl")
            } else {
                cg.builder.build_int_mul(l, r, "mul")
            }
        }
        BinOp::Div | BinOp::Mod => {
            if let Some(c) = r.get_sign_extended_constant() {
                if c != 0 && c != -1 {
                    return if op == BinOp::Div {
                        cg.builder
                            .build_int_signed_div(l, r, "sdiv")
                            .map(Into::into)
                            .map_err(|e| expr_err(format!("sdiv failed: {e}")))
                    } else {
                        cg.builder
                            .build_int_signed_rem(l, r, "srem")
                            .map(Into::into)
                            .map_err(|e| expr_err(format!("srem failed: {e}")))
                    };
                }
            }
            emit_zero_guard(cg, r, if op == BinOp::Div { "div" } else { "mod" })?;
            let int_ty = l.get_type();
            let min_val = if int_ty.get_bit_width() == 64 {
                int_ty.const_int(i64::MIN as u64, true)
            } else {
                int_ty.const_int(1u64 << (int_ty.get_bit_width() - 1), true)
            };
            let neg_one = int_ty.const_all_ones();
            let one = int_ty.const_int(1, false);
            let is_min = cg
                .builder
                .build_int_compare(IntPredicate::EQ, l, min_val, "is_min")
                .map_err(|e| expr_err(format!("min cmp failed: {e}")))?;
            let is_neg1 = cg
                .builder
                .build_int_compare(IntPredicate::EQ, r, neg_one, "is_neg1")
                .map_err(|e| expr_err(format!("neg1 cmp failed: {e}")))?;
            let is_ovf = cg
                .builder
                .build_and(is_min, is_neg1, "is_sdiv_ovf")
                .map_err(|e| expr_err(format!("ovf and failed: {e}")))?;
            let safe_r = cg
                .builder
                .build_select(is_ovf, one, r, "safe_divisor")
                .map_err(|e| expr_err(format!("safe_divisor select failed: {e}")))?
                .into_int_value();
            if op == BinOp::Div {
                cg.builder.build_int_signed_div(l, safe_r, "sdiv")
            } else {
                cg.builder.build_int_signed_rem(l, safe_r, "srem")
            }
        }
        BinOp::Lt => {
            let cmp = cg
                .builder
                .build_int_compare(IntPredicate::SLT, l, r, "lt")
                .map_err(|e| expr_err(format!("icmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Gt => {
            let cmp = cg
                .builder
                .build_int_compare(IntPredicate::SGT, l, r, "gt")
                .map_err(|e| expr_err(format!("icmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Le => {
            let cmp = cg
                .builder
                .build_int_compare(IntPredicate::SLE, l, r, "le")
                .map_err(|e| expr_err(format!("icmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Ge => {
            let cmp = cg
                .builder
                .build_int_compare(IntPredicate::SGE, l, r, "ge")
                .map_err(|e| expr_err(format!("icmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Eq => {
            let cmp = cg
                .builder
                .build_int_compare(IntPredicate::EQ, l, r, "eq")
                .map_err(|e| expr_err(format!("icmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Ne => {
            let cmp = cg
                .builder
                .build_int_compare(IntPredicate::NE, l, r, "ne")
                .map_err(|e| expr_err(format!("icmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::And => cg.builder.build_and(l, r, "and"),
        BinOp::Or => cg.builder.build_or(l, r, "or"),
        BinOp::BitAnd => cg.builder.build_and(l, r, "bitand"),
        BinOp::BitOr => cg.builder.build_or(l, r, "bitor"),
        BinOp::BitXor => cg.builder.build_xor(l, r, "bitxor"),
        BinOp::Shl => {
            let mask = cg.i64_type().const_int(63, false);
            let masked_r = cg
                .builder
                .build_and(r, mask, "shl_mask")
                .map_err(|e| expr_err(format!("shl mask failed: {e}")))?;
            cg.builder.build_left_shift(l, masked_r, "shl")
        }
        BinOp::Shr => {
            let mask = cg.i64_type().const_int(63, false);
            let masked_r = cg
                .builder
                .build_and(r, mask, "shr_mask")
                .map_err(|e| expr_err(format!("shr mask failed: {e}")))?;
            cg.builder.build_right_shift(l, masked_r, true, "ashr")
        }
        BinOp::Pow => {
            let pow_fn = cg
                .module
                .get_function("hr_math_pow_int")
                .ok_or_else(|| expr_err("hr_math_pow_int not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(pow_fn, &[l.into(), r.into()], "pow_call")
                .map_err(|e| expr_err(format!("pow call failed: {e}")))?;
            let val = call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.i64_type().const_int(0, false).into());
            return Ok(val);
        }
        _ => {
            return Err(expr_err(format!(
                "unhandled integer binary operator: {op:?}"
            )));
        }
    }
    .map_err(|e| expr_err(format!("int binop failed: {e}")))?;
    Ok(result.into())
}

pub(crate) fn compile_float_binop<'ctx>(
    cg: &Codegen<'ctx>,
    lhs: BasicValueEnum<'ctx>,
    op: BinOp,
    rhs: BasicValueEnum<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let l = lhs.into_float_value();
    let r = rhs.into_float_value();
    let result = match op {
        BinOp::Add => cg.builder.build_float_add(l, r, "fadd"),
        BinOp::Sub => cg.builder.build_float_sub(l, r, "fsub"),
        BinOp::Mul => cg.builder.build_float_mul(l, r, "fmul"),
        BinOp::Div | BinOp::Mod => compile_checked_float_div_mod(cg, l, r, op == BinOp::Mod),
        BinOp::Lt => {
            let cmp = cg
                .builder
                .build_float_compare(FloatPredicate::OLT, l, r, "flt")
                .map_err(|e| expr_err(format!("fcmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Le => {
            let cmp = cg
                .builder
                .build_float_compare(FloatPredicate::OLE, l, r, "fle")
                .map_err(|e| expr_err(format!("fcmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Gt => {
            let cmp = cg
                .builder
                .build_float_compare(FloatPredicate::OGT, l, r, "fgt")
                .map_err(|e| expr_err(format!("fcmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Ge => {
            let cmp = cg
                .builder
                .build_float_compare(FloatPredicate::OGE, l, r, "fge")
                .map_err(|e| expr_err(format!("fcmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Eq => {
            let cmp = cg
                .builder
                .build_float_compare(FloatPredicate::OEQ, l, r, "feq")
                .map_err(|e| expr_err(format!("fcmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Ne => {
            let cmp = cg
                .builder
                .build_float_compare(FloatPredicate::UNE, l, r, "fne")
                .map_err(|e| expr_err(format!("fcmp failed: {e}")))?;
            return Ok(cmp.into());
        }
        BinOp::Pow => {
            let pow_fn = cg
                .module
                .get_function("hr_math_pow_float")
                .ok_or_else(|| expr_err("hr_math_pow_float not declared".to_string()))?;
            let call = cg
                .builder
                .build_call(pow_fn, &[l.into(), r.into()], "fpow_call")
                .map_err(|e| expr_err(format!("fpow call failed: {e}")))?;
            let val = call
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| cg.f64_type().const_float(0.0).into());
            return Ok(val);
        }
        _ => {
            return Err(expr_err(format!("unhandled float binary operator: {op:?}")));
        }
    }
    .map_err(|e| expr_err(format!("float binop failed: {e}")))?;
    Ok(result.into())
}

pub(crate) fn compile_unaryop<'ctx>(
    cg: &mut Codegen<'ctx>,
    op: UnaryOp,
    operand: &Expr,
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let val = compile_expr(cg, operand, function)?;
    match op {
        UnaryOp::Neg => {
            if val.is_float_value() {
                let result = cg
                    .builder
                    .build_float_neg(val.into_float_value(), "fneg")
                    .map_err(|e| expr_err(format!("fneg failed: {e}")))?;
                Ok(result.into())
            } else {
                let result = cg
                    .builder
                    .build_int_neg(val.into_int_value(), "neg")
                    .map_err(|e| expr_err(format!("neg failed: {e}")))?;
                Ok(result.into())
            }
        }
        UnaryOp::Not => {
            let result = cg
                .builder
                .build_not(val.into_int_value(), "not")
                .map_err(|e| expr_err(format!("not failed: {e}")))?;
            Ok(result.into())
        }
        UnaryOp::BitNot => {
            let result = cg
                .builder
                .build_not(val.into_int_value(), "bitnot")
                .map_err(|e| expr_err(format!("bitnot failed: {e}")))?;
            Ok(result.into())
        }
    }
}

pub(crate) fn compile_call<'ctx>(
    cg: &mut Codegen<'ctx>,
    callee: &Expr,
    args: &[Expr],
    labels: &[Option<String>],
    function: inkwell::values::FunctionValue<'ctx>,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    if args.is_empty() {
        if matches!(callee, Expr::TemplateLit { .. } | Expr::StringLit { .. }) {
            return compile_expr(cg, callee, function);
        }
        if let Expr::Ident { name, .. } = callee {
            let resolved_fn = cg
                .resolve_function_name(name, &cg.current_namespace)
                .unwrap_or_else(|| name.to_string());
            if !cg.functions.contains_key(&resolved_fn)
                && !crate::stdlib::rust_bridge::is_registered(&resolved_fn)
            {
                let resolved_var = cg.resolve_var_name(name);
                let is_fn_var = matches!(
                    cg.var_hr_types
                        .get(&resolved_var)
                        .map(|t| resolve_codegen_alias(cg, t)),
                    Some(HrType::Function(..))
                );
                if cg.variables.contains_key(&resolved_var) && !is_fn_var {
                    return compile_expr(cg, callee, function);
                }
            }
        }
    }

    let variant_info = match callee {
        Expr::Ident { name, .. } => cg.find_variant(std::slice::from_ref(name)),
        Expr::PathExpr { segments, .. } => cg.find_variant(segments),
        _ => None,
    };

    if let Some((ename, tag, fields)) = variant_info {
        let inl = cg.inline_scalar_enum_arity(&ename);
        return compile_enum_val(cg, tag, args, &fields, inl, function);
    }

    match callee {
        Expr::Ident { name, .. } => {
            let resolved_var = cg.resolve_var_name(name);
            let is_local_fn_var = cg.variables.contains_key(&resolved_var)
                && matches!(
                    cg.var_hr_types
                        .get(&resolved_var)
                        .map(|t| resolve_codegen_alias(cg, t)),
                    Some(HrType::Function(..))
                );
            let resolved_name = cg
                .resolve_function_name(name, &cg.current_namespace)
                .unwrap_or_else(|| name.to_string());
            if is_local_fn_var
                || (!cg.functions.contains_key(&resolved_name)
                    && !crate::stdlib::rust_bridge::is_registered(&resolved_name)
                    && cg.variables.contains_key(&resolved_var))
            {
                return compile_indirect_closure_call(cg, callee, args, function);
            }
            if !cg.functions.contains_key(&resolved_name) {
                if matches!(
                    name.as_str(),
                    "abs" | "min" | "max" | "sqrt" | "pow" | "floor" | "ceil"
                ) {
                    return compile_llvm_math_call(cg, name, args, function);
                }
                if name == "env_var" {
                    return compile_direct_call(cg, "hr_io_env_var", args, labels, function);
                }
            }
            compile_direct_call(cg, &resolved_name, args, labels, function)
        }
        Expr::PathExpr { segments, .. } => {
            // Inline & overloaded math functions: abs, min, max, sqrt, floor, ceil, pow
            if segments.len() == 2 && segments[0] == "math" {
                let name = segments[1].as_str();
                if matches!(
                    name,
                    "abs" | "min" | "max" | "sqrt" | "pow" | "floor" | "ceil"
                ) {
                    return compile_llvm_math_call(cg, name, args, function);
                }
            }

            // Special handling for fmt::format — variadic via arity-specific functions
            if segments.len() == 2 && segments[0] == "fmt" && segments[1] == "format" {
                return compile_fmt_format(cg, args, function);
            }
            if segments.len() == 2 && segments[0] == "process" && segments[1] == "command" {
                return compile_process_command_call(cg, args, function);
            }
            if segments.len() == 2
                && segments[0] == "rizz"
                && matches!(segments[1].as_str(), "put_on")
            {
                return compile_rizz_put_on_call(cg, args, function);
            }
            if segments.len() == 2 && segments[0] == "hr" && segments[1] == "performance_review" {
                return compile_hr_performance_review(cg, args, function);
            }

            // Special handling for thread::spawn — compiles to pthread_create with wrapper
            if segments.len() == 2 && segments[0] == "thread" && segments[1] == "spawn" {
                return compile_thread_spawn(cg, args, function);
            }

            let resolved_name = cg
                .resolve_path_call(segments, &cg.current_namespace)
                .unwrap_or_else(|| format!("hr_{}", segments.join("_")));

            compile_direct_call(cg, &resolved_name, args, labels, function)
        }
        Expr::FieldAccess { object, field, .. } => {
            if matches!(
                infer_hr_type(cg, callee).map(|t| resolve_codegen_alias(cg, &t).clone()),
                Some(HrType::Function(..))
            ) {
                return compile_indirect_closure_call(cg, callee, args, function);
            }
            compile_method_call(cg, object, field, args, labels, function)
        }
        _ => compile_indirect_closure_call(cg, callee, args, function),
    }
}

/// Compiles a direct function call using precompiled arguments.
pub(crate) fn compile_direct_call_with_values<'ctx>(
    cg: &mut Codegen<'ctx>,
    func_name: &str,
    compiled_args: &[BasicValueEnum<'ctx>],
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let target_fn = match cg.functions.get(func_name).copied() {
        Some(f) => f,
        None if cg.is_jit && crate::stdlib::rust_bridge::is_registered(func_name) => {
            // Emit an inline bridge call directly — no wrapper function needed.
            return compile_inline_bridge_call(cg, func_name, compiled_args);
        }
        None => {
            return Err(expr_err(format!(
                "Function '{func_name}' not found in codegen"
            )))
        }
    };

    let mut coerced_args = Vec::new();
    let param_count = target_fn.count_params();
    for (i, &val) in compiled_args.iter().enumerate() {
        if (i as u32) < param_count {
            let expected_ty = target_fn.get_nth_param(i as u32).unwrap().get_type();
            let coerced = coerce_arg_type(cg, val, expected_ty)?;
            coerced_args.push(coerced.into());
        } else {
            coerced_args.push(val.into());
        }
    }

    let call = cg
        .builder
        .build_call(target_fn, &coerced_args, &format!("{func_name}_call"))
        .map_err(|e| expr_err(format!("call to '{func_name}' failed: {e}")))?;

    match call.try_as_basic_value().basic() {
        Some(val) => Ok(val),
        None => Ok(cg.i64_type().const_int(0, false).into()),
    }
}

pub(crate) mod checked_arith;

mod fast_array;
pub(crate) use fast_array::*;

mod expr_calls;
pub(crate) use expr_calls::*;

mod expr_coercions;
pub(crate) use expr_coercions::*;

mod expr_hashmap;
pub(crate) use expr_hashmap::*;

mod expr_methods;
pub(crate) use expr_methods::*;

mod expr_str_methods;
pub(crate) use expr_str_methods::*;

mod expr_closures;
pub(crate) use expr_closures::*;

pub(crate) mod expr_threads;
pub(crate) use expr_threads::*;
