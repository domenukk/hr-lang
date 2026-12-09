//! Print, direct/indirect call, builtin dispatch, and MIR type helpers for the CIT backend.

use super::*;

impl<'fb, 'f, 'mir, 'm, 'a> FnLowerer<'fb, 'f, 'mir, 'm, 'a> {
    pub(super) fn emit_print(
        &mut self,
        operand: &MirOperand,
        ty: &HrType,
        stderr: bool,
    ) -> Result<(), String> {
        let kind = match ty {
            HrType::Int => CitPrintKind::SignedInt,
            HrType::SizedInt(k) if !k.is_signed() => CitPrintKind::UnsignedInt,
            HrType::SizedInt(_) => CitPrintKind::SignedInt,
            HrType::Float => CitPrintKind::Float,
            HrType::Bool => CitPrintKind::Bool,
            HrType::Char => CitPrintKind::Char,
            HrType::Str => CitPrintKind::Str,
            HrType::Array(inner) if **inner == HrType::Int => CitPrintKind::IntArray,
            HrType::Array(inner) if **inner == HrType::Str => CitPrintKind::StrArray,
            HrType::Array(inner) if **inner == HrType::Bool => CitPrintKind::BoolArray,
            other => {
                return Err(format!("unsupported print type {other:?} in CIT JIT"));
            }
        };
        let v = self.emit_operand(operand)?;
        let kv = self.fb.ins().iconst(types::I64, kind as i64);
        let ev = self.fb.ins().iconst(types::I64, i64::from(stderr));
        let _print_ret = self.emit_helper_call(
            cit_rt_print as *const () as usize,
            &[self.ctx_ptr, v, kv, ev],
        );
        Ok(())
    }

    /// Lowers a `MirTerminator::Call`, returning `Ok(true)` when a `return_call` tail terminator
    /// was emitted (so the caller must not emit a trailing `jump` to `target`).
    pub(super) fn emit_call(
        &mut self,
        callee: &MirOperand,
        args: &[MirOperand],
        dest: &MirPlace,
        target: BlockId,
        is_indirect: bool,
    ) -> Result<bool, String> {
        if is_indirect {
            let env_ptr = self.emit_operand(callee)?;
            let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, env_ptr, 0);
            self.emit_trap_if(is_null, CitTrapStatus::NullIndirectCallee);
            let slot_idx = self
                .fb
                .ins()
                .load(types::I64, MemFlagsData::trusted(), env_ptr, 0);
            let tbl_len = self.fb.ins().load(
                types::I64,
                MEM_TRUSTED_RO,
                self.ctx_ptr,
                CitVmCtx::FN_TABLE_LEN_OFFSET,
            );
            let oob = self
                .fb
                .ins()
                .icmp(IntCC::UnsignedGreaterThanOrEqual, slot_idx, tbl_len);
            self.emit_trap_if(oob, CitTrapStatus::NullIndirectCallee);
            let tbl_ptr = self.fb.ins().load(
                self.ptr_ty,
                MEM_TRUSTED_RO,
                self.ctx_ptr,
                CitVmCtx::FN_TABLE_PTR_OFFSET,
            );
            let byte_off = self.fb.ins().ishl_imm_u(slot_idx, 3);
            let slot_addr = self.fb.ins().iadd(tbl_ptr, byte_off);
            let target_pc = self
                .fb
                .ins()
                .load(self.ptr_ty, MEM_TRUSTED_RO, slot_addr, 0);
            let pc_null = self.fb.ins().icmp_imm_s(IntCC::Equal, target_pc, 0);
            self.emit_trap_if(pc_null, CitTrapStatus::NullIndirectCallee);

            let sig = build_mir_fn_sig(self.call_conv, self.ptr_ty, 1 + args.len());
            let sig_ref = self.fb.import_signature(sig);
            let mut call_args = Vec::with_capacity(2 + args.len());
            call_args.push(self.ctx_ptr);
            call_args.push(env_ptr);
            for arg in args {
                let v = self.emit_operand(arg)?;
                self.maybe_freeze_escaping_str(arg, v);
                call_args.push(v);
            }
            let call = self.fb.ins().call_indirect(sig_ref, target_pc, &call_args);
            let res = self.fb.inst_results(call)[0];
            self.emit_propagate_trap();
            self.emit_store_place(dest, res)?;
            return Ok(false);
        }

