//! FFI call lowering, symbol lookup, type inference, and struct offset helpers.

use cranelift_codegen::ir::ExtFuncData;

use super::*;

impl<'a, 'b, 'syms> FuncTransCtx<'a, 'b, 'syms> {
    pub(crate) fn emit_call(
        &mut self,
        name: &str,
        args: &[cranelift_codegen::ir::Value],
    ) -> HrResult<cranelift_codegen::ir::Value> {
        if let Some(info) = self.compiler.extern_funcs.get(name) {
            if info.return_type.is_some() {
                self.call_extern_ret(name, args)
            } else {
                self.call_extern(name, args)?;
                Ok(self.builder.ins().iconst(I64, 0))
            }
        } else if self.compiler.hr_func_indices.contains_key(name) {
            let has_ret = self
                .compiler
                .hr_funcs
                .iter()
                .find(|f| f.name == name)
                .is_some_and(|f| f.return_type.is_some());
            if has_ret {
                self.call_extern_ret(name, args)
            } else {
                self.call_extern(name, args)?;
                Ok(self.builder.ins().iconst(I64, 0))
            }
        } else if args.is_empty() {
            self.call_extern_ret(name, args)
        } else {
            self.call_extern(name, args)?;
            Ok(self.builder.ins().iconst(I64, 0))
        }
    }

    pub(crate) fn lookup_jit_sym(&self, name: &str) -> Option<u64> {
        if let Some(sym_table) = self.compiler.symbol_table {
            if let Some(addr) = sym_table.get(name) {
                return Some(addr);
            }
            if self.compiler.allow_builtin_jit_syms {
                if let Some(addr) = jit_runtime::builtin_jit_symbol_addr(name) {
                    return Some(addr);
                }
            }
        }
        None
    }

    pub(crate) fn call_extern(
        &mut self,
        name: &str,
        args: &[cranelift_codegen::ir::Value],
    ) -> HrResult<()> {
        let mut sig = Signature::new(CallConv::SystemV);
        for _ in args {
            sig.params.push(AbiParam::new(I64));
        }
        let sig_ref = self.builder.import_signature(sig);

        if let Some(addr) = self.lookup_jit_sym(name) {
            let addr_val = self.builder.ins().iconst(I64, addr as i64);
            self.builder.ins().call_indirect(sig_ref, addr_val, args);
            return Ok(());
        }

        let ext_name = self.compiler.next_ext_name();
        let callee_ref = self
            .builder
            .func
            .declare_imported_user_function(UserExternalName::new(1, ext_name));
        let func_ref = self.builder.import_function(ExtFuncData {
            name: ExternalName::User(callee_ref),
            signature: sig_ref,
            colocated: false,
            patchable: false,
        });

        self.builder.ins().call(func_ref, args);
        Ok(())
    }

    pub(crate) fn call_extern_ret(
        &mut self,
        name: &str,
        args: &[cranelift_codegen::ir::Value],
    ) -> HrResult<cranelift_codegen::ir::Value> {
        let mut sig = Signature::new(CallConv::SystemV);
        for _ in args {
            sig.params.push(AbiParam::new(I64));
        }
        sig.returns.push(AbiParam::new(I64));
        let sig_ref = self.builder.import_signature(sig);

        if let Some(addr) = self.lookup_jit_sym(name) {
            let addr_val = self.builder.ins().iconst(I64, addr as i64);
            let call = self.builder.ins().call_indirect(sig_ref, addr_val, args);
            return Ok(self.builder.inst_results(call)[0]);
        }

        let ext_name = self.compiler.next_ext_name();
        let callee_ref = self
            .builder
            .func
            .declare_imported_user_function(UserExternalName::new(1, ext_name));
        let func_ref = self.builder.import_function(ExtFuncData {
            name: ExternalName::User(callee_ref),
            signature: sig_ref,
            colocated: false,
            patchable: false,
        });

        let call = self.builder.ins().call(func_ref, args);
        Ok(self.builder.inst_results(call)[0])
    }

