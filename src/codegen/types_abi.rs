//! LLVM type mapping, word boxing/packing, and ownership inference helpers.

use super::*;
use crate::ast::BinOp;

/// Creates a codegen error vec.
pub(crate) fn codegen_errors(msg: String) -> Vec<HrError> {
    vec![HrError::new(ErrorKind::Io, msg, None)]
}

const MAX_LLVM_ALIAS_DEPTH: usize = 32;

/// Converts an `HrType` to the corresponding LLVM `BasicTypeEnum`.
pub(crate) fn hr_type_to_llvm<'ctx>(
    cg: &Codegen<'ctx>,
    ty: &crate::ast::types::HrType,
) -> BasicTypeEnum<'ctx> {
    hr_type_to_llvm_bounded(cg, ty, 0)
}

fn hr_type_to_llvm_bounded<'ctx>(
    cg: &Codegen<'ctx>,
    ty: &crate::ast::types::HrType,
    depth: usize,
) -> BasicTypeEnum<'ctx> {
    use crate::ast::types::HrType;
    if depth >= MAX_LLVM_ALIAS_DEPTH {
        return cg.i64_type().into();
    }
    match ty {
        HrType::Int | HrType::SizedInt(_) => cg.i64_type().into(),
        HrType::Float => cg.f64_type().into(),
        HrType::Bool => cg.bool_type().into(),
        HrType::Str => cg.context.ptr_type(AddressSpace::default()).into(),
        HrType::Ref(..) | HrType::RefMut(..) => cg.context.ptr_type(AddressSpace::default()).into(),
        HrType::Void => cg.i64_type().into(),
        HrType::Result(_, _) | HrType::Option(_) => result_type(cg).into(),
        HrType::Generic(name, _) if name == "Option" || name == "Result" => result_type(cg).into(),
        HrType::Tuple(tys) => {
            let llvm_tys: Vec<BasicTypeEnum<'ctx>> = tys
                .iter()
                .map(|t| hr_type_to_llvm_bounded(cg, t, depth + 1))
                .collect();
            cg.context.struct_type(&llvm_tys, false).into()
        }
        HrType::Named(name) => {
            if let Some(target) = cg.type_aliases.get(name) {
                return hr_type_to_llvm_bounded(cg, target, depth + 1);
            }
            if cg.is_enum(name) {
                enum_type_for(cg, name).into()
            } else if let Some(struct_ty) = cg.lookup_struct_type(name) {
                struct_ty.into()
            } else {
                cg.i64_type().into()
            }
        }
        HrType::SelfType => cg.i64_type().into(),
        _ => cg.i64_type().into(),
    }
}

fn expr_is_known_tuple_ro(cg: &Codegen<'_>, expr: &Expr) -> bool {
    match expr {
        Expr::TupleLit { .. } => true,
        Expr::Ident { name, .. } => {
            let resolved = cg.resolve_var_name(name);
            cg.var_hr_types.get(&resolved).is_some_and(|t| {
                matches!(
                    super::expr::unwrap_ref_type(cg, t.clone()),
                    HrType::Tuple(_)
                )
            })
        }
        Expr::Deref { value, .. } | Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            expr_is_known_tuple_ro(cg, value)
        }
        _ => false,
    }
}

/// Returns `true` when `expr` indexes into a `HrType::Tuple`, whose string elements are borrowed
/// from either the tuple struct value or an `EntryPair` snapshot handle rather than freshly owned.
pub(crate) fn is_borrowed_tuple_index(cg: &Codegen<'_>, expr: &Expr) -> bool {
    let Expr::Index { object, .. } = expr else {
        return false;
    };
    expr_is_known_tuple_ro(cg, object)
}

impl<'ctx> Codegen<'ctx> {
    pub(crate) fn is_enum(&self, name: &str) -> bool {
        if self.enums.contains_key(name) || self.enum_by_short.contains_key(name) {
            return true;
        }
        if name.contains("::") {
            let mangled = format!("hr_{}", name.replace("::", "_"));
            if self.enums.contains_key(&mangled) {
                return true;
            }
            if let Some(tail) = name.rsplit("::").next() {
                return self.enum_by_short.contains_key(tail);
            }
        }
        false
    }