        let MirOperand::Const(MirConst::FnRef(fname)) = callee else {
            return Err(String::from("non-FnRef direct call in CIT JIT"));
        };

        if let Some(gname) = fname.strip_prefix(PSEUDO_GLOBAL_GET_PREFIX) {
            let Some(&gidx) = self.meta.global_indices.get(gname) else {
                return Err(format!("unknown MIR global '{gname}' in CIT JIT"));
            };
            let gptr = self.fb.ins().load(
                self.ptr_ty,
                MEM_TRUSTED_RO,
                self.ctx_ptr,
                CitVmCtx::GLOBALS_PTR_OFFSET,
            );
            let off = i32::try_from(gidx * (WORD_BYTES as usize))
                .map_err(|err| format!("global offset overflow: {err}"))?;
            let val = self
                .fb
                .ins()
                .load(types::I64, MemFlagsData::trusted(), gptr, off);
            self.emit_store_place(dest, val)?;
            return Ok(false);
        }
        if let Some(gname) = fname.strip_prefix(PSEUDO_GLOBAL_SET_PREFIX) {
            let Some(&gidx) = self.meta.global_indices.get(gname) else {
                return Err(format!("unknown MIR global '{gname}' in CIT JIT"));
            };
            let Some(arg0) = args.first() else {
                return Err(format!("global set '{gname}' missing value"));
            };
            let val = self.emit_operand(arg0)?;
            self.maybe_freeze_escaping_str(arg0, val);
            let gptr = self.fb.ins().load(
                self.ptr_ty,
                MEM_TRUSTED_RO,
                self.ctx_ptr,
                CitVmCtx::GLOBALS_PTR_OFFSET,
            );
            let off = i32::try_from(gidx * (WORD_BYTES as usize))
                .map_err(|err| format!("global offset overflow: {err}"))?;
            self.fb.ins().store(MemFlagsData::trusted(), val, gptr, off);
            let zero = self.fb.ins().iconst(types::I64, 0);
            self.emit_store_place(dest, zero)?;
            return Ok(false);
        }

        if let Some(res) = self.try_emit_builtin_call(fname, args)? {
            self.emit_store_place(dest, res)?;
            return Ok(false);
        }

