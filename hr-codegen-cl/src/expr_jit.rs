//! Expression translation and binary operators for Cranelift.

use super::*;

impl<'a, 'b, 'syms> FuncTransCtx<'a, 'b, 'syms> {
    pub(crate) fn translate_expr_with_expected(
        &mut self,
        expr: &Expr,
        expected_ty: Option<&HrType>,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        if let Expr::ArrayLit { elements, .. } = expr {
            return self.translate_array_lit(elements, expected_ty);
        }
        self.translate_expr(expr)
    }

    fn translate_array_lit(
        &mut self,
        elements: &[Expr],
        expected_ty: Option<&HrType>,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        let is_str = if let Some(first) = elements.first() {
            self.expr_is_string(first)
        } else {
            expected_ty.is_some_and(|et| {
                let resolved = Compiler::normalize_builtin_generic(
                    self.compiler.resolve_type_alias(et).clone(),
                );
                matches!(
                    resolved,
                    HrType::Array(ref inner)
                        if *self.compiler.resolve_type_alias(inner) == HrType::Str
                )
            })
        };
        let arr = if is_str {
            self.call_extern_ret("hr_array_new_str", &[])?
        } else {
            self.call_extern_ret("hr_array_new_int", &[])?
        };
        for elem in elements {
            let ev = self.translate_expr(elem)?;
            if is_str {
                self.call_extern("hr_array_push_str", &[arr, ev])?;
            } else {
                self.call_extern("hr_array_push_int", &[arr, ev])?;
            }
        }
        Ok(arr)
    }

    pub(crate) fn translate_expr(&mut self, expr: &Expr) -> HrResult<cranelift_codegen::ir::Value> {
        match expr {
            Expr::IntLit { value, .. } => Ok(self.builder.ins().iconst(I64, *value)),

            Expr::FloatLit { value, span } => {
                let f: f64 = value.parse().map_err(|e| {
                    vec![HrError::new(
                        hr_frontend::error::ErrorKind::Runtime,
                        format!("Invalid float literal '{value}': {e}"),
                        Some(*span),
                    )]
                })?;
                Ok(self.builder.ins().iconst(I64, f.to_bits() as i64))
            }

            Expr::CharLit { value, .. } => Ok(self.builder.ins().iconst(I64, *value as i64)),

            Expr::BoolLit { value, .. } => {
                let v: i64 = if *value { 1 } else { 0 };
                Ok(self.builder.ins().iconst(I64, v))
            }

            Expr::StringLit { value, .. } => self.emit_string_literal(value),

            Expr::TemplateLit { source, .. } => self.emit_string_literal(source),

            Expr::Ident { name, span } => {
                if let Some(&slot) = self.local_slots.get(name.as_str()) {
                    let addr = self.builder.ins().stack_addr(I64, slot, 0);
                    Ok(self.builder.ins().load(I64, MemFlagsData::new(), addr, 0))
                } else if let Some(&var) = self.locals.get(name.as_str()) {
                    Ok(self.builder.use_var(var))
                } else if let Some(cv) = self.compiler.constants.get(name.as_str()).cloned() {
                    match cv {
                        ConstValue::Int(v) => Ok(self.builder.ins().iconst(I64, v)),
                        ConstValue::Str(ref s) => self.emit_string_literal(s),
                    }
                } else {
                    Err(vec![HrError::new(
                        hr_frontend::error::ErrorKind::Runtime,
                        format!("Unbound identifier '{name}' in Cranelift JIT backend"),
                        Some(*span),
                    )])
                }
            }

            Expr::SelfRef { span } => {
                for key in ["self", "me"] {
                    if let Some(&slot) = self.local_slots.get(key) {
                        let addr = self.builder.ins().stack_addr(I64, slot, 0);
                        return Ok(self.builder.ins().load(I64, MemFlagsData::new(), addr, 0));
                    }
                    if let Some(&var) = self.locals.get(key) {
                        return Ok(self.builder.use_var(var));
                    }
                }
                Err(vec![HrError::new(
                    hr_frontend::error::ErrorKind::Runtime,
                    "Self reference ('me'/'self') outside method in Cranelift JIT backend",
                    Some(*span),
                )])
            }

            Expr::Rebound { value, .. } => {
                let v = self.translate_expr(value)?;
                if self.expr_is_string(value) {
                    self.call_extern_ret("hr_str_dup", &[v])
                } else {
                    Ok(v)
                }
            }

            Expr::BinaryOp {
                left,
                op,
                right,
                span,
            } => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    return self.translate_short_circuit(*op == BinOp::And, left, right);
                }
                if matches!(
                    self.infer_expr_type(left).map(|t| self.unwrap_cl_type(t)),
                    Some(HrType::Float)
                ) || matches!(
                    self.infer_expr_type(right).map(|t| self.unwrap_cl_type(t)),
                    Some(HrType::Float)
                ) {
                    return Err(vec![HrError::new(
                        hr_frontend::error::ErrorKind::Runtime,
                        "Floating-point binary operations are not supported in Ring-0 no-SSE Cranelift backend",
                        Some(*span),
                    )]);
                }
                let lhs = self.translate_expr(left)?;
                let rhs = self.translate_expr(right)?;
                if matches!(op, BinOp::Eq | BinOp::Ne)
                    && (self.expr_is_string(left) || self.expr_is_string(right))
                {
                    let eq_val = self.call_extern_ret("hr_str_eq", &[lhs, rhs])?;
                    if *op == BinOp::Ne {
                        let zero = self.builder.ins().iconst(I64, 0);
                        let is_ne = self.builder.ins().icmp(IntCC::Equal, eq_val, zero);
                        return Ok(self.builder.ins().uextend(I64, is_ne));
                    }
                    return Ok(eq_val);
                }
                let sized_kind = if matches!(op, BinOp::Shl | BinOp::Shr) {
                    self.infer_expr_type(left)
                        .and_then(|t| self.unwrap_cl_type(t).sized_int_kind())
                } else {
                    self.infer_expr_type(left)
                        .and_then(|t| self.unwrap_cl_type(t).sized_int_kind())
                        .or_else(|| {
                            self.infer_expr_type(right)
                                .and_then(|t| self.unwrap_cl_type(t).sized_int_kind())
                        })
                };
                if let Some(kind) = sized_kind {
                    return self.translate_sized_int_binop(*op, lhs, rhs, kind);
                }
                if matches!(op, BinOp::Div | BinOp::Mod)
                    && matches!(right.as_ref(), Expr::IntLit { value, .. } if *value != 0 && *value != -1)
                {
                    return if matches!(op, BinOp::Div) {
                        Ok(self.builder.ins().sdiv(lhs, rhs))
                    } else {
                        Ok(self.builder.ins().srem(lhs, rhs))
                    };
                }
                self.translate_binop(*op, lhs, rhs)
            }