    /// Maximum inline scalar payload arity (`0..=3`) when every variant of `name` holds at most 3
    /// pure-Copy scalar fields (`Int`, `Float`, `Bool`, `Char`) and `name` is not `Crashout`.
    pub(crate) fn inline_scalar_enum_arity(&self, name: &str) -> Option<usize> {
        if self
            .module
            .get_triple()
            .as_str()
            .to_bytes()
            .starts_with(b"m68k")
        {
            return None;
        }
        let decl = self
            .enums
            .get(name)
            .or_else(|| {
                self.lookup_cache
                    .mangled_in_namespace(&self.current_namespace, name)
                    .and_then(|q| self.enums.get(&q))
            })
            .or_else(|| {
                name.contains("::")
                    .then(|| format!("hr_{}", name.replace("::", "_")))
                    .and_then(|m| self.enums.get(&m))
            })
            .or_else(|| self.enum_by_short.get(name).and_then(|q| self.enums.get(q)))?;
        if self.crashout_types.contains(name) || self.crashout_types.contains(&decl.name) {
            return None;
        }
        let mut max_arity = 0usize;
        for v in &decl.variants {
            if v.fields.len() > 3 {
                return None;
            }
            if !v.fields.iter().all(|fty| {
                matches!(
                    expr::resolve_codegen_alias(self, fty),
                    HrType::Int | HrType::SizedInt(_) | HrType::Float | HrType::Bool | HrType::Char
                )
            }) {
                return None;
            }
            max_arity = max_arity.max(v.fields.len());
        }
        Some(max_arity)
    }

    /// Returns `true` when `name` uses zero-allocation inline scalar enum layout (`0..=3` fields).
    #[inline]
    pub(crate) fn is_inline_scalar_enum(&self, name: &str) -> bool {
        self.inline_scalar_enum_arity(name).is_some()
    }

    /// Finds the enum declaration and the tag index of a variant in O(1) via pre-indexed tables.
    /// Returns `(enum_name, tag_index, variant_fields)`.
    pub(crate) fn find_variant(
        &self,
        variant_path: &[String],
    ) -> Option<(String, usize, Vec<crate::ast::types::HrType>)> {
        if variant_path.len() == 1 {
            return self.variant_by_short.get(&variant_path[0]).map(|entry| {
                (
                    entry.enum_name.clone(),
                    entry.tag_index,
                    entry.fields.clone(),
                )
            });
        }
        if variant_path.len() >= 2 {
            let ename = &variant_path[variant_path.len() - 2];
            let vname = &variant_path[variant_path.len() - 1];
            let mangled_key = format!("hr_{}", variant_path[..variant_path.len() - 1].join("_"));
            let found = self
                .enums
                .get(&mangled_key)
                .or_else(|| self.enums.get(ename))
                .or_else(|| {
                    self.enum_by_short
                        .get(ename)
                        .and_then(|q| self.enums.get(q))
                });
            if let Some(edecl) = found {
                for (idx, var) in edecl.variants.iter().enumerate() {
                    if &var.name == vname {
                        return Some((edecl.name.clone(), idx, var.fields.clone()));
                    }
                }
            }
        }
        None
    }
}

/// Returns the `{i64, i8*}` struct type used for custom Enums.
pub(crate) fn enum_type<'ctx>(cg: &Codegen<'ctx>) -> inkwell::types::StructType<'ctx> {
    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    cg.context
        .struct_type(&[i64_ty.into(), ptr_ty.into()], false)
}

/// Returns the LLVM struct representation for a specific `mood` enum (`{ i64, i64, i64 }` /
/// `{ i64, i64, i64, i64 }` for 2–3 field pure-scalar enums, `{ i64, ptr }` otherwise).
pub(crate) fn enum_type_for<'ctx>(
    cg: &Codegen<'ctx>,
    enum_name: &str,
) -> inkwell::types::StructType<'ctx> {
    let i64_b: BasicTypeEnum<'ctx> = cg.i64_type().into();
    match cg.inline_scalar_enum_arity(enum_name) {
        Some(2) => cg.context.struct_type(&[i64_b, i64_b, i64_b], false),
        Some(3) => cg.context.struct_type(&[i64_b, i64_b, i64_b, i64_b], false),
        _ => enum_type(cg),
    }
}