        let Some(&target_idx) = self.meta.fn_indices.get(fname) else {
            return Err(format!("unsupported external callee '{fname}' in CIT JIT"));
        };
        let Some(&expected_params) = self.meta.fn_param_counts.get(fname) else {
            return Err(format!(
                "missing parameter count for callee '{fname}' in CIT JIT"
            ));
        };
        if args.len() != expected_params {
            return Err(format!(
                "callee '{fname}' expects {expected_params} args, got {}",
                args.len()
            ));
        }
        let wants_ref = self.meta.fn_first_param_is_ref.get(fname).copied() == Some(true);
        let mut has_ref_arg = wants_ref;
        let mut call_args = Vec::with_capacity(args.len());
        for (idx, arg) in args.iter().enumerate() {
            let v = self.emit_operand(arg)?;
            self.maybe_freeze_escaping_str(arg, v);
            let arg_ty = operand_ty(arg, self.func);
            if matches!(arg_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                has_ref_arg = true;
            }
            if idx == 0 && wants_ref && !matches!(arg_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                let ss = self.fb.create_sized_stack_slot(StackSlotData::new(
                    StackSlotKind::ExplicitSlot,
                    WORD_BYTES as u32,
                    3,
                ));
                self.fb.ins().stack_store(self.ptr_ty, v, ss, 0);
                call_args.push(self.fb.ins().stack_addr(self.ptr_ty, ss, 0));
                continue;
            }
            call_args.push(v);
        }
        let can_tail_call = !self.checked_depth
            && self.slob_start_var.is_none()
            && !has_ref_arg
            && is_tail_return_target(self.func, dest, target);
        if can_tail_call {
            self.emit_tail_direct_call(target_idx, &call_args);
            return Ok(true);
        }
        let res = self.emit_direct_call(target_idx, &call_args);
        if self.meta.fn_can_trap.get(target_idx as usize).copied() != Some(false) {
            self.emit_propagate_trap();
        }
        self.emit_store_place(dest, res)?;
        Ok(false)
    }

    fn try_emit_builtin_call(
        &mut self,
        fname: &str,
        args: &[MirOperand],
    ) -> Result<Option<Value>, String> {
        match (fname, args.len()) {
            (PSEUDO_READ_LINE, 0) => {
                let r =
                    self.emit_helper_call(cit_rt_read_line as *const () as usize, &[self.ctx_ptr]);
                self.emit_propagate_trap();
                Ok(Some(r))
            }
            ("hr_str_len" | "_len", 1) => {
                let a = self.emit_operand(&args[0])?;
                Ok(Some(self.emit_helper_call(
                    cit_rt_str_len as *const () as usize,
                    &[a],
                )))
            }
            ("hr_str_eq", 2) => {
                let a = self.emit_operand(&args[0])?;
                let b = self.emit_operand(&args[1])?;
                Ok(Some(self.emit_helper_call(
                    cit_rt_str_eq as *const () as usize,
                    &[a, b],
                )))
            }
            ("hr_str_concat", 2) => {
                let a = self.emit_operand(&args[0])?;
                let b = self.emit_operand(&args[1])?;
                let r = self.emit_helper_call(
                    cit_rt_str_concat as *const () as usize,
                    &[self.ctx_ptr, a, b],
                );
                self.emit_propagate_trap();
                Ok(Some(r))
            }
            (n, 1) if n == MIR_FN_ARRAY_CLONE => {
                let a = self.emit_operand(&args[0])?;
                let r = self
                    .emit_helper_call(cit_rt_array_clone as *const () as usize, &[self.ctx_ptr, a]);
                self.emit_propagate_trap();
                Ok(Some(r))
            }
            (n, 2) if n == MIR_FN_ARRAY_PUSH => {
                let a = self.emit_operand(&args[0])?;
                let v = self.emit_operand(&args[1])?;
                self.maybe_freeze_escaping_str(&args[1], v);

                let check_cap_bb = self.fb.create_block();
                let fast_bb = self.fb.create_block();
                let slow_bb = self.fb.create_block();
                let done_bb = self.fb.create_block();
                self.fb.set_cold_block(slow_bb);
                self.fb.append_block_param(done_bb, types::I64);

                let is_null = self.fb.ins().icmp_imm_s(IntCC::Equal, a, 0);
                self.fb.ins().brif(is_null, slow_bb, &[], check_cap_bb, &[]);

                self.fb.switch_to_block(check_cap_bb);
                let len = self.fb.ins().load(
                    types::I64,
                    self.array_hdr_flags,
                    a,
                    CitArrayHdr::LEN_OFFSET,
                );
                let cap = self.fb.ins().load(
                    types::I64,
                    self.array_hdr_flags,
                    a,
                    CitArrayHdr::CAP_OFFSET,
                );
                let has_room = self.fb.ins().icmp(IntCC::UnsignedLessThan, len, cap);
                self.fb.ins().brif(has_room, fast_bb, &[], slow_bb, &[]);

                self.fb.switch_to_block(fast_bb);
                let data_ptr = self.fb.ins().load(
                    self.ptr_ty,
                    self.array_hdr_flags,
                    a,
                    CitArrayHdr::DATA_OFFSET,
                );
                let byte_off = self.fb.ins().ishl_imm_u(len, 3);
                let dst_addr = self.fb.ins().iadd(data_ptr, byte_off);
                self.fb.ins().store(self.array_elem_flags, v, dst_addr, 0);
                let next_len = self.fb.ins().iadd_imm_s(len, 1);
                self.fb
                    .ins()
                    .store(self.array_hdr_flags, next_len, a, CitArrayHdr::LEN_OFFSET);
                self.fb.ins().jump(done_bb, &[a.into()]);

                self.fb.switch_to_block(slow_bb);
                let r = self.emit_helper_call(
                    cit_rt_array_push as *const () as usize,
                    &[self.ctx_ptr, a, v],
                );
                self.emit_propagate_trap();
                self.fb.ins().jump(done_bb, &[r.into()]);

                self.fb.switch_to_block(done_bb);
                Ok(Some(self.fb.block_params(done_bb)[0]))
            }
            (n, 1) if n == MIR_FN_ARRAY_POP => {
                let a = self.emit_operand(&args[0])?;
                let r = self
                    .emit_helper_call(cit_rt_array_pop as *const () as usize, &[self.ctx_ptr, a]);
                self.emit_propagate_trap();
                Ok(Some(r))
            }
            ("math::abs", 1) => {
                let a = self.emit_operand(&args[0])?;
                if operand_ty(&args[0], self.func) == HrType::Float {
                    let op_v = self.fb.ins().iconst(types::I64, CitMathOp::Abs as i64);
                    let z = self.fb.ins().iconst(types::I64, 0);
                    Ok(Some(self.emit_helper_call(
                        cit_rt_math_f64 as *const () as usize,
                        &[op_v, a, z],
                    )))
                } else {
                    if self.meta.overflow_mode == MirOverflowMode::Checked {
                        let min_v = self.fb.ins().iconst(types::I64, i64::MIN);
                        let is_min = self.fb.ins().icmp(IntCC::Equal, a, min_v);
                        self.emit_trap_if(is_min, CitTrapStatus::IntOverflowNeg);
                    }
                    let neg = self.fb.ins().ineg(a);
                    let is_neg = self.fb.ins().icmp_imm_s(IntCC::SignedLessThan, a, 0);
                    Ok(Some(self.fb.ins().select(is_neg, neg, a)))
                }
            }
            ("math::min" | "math::max", 2) => {
                let a = self.emit_operand(&args[0])?;
                let b = self.emit_operand(&args[1])?;
                if operand_ty(&args[0], self.func) == HrType::Float
                    || operand_ty(&args[1], self.func) == HrType::Float
                {
                    let af = self.fb.ins().bitcast(types::F64, MemFlagsData::new(), a);
                    let bf = self.fb.ins().bitcast(types::F64, MemFlagsData::new(), b);
                    let r = if fname == "math::min" {
                        self.fb.ins().fmin(af, bf)
                    } else {
                        self.fb.ins().fmax(af, bf)
                    };
                    Ok(Some(self.fb.ins().bitcast(
                        types::I64,
                        MemFlagsData::new(),
                        r,
                    )))
                } else {
                    let cc = if fname == "math::min" {
                        IntCC::SignedLessThan
                    } else {
                        IntCC::SignedGreaterThan
                    };
                    let take_a = self.fb.ins().icmp(cc, a, b);
                    Ok(Some(self.fb.ins().select(take_a, a, b)))
                }
            }
            ("math::sqrt" | "math::floor" | "math::ceil", 1) => {
                let a = self.emit_operand(&args[0])?;
                let a_bits = if operand_ty(&args[0], self.func) == HrType::Float {
                    a
                } else {
                    let f = self.fb.ins().fcvt_from_sint(types::F64, a);
                    self.fb.ins().bitcast(types::I64, MemFlagsData::new(), f)
                };
                let op = match fname {
                    "math::sqrt" => CitMathOp::Sqrt,
                    "math::floor" => CitMathOp::Floor,
                    _ => CitMathOp::Ceil,
                };
                let op_v = self.fb.ins().iconst(types::I64, op as i64);
                let z = self.fb.ins().iconst(types::I64, 0);
                Ok(Some(self.emit_helper_call(
                    cit_rt_math_f64 as *const () as usize,
                    &[op_v, a_bits, z],
                )))
            }
            ("math::pow", 2) => {
                let a = self.emit_operand(&args[0])?;
                let b = self.emit_operand(&args[1])?;
                if operand_ty(&args[0], self.func) == HrType::Float
                    || operand_ty(&args[1], self.func) == HrType::Float
                {
                    let a_bits = if operand_ty(&args[0], self.func) == HrType::Float {
                        a
                    } else {
                        let f = self.fb.ins().fcvt_from_sint(types::F64, a);
                        self.fb.ins().bitcast(types::I64, MemFlagsData::new(), f)
                    };
                    let b_bits = if operand_ty(&args[1], self.func) == HrType::Float {
                        b
                    } else {
                        let f = self.fb.ins().fcvt_from_sint(types::F64, b);
                        self.fb.ins().bitcast(types::I64, MemFlagsData::new(), f)
                    };
                    let op_v = self.fb.ins().iconst(types::I64, CitMathOp::Pow as i64);
                    Ok(Some(self.emit_helper_call(
                        cit_rt_math_f64 as *const () as usize,
                        &[op_v, a_bits, b_bits],
                    )))
                } else {
                    let chk = self.fb.ins().iconst(
                        types::I64,
                        i64::from(self.meta.overflow_mode == MirOverflowMode::Checked),
                    );
                    let r = self.emit_helper_call(
                        cit_rt_pow_i64 as *const () as usize,
                        &[self.ctx_ptr, a, b, chk],
                    );
                    self.emit_propagate_trap();
                    Ok(Some(r))
                }
            }
            _ => Ok(None),
        }
    }

    pub(super) fn emit_direct_call(&mut self, target_idx: u32, user_args: &[Value]) -> Value {
        let sig = build_mir_fn_sig(self.call_conv, self.ptr_ty, user_args.len());
        let sig_ref = self.fb.import_signature(sig);
        let uref = self
            .fb
            .func
            .declare_imported_user_function(UserExternalName {
                namespace: USER_FN_NAMESPACE,
                index: target_idx,
            });
        let fref = self.fb.import_function(ExtFuncData {
            name: ExternalName::User(uref),
            signature: sig_ref,
            colocated: true,
            patchable: false,
        });
        let mut all_args = Vec::with_capacity(1 + user_args.len());
        all_args.push(self.ctx_ptr);
        all_args.extend_from_slice(user_args);
        let call = self.fb.ins().call(fref, &all_args);
        self.fb.inst_results(call)[0]
    }

    pub(super) fn emit_tail_direct_call(&mut self, target_idx: u32, user_args: &[Value]) {
        let sig = build_mir_fn_sig(self.call_conv, self.ptr_ty, user_args.len());
        let sig_ref = self.fb.import_signature(sig);
        let uref = self
            .fb
            .func
            .declare_imported_user_function(UserExternalName {
                namespace: USER_FN_NAMESPACE,
                index: target_idx,
            });
        let fref = self.fb.import_function(ExtFuncData {
            name: ExternalName::User(uref),
            signature: sig_ref,
            colocated: true,
            patchable: false,
        });
        let mut all_args = Vec::with_capacity(1 + user_args.len());
        all_args.push(self.ctx_ptr);
        all_args.extend_from_slice(user_args);
        self.fb.ins().return_call(fref, &all_args);
    }

    pub(super) fn emit_helper_call(&mut self, helper_addr: usize, args: &[Value]) -> Value {
        let mut sig = Signature::new(self.c_call_conv);
        for &arg in args {
            let ty = self.fb.func.dfg.value_type(arg);
            sig.params.push(AbiParam::new(ty));
        }
        sig.returns.push(AbiParam::new(types::I64));
        let sig_ref = self.fb.import_signature(sig);
        let target = self.fb.ins().iconst(self.ptr_ty, helper_addr as i64);
        let call = self.fb.ins().call_indirect(sig_ref, target, args);
        self.fb.inst_results(call)[0]
    }
}

pub(super) fn operand_ty(op: &MirOperand, func: &MirFunction) -> HrType {
    match op {
        MirOperand::Const(c) => c.ty(),
        MirOperand::Copy(place) | MirOperand::Move(place) => place_ty(place, func),
    }
}

pub(super) fn place_ty(place: &MirPlace, func: &MirFunction) -> HrType {
    let mut ty = match func.locals.get(place.local.0) {
        Some(l) => l.ty.clone(),
        None => HrType::Int,
    };
    for proj in &place.projections {
        ty = match proj {
            MirProjection::Deref => match ty {
                HrType::Ref(inner, _) | HrType::RefMut(inner, _) => *inner,
                other => other,
            },
            MirProjection::Index(_) => match ty {
                HrType::Array(inner) => *inner,
                _ => HrType::Int,
            },
            MirProjection::Field(idx, _) => match ty {
                HrType::Tuple(ref ts) => match ts.get(*idx) {
                    Some(t) => t.clone(),
                    None => HrType::Int,
                },
                _ => HrType::Int,
            },
        };
    }
    ty
}