            Expr::UnaryOp { op, operand, .. } => {
                let val = self.translate_expr(operand)?;
                match op {
                    UnaryOp::Neg => {
                        if matches!(
                            self.infer_expr_type(operand)
                                .map(|t| self.unwrap_cl_type(t)),
                            Some(HrType::Float)
                        ) {
                            let sign_bit = self.builder.ins().iconst(I64, i64::MIN);
                            Ok(self.builder.ins().bxor(val, sign_bit))
                        } else {
                            let zero = self.builder.ins().iconst(I64, 0);
                            Ok(self.builder.ins().isub(zero, val))
                        }
                    }
                    UnaryOp::Not => {
                        let zero = self.builder.ins().iconst(I64, 0);
                        let cmp = self.builder.ins().icmp(IntCC::Equal, val, zero);
                        Ok(self.builder.ins().sextend(I64, cmp))
                    }
                    UnaryOp::BitNot => Ok(self.builder.ins().bnot(val)),
                }
            }

            Expr::Call { callee, args, .. } => {
                let arg_vals: Vec<cranelift_codegen::ir::Value> = args
                    .iter()
                    .map(|a| self.translate_expr(a))
                    .collect::<HrResult<Vec<_>>>()?;

                let func_name = match callee.as_ref() {
                    Expr::Ident { name, .. } => name.clone(),
                    _ => {
                        return Err(vec![HrError::new(
                            hr_frontend::error::ErrorKind::Runtime,
                            "Only direct function calls are supported in codegen",
                            None,
                        )]);
                    }
                };

                self.emit_call(&func_name, &arg_vals)
            }

            Expr::MethodCall {
                receiver,
                method,
                args,
                span,
                ..
            } => self.translate_method_call(receiver, method, args, *span),

            Expr::Cast {
                value, target_type, ..
            } => {
                let src_ty = self.infer_expr_type(value).map(|t| self.unwrap_cl_type(t));
                let src_is_str = self.expr_is_string(value);
                let src_is_float = matches!(src_ty, Some(HrType::Float));
                let src_is_bool = matches!(
                    value.as_ref(),
                    Expr::BoolLit { .. }
                        | Expr::BinaryOp {
                            op: BinOp::Eq
                                | BinOp::Ne
                                | BinOp::Lt
                                | BinOp::Le
                                | BinOp::Gt
                                | BinOp::Ge
                                | BinOp::And
                                | BinOp::Or,
                            ..
                        }
                        | Expr::UnaryOp {
                            op: UnaryOp::Not,
                            ..
                        }
                );
                let val = self.translate_expr(value)?;
                let resolved_target = self.compiler.resolve_type_alias(target_type).clone();
                match resolved_target {
                    HrType::Int | HrType::Char if src_is_str => {
                        self.call_extern_ret("hr_str_to_int", &[val])
                    }
                    HrType::Str if !src_is_str => {
                        let sym = if src_is_bool {
                            "hr_bool_to_str"
                        } else {
                            "hr_int_to_str"
                        };
                        self.call_extern_ret(sym, &[val])
                    }
                    HrType::SizedInt(kind) => {
                        let raw = if src_is_float {
                            let fval = self.builder.ins().bitcast(
                                cranelift_codegen::ir::types::F64,
                                MemFlagsData::new(),
                                val,
                            );
                            if kind.is_signed() {
                                self.builder.ins().fcvt_to_sint_sat(I64, fval)
                            } else {
                                self.builder.ins().fcvt_to_uint_sat(I64, fval)
                            }
                        } else if src_is_str {
                            if kind.is_signed() {
                                self.call_extern_ret("hr_str_to_int", &[val])?
                            } else {
                                self.call_str_to_uint(val)?
                            }
                        } else {
                            val
                        };
                        Ok(self.normalize_cl_sized_int(raw, kind))
                    }
                    HrType::Bool => {
                        let flag = self.builder.ins().icmp_imm_s(IntCC::NotEqual, val, 0);
                        Ok(self.builder.ins().uextend(I64, flag))
                    }
                    _ => Ok(val),
                }
            }

            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => self.translate_if_expr(condition, then_body, else_body),