    pub(crate) fn unwrap_cl_type(&self, mut ty: HrType) -> HrType {
        for _ in 0..16 {
            ty = Compiler::normalize_builtin_generic(self.compiler.resolve_type_alias(&ty).clone());
            match ty {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => ty = *inner,
                other => return other,
            }
        }
        ty
    }

    pub(crate) fn expr_is_string(&self, expr: &Expr) -> bool {
        if matches!(
            self.infer_expr_type(expr)
                .map(|t| self.compiler.resolve_type_alias(&t).clone()),
            Some(HrType::Str)
        ) {
            return true;
        }
        match expr {
            Expr::StringLit { .. }
            | Expr::TemplateLit { .. }
            | Expr::StringInterpolation { .. }
            | Expr::BinaryOp {
                op: BinOp::Concat, ..
            } => true,
            Expr::Ident { name, .. } => matches!(
                self.compiler.constants.get(name.as_str()),
                Some(ConstValue::Str(_))
            ),
            Expr::Call { callee, .. } => {
                if let Expr::Ident { name, .. } = callee.as_ref() {
                    matches!(
                        name.as_str(),
                        "hr_str_concat"
                            | "hr_str_dup"
                            | "hr_int_to_str"
                            | "hr_bool_to_str"
                            | "hr_array_get_str"
                            | "hr_array_pop_str"
                            | "hr_hashmap_get"
                            | "hr_hashmap_get_int_str"
                            | "hr_malloc"
                    )
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    pub(crate) fn expr_is_bool(&self, expr: &Expr) -> bool {
        matches!(
            self.infer_expr_type(expr)
                .map(|t| self.compiler.resolve_type_alias(&t).clone()),
            Some(HrType::Bool)
        )
    }

    pub(crate) fn is_struct_var(&self, name: &str) -> bool {
        match self
            .local_types
            .get(name)
            .map(|t| self.compiler.resolve_type_alias(t))
        {
            Some(HrType::Named(s)) => self.compiler.struct_defs.contains_key(s),
            _ => false,
        }
    }

    pub(crate) fn translate_field_base_addr(
        &mut self,
        object: &Expr,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        match object {
            Expr::Deref {
                value: inner_ptr, ..
            } => self.translate_expr(inner_ptr),
            _ => self.translate_expr(object),
        }
    }

    pub(crate) fn infer_expr_type(&self, expr: &Expr) -> Option<HrType> {
        match expr {
            Expr::IntLit { .. } | Expr::Length { .. } => Some(HrType::Int),
            Expr::FloatLit { .. } => Some(HrType::Float),
            Expr::CharLit { .. } => Some(HrType::Char),
            Expr::BoolLit { .. } => Some(HrType::Bool),
            Expr::StringLit { .. }
            | Expr::TemplateLit { .. }
            | Expr::StringInterpolation { .. } => Some(HrType::Str),
            Expr::Cast { target_type, .. } => {
                Some(self.compiler.resolve_type_alias(target_type).clone())
            }
            Expr::Ident { name, .. } => {
                self.local_types.get(name).cloned().or_else(|| {
                    match self.compiler.constants.get(name) {
                        Some(ConstValue::Int(_)) => Some(HrType::Int),
                        Some(ConstValue::Str(_)) => Some(HrType::Str),
                        None => None,
                    }
                })
            }
            Expr::SelfRef { .. } => self
                .local_types
                .get("self")
                .cloned()
                .or_else(|| self.local_types.get("me").cloned()),
            Expr::BinaryOp {
                left, op, right, ..
            } => match op {
                BinOp::Concat => Some(HrType::Str),
                BinOp::Lt
                | BinOp::Gt
                | BinOp::Le
                | BinOp::Ge
                | BinOp::Eq
                | BinOp::Ne
                | BinOp::And
                | BinOp::Or => Some(HrType::Bool),
                BinOp::Shl | BinOp::Shr => {
                    if let Some(kind) = self
                        .infer_expr_type(left)
                        .and_then(|t| self.unwrap_cl_type(t).sized_int_kind())
                    {
                        Some(HrType::SizedInt(kind))
                    } else {
                        Some(HrType::Int)
                    }
                }
                _ => {
                    if let Some(kind) = self
                        .infer_expr_type(left)
                        .and_then(|t| self.unwrap_cl_type(t).sized_int_kind())
                        .or_else(|| {
                            self.infer_expr_type(right)
                                .and_then(|t| self.unwrap_cl_type(t).sized_int_kind())
                        })
                    {
                        Some(HrType::SizedInt(kind))
                    } else {
                        Some(HrType::Int)
                    }
                }
            },
            Expr::UnaryOp { op, operand, .. } => match op {
                UnaryOp::Not => Some(HrType::Bool),
                UnaryOp::Neg | UnaryOp::BitNot => match self.infer_expr_type(operand) {
                    Some(ty) => Some(self.unwrap_cl_type(ty)),
                    None => Some(HrType::Int),
                },
            },
            Expr::ArrayLit { elements, .. } => {
                let elem_ty = match elements.first().and_then(|e| self.infer_expr_type(e)) {
                    Some(ty) => ty,
                    None => HrType::Int,
                };
                Some(HrType::Array(Box::new(elem_ty)))
            }
            Expr::HashMapLit { entries, .. } => {
                if let Some((k, v)) = entries.first() {
                    let key_ty = match self.infer_expr_type(k) {
                        Some(ty) => ty,
                        None => HrType::Str,
                    };
                    let val_ty = match self.infer_expr_type(v) {
                        Some(ty) => ty,
                        None => HrType::Int,
                    };
                    Some(HrType::HashMap(Box::new(key_ty), Box::new(val_ty)))
                } else {
                    Some(HrType::HashMap(
                        Box::new(HrType::Void),
                        Box::new(HrType::Void),
                    ))
                }
            }
            Expr::Index { object, .. } => {
                match self.infer_expr_type(object).map(|t| self.unwrap_cl_type(t)) {
                    Some(HrType::Array(inner)) => {
                        Some(self.compiler.resolve_type_alias(&inner).clone())
                    }
                    Some(HrType::HashMap(_, val_ty)) => {
                        Some(self.compiler.resolve_type_alias(&val_ty).clone())
                    }
                    Some(HrType::Str) => Some(HrType::Char),
                    _ => None,
                }
            }
            Expr::MethodCall {
                receiver, method, ..
            } => {
                let recv_ty = self.unwrap_cl_type(self.infer_expr_type(receiver)?);
                match recv_ty {
                    HrType::HashMap(k_ty, v_ty) => match method.as_str() {
                        "keys" => Some(HrType::Array(Box::new(
                            self.compiler.resolve_type_alias(&k_ty).clone(),
                        ))),
                        "values" => Some(HrType::Array(Box::new(
                            self.compiler.resolve_type_alias(&v_ty).clone(),
                        ))),
                        "insert" | "remove" | "clear" => Some(HrType::Void),
                        "contains" | "is_empty" => Some(HrType::Bool),
                        "len" => Some(HrType::Int),
                        _ => None,
                    },
                    HrType::Array(_) => match method.as_str() {
                        "len" => Some(HrType::Int),
                        "contains" | "is_empty" => Some(HrType::Bool),
                        "clear" => Some(HrType::Void),
                        _ => None,
                    },
                    HrType::Str => match method.as_str() {
                        "len" => Some(HrType::Int),
                        "is_empty" | "contains" => Some(HrType::Bool),
                        _ => None,
                    },
                    _ => None,
                }
            }
            Expr::StructLit { name, .. } => Some(HrType::Named(name.clone())),
            Expr::Ref { value, .. } => self
                .infer_expr_type(value)
                .map(|t| HrType::Ref(Box::new(t), None)),
            Expr::RefMut { value, .. } => self
                .infer_expr_type(value)
                .map(|t| HrType::RefMut(Box::new(t), None)),
            Expr::Deref { value, .. } => match self
                .infer_expr_type(value)
                .map(|t| self.compiler.resolve_type_alias(&t).clone())
            {
                Some(HrType::Ref(inner, _)) | Some(HrType::RefMut(inner, _)) => {
                    Some(self.compiler.resolve_type_alias(&inner).clone())
                }
                Some(HrType::Named(s)) => Some(HrType::Named(s)),
                _ => None,
            },
            Expr::FieldAccess { object, field, .. } => {
                let obj_ty = self.unwrap_cl_type(self.infer_expr_type(object)?);
                let HrType::Named(ref struct_name) = obj_ty else {
                    return None;
                };
                let def = self.compiler.struct_defs.get(struct_name)?;
                for (f_name, f_ty) in &def.fields {
                    if f_name == field {
                        return Some(self.compiler.resolve_type_alias(f_ty).clone());
                    }
                }
                None
            }
            Expr::Call { callee, .. } => {
                if let Expr::Ident { name, .. } = callee.as_ref() {
                    if let Some(&idx) = self.compiler.hr_func_indices.get(name) {
                        return self
                            .compiler
                            .hr_funcs
                            .get(idx)
                            .and_then(|f| f.return_type.clone());
                    }
                    if let Some(ext) = self.compiler.extern_funcs.get(name) {
                        return ext.return_type.clone();
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub(crate) fn lookup_field_offset(&self, object: &Expr, field: &str) -> HrResult<i32> {
        if let Some(ty) = self.infer_expr_type(object) {
            if let HrType::Named(s) = self.unwrap_cl_type(ty) {
                if let Some(def) = self.compiler.struct_defs.get(&s) {
                    if let Some(&off) = def.field_offsets.get(field) {
                        return Ok(off);
                    }
                    return Err(vec![HrError::new(
                        hr_frontend::error::ErrorKind::Type,
                        format!("Field '{}' not found on struct '{}'", field, s),
                        None,
                    )]);
                }
            }
        }
        Err(vec![HrError::new(
            hr_frontend::error::ErrorKind::Type,
            format!("Cannot determine struct type for field '{}'", field),
            None,
        )])
    }

    pub(crate) fn normalize_cl_sized_int(
        &mut self,
        val: cranelift_codegen::ir::Value,
        kind: hr_frontend::ast::types::IntKind,
    ) -> cranelift_codegen::ir::Value {
        use hr_frontend::ast::types::IntKind;
        match kind {
            IntKind::U8 | IntKind::U16 | IntKind::U32 => {
                self.builder.ins().band_imm_s(val, kind.mask_u64() as i64)
            }
            IntKind::I8 | IntKind::I16 | IntKind::I32 => {
                let sh = i64::from(64 - kind.bit_width());
                let hi = self.builder.ins().ishl_imm_s(val, sh);
                self.builder.ins().sshr_imm_s(hi, sh)
            }
            IntKind::U64 | IntKind::Usize => val,
        }
    }

    pub(crate) fn translate_sized_int_binop(
        &mut self,
        op: hr_frontend::ast::BinOp,
        lhs_raw: cranelift_codegen::ir::Value,
        rhs_raw: cranelift_codegen::ir::Value,
        kind: hr_frontend::ast::types::IntKind,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        use hr_frontend::ast::BinOp;
        let l = self.normalize_cl_sized_int(lhs_raw, kind);
        let r = if matches!(op, BinOp::Shl | BinOp::Shr) {
            self.builder
                .ins()
                .band_imm_s(rhs_raw, i64::from(kind.bit_width() - 1))
        } else {
            self.normalize_cl_sized_int(rhs_raw, kind)
        };
        let unsigned = !kind.is_signed();
        let cmp = |this: &mut Self, cc: IntCC| {
            let b = this.builder.ins().icmp(cc, l, r);
            this.builder.ins().uextend(I64, b)
        };
        let raw = match op {
            BinOp::Add => self.builder.ins().iadd(l, r),
            BinOp::Sub => self.builder.ins().isub(l, r),
            BinOp::Mul => self.builder.ins().imul(l, r),
            BinOp::Div | BinOp::Mod => {
                let is_mod = op == BinOp::Mod;
                let zero = self.builder.ins().iconst(I64, 0);
                let is_zero = self.builder.ins().icmp(IntCC::Equal, r, zero);
                if self.lookup_jit_sym("hr_zero_div_panic").is_some() {
                    let panic_blk = self.builder.create_block();
                    let ok_blk = self.builder.create_block();
                    self.builder
                        .ins()
                        .brif(is_zero, panic_blk, &[], ok_blk, &[]);
                    self.builder.switch_to_block(panic_blk);
                    self.builder.seal_block(panic_blk);
                    self.call_extern("hr_zero_div_panic", &[])?;
                    self.builder
                        .ins()
                        .trap(cranelift_codegen::ir::TrapCode::INTEGER_DIVISION_BY_ZERO);
                    self.builder.switch_to_block(ok_blk);
                    self.builder.seal_block(ok_blk);
                } else {
                    self.builder.ins().trapnz(
                        is_zero,
                        cranelift_codegen::ir::TrapCode::INTEGER_DIVISION_BY_ZERO,
                    );
                }
                if unsigned {
                    if is_mod {
                        self.builder.ins().urem(l, r)
                    } else {
                        self.builder.ins().udiv(l, r)
                    }
                } else {
                    let min_i64 = self.builder.ins().iconst(I64, i64::MIN);
                    let neg_one = self.builder.ins().iconst(I64, -1);
                    let pos_one = self.builder.ins().iconst(I64, 1);
                    let is_min = self.builder.ins().icmp(IntCC::Equal, l, min_i64);
                    let is_neg1 = self.builder.ins().icmp(IntCC::Equal, r, neg_one);
                    let is_ovf = self.builder.ins().band(is_min, is_neg1);
                    let safe_r = self.builder.ins().select(is_ovf, pos_one, r);
                    if is_mod {
                        self.builder.ins().srem(l, safe_r)
                    } else {
                        self.builder.ins().sdiv(l, safe_r)
                    }
                }
            }
            BinOp::BitAnd | BinOp::And => self.builder.ins().band(l, r),
            BinOp::BitOr | BinOp::Or => self.builder.ins().bor(l, r),
            BinOp::BitXor => self.builder.ins().bxor(l, r),
            BinOp::Shl => self.builder.ins().ishl(l, r),
            BinOp::Shr => {
                if unsigned {
                    self.builder.ins().ushr(l, r)
                } else {
                    self.builder.ins().sshr(l, r)
                }
            }
            BinOp::Eq => return Ok(cmp(self, IntCC::Equal)),
            BinOp::Ne => return Ok(cmp(self, IntCC::NotEqual)),
            BinOp::Lt => {
                return Ok(cmp(
                    self,
                    if unsigned {
                        IntCC::UnsignedLessThan
                    } else {
                        IntCC::SignedLessThan
                    },
                ));
            }
            BinOp::Le => {
                return Ok(cmp(
                    self,
                    if unsigned {
                        IntCC::UnsignedLessThanOrEqual
                    } else {
                        IntCC::SignedLessThanOrEqual
                    },
                ));
            }
            BinOp::Gt => {
                return Ok(cmp(
                    self,
                    if unsigned {
                        IntCC::UnsignedGreaterThan
                    } else {
                        IntCC::SignedGreaterThan
                    },
                ));
            }
            BinOp::Ge => {
                return Ok(cmp(
                    self,
                    if unsigned {
                        IntCC::UnsignedGreaterThanOrEqual
                    } else {
                        IntCC::SignedGreaterThanOrEqual
                    },
                ));
            }
            other => return self.translate_binop(other, l, r),
        };
        Ok(self.normalize_cl_sized_int(raw, kind))
    }

    pub(crate) fn call_str_to_uint(
        &mut self,
        val: cranelift_codegen::ir::Value,
    ) -> HrResult<cranelift_codegen::ir::Value> {
        if self.lookup_jit_sym("hr_str_to_uint").is_some()
            || self.compiler.symbol_table.is_none()
            || !self.compiler.allow_builtin_jit_syms
        {
            return self.call_extern_ret("hr_str_to_uint", &[val]);
        }
        let mut sig = Signature::new(CallConv::SystemV);
        sig.params.push(AbiParam::new(I64));
        sig.returns.push(AbiParam::new(I64));
        let sig_ref = self.builder.import_signature(sig);
        let addr_val = self
            .builder
            .ins()
            .iconst(I64, (cl_jit_str_to_uint as *const () as u64) as i64);
        let call = self.builder.ins().call_indirect(sig_ref, addr_val, &[val]);
        Ok(self.builder.inst_results(call)[0])
    }
}

unsafe extern "C" fn cl_jit_str_to_uint(s: *const u8) -> i64 {
    if s.is_null() {
        return 0;
    }
    let mut len = 0usize;
    while *s.add(len) != 0 {
        len += 1;
    }
    let bytes = core::slice::from_raw_parts(s, len);
    match core::str::from_utf8(bytes) {
        Ok(txt) => match txt.trim().parse::<u64>() {
            Ok(val) => val as i64,
            Err(_parse_err) => 0,
        },
        Err(_utf8_err) => 0,
    }
}

#[cfg(all(test, target_arch = "x86_64", unix))]
mod sized_int_reg_tests {
    use alloc::format;
    use target_lexicon::Triple;

    use crate::{compile_jit_at, SymbolTable};

    unsafe fn run_cl_jit(source: &str, syms: &SymbolTable) -> Result<i64, alloc::string::String> {
        extern "C" {
            fn mmap(
                addr: *mut u8,
                len: usize,
                prot: i32,
                flags: i32,
                fd: i32,
                offset: i64,
            ) -> *mut u8;
            fn munmap(addr: *mut u8, len: usize) -> i32;
            fn mprotect(addr: *mut u8, len: usize, prot: i32) -> i32;
        }
        const PROT_READ: i32 = 1;
        const PROT_WRITE: i32 = 2;
        const PROT_EXEC: i32 = 4;
        const MAP_PRIVATE: i32 = 2;
        const MAP_ANONYMOUS: i32 = 0x20;

        let len = 65536;
        let ptr = mmap(
            core::ptr::null_mut(),
            len,
            PROT_READ | PROT_WRITE,
            MAP_PRIVATE | MAP_ANONYMOUS,
            -1,
            0,
        );
        if ptr.is_null() || ptr as isize == -1 {
            return Err(alloc::string::String::from("mmap failed"));
        }
        let code = match compile_jit_at(source, Triple::host(), syms, ptr as u64) {
            Ok(c) => c,
            Err(e) => {
                munmap(ptr, len);
                return Err(format!("compile failed: {e:?}"));
            }
        };
        core::ptr::copy_nonoverlapping(code.as_ptr(), ptr, code.len());
        mprotect(ptr, len, PROT_READ | PROT_EXEC);
        let func: extern "C" fn() -> i64 = core::mem::transmute(ptr);
        let res = func();
        munmap(ptr, len);
        Ok(res)
    }

    #[test]
    fn test_cl_shift_i64_by_sized_int_and_sized_lhs_shifts() {
        let src = r#"
cook main || ~> d-_-b {uwu}
    fr d-_-b s1 ~> 1000 <<> (2 ~~~> u8) >_<
    fr d-_-b s2 ~> 4000 <>> (2 ~~~> u8) >_<
    fr u8 s3 ~> (1 ~~~> u8) <<> 7 >_<
    fr u8 s4 ~> (1 ~~~> u8) <<> (7 ~~~> u16) >_<
    vibe (s1 =_= 4000) &&> (s2 =_= 1000) &&> (s3 =_= 128) &&> (s4 =_= 128) {uwu}
        cooked s1 >_<
    {owo}
    cooked 0 >_<
{owo}
"#;
        let res = unsafe { run_cl_jit(src, &SymbolTable::new()) }.expect("CL shift JIT");
        assert_eq!(res, 4000);
    }

    #[test]
    fn test_cl_float_and_str_to_sized_int_casts_and_signed_min_div() {
        let src = r#"
cook main || ~> d-_-b {uwu}
    fr u8 f1 ~> 3.7 ~~~> u8 >_<
    fr i8 f2 ~> (-_- 3.7) ~~~> i8 >_<
    fr u8 s1 ~> {{200}} ~~~> u8 >_<
    fr i8 s2 ~> {{-42}} ~~~> i8 >_<
    fr u64 big_u ~> {{18446744073709551615}} ~~~> u64 >_<
    fr i8 min_i8 ~> -_- 128 >_<
    fr i8 neg_one ~> -_- 1 >_<
    fr i8 min_div ~> min_i8 /_/ neg_one >_<
    fr i8 min_mod ~> min_i8 %_% neg_one >_<
    vibe (f1 =_= 3) &&> (f2 =_= -_- 3) &&> (s1 =_= 200) &&> (s2 =_= -_- 42) &&> (big_u =_= 0xFFFF_FFFF_FFFF_FFFF) &&> (min_div =_= -_- 128) &&> (min_mod =_= 0) {uwu}
        cooked (f1 ~~~> d-_-b) *_* 100 +_+ (s1 ~~~> d-_-b) >_<
    {owo}
    cooked 0 >_<
{owo}
"#;
        let res = unsafe { run_cl_jit(src, &SymbolTable::new()) }.expect("CL cast/div JIT");
        assert_eq!(res, 500);
    }

    #[test]
    fn test_cl_sized_int_div_zero_traps_cleanly() {
        extern "C" {
            fn fork() -> i32;
            fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
            fn _exit(status: i32) -> !;
        }
        extern "C" fn test_zero_div_hook() {
            unsafe { _exit(77) }
        }

        let src_unsigned = r#"
cook main || ~> d-_-b {uwu}
    fr u8 a ~> 10 >_<
    fr u8 z ~> 0 >_<
    fr u8 q ~> a /_/ z >_<
    cooked q ~~~> d-_-b >_<
{owo}
"#;
        let src_signed = r#"
cook main || ~> d-_-b {uwu}
    fr i8 a ~> -_- 10 >_<
    fr i8 z ~> 0 >_<
    fr i8 q ~> a /_/ z >_<
    cooked q ~~~> d-_-b >_<
{owo}
"#;

        // 1. Unsigned div-by-zero with `hr_zero_div_panic` hook exits with code 77.
        let mut syms_hook = SymbolTable::new();
        syms_hook.add("hr_zero_div_panic", test_zero_div_hook as *const () as u64);
        let pid = unsafe { fork() };
        assert!(pid >= 0, "fork failed");
        if pid == 0 {
            match unsafe { run_cl_jit(src_unsigned, &syms_hook) } {
                Ok(_val) => unsafe { _exit(1) },
                Err(_err) => unsafe { _exit(2) },
            }
        }
        let mut status: i32 = 0;
        let waited = unsafe { waitpid(pid, &mut status, 0) };
        assert_eq!(waited, pid);
        let exited = (status & 0x7f) == 0;
        let exit_code = (status >> 8) & 0xff;
        assert!(
            exited && exit_code == 77,
            "unsigned sized div-by-zero must invoke hr_zero_div_panic (status={status:#x})"
        );

        // 2. Signed div-by-zero without hook triggers Cranelift trap (killed by signal).
        let pid2 = unsafe { fork() };
        assert!(pid2 >= 0, "fork failed");
        if pid2 == 0 {
            match unsafe { run_cl_jit(src_signed, &SymbolTable::new()) } {
                Ok(_val) => unsafe { _exit(0) },
                Err(_err) => unsafe { _exit(2) },
            }
        }
        let mut status2: i32 = 0;
        let waited2 = unsafe { waitpid(pid2, &mut status2, 0) };
        assert_eq!(waited2, pid2);
        let sig = status2 & 0x7f;
        assert!(
            sig != 0,
            "signed sized div-by-zero without hook must trap via signal (status={status2:#x})"
        );
    }
}
