//! Operand, rvalue, binary-operator, and aggregate lowering for the CIT Cranelift backend.

use super::calls::operand_ty;
use super::*;

impl<'fb, 'f, 'mir, 'm, 'a> FnLowerer<'fb, 'f, 'mir, 'm, 'a> {
    pub(super) fn emit_operand(&mut self, op: &MirOperand) -> Result<Value, String> {
        match op {
            MirOperand::Copy(p) | MirOperand::Move(p) => self.emit_load_place(p),
            MirOperand::Const(c) => match c {
                MirConst::Int(n) => Ok(self.fb.ins().iconst(types::I64, *n)),
                MirConst::SizedInt { bits, kind } => {
                    let norm = kind.normalize_bits(*bits) as i64;
                    Ok(self.fb.ins().iconst(types::I64, norm))
                }
                MirConst::Float(f) => Ok(self.fb.ins().iconst(types::I64, f.to_bits() as i64)),
                MirConst::Bool(b) => Ok(self.fb.ins().iconst(types::I64, i64::from(*b))),
                MirConst::Char(ch) => Ok(self.fb.ins().iconst(types::I64, i64::from(*ch as u32))),
                MirConst::Unit => Ok(self.fb.ins().iconst(types::I64, 0)),
                MirConst::Str(s) => {
                    let idx = self.meta.intern_string(s);
                    let tbl = self.fb.ins().load(
                        self.ptr_ty,
                        MEM_TRUSTED_RO,
                        self.ctx_ptr,
                        CitVmCtx::STRINGS_PTR_OFFSET,
                    );
                    let off = i32::try_from(idx * (WORD_BYTES as usize))
                        .map_err(|err| format!("string pool offset overflow: {err}"))?;
                    Ok(self.fb.ins().load(types::I64, MEM_TRUSTED_RO, tbl, off))
                }
                MirConst::FnRef(name) => {
                    let Some(&fidx) = self.meta.fn_indices.get(name) else {
                        return Err(format!("undefined FnRef '{name}' in CIT JIT"));
                    };
                    let words = self.fb.ins().iconst(types::I64, 1);
                    let cell = self.emit_helper_call(
                        cit_rt_alloc_words as *const () as usize,
                        &[self.ctx_ptr, words],
                    );
                    self.emit_propagate_trap();
                    let slot_v = self.fb.ins().iconst(types::I64, i64::from(fidx));
                    self.fb
                        .ins()
                        .store(MemFlagsData::trusted(), slot_v, cell, 0);
                    Ok(cell)
                }
            },
        }
    }

    fn emit_normalize_int_kind(&mut self, val: Value, kind: IntKind) -> Value {
        let width = kind.bit_width();
        if width >= 64 {
            return val;
        }
        if kind.is_signed() {
            let shift = i64::from(64 - width);
            let up = self.fb.ins().ishl_imm_u(val, shift);
            self.fb.ins().sshr_imm_u(up, shift)
        } else {
            let mask = ((1u64 << width) - 1) as i64;
            self.fb.ins().band_imm_u(val, mask)
        }
    }