            Expr::StringInterpolation { parts, .. } => self.translate_string_interpolation(parts),

            Expr::ArrayLit { elements, .. } => self.translate_array_lit(elements, None),

            Expr::HashMapLit { entries, .. } => {
                let map = self.call_extern_ret("hr_hashmap_new", &[])?;
                for (k, v) in entries {
                    let k_is_str = self.expr_is_string(k);
                    let v_is_str = self.expr_is_string(v);
                    let kv = self.translate_expr(k)?;
                    let vv = self.translate_expr(v)?;
                    let sym = match (k_is_str, v_is_str) {
                        (true, true) => "hr_hashmap_insert",
                        (true, false) => "hr_hashmap_insert_word",
                        (false, true) => "hr_hashmap_insert_int_str",
                        (false, false) => "hr_hashmap_insert_int_word",
                    };
                    self.call_extern(sym, &[map, kv, vv])?;
                }
                Ok(map)
            }

            Expr::Index { object, index, .. } => {
                let effective_index = match index.as_ref() {
                    Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                    other => other,
                };
                let obj_val = self.translate_expr(object)?;
                let idx_val = self.translate_expr(effective_index)?;

                let obj_ty = self.infer_expr_type(object).map(|t| self.unwrap_cl_type(t));
                if let Some(HrType::HashMap(ref k_ty, ref v_ty)) = obj_ty {
                    let k_is_str = *self.compiler.resolve_type_alias(k_ty) == HrType::Str
                        || self.expr_is_string(effective_index);
                    let v_is_str = *self.compiler.resolve_type_alias(v_ty) == HrType::Str;
                    let sym = match (k_is_str, v_is_str) {
                        (true, true) => "hr_hashmap_get",
                        (true, false) => "hr_hashmap_get_word",
                        (false, true) => "hr_hashmap_get_int_str",
                        (false, false) => "hr_hashmap_get_int_word",
                    };
                    self.call_extern_ret(sym, &[obj_val, idx_val])
                } else if self.expr_is_string(effective_index) {
                    self.call_extern_ret("hr_hashmap_get", &[obj_val, idx_val])
                } else if matches!(
                    obj_ty,
                    Some(HrType::Array(ref inner))
                        if *self.compiler.resolve_type_alias(inner) == HrType::Str
                ) {
                    self.call_extern_ret("hr_array_get_str", &[obj_val, idx_val])
                } else {
                    self.call_extern_ret("hr_array_get_int", &[obj_val, idx_val])
                }
            }

            Expr::Length { value, .. } => {
                let val = self.translate_expr(value)?;
                if self.expr_is_string(value) {
                    self.call_extern_ret("hr_str_len", &[val])
                } else if matches!(
                    self.infer_expr_type(value).map(|t| self.unwrap_cl_type(t)),
                    Some(HrType::HashMap(..))
                ) {
                    self.call_extern_ret("hr_hashmap_len", &[val])
                } else {
                    self.call_extern_ret("hr_array_len", &[val])
                }
            }

            Expr::Yeet {
                collection, value, ..
            } => {
                let mut coll = self.translate_expr(collection)?;
                let mut cur_ty = self
                    .infer_expr_type(collection)
                    .map(|t| self.compiler.resolve_type_alias(&t).clone());
                while let Some(HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = cur_ty {
                    coll = self.builder.ins().load(I64, MemFlagsData::new(), coll, 0);
                    cur_ty = Some(self.compiler.resolve_type_alias(&inner).clone());
                }
                let val = self.translate_expr(value)?;
                let elem_is_str = matches!(
                    cur_ty,
                    Some(HrType::Array(ref inner))
                        if *self.compiler.resolve_type_alias(inner) == HrType::Str
                );
                if elem_is_str || self.expr_is_string(value) {
                    self.call_extern("hr_array_push_str", &[coll, val])?;
                } else {
                    self.call_extern("hr_array_push_int", &[coll, val])?;
                }
                Ok(self.builder.ins().iconst(I64, 0))
            }

            Expr::StructLit { name, fields, .. } => {
                let resolved_name = match self
                    .compiler
                    .resolve_type_alias(&HrType::Named(name.clone()))
                {
                    HrType::Named(s) => s.clone(),
                    _ => name.clone(),
                };
                let def = self
                    .compiler
                    .struct_defs
                    .get(&resolved_name)
                    .cloned()
                    .ok_or_else(|| {
                        vec![HrError::new(
                            hr_frontend::error::ErrorKind::Runtime,
                            format!("Unknown struct type '{}'", name),
                            None,
                        )]
                    })?;

                let base_addr = if self.lookup_jit_sym("hr_malloc").is_some() {
                    let sz_val = self.builder.ins().iconst(I64, def.size as i64);
                    self.call_extern_ret("hr_malloc", &[sz_val])?
                } else {
                    let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                        StackSlotKind::ExplicitSlot,
                        def.size,
                        3,
                    ));
                    self.builder.ins().stack_addr(I64, slot, 0)
                };