/// Returns the `{i64, i64}` struct type used for `Result<T,E>` and `Option<T>`.
pub(crate) fn result_type<'ctx>(cg: &Codegen<'ctx>) -> inkwell::types::StructType<'ctx> {
    cg.context
        .struct_type(&[cg.i64_type().into(), cg.i64_type().into()], false)
}

/// Boxes any LLVM `StructValue` (user `drip` struct, `mood` enum, or nested `Option`/`Result`)
/// into a heap allocation and returns its address as `i64`.
pub(crate) fn box_struct_value_to_i64<'ctx>(
    cg: &Codegen<'ctx>,
    sv: inkwell::values::StructValue<'ctx>,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    let err = |msg: String| vec![HrError::new(ErrorKind::Io, msg, None)];
    let st = sv.get_type();
    let alloc_ptr = if let Some(malloc_fn) = cg.module.get_function("malloc") {
        if let Some(size_val) = st.size_of() {
            let call = cg
                .builder
                .build_call(malloc_fn, &[size_val.into()], "struct_payload_malloc")
                .map_err(|e| err(format!("struct malloc failed: {e}")))?;
            call.try_as_basic_value()
                .basic()
                .map(|v| v.into_pointer_value())
        } else {
            None
        }
    } else {
        None
    };
    let ptr = match alloc_ptr {
        Some(p) => p,
        None => {
            let parent_fn = cg
                .builder
                .get_insert_block()
                .and_then(|bb| bb.get_parent())
                .ok_or_else(|| err("struct alloca missing enclosing function".to_string()))?;
            cg.create_entry_alloca(parent_fn, "struct_payload_alloca", st.into())
        }
    };
    cg.builder
        .build_store(ptr, sv)
        .map_err(|e| err(format!("struct payload store failed: {e}")))?;
    cg.builder
        .build_ptr_to_int(ptr, cg.i64_type(), "struct_payload_p2i")
        .map_err(|e| err(format!("struct payload ptrtoint failed: {e}")))
}

/// Packs any LLVM value into a 64-bit word for `Option`/`Result`, `Array`, or `HashMap` storage:
/// boxes EVERY `StructValue` (including `mood` enums and nested `Option`/`Result`) so tag+payload
/// are preserved intact, and delegates scalars/pointers/floats to `coerce_to_i64`.
pub(crate) fn pack_llvm_word_value<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    if val.is_struct_value() {
        box_struct_value_to_i64(cg, val.into_struct_value())
    } else {
        coerce_to_i64(cg, val)
    }
}

/// Coerces a `BasicValueEnum` to `i64` for packing into tagged union payloads.
pub(crate) fn coerce_to_i64<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    let err = |msg: String| vec![HrError::new(ErrorKind::Io, msg, None)];
    if val.is_int_value() {
        let iv = val.into_int_value();
        if iv.get_type().get_bit_width() == 64 {
            Ok(iv)
        } else {
            cg.builder
                .build_int_z_extend(iv, cg.i64_type(), "coerce_zext")
                .map_err(|e| err(format!("coerce zext failed: {e}")))
        }
    } else if val.is_float_value() {
        cg.builder
            .build_bit_cast(val.into_float_value(), cg.i64_type(), "f2i_bits")
            .map(|v| v.into_int_value())
            .map_err(|e| err(format!("coerce float->i64 failed: {e}")))
    } else if val.is_pointer_value() {
        cg.builder
            .build_ptr_to_int(val.into_pointer_value(), cg.i64_type(), "ptr2int")
            .map_err(|e| err(format!("coerce ptr->i64 failed: {e}")))
    } else if val.is_struct_value() {
        let sv = val.into_struct_value();
        let st = sv.get_type();
        if st == result_type(cg) {
            let payload = cg
                .builder
                .build_extract_value(sv, 1, "nested_payload")
                .map_err(|e| err(format!("extractvalue from struct failed: {e}")))?;
            coerce_to_i64(cg, payload)
        } else {
            box_struct_value_to_i64(cg, sv)
        }
    } else {
        Ok(cg.i64_type().const_int(0, false))
    }
}