    pub(super) fn emit_rvalue(&mut self, rv: &MirRvalue) -> Result<Value, String> {
        match rv {
            MirRvalue::Use(op) => {
                let val = self.emit_operand(op)?;
                self.maybe_freeze_escaping_str(op, val);
                Ok(val)
            }
            MirRvalue::UnaryOp { op, operand, ty } => {
                let v = self.emit_operand(operand)?;
                match op {
                    UnaryOp::Not => {
                        let z = self.fb.ins().icmp_imm_s(IntCC::Equal, v, 0);
                        Ok(self.fb.ins().uextend(types::I64, z))
                    }
                    UnaryOp::BitNot => {
                        let inv = self.fb.ins().bnot(v);
                        if let Some(k) = ty.sized_int_kind() {
                            Ok(self.emit_normalize_int_kind(inv, k))
                        } else {
                            Ok(inv)
                        }
                    }
                    UnaryOp::Neg => {
                        if *ty == HrType::Float {
                            let fv = self.fb.ins().bitcast(types::F64, MemFlagsData::new(), v);
                            let nf = self.fb.ins().fneg(fv);
                            Ok(self.fb.ins().bitcast(types::I64, MemFlagsData::new(), nf))
                        } else if self.meta.overflow_mode == MirOverflowMode::Checked
                            && ty.sized_int_kind().is_none()
                        {
                            let min_v = self.fb.ins().iconst(types::I64, i64::MIN);
                            let is_min = self.fb.ins().icmp(IntCC::Equal, v, min_v);
                            self.emit_trap_if(is_min, CitTrapStatus::IntOverflowNeg);
                            Ok(self.fb.ins().ineg(v))
                        } else {
                            let neg = self.fb.ins().ineg(v);
                            if let Some(k) = ty.sized_int_kind() {
                                Ok(self.emit_normalize_int_kind(neg, k))
                            } else {
                                Ok(neg)
                            }
                        }
                    }
                }
            }
            MirRvalue::BinaryOp { op, lhs, rhs, ty } => self.emit_binop(*op, lhs, rhs, ty),
            MirRvalue::Cast {
                operand,
                from_ty,
                to_ty,
            } => {
                let v = self.emit_operand(operand)?;
                if *to_ty == HrType::Str {
                    if *from_ty == HrType::Str {
                        self.maybe_freeze_escaping_str(operand, v);
                        return Ok(v);
                    }
                    let kind = match from_ty {
                        HrType::Float => CitStrConvKind::Float,
                        HrType::Bool => CitStrConvKind::Bool,
                        HrType::Char => CitStrConvKind::Char,
                        t if t.is_unsigned_int() => CitStrConvKind::UnsignedInt,
                        _ => CitStrConvKind::SignedInt,
                    };
                    let kv = self.fb.ins().iconst(types::I64, kind as i64);
                    let res = self.emit_helper_call(
                        cit_rt_to_str as *const () as usize,
                        &[self.ctx_ptr, v, kv],
                    );
                    self.emit_propagate_trap();
                    Ok(res)
                } else if *from_ty == HrType::Str && *to_ty == HrType::Float {
                    Ok(self.emit_helper_call(cit_rt_str_to_float as *const () as usize, &[v]))
                } else if *from_ty == HrType::Str && to_ty.is_integer() {
                    let parsed =
                        self.emit_helper_call(cit_rt_str_to_int as *const () as usize, &[v]);
                    if let Some(k) = to_ty.sized_int_kind() {
                        Ok(self.emit_normalize_int_kind(parsed, k))
                    } else {
                        Ok(parsed)
                    }
                } else if *to_ty == HrType::Float && *from_ty != HrType::Float {
                    let f = if from_ty.is_unsigned_int() {
                        self.fb.ins().fcvt_from_uint(types::F64, v)
                    } else {
                        self.fb.ins().fcvt_from_sint(types::F64, v)
                    };
                    Ok(self.fb.ins().bitcast(types::I64, MemFlagsData::new(), f))
                } else if *from_ty == HrType::Float && to_ty.is_integer() {
                    let f = self.fb.ins().bitcast(types::F64, MemFlagsData::new(), v);
                    let iv = if to_ty.is_unsigned_int() {
                        self.fb.ins().fcvt_to_uint_sat(types::I64, f)
                    } else {
                        self.fb.ins().fcvt_to_sint_sat(types::I64, f)
                    };
                    if let Some(k) = to_ty.sized_int_kind() {
                        Ok(self.emit_normalize_int_kind(iv, k))
                    } else {
                        Ok(iv)
                    }
                } else if let Some(k) = to_ty.sized_int_kind() {
                    Ok(self.emit_normalize_int_kind(v, k))
                } else if *to_ty == HrType::Bool {
                    let nz = self.fb.ins().icmp_imm_s(IntCC::NotEqual, v, 0);
                    Ok(self.fb.ins().uextend(types::I64, nz))
                } else {
                    Ok(v)
                }
            }
            MirRvalue::Ref { place, .. } => self.emit_place_addr(place),
            MirRvalue::Len(op) => {
                let ptr = self.emit_operand(op)?;
                let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, ptr, 0);
                let ok_bb = self.fb.create_block();
                let null_bb = self.fb.create_block();
                let done_bb = self.fb.create_block();
                self.fb.append_block_param(done_bb, types::I64);
                self.fb.ins().brif(is_null, null_bb, &[], ok_bb, &[]);
                self.fb.switch_to_block(null_bb);
                let zero = self.fb.ins().iconst(types::I64, 0);
                self.fb.ins().jump(done_bb, &[zero.into()]);
                self.fb.switch_to_block(ok_bb);
                let len = self.fb.ins().load(types::I64, self.array_hdr_flags, ptr, 0);
                self.fb.ins().jump(done_bb, &[len.into()]);
                self.fb.switch_to_block(done_bb);
                Ok(self.fb.block_params(done_bb)[0])
            }
            MirRvalue::Discriminant(op) => {
                let ptr = self.emit_operand(op)?;
                let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, ptr, 0);
                self.emit_trap_if(is_null, CitTrapStatus::BoundsOutOfRange);
                Ok(self
                    .fb
                    .ins()
                    .load(types::I64, MemFlagsData::trusted(), ptr, 0))
            }
            MirRvalue::MemReadU16(_) => Err(String::from(
                "raw MemReadU16 is unsupported in host CIT JIT",
            )),
            MirRvalue::Aggregate { kind, operands } => self.emit_aggregate(kind, operands),
        }
    }

    fn emit_binop(
        &mut self,
        op: BinOp,
        lhs: &MirOperand,
        rhs: &MirOperand,
        ty: &HrType,
    ) -> Result<Value, String> {
        if op == BinOp::Concat {
            let lv = self.emit_operand(lhs)?;
            let rv = self.emit_operand(rhs)?;
            let res = self.emit_helper_call(
                cit_rt_str_concat as *const () as usize,
                &[self.ctx_ptr, lv, rv],
            );
            self.emit_propagate_trap();
            return Ok(res);
        }
        let is_str_cmp = matches!(op, BinOp::Eq | BinOp::Ne)
            && (*ty == HrType::Str
                || operand_ty(lhs, self.func) == HrType::Str
                || operand_ty(rhs, self.func) == HrType::Str);
        if is_str_cmp {
            let lv = self.emit_operand(lhs)?;
            let rv = self.emit_operand(rhs)?;
            let eq = self.emit_helper_call(cit_rt_str_eq as *const () as usize, &[lv, rv]);
            if op == BinOp::Ne {
                let z = self.fb.ins().icmp_imm_s(IntCC::Equal, eq, 0);
                return Ok(self.fb.ins().uextend(types::I64, z));
            }
            return Ok(eq);
        }
        if *ty == HrType::Float {
            let lv = self.emit_operand(lhs)?;
            let rv = self.emit_operand(rhs)?;
            let lf = self.fb.ins().bitcast(types::F64, MemFlagsData::new(), lv);
            let rf = self.fb.ins().bitcast(types::F64, MemFlagsData::new(), rv);
            return match op {
                BinOp::Add => {
                    let r = self.fb.ins().fadd(lf, rf);
                    Ok(self.fb.ins().bitcast(types::I64, MemFlagsData::new(), r))
                }
                BinOp::Sub => {
                    let r = self.fb.ins().fsub(lf, rf);
                    Ok(self.fb.ins().bitcast(types::I64, MemFlagsData::new(), r))
                }
                BinOp::Mul => {
                    let r = self.fb.ins().fmul(lf, rf);
                    Ok(self.fb.ins().bitcast(types::I64, MemFlagsData::new(), r))
                }
                BinOp::Div => {
                    let zero = self.fb.ins().f64const(0.0);
                    let is_zero = self.fb.ins().fcmp(FloatCC::Equal, rf, zero);
                    self.emit_trap_if(is_zero, CitTrapStatus::DivByZero);
                    let r = self.fb.ins().fdiv(lf, rf);
                    Ok(self.fb.ins().bitcast(types::I64, MemFlagsData::new(), r))
                }
                BinOp::Pow => {
                    let op_v = self.fb.ins().iconst(types::I64, CitMathOp::Pow as i64);
                    Ok(self
                        .emit_helper_call(cit_rt_math_f64 as *const () as usize, &[op_v, lv, rv]))
                }
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                    let cc = match op {
                        BinOp::Eq => FloatCC::Equal,
                        BinOp::Ne => FloatCC::NotEqual,
                        BinOp::Lt => FloatCC::LessThan,
                        BinOp::Gt => FloatCC::GreaterThan,
                        BinOp::Le => FloatCC::LessThanOrEqual,
                        _ => FloatCC::GreaterThanOrEqual,
                    };
                    let c = self.fb.ins().fcmp(cc, lf, rf);
                    Ok(self.fb.ins().uextend(types::I64, c))
                }
                other => Err(format!("unsupported f64 binary op {other:?} in CIT JIT")),
            };
        }

        let kind_opt = ty.sized_int_kind();
        let unsigned = ty.is_unsigned_int();
        let checked_i64 =
            self.meta.overflow_mode == MirOverflowMode::Checked && kind_opt.is_none() && !unsigned;

        let mut lv = self.emit_operand(lhs)?;
        if let Some(k) = kind_opt {
            lv = self.emit_normalize_int_kind(lv, k);
        }
        let mut rv = self.emit_operand(rhs)?;
        if !matches!(op, BinOp::Shl | BinOp::Shr) {
            if let Some(k) = kind_opt {
                rv = self.emit_normalize_int_kind(rv, k);
            }
        } else if let Some(k) = kind_opt {
            rv = self.fb.ins().band_imm_u(rv, i64::from(k.bit_width() - 1));
        }

        let (res, needs_norm) = match op {
            BinOp::Add if checked_i64 => {
                let (sum, ovf) = self.fb.ins().sadd_overflow(lv, rv);
                self.emit_trap_if(ovf, CitTrapStatus::IntOverflowAdd);
                (sum, false)
            }
            BinOp::Sub if checked_i64 => {
                let (diff, ovf) = self.fb.ins().ssub_overflow(lv, rv);
                self.emit_trap_if(ovf, CitTrapStatus::IntOverflowSub);
                (diff, false)
            }
            BinOp::Mul if checked_i64 => {
                let (prod, ovf) = self.fb.ins().smul_overflow(lv, rv);
                self.emit_trap_if(ovf, CitTrapStatus::IntOverflowMul);
                (prod, false)
            }
            BinOp::Add => (self.fb.ins().iadd(lv, rv), true),
            BinOp::Sub => (self.fb.ins().isub(lv, rv), true),
            BinOp::Mul => (self.fb.ins().imul(lv, rv), true),
            BinOp::Div | BinOp::Mod => {
                let is_zero = self.fb.ins().icmp_imm_s(IntCC::Equal, rv, 0);
                self.emit_trap_if(
                    is_zero,
                    if op == BinOp::Div {
                        CitTrapStatus::DivByZero
                    } else {
                        CitTrapStatus::ModByZero
                    },
                );
                if unsigned {
                    let q = if op == BinOp::Div {
                        self.fb.ins().udiv(lv, rv)
                    } else {
                        self.fb.ins().urem(lv, rv)
                    };
                    (q, true)
                } else {
                    let min_c = self.fb.ins().iconst(types::I64, i64::MIN);
                    let is_min = self.fb.ins().icmp(IntCC::Equal, lv, min_c);
                    let is_neg1 = self.fb.ins().icmp_imm_s(IntCC::Equal, rv, -1);
                    let is_ovf = self.fb.ins().band(is_min, is_neg1);
                    if checked_i64 {
                        self.emit_trap_if(
                            is_ovf,
                            if op == BinOp::Div {
                                CitTrapStatus::IntOverflowDiv
                            } else {
                                CitTrapStatus::IntOverflowMod
                            },
                        );
                        let q = if op == BinOp::Div {
                            self.fb.ins().sdiv(lv, rv)
                        } else {
                            self.fb.ins().srem(lv, rv)
                        };
                        (q, false)
                    } else {
                        let one = self.fb.ins().iconst(types::I64, 1);
                        let safe_r = self.fb.ins().select(is_ovf, one, rv);
                        let q = if op == BinOp::Div {
                            self.fb.ins().sdiv(lv, safe_r)
                        } else {
                            self.fb.ins().srem(lv, safe_r)
                        };
                        (q, true)
                    }
                }
            }
            BinOp::Pow => {
                let chk = self.fb.ins().iconst(types::I64, i64::from(checked_i64));
                let r = self.emit_helper_call(
                    cit_rt_pow_i64 as *const () as usize,
                    &[self.ctx_ptr, lv, rv, chk],
                );
                self.emit_propagate_trap();
                (r, true)
            }
            BinOp::BitAnd | BinOp::And => (self.fb.ins().band(lv, rv), true),
            BinOp::BitOr | BinOp::Or => (self.fb.ins().bor(lv, rv), true),
            BinOp::BitXor => (self.fb.ins().bxor(lv, rv), true),
            BinOp::Shl => {
                if checked_i64 {
                    let bad =
                        self.fb
                            .ins()
                            .icmp_imm_s(IntCC::UnsignedGreaterThan, rv, MAX_I64_SHIFT);
                    self.emit_trap_if(bad, CitTrapStatus::ShiftOutOfRange);
                }
                (self.fb.ins().ishl(lv, rv), true)
            }
            BinOp::Shr => {
                if checked_i64 {
                    let bad =
                        self.fb
                            .ins()
                            .icmp_imm_s(IntCC::UnsignedGreaterThan, rv, MAX_I64_SHIFT);
                    self.emit_trap_if(bad, CitTrapStatus::ShiftOutOfRange);
                }
                let shifted = if unsigned {
                    self.fb.ins().ushr(lv, rv)
                } else {
                    self.fb.ins().sshr(lv, rv)
                };
                (shifted, true)
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                let cc = match (op, unsigned) {
                    (BinOp::Eq, _) => IntCC::Equal,
                    (BinOp::Ne, _) => IntCC::NotEqual,
                    (BinOp::Lt, true) => IntCC::UnsignedLessThan,
                    (BinOp::Lt, false) => IntCC::SignedLessThan,
                    (BinOp::Gt, true) => IntCC::UnsignedGreaterThan,
                    (BinOp::Gt, false) => IntCC::SignedGreaterThan,
                    (BinOp::Le, true) => IntCC::UnsignedLessThanOrEqual,
                    (BinOp::Le, false) => IntCC::SignedLessThanOrEqual,
                    (BinOp::Ge, true) => IntCC::UnsignedGreaterThanOrEqual,
                    _ => IntCC::SignedGreaterThanOrEqual,
                };
                let c = self.fb.ins().icmp(cc, lv, rv);
                (self.fb.ins().uextend(types::I64, c), false)
            }
            BinOp::Concat => unreachable!(),
        };
        if needs_norm {
            if let Some(k) = kind_opt {
                return Ok(self.emit_normalize_int_kind(res, k));
            }
        }
        Ok(res)
    }

    fn emit_aggregate(
        &mut self,
        kind: &MirAggregateKind,
        operands: &[MirOperand],
    ) -> Result<Value, String> {
        if matches!(kind, MirAggregateKind::Array(_)) {
            let total_words = ARRAY_HDR_WORDS + (operands.len() as i64);
            let wc = self.fb.ins().iconst(types::I64, total_words);
            let hdr = self.emit_helper_call(
                cit_rt_alloc_words as *const () as usize,
                &[self.ctx_ptr, wc],
            );
            self.emit_propagate_trap();
            let len_v = self.fb.ins().iconst(types::I64, operands.len() as i64);
            let data_ptr = self.fb.ins().iadd_imm_s(hdr, ARRAY_HDR_WORDS * WORD_BYTES);
            self.fb
                .ins()
                .store(self.array_hdr_flags, len_v, hdr, CitArrayHdr::LEN_OFFSET);
            self.fb
                .ins()
                .store(self.array_hdr_flags, len_v, hdr, CitArrayHdr::CAP_OFFSET);
            self.fb.ins().store(
                self.array_hdr_flags,
                data_ptr,
                hdr,
                CitArrayHdr::DATA_OFFSET,
            );
            for (idx, op) in operands.iter().enumerate() {
                let v = self.emit_operand(op)?;
                self.maybe_freeze_escaping_str(op, v);
                let off = i32::try_from((ARRAY_HDR_WORDS as usize + idx) * (WORD_BYTES as usize))
                    .map_err(|err| format!("array literal offset overflow: {err}"))?;
                self.fb.ins().store(self.array_elem_flags, v, hdr, off);
            }
            return Ok(hdr);
        }

        let (header_word, skip_header): (Option<i64>, usize) = match kind {
            MirAggregateKind::Tuple | MirAggregateKind::Struct(_) => (None, 0),
            MirAggregateKind::Array(_) => unreachable!(),
            MirAggregateKind::Enum { tag, .. } => (Some(i64::from(*tag)), 1),
            MirAggregateKind::OptionNone | MirAggregateKind::ResultErr => (Some(0), 1),
            MirAggregateKind::OptionSome | MirAggregateKind::ResultOk => (Some(1), 1),
            MirAggregateKind::Closure { fn_name } => {
                let Some(&fidx) = self.meta.fn_indices.get(fn_name) else {
                    return Err(format!("closure '{fn_name}' missing in CIT JIT"));
                };
                (Some(i64::from(fidx)), 1)
            }
        };
        let words = (operands.len() + skip_header).max(1) as i64;
        let wc = self.fb.ins().iconst(types::I64, words);
        let ptr = self.emit_helper_call(
            cit_rt_alloc_words as *const () as usize,
            &[self.ctx_ptr, wc],
        );
        self.emit_propagate_trap();
        if let Some(hw) = header_word {
            let hv = self.fb.ins().iconst(types::I64, hw);
            self.fb.ins().store(MemFlagsData::trusted(), hv, ptr, 0);
        }
        for (idx, op) in operands.iter().enumerate() {
            let v = self.emit_operand(op)?;
            self.maybe_freeze_escaping_str(op, v);
            let off = i32::try_from((idx + skip_header) * (WORD_BYTES as usize))
                .map_err(|err| format!("aggregate offset overflow: {err}"))?;
            self.fb.ins().store(MemFlagsData::trusted(), v, ptr, off);
        }
        Ok(ptr)
    }
}