                for (f_name, f_expr) in fields {
                    let field_ty = def
                        .fields
                        .iter()
                        .find_map(|(n, t)| (n == f_name).then_some(t));
                    let f_val = self.translate_expr_with_expected(f_expr, field_ty)?;
                    if let Some(&offset) = def.field_offsets.get(f_name) {
                        let field_addr = if offset != 0 {
                            self.builder.ins().iadd_imm_s(base_addr, offset as i64)
                        } else {
                            base_addr
                        };
                        self.builder
                            .ins()
                            .store(MemFlagsData::new(), f_val, field_addr, 0);
                    }
                }

                Ok(base_addr)
            }

            Expr::FieldAccess { object, field, .. } => {
                let base_addr = self.translate_field_base_addr(object)?;
                let offset = self.lookup_field_offset(object, field)?;
                let field_addr = if offset != 0 {
                    self.builder.ins().iadd_imm_s(base_addr, offset as i64)
                } else {
                    base_addr
                };
                Ok(self
                    .builder
                    .ins()
                    .load(I64, MemFlagsData::new(), field_addr, 0))
            }

            Expr::Ref { value, .. } | Expr::RefMut { value, .. } => match value.as_ref() {
                Expr::Ident { name, .. } => {
                    if self.is_struct_var(name) {
                        self.translate_expr(value)
                    } else if let Some(&slot) = self.local_slots.get(name.as_str()) {
                        Ok(self.builder.ins().stack_addr(I64, slot, 0))
                    } else {
                        Ok(self.builder.ins().iconst(I64, 0))
                    }
                }
                Expr::FieldAccess { object, field, .. } => {
                    let base_addr = self.translate_field_base_addr(object)?;
                    let offset = self.lookup_field_offset(object, field)?;
                    let field_addr = if offset != 0 {
                        self.builder.ins().iadd_imm_s(base_addr, offset as i64)
                    } else {
                        base_addr
                    };
                    let is_struct_field = match self.infer_expr_type(value) {
                        Some(HrType::Named(ref s)) => self.compiler.struct_defs.contains_key(s),
                        _ => false,
                    };
                    if is_struct_field {
                        Ok(self
                            .builder
                            .ins()
                            .load(I64, MemFlagsData::new(), field_addr, 0))
                    } else {
                        Ok(field_addr)
                    }
                }
                Expr::Deref { value: inner, .. } => self.translate_expr(inner),
                _ => {
                    let val = self.translate_expr(value)?;
                    let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                        StackSlotKind::ExplicitSlot,
                        8,
                        3,
                    ));
                    let addr = self.builder.ins().stack_addr(I64, slot, 0);
                    self.builder.ins().store(MemFlagsData::new(), val, addr, 0);
                    Ok(addr)
                }
            },

            Expr::Deref { value, .. } => {
                let ptr = self.translate_expr(value)?;
                Ok(self.builder.ins().load(I64, MemFlagsData::new(), ptr, 0))
            }

            other => Err(vec![HrError::new(
                hr_frontend::error::ErrorKind::Runtime,
                format!("Unsupported expression in Cranelift JIT backend: {other:?}"),
                Some(other.span()),
            )]),
        }
    }

    fn translate_method_call(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: hr_frontend::span::Span,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        let mut recv_val = self.translate_expr(receiver)?;
        let mut cur_ty = self.infer_expr_type(receiver).map(|t| {
            Compiler::normalize_builtin_generic(self.compiler.resolve_type_alias(&t).clone())
        });
        while let Some(HrType::Ref(inner, _) | HrType::RefMut(inner, _)) = cur_ty {
            let next = Compiler::normalize_builtin_generic(
                self.compiler.resolve_type_alias(&inner).clone(),
            );
            let is_struct_ptr = match &next {
                HrType::Named(s) => self.compiler.struct_defs.contains_key(s),
                _ => false,
            };
            if !is_struct_ptr {
                recv_val = self
                    .builder
                    .ins()
                    .load(I64, MemFlagsData::new(), recv_val, 0);
            }
            cur_ty = Some(next);
        }

        if matches!(method, "insert") && args.len() >= 2 {
            if let Some(HrType::HashMap(ref k, ref v)) = cur_ty {
                if **k == HrType::Void && **v == HrType::Void {
                    let kt = self
                        .infer_expr_type(&args[0])
                        .map_or(HrType::Str, |t| self.unwrap_cl_type(t));
                    let vt = self
                        .infer_expr_type(&args[1])
                        .map_or(HrType::Int, |t| self.unwrap_cl_type(t));
                    let upgraded = HrType::HashMap(Box::new(kt), Box::new(vt));
                    if let Expr::Ident { name, .. } = receiver {
                        self.local_types.insert(name.clone(), upgraded.clone());
                    }
                    cur_ty = Some(upgraded);
                }
            }
        }

        match &cur_ty {
            Some(HrType::HashMap(k_ty, v_ty)) => {
                let k_resolved = self.compiler.resolve_type_alias(k_ty).clone();
                let v_resolved = self.compiler.resolve_type_alias(v_ty).clone();
                match method {
                    "insert" if args.len() == 2 => {
                        let k_is_str = k_resolved == HrType::Str || self.expr_is_string(&args[0]);
                        let v_is_str = v_resolved == HrType::Str || self.expr_is_string(&args[1]);
                        let kv = self.translate_expr(&args[0])?;
                        let vv = self.translate_expr(&args[1])?;
                        let sym = match (k_is_str, v_is_str) {
                            (true, true) => "hr_hashmap_insert",
                            (true, false) => "hr_hashmap_insert_word",
                            (false, true) => "hr_hashmap_insert_int_str",
                            (false, false) => "hr_hashmap_insert_int_word",
                        };
                        self.call_extern(sym, &[recv_val, kv, vv])?;
                        Ok(self.builder.ins().iconst(I64, 0))
                    }
                    "remove" if args.len() == 1 => {
                        let k_is_str = k_resolved == HrType::Str || self.expr_is_string(&args[0]);
                        let kv = self.translate_expr(&args[0])?;
                        let sym = if k_is_str {
                            "hr_hashmap_remove"
                        } else {
                            "hr_hashmap_remove_int"
                        };
                        self.call_extern(sym, &[recv_val, kv])?;
                        Ok(self.builder.ins().iconst(I64, 0))
                    }
                    "clear" if args.is_empty() => {
                        self.call_extern("hr_hashmap_clear", &[recv_val])?;
                        Ok(self.builder.ins().iconst(I64, 0))
                    }
                    "contains" if args.len() == 1 => {
                        let k_is_str = k_resolved == HrType::Str || self.expr_is_string(&args[0]);
                        let kv = self.translate_expr(&args[0])?;
                        let sym = if k_is_str {
                            "hr_hashmap_contains"
                        } else {
                            "hr_hashmap_contains_int"
                        };
                        self.call_extern_ret(sym, &[recv_val, kv])
                    }
                    "len" if args.is_empty() => {
                        self.call_extern_ret("hr_hashmap_len", &[recv_val])
                    }
                    "is_empty" if args.is_empty() => {
                        let len = self.call_extern_ret("hr_hashmap_len", &[recv_val])?;
                        let zero = self.builder.ins().iconst(I64, 0);
                        let cmp = self.builder.ins().icmp(IntCC::Equal, len, zero);
                        Ok(self.builder.ins().uextend(I64, cmp))
                    }
                    "keys" if args.is_empty() => {
                        let sym = if k_resolved == HrType::Str {
                            "hr_hashmap_keys"
                        } else {
                            "hr_hashmap_keys_word"
                        };
                        self.call_extern_ret(sym, &[recv_val])
                    }
                    "values" if args.is_empty() => {
                        let sym = if v_resolved == HrType::Str {
                            "hr_hashmap_values"
                        } else {
                            "hr_hashmap_values_word"
                        };
                        self.call_extern_ret(sym, &[recv_val])
                    }
                    _ => Err(vec![HrError::new(
                        hr_frontend::error::ErrorKind::Runtime,
                        format!(
                            "Unsupported HashMap method '{method}' (arity {}) in Cranelift JIT backend",
                            args.len()
                        ),
                        Some(span),
                    )]),
                }
            }
            Some(HrType::Array(inner)) => {
                let elem_ty = self.compiler.resolve_type_alias(inner).clone();
                match method {
                    "len" if args.is_empty() => {
                        self.call_extern_ret("hr_array_len", &[recv_val])
                    }
                    "is_empty" if args.is_empty() => {
                        let len = self.call_extern_ret("hr_array_len", &[recv_val])?;
                        let zero = self.builder.ins().iconst(I64, 0);
                        let cmp = self.builder.ins().icmp(IntCC::Equal, len, zero);
                        Ok(self.builder.ins().uextend(I64, cmp))
                    }
                    "clear" if args.is_empty() => {
                        self.call_extern("hr_array_clear", &[recv_val])?;
                        Ok(self.builder.ins().iconst(I64, 0))
                    }
                    "contains" if args.len() == 1 => {
                        let ev = self.translate_expr(&args[0])?;
                        let sym = if elem_ty == HrType::Str || self.expr_is_string(&args[0]) {
                            "hr_array_contains_str"
                        } else {
                            "hr_array_contains_int"
                        };
                        self.call_extern_ret(sym, &[recv_val, ev])
                    }
                    _ => Err(vec![HrError::new(
                        hr_frontend::error::ErrorKind::Runtime,
                        format!(
                            "Unsupported Array method '{method}' (arity {}) in Cranelift JIT backend",
                            args.len()
                        ),
                        Some(span),
                    )]),
                }
            }
            Some(HrType::Str) => match method {
                "len" if args.is_empty() => {
                    self.call_extern_ret("hr_str_len", &[recv_val])
                }
                "is_empty" if args.is_empty() => {
                    let len = self.call_extern_ret("hr_str_len", &[recv_val])?;
                    let zero = self.builder.ins().iconst(I64, 0);
                    let cmp = self.builder.ins().icmp(IntCC::Equal, len, zero);
                    Ok(self.builder.ins().uextend(I64, cmp))
                }
                "contains" if args.len() == 1 => {
                    let needle = self.translate_expr(&args[0])?;
                    self.call_extern_ret("hr_str_contains", &[recv_val, needle])
                }
                _ => Err(vec![HrError::new(
                    hr_frontend::error::ErrorKind::Runtime,
                    format!(
                        "Unsupported String method '{method}' (arity {}) in Cranelift JIT backend",
                        args.len()
                    ),
                    Some(span),
                )]),
            },
            _ => Err(vec![HrError::new(
                hr_frontend::error::ErrorKind::Runtime,
                format!(
                    "Unsupported method '{method}' on receiver type {cur_ty:?} in Cranelift JIT backend"
                ),
                Some(span),
            )]),
        }
    }

    pub(crate) fn translate_binop(
        &mut self,
        op: BinOp,
        lhs: cranelift_codegen::ir::Value,
        rhs: cranelift_codegen::ir::Value,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        match op {
            BinOp::Add => Ok(self.builder.ins().iadd(lhs, rhs)),
            BinOp::Sub => Ok(self.builder.ins().isub(lhs, rhs)),
            BinOp::Mul => Ok(self.builder.ins().imul(lhs, rhs)),
            BinOp::Div => Ok(self.emit_checked_div_or_mod(lhs, rhs, false)),
            BinOp::Mod => Ok(self.emit_checked_div_or_mod(lhs, rhs, true)),
            BinOp::Pow => Ok(self.emit_int_pow(lhs, rhs)),
            BinOp::Concat => self.call_extern_ret("hr_str_concat", &[lhs, rhs]),
            BinOp::Lt => {
                let cmp = self.builder.ins().icmp(IntCC::SignedLessThan, lhs, rhs);
                Ok(self.builder.ins().uextend(I64, cmp))
            }
            BinOp::Gt => {
                let cmp = self.builder.ins().icmp(IntCC::SignedGreaterThan, lhs, rhs);
                Ok(self.builder.ins().uextend(I64, cmp))
            }
            BinOp::Le => {
                let cmp = self
                    .builder
                    .ins()
                    .icmp(IntCC::SignedLessThanOrEqual, lhs, rhs);
                Ok(self.builder.ins().uextend(I64, cmp))
            }
            BinOp::Ge => {
                let cmp = self
                    .builder
                    .ins()
                    .icmp(IntCC::SignedGreaterThanOrEqual, lhs, rhs);
                Ok(self.builder.ins().uextend(I64, cmp))
            }
            BinOp::Eq => {
                let cmp = self.builder.ins().icmp(IntCC::Equal, lhs, rhs);
                Ok(self.builder.ins().uextend(I64, cmp))
            }
            BinOp::Ne => {
                let cmp = self.builder.ins().icmp(IntCC::NotEqual, lhs, rhs);
                Ok(self.builder.ins().uextend(I64, cmp))
            }
            BinOp::And | BinOp::Or => unreachable!("short-circuited in translate_expr"),
            BinOp::BitAnd => Ok(self.builder.ins().band(lhs, rhs)),
            BinOp::BitOr => Ok(self.builder.ins().bor(lhs, rhs)),
            BinOp::BitXor => Ok(self.builder.ins().bxor(lhs, rhs)),
            BinOp::Shl => Ok(self.builder.ins().ishl(lhs, rhs)),
            BinOp::Shr => Ok(self.builder.ins().sshr(lhs, rhs)),
        }
    }

    fn emit_checked_div_or_mod(
        &mut self,
        lhs: cranelift_codegen::ir::Value,
        rhs: cranelift_codegen::ir::Value,
        is_mod: bool,
    ) -> cranelift_codegen::ir::Value {
        let zero = self.builder.ins().iconst(I64, 0);
        let is_zero = self.builder.ins().icmp(IntCC::Equal, rhs, zero);
        self.builder
            .ins()
            .trapnz(is_zero, cranelift_codegen::ir::TrapCode::unwrap_user(4));

        let min_i64 = self.builder.ins().iconst(I64, i64::MIN);
        let neg_one = self.builder.ins().iconst(I64, -1);
        let pos_one = self.builder.ins().iconst(I64, 1);
        let is_min = self.builder.ins().icmp(IntCC::Equal, lhs, min_i64);
        let is_neg1 = self.builder.ins().icmp(IntCC::Equal, rhs, neg_one);
        let is_ovf = self.builder.ins().band(is_min, is_neg1);
        let safe_rhs = self.builder.ins().select(is_ovf, pos_one, rhs);
        if is_mod {
            self.builder.ins().srem(lhs, safe_rhs)
        } else {
            self.builder.ins().sdiv(lhs, safe_rhs)
        }
    }

    fn translate_short_circuit(
        &mut self,
        is_and: bool,
        left: &Expr,
        right: &Expr,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        let lhs = self.translate_expr(left)?;
        let zero = self.builder.ins().iconst(I64, 0);
        let one = self.builder.ins().iconst(I64, 1);
        let lhs_nz = self.builder.ins().icmp(IntCC::NotEqual, lhs, zero);

        let rhs_blk = self.builder.create_block();
        let merge_blk = self.builder.create_block();
        self.builder.append_block_param(merge_blk, I64);

        if is_and {
            self.builder
                .ins()
                .brif(lhs_nz, rhs_blk, &[], merge_blk, &[BlockArg::Value(zero)]);
        } else {
            self.builder
                .ins()
                .brif(lhs_nz, merge_blk, &[BlockArg::Value(one)], rhs_blk, &[]);
        }

        self.builder.switch_to_block(rhs_blk);
        self.builder.seal_block(rhs_blk);
        let rhs = self.translate_expr(right)?;
        let rhs_zero = self.builder.ins().iconst(I64, 0);
        let rhs_nz = self.builder.ins().icmp(IntCC::NotEqual, rhs, rhs_zero);
        let rhs_i64 = self.builder.ins().uextend(I64, rhs_nz);
        if !self.is_current_block_filled() {
            self.builder
                .ins()
                .jump(merge_blk, &[BlockArg::Value(rhs_i64)]);
        }

        self.builder.switch_to_block(merge_blk);
        self.builder.seal_block(merge_blk);
        Ok(self.builder.block_params(merge_blk)[0])
    }

    /// Emits a Cranelift SSA binary-exponentiation loop for `base ^ exp`:
    /// - `exp == 0` -> `1`
    /// - `exp < 0`  -> `1` if `base == 1`, `-1`/`1` if `base == -1` (odd/even `exp`), else `0`
    /// - `exp > 0`  -> $O(\log \text{exp})$ squaring loop in SSA registers
    fn emit_int_pow(
        &mut self,
        base: cranelift_codegen::ir::Value,
        exp: cranelift_codegen::ir::Value,
    ) -> cranelift_codegen::ir::Value {
        let neg_blk = self.builder.create_block();
        let loop_hdr = self.builder.create_block();
        let loop_body = self.builder.create_block();
        let done_blk = self.builder.create_block();

        self.builder.append_block_param(loop_hdr, I64); // acc
        self.builder.append_block_param(loop_hdr, I64); // cur_base
        self.builder.append_block_param(loop_hdr, I64); // cur_exp
        self.builder.append_block_param(done_blk, I64); // result

        let zero = self.builder.ins().iconst(I64, 0);
        let one = self.builder.ins().iconst(I64, 1);
        let is_neg = self.builder.ins().icmp(IntCC::SignedLessThan, exp, zero);
        self.builder.ins().brif(
            is_neg,
            neg_blk,
            &[],
            loop_hdr,
            &[
                BlockArg::Value(one),
                BlockArg::Value(base),
                BlockArg::Value(exp),
            ],
        );

        // Negative exponent handling
        self.builder.switch_to_block(neg_blk);
        self.builder.seal_block(neg_blk);
        let neg_zero = self.builder.ins().iconst(I64, 0);
        let neg_pos_one = self.builder.ins().iconst(I64, 1);
        let neg_minus_one = self.builder.ins().iconst(I64, -1);
        let is_pos_one = self.builder.ins().icmp(IntCC::Equal, base, neg_pos_one);
        let is_neg_one = self.builder.ins().icmp(IntCC::Equal, base, neg_minus_one);
        let odd_bit = self.builder.ins().band(exp, neg_pos_one);
        let is_odd_exp = self.builder.ins().icmp(IntCC::NotEqual, odd_bit, neg_zero);
        let neg_one_res = self
            .builder
            .ins()
            .select(is_odd_exp, neg_minus_one, neg_pos_one);
        let neg_or_zero = self.builder.ins().select(is_neg_one, neg_one_res, neg_zero);
        let neg_final = self
            .builder
            .ins()
            .select(is_pos_one, neg_pos_one, neg_or_zero);
        self.builder
            .ins()
            .jump(done_blk, &[BlockArg::Value(neg_final)]);

        // Binary exponentiation header
        self.builder.switch_to_block(loop_hdr);
        let acc = self.builder.block_params(loop_hdr)[0];
        let cur_base = self.builder.block_params(loop_hdr)[1];
        let cur_exp = self.builder.block_params(loop_hdr)[2];
        let zero_h = self.builder.ins().iconst(I64, 0);
        let gt_zero = self
            .builder
            .ins()
            .icmp(IntCC::SignedGreaterThan, cur_exp, zero_h);
        self.builder
            .ins()
            .brif(gt_zero, loop_body, &[], done_blk, &[BlockArg::Value(acc)]);

        // Binary exponentiation body
        self.builder.switch_to_block(loop_body);
        self.builder.seal_block(loop_body);
        let zero_b = self.builder.ins().iconst(I64, 0);
        let one_b = self.builder.ins().iconst(I64, 1);
        let low_bit = self.builder.ins().band(cur_exp, one_b);
        let is_odd = self.builder.ins().icmp(IntCC::NotEqual, low_bit, zero_b);
        let mul_acc = self.builder.ins().imul(acc, cur_base);
        let next_acc = self.builder.ins().select(is_odd, mul_acc, acc);
        let next_base = self.builder.ins().imul(cur_base, cur_base);
        let next_exp = self.builder.ins().ushr(cur_exp, one_b);
        self.builder.ins().jump(
            loop_hdr,
            &[
                BlockArg::Value(next_acc),
                BlockArg::Value(next_base),
                BlockArg::Value(next_exp),
            ],
        );

        self.builder.seal_block(loop_hdr);
        self.builder.switch_to_block(done_blk);
        self.builder.seal_block(done_blk);
        self.builder.block_params(done_blk)[0]
    }

    fn translate_if_expr(
        &mut self,
        condition: &Expr,
        then_body: &[Stmt],
        else_body: &[Stmt],
    ) -> HrResult<cranelift_codegen::ir::Value> {
        let cond = self.translate_expr(condition)?;

        let then_block = self.builder.create_block();
        let else_block = self.builder.create_block();
        let merge_block = self.builder.create_block();
        self.builder.append_block_param(merge_block, I64);

        self.builder
            .ins()
            .brif(cond, then_block, &[], else_block, &[]);

        self.builder.switch_to_block(then_block);
        self.builder.seal_block(then_block);
        let saved_slots = self.local_slots.clone();
        let saved_locals = self.locals.clone();
        let saved_types = self.local_types.clone();
        let mut then_val = self.builder.ins().iconst(I64, 0);
        let mut then_err = None;
        for s in then_body {
            if self.is_current_block_filled() {
                break;
            }
            if let Stmt::ExprStmt { expr, .. } = s {
                match self.translate_expr(expr) {
                    Ok(v) => then_val = v,
                    Err(e) => {
                        then_err = Some(e);
                        break;
                    }
                }
            } else {
                match self.translate_stmt(s, true) {
                    Ok(true) => break,
                    Ok(false) => {}
                    Err(e) => {
                        then_err = Some(e);
                        break;
                    }
                }
            }
        }
        self.local_slots = saved_slots.clone();
        self.locals = saved_locals.clone();
        self.local_types = saved_types.clone();
        if let Some(e) = then_err {
            return Err(e);
        }
        if !self.is_current_block_filled() {
            self.builder
                .ins()
                .jump(merge_block, &[BlockArg::Value(then_val)]);
        }

        self.builder.switch_to_block(else_block);
        self.builder.seal_block(else_block);
        let mut else_val = self.builder.ins().iconst(I64, 0);
        let mut else_err = None;
        for s in else_body {
            if self.is_current_block_filled() {
                break;
            }
            if let Stmt::ExprStmt { expr, .. } = s {
                match self.translate_expr(expr) {
                    Ok(v) => else_val = v,
                    Err(e) => {
                        else_err = Some(e);
                        break;
                    }
                }
            } else {
                match self.translate_stmt(s, true) {
                    Ok(true) => break,
                    Ok(false) => {}
                    Err(e) => {
                        else_err = Some(e);
                        break;
                    }
                }
            }
        }
        self.local_slots = saved_slots;
        self.locals = saved_locals;
        self.local_types = saved_types;
        if let Some(e) = else_err {
            return Err(e);
        }
        if !self.is_current_block_filled() {
            self.builder
                .ins()
                .jump(merge_block, &[BlockArg::Value(else_val)]);
        }

        self.builder.switch_to_block(merge_block);
        self.builder.seal_block(merge_block);
        Ok(self.builder.block_params(merge_block)[0])
    }

    pub(crate) fn emit_string_literal(
        &mut self,
        s: &str,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        let bytes = s.as_bytes();
        let len = bytes.len() + 1;
        let aligned_len = (len + 7) & !7;
        let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
            StackSlotKind::ExplicitSlot,
            aligned_len as u32,
            3,
        ));
        let addr = self.builder.ins().stack_addr(I64, slot, 0);

        for (i, &byte) in bytes.iter().enumerate() {
            let byte_val = self.builder.ins().iconst(I8, byte as i64);
            self.builder
                .ins()
                .store(MemFlagsData::new(), byte_val, addr, i as i32);
        }
        let zero_byte = self.builder.ins().iconst(I8, 0);
        self.builder
            .ins()
            .store(MemFlagsData::new(), zero_byte, addr, bytes.len() as i32);

        if self.lookup_jit_sym("hr_str_dup").is_some() {
            self.call_extern_ret("hr_str_dup", &[addr])
        } else {
            Ok(addr)
        }
    }

    fn translate_string_interpolation(
        &mut self,
        parts: &[StringPart],
    ) -> HrResult<cranelift_codegen::ir::Value> {
        let mut result = self.emit_string_literal("")?;

        for part in parts {
            match part {
                StringPart::Literal(s) => {
                    if !s.is_empty() {
                        let lit = self.emit_string_literal(s)?;
                        result = self.call_extern_ret("hr_str_concat", &[result, lit])?;
                    }
                }
                StringPart::Expr(expr) => {
                    let piece = if let Expr::FloatLit { value, .. } = expr {
                        self.emit_string_literal(value)?
                    } else {
                        let val = self.translate_expr(expr)?;
                        if self.expr_is_string(expr) {
                            val
                        } else if self.expr_is_bool(expr) {
                            self.call_extern_ret("hr_bool_to_str", &[val])?
                        } else {
                            self.call_extern_ret("hr_int_to_str", &[val])?
                        }
                    };
                    result = self.call_extern_ret("hr_str_concat", &[result, piece])?;
                }
            }
        }

        Ok(result)
    }
}