impl<'ctx> Codegen<'ctx> {
    pub(crate) fn check_and_emit_call_arg_ghosting(
        &mut self,
        arg: &Expr,
        function: inkwell::values::FunctionValue<'ctx>,
    ) -> Result<(), Vec<HrError>> {
        if let Expr::Ident { name, .. } = arg {
            let resolved = self.resolve_var_name(name);
            let is_crashout = self.var_hr_types.get(&resolved).is_some_and(|ty| {
                matches!(ty, crate::ast::types::HrType::Named(s) if self.crashout_types.contains(s))
            });
            if is_crashout {
                return self.check_and_emit_move_ghosting(arg, function);
            }
        }
        Ok(())
    }

    pub(crate) fn infer_var_ownership(
        &self,
        hr_ty: &crate::ast::types::HrType,
        value: &Expr,
    ) -> crate::consent::env::OwnershipState {
        if let Expr::Ident { name, .. } = value {
            let resolved = self.resolve_var_name(name);
            if !self.variables.contains_key(&resolved) && self.globals.contains_key(&resolved) {
                return crate::consent::env::OwnershipState::Borrowed;
            }
            if self.baggage_flags.contains_key(&resolved) {
                return crate::consent::env::OwnershipState::Owned;
            }
            return match self.static_ownership.get(&resolved).cloned() {
                Some(state) => state,
                None => crate::consent::env::OwnershipState::Owned,
            };
        }
        if matches!(
            super::expr::resolve_codegen_alias(self, hr_ty),
            crate::ast::types::HrType::Str
        ) {
            if is_borrowed_tuple_index(self, value) {
                return crate::consent::env::OwnershipState::Borrowed;
            }
            super::expr::infer_ownership(value)
        } else if super::stmt::result_or_option_str_err(self, hr_ty).is_some()
            && matches!(
                value,
                Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. }
            )
        {
            crate::consent::env::OwnershipState::Borrowed
        } else {
            crate::consent::env::OwnershipState::Owned
        }
    }

    pub(crate) fn prepare_aggregate_field_value(
        &mut self,
        field_expr: &Expr,
        mut field_val: inkwell::values::BasicValueEnum<'ctx>,
        expected_hr_ty: Option<&crate::ast::types::HrType>,
        function: inkwell::values::FunctionValue<'ctx>,
    ) -> Result<inkwell::values::BasicValueEnum<'ctx>, Vec<HrError>> {
        let inferred_ty = expected_hr_ty
            .cloned()
            .or_else(|| super::expr::infer_hr_type(self, field_expr));
        if super::expr::is_c_string_value(self, field_val, inferred_ty.as_ref()) {
            match field_expr {
                Expr::StringLit { .. } | Expr::TemplateLit { .. } => return Ok(field_val),
                Expr::Ident { name, .. } => {
                    let resolved = self.resolve_var_name(name);
                    if !self.variables.contains_key(&resolved)
                        && self.globals.contains_key(&resolved)
                    {
                        return Ok(field_val);
                    }
                    return self.consume_ident_str_as_owned(name, field_val, function);
                }
                other => {
                    let is_borrowed = is_borrowed_tuple_index(self, other)
                        || matches!(
                            super::expr::infer_ownership(other),
                            crate::consent::env::OwnershipState::Borrowed
                                | crate::consent::env::OwnershipState::Ghosted
                        );
                    if is_borrowed {
                        if let Some(dup_fn) = self.module.get_function("hr_str_dup") {
                            let dup_call = self
                                .builder
                                .build_call(dup_fn, &[field_val.into()], "agg_str_dup")
                                .map_err(|e| {
                                    codegen_errors(format!(
                                        "hr_str_dup for aggregate field failed: {e}"
                                    ))
                                })?;
                            if let Some(dup_v) = dup_call.try_as_basic_value().basic() {
                                field_val = dup_v;
                            }
                        }
                    }
                    return Ok(field_val);
                }
            }
        }
        self.check_and_emit_move_ghosting(field_expr, function)?;
        Ok(field_val)
    }

    pub(crate) fn check_and_emit_move_ghosting(
        &mut self,
        value: &Expr,
        _function: inkwell::values::FunctionValue<'ctx>,
    ) -> Result<(), Vec<HrError>> {
        let Expr::Ident {
            name: source_name, ..
        } = value
        else {
            return Ok(());
        };
        let resolved_source = self.resolve_var_name(source_name);
        let Some(source_hr_ty) = self.var_hr_types.get(&resolved_source).cloned() else {
            return Ok(());
        };
        if !crate::types::has_plot_armor(&source_hr_ty) {
            self.static_ownership.insert(
                resolved_source.clone(),
                crate::consent::env::OwnershipState::Ghosted,
            );
            if let Some(&flag_ptr) = self.baggage_flags.get(&resolved_source) {
                let zero = self.context.bool_type().const_int(0, false);
                self.builder.build_store(flag_ptr, zero).map_err(|e| {
                    codegen_errors(format!(
                        "Failed to clear baggage flag for moved variable {source_name}: {e}"
                    ))
                })?;
            }
        }
        Ok(())
    }
}

/// Normalizes a 64-bit LLVM integer register to the exact bit width and signedness of `kind`
/// (sign-extending `i8`/`i16`/`i32`, zero-extending `u8`/`u16`/`u32`, identity for `u64`/`usize`).
pub(crate) fn emit_normalize_sized_int<'ctx>(
    cg: &Codegen<'ctx>,
    val: inkwell::values::IntValue<'ctx>,
    kind: crate::ast::types::IntKind,
) -> Result<inkwell::values::IntValue<'ctx>, Vec<HrError>> {
    use crate::ast::types::IntKind;
    let i64_ty = cg.i64_type();
    let v64 = if val.get_type().get_bit_width() < 64 {
        cg.builder
            .build_int_z_extend(val, i64_ty, "sint_zext64")
            .map_err(|e| codegen_errors(format!("zext64 failed: {e}")))?
    } else {
        val
    };
    match kind {
        IntKind::I8 | IntKind::I16 | IntKind::I32 => {
            let narrow_ty = match kind {
                IntKind::I8 => cg.context.i8_type(),
                IntKind::I16 => cg.context.i16_type(),
                IntKind::I32 => cg.context.i32_type(),
                _ => cg.context.i64_type(),
            };
            let trunc = cg
                .builder
                .build_int_truncate(v64, narrow_ty, "sint_trunc")
                .map_err(|e| codegen_errors(format!("trunc failed: {e}")))?;
            cg.builder
                .build_int_s_extend(trunc, i64_ty, "sint_sext")
                .map_err(|e| codegen_errors(format!("sext failed: {e}")))
        }
        IntKind::U8 | IntKind::U16 | IntKind::U32 => {
            let mask = i64_ty.const_int(kind.mask_u64(), false);
            cg.builder
                .build_and(v64, mask, "uint_mask")
                .map_err(|e| codegen_errors(format!("uint mask failed: {e}")))
        }
        IntKind::U64 | IntKind::Usize => Ok(v64),
    }
}

/// Compiles binary operations when at least one operand is a fixed-width `HrType::SizedInt(kind)`.
pub(crate) fn compile_sized_int_binop<'ctx>(
    cg: &Codegen<'ctx>,
    lhs: BasicValueEnum<'ctx>,
    op: BinOp,
    rhs: BasicValueEnum<'ctx>,
    kind: crate::ast::types::IntKind,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    use inkwell::IntPredicate;
    let i64_ty = cg.i64_type();
    let l_raw = coerce_to_i64(cg, lhs)?;
    let r_raw = coerce_to_i64(cg, rhs)?;
    let l = emit_normalize_sized_int(cg, l_raw, kind)?;
    let r = if matches!(op, BinOp::Shl | BinOp::Shr) {
        r_raw
    } else {
        emit_normalize_sized_int(cg, r_raw, kind)?
    };
    let unsigned = !kind.is_signed();

    let res_iv = match op {
        BinOp::Add => {
            let raw = cg
                .builder
                .build_int_add(l, r, "sadd")
                .map_err(|e| codegen_errors(format!("sadd failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::Sub => {
            let raw = cg
                .builder
                .build_int_sub(l, r, "ssub")
                .map_err(|e| codegen_errors(format!("ssub failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::Mul => {
            let raw = cg
                .builder
                .build_int_mul(l, r, "smul")
                .map_err(|e| codegen_errors(format!("smul failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::Div | BinOp::Mod => {
            let current_bb = cg
                .builder
                .get_insert_block()
                .ok_or_else(|| codegen_errors("missing insert block for sized div".to_string()))?;
            let parent_fn = current_bb
                .get_parent()
                .ok_or_else(|| codegen_errors("missing parent fn for sized div".to_string()))?;
            let is_zero = cg
                .builder
                .build_int_compare(IntPredicate::EQ, r, i64_ty.const_int(0, false), "sdiv_z")
                .map_err(|e| codegen_errors(format!("sdiv_z cmp failed: {e}")))?;
            let panic_bb = cg.context.append_basic_block(parent_fn, "sdiv_zero");
            let safe_bb = cg.context.append_basic_block(parent_fn, "sdiv_ok");
            cg.builder
                .build_conditional_branch(is_zero, panic_bb, safe_bb)
                .map_err(|e| codegen_errors(format!("sdiv cond br failed: {e}")))?;
            cg.builder.position_at_end(panic_bb);
            let panic_fn = match cg.module.get_function("hr_zero_div_panic") {
                Some(f) => f,
                None => cg.module.add_function(
                    "hr_zero_div_panic",
                    cg.context.void_type().fn_type(&[], false),
                    None,
                ),
            };
            cg.builder
                .build_call(panic_fn, &[], "")
                .map_err(|e| codegen_errors(format!("panic call failed: {e}")))?;
            cg.builder
                .build_unreachable()
                .map_err(|e| codegen_errors(format!("unreachable failed: {e}")))?;
            cg.builder.position_at_end(safe_bb);
            let raw = if unsigned {
                if op == BinOp::Div {
                    cg.builder.build_int_unsigned_div(l, r, "udiv")
                } else {
                    cg.builder.build_int_unsigned_rem(l, r, "urem")
                }
            } else if op == BinOp::Div {
                cg.builder.build_int_signed_div(l, r, "sdiv")
            } else {
                cg.builder.build_int_signed_rem(l, r, "srem")
            }
            .map_err(|e| codegen_errors(format!("sized div/rem failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::Lt => {
            let pred = if unsigned {
                IntPredicate::ULT
            } else {
                IntPredicate::SLT
            };
            return Ok(cg
                .builder
                .build_int_compare(pred, l, r, "slt")
                .map_err(|e| codegen_errors(format!("slt failed: {e}")))?
                .into());
        }
        BinOp::Gt => {
            let pred = if unsigned {
                IntPredicate::UGT
            } else {
                IntPredicate::SGT
            };
            return Ok(cg
                .builder
                .build_int_compare(pred, l, r, "sgt")
                .map_err(|e| codegen_errors(format!("sgt failed: {e}")))?
                .into());
        }
        BinOp::Le => {
            let pred = if unsigned {
                IntPredicate::ULE
            } else {
                IntPredicate::SLE
            };
            return Ok(cg
                .builder
                .build_int_compare(pred, l, r, "sle")
                .map_err(|e| codegen_errors(format!("sle failed: {e}")))?
                .into());
        }
        BinOp::Ge => {
            let pred = if unsigned {
                IntPredicate::UGE
            } else {
                IntPredicate::SGE
            };
            return Ok(cg
                .builder
                .build_int_compare(pred, l, r, "sge")
                .map_err(|e| codegen_errors(format!("sge failed: {e}")))?
                .into());
        }
        BinOp::Eq => {
            return Ok(cg
                .builder
                .build_int_compare(IntPredicate::EQ, l, r, "seq")
                .map_err(|e| codegen_errors(format!("seq failed: {e}")))?
                .into());
        }
        BinOp::Ne => {
            return Ok(cg
                .builder
                .build_int_compare(IntPredicate::NE, l, r, "sne")
                .map_err(|e| codegen_errors(format!("sne failed: {e}")))?
                .into());
        }
        BinOp::BitAnd => {
            let raw = cg
                .builder
                .build_and(l, r, "sand")
                .map_err(|e| codegen_errors(format!("sand failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::BitOr => {
            let raw = cg
                .builder
                .build_or(l, r, "sor")
                .map_err(|e| codegen_errors(format!("sor failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::BitXor => {
            let raw = cg
                .builder
                .build_xor(l, r, "sxor")
                .map_err(|e| codegen_errors(format!("sxor failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::Shl => {
            let shift_mask = i64_ty.const_int(u64::from(kind.bit_width() - 1), false);
            let amt = cg
                .builder
                .build_and(r, shift_mask, "sshl_m")
                .map_err(|e| codegen_errors(format!("sshl_m failed: {e}")))?;
            let raw = cg
                .builder
                .build_left_shift(l, amt, "sshl")
                .map_err(|e| codegen_errors(format!("sshl failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::Shr => {
            let shift_mask = i64_ty.const_int(u64::from(kind.bit_width() - 1), false);
            let amt = cg
                .builder
                .build_and(r, shift_mask, "sshr_m")
                .map_err(|e| codegen_errors(format!("sshr_m failed: {e}")))?;
            let raw = cg
                .builder
                .build_right_shift(l, amt, !unsigned, "sshr")
                .map_err(|e| codegen_errors(format!("sshr failed: {e}")))?;
            emit_normalize_sized_int(cg, raw, kind)?
        }
        BinOp::Pow => {
            let pow_fn = cg
                .module
                .get_function("hr_math_pow_int")
                .ok_or_else(|| codegen_errors("hr_math_pow_int not declared".to_string()))?;
            let raw = cg
                .builder
                .build_call(pow_fn, &[l.into(), r.into()], "spow")
                .map_err(|e| codegen_errors(format!("spow failed: {e}")))?
                .try_as_basic_value()
                .basic()
                .unwrap_or_else(|| i64_ty.const_int(0, false).into())
                .into_int_value();
            emit_normalize_sized_int(cg, raw, kind)?
        }
        _ => {
            return Err(codegen_errors(format!(
                "unhandled sized integer binary operator: {op:?}"
            )));
        }
    };
    Ok(res_iv.into())
}

/// Compiles `val ~~~> SizedInt(kind)` with float/string/int handling and exact width normalization.
pub(crate) fn compile_cast_to_sized_int<'ctx>(
    cg: &Codegen<'ctx>,
    val: BasicValueEnum<'ctx>,
    kind: crate::ast::types::IntKind,
    is_str_src: bool,
    freestanding_ptr_cast: bool,
) -> Result<BasicValueEnum<'ctx>, Vec<HrError>> {
    let raw_i64 = if val.is_float_value() {
        if kind.is_signed() {
            super::expr::emit_fptosi_sat_i64(cg, val.into_float_value(), "fptosi_sat")?
        } else {
            cg.builder
                .build_float_to_unsigned_int(val.into_float_value(), cg.i64_type(), "fptoui")
                .map_err(|e| codegen_errors(format!("fptoui failed: {e}")))?
        }
    } else if is_str_src && !freestanding_ptr_cast {
        let fn_name = if kind.is_signed() {
            "hr_str_to_int"
        } else {
            "hr_str_to_uint"
        };
        let parse_fn = cg
            .module
            .get_function(fn_name)
            .ok_or_else(|| codegen_errors(format!("{fn_name} not declared")))?;
        cg.builder
            .build_call(parse_fn, &[val.into()], "cast_str_to_sint")
            .map_err(|e| codegen_errors(format!("{fn_name} call failed: {e}")))?
            .try_as_basic_value()
            .basic()
            .unwrap_or_else(|| cg.i64_type().const_int(0, false).into())
            .into_int_value()
    } else {
        coerce_to_i64(cg, val)?
    };
    Ok(emit_normalize_sized_int(cg, raw_i64, kind)?.into())
}

/// Infers `HrType` for `Expr::BinaryOp` / `Expr::UnaryOp` preserving `HrType::SizedInt`.
pub(crate) fn infer_op_hr_type(
    op: BinOp,
    lhs: Option<HrType>,
    rhs: Option<HrType>,
) -> Option<HrType> {
    if matches!(
        op,
        BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Gt
            | BinOp::Le
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or
    ) {
        return Some(HrType::Bool);
    }
    if op == BinOp::Concat {
        return Some(HrType::Str);
    }
    if let Some(HrType::SizedInt(k)) = lhs {
        return Some(HrType::SizedInt(k));
    }
    if !matches!(op, BinOp::Shl | BinOp::Shr) {
        if let Some(HrType::SizedInt(k)) = rhs {
            return Some(HrType::SizedInt(k));
        }
    }
    lhs.or(rhs)
}
