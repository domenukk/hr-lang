//! Host print, string conversion/unpacking, global pseudo-call, and `CompatI32` intrinsic
//! bytecode emission for [`ModuleEmitCtx`].

use alloc::{format, string::String, vec::Vec};

use super::{
    emit::{EmitFrame, FuncScratchLocals, ModuleEmitCtx},
    emit_i32_const, emit_i64_const, emit_u32_op,
    prep::{
        is_inline_compat_intrinsic, PSEUDO_GLOBAL_GET_PREFIX, PSEUDO_GLOBAL_SET_PREFIX,
        PSEUDO_READ_LINE,
    },
    WasmAbiMode, WasmGlobalRepr, BLOCKTYPE_EMPTY, DEFAULT_IPC_PORT_ID, OP_CALL, OP_DROP, OP_ELSE,
    OP_END, OP_F64_REINTERPRET_I64, OP_GLOBAL_GET, OP_GLOBAL_SET, OP_I32_ADD, OP_I32_EQ,
    OP_I32_LOAD, OP_I32_LOAD8_U, OP_I32_STORE, OP_I32_STORE8, OP_I32_WRAP_I64, OP_I64_EXTEND_I32_S,
    OP_I64_EXTEND_I32_U, OP_I64_GE_S, OP_I64_LE_S, OP_I64_LOAD, OP_I64_LOAD16_U, OP_I64_NE,
    OP_I64_REINTERPRET_F64, OP_I64_SHR_U, OP_I64_STORE, OP_I64_STORE16, OP_IF, OP_LOCAL_GET,
    OP_LOCAL_TEE, OP_PREFIX_BULK_MEM, SUBOP_MEMORY_COPY, VALTYPE_I64,
};
use crate::{
    ast::types::{HrType, IntKind},
    mir::{MirConst, MirOperand, MirPlace},
};

impl ModuleEmitCtx {
    pub(super) fn emit_unpack_str_ptr_len(
        &mut self,
        op: &MirOperand,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<(), String> {
        let scratch = frame.scratch;
        if let MirOperand::Const(MirConst::Str(s)) = op {
            let (ptr, len) = self.strings.intern(s);
            emit_i32_const(code, ptr as i32);
            emit_i32_const(code, len as i32);
            return Ok(());
        }
        self.emit_operand(op, frame, code)?;
        emit_u32_op(code, OP_LOCAL_TEE, scratch.val);
        code.push(OP_I32_WRAP_I64);
        emit_u32_op(code, OP_LOCAL_GET, scratch.val);
        if let Some(len_idx) = self.helpers.str_len_idx {
            emit_u32_op(code, OP_CALL, len_idx);
            code.push(OP_I32_WRAP_I64);
        } else {
            emit_i64_const(code, 32);
            code.extend_from_slice(&[OP_I64_SHR_U, OP_I32_WRAP_I64]);
        }
        Ok(())
    }

    pub(super) fn emit_cast_to_str(
        &mut self,
        from_ty: &HrType,
        code: &mut Vec<u8>,
    ) -> Result<(), String> {
        if *from_ty == HrType::Str {
            return Ok(());
        }
        if *from_ty == HrType::Bool {
            let love_packed = self.strings.intern_packed("love");
            let nah_packed = self.strings.intern_packed("nah");
            emit_i64_const(code, 0);
            code.extend_from_slice(&[OP_I64_NE, OP_IF, VALTYPE_I64]);
            emit_i64_const(code, love_packed);
            code.push(OP_ELSE);
            emit_i64_const(code, nah_packed);
            code.push(OP_END);
            return Ok(());
        }
        if *from_ty == HrType::Float {
            let Some(fidx) = self.helpers.f64_to_str_idx else {
                return Err(String::from("Missing __hr_f64_to_str helper"));
            };
            emit_u32_op(code, OP_CALL, fidx);
            return Ok(());
        }
        if *from_ty == HrType::Char {
            let Some(cidx) = self.helpers.char_to_str_idx else {
                return Err(String::from("Missing __hr_char_to_str helper"));
            };
            emit_u32_op(code, OP_CALL, cidx);
            return Ok(());
        }
        if from_ty.is_unsigned_int() {
            let Some(uidx) = self.helpers.u64_to_str_idx else {
                return Err(String::from("Missing __hr_u64_to_str helper"));
            };
            emit_u32_op(code, OP_CALL, uidx);
            return Ok(());
        }
        let Some(iidx) = self.helpers.i64_to_str_idx else {
            return Err(String::from("Missing __hr_i64_to_str helper"));
        };
        emit_u32_op(code, OP_CALL, iidx);
        Ok(())
    }

    fn emit_call_print_packed_str(
        print_str_idx: u32,
        scratch: FuncScratchLocals,
        code: &mut Vec<u8>,
    ) {
        emit_u32_op(code, OP_LOCAL_TEE, scratch.val);
        code.push(OP_I32_WRAP_I64);
        emit_u32_op(code, OP_LOCAL_GET, scratch.val);
        emit_i64_const(code, 32);
        code.extend_from_slice(&[OP_I64_SHR_U, OP_I32_WRAP_I64]);
        emit_u32_op(code, OP_CALL, print_str_idx);
    }

    fn try_emit_composite_print(
        &mut self,
        operand: &MirOperand,
        ty: &HrType,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<bool, String> {
        let scratch = frame.scratch;
        let Some(print_str_idx) = self.host_imports.print_str_idx else {
            return Ok(false);
        };
        match ty {
            HrType::Array(inner) => {
                let fmt_idx = if **inner == HrType::Str {
                    self.helpers.array_str_fmt_idx
                } else if inner.is_unsigned_int() {
                    self.helpers.array_u64_fmt_idx
                } else if matches!(inner.as_ref(), HrType::Int | HrType::SizedInt(_)) {
                    self.helpers.array_i64_fmt_idx
                } else {
                    None
                };
                let Some(fidx) = fmt_idx else {
                    return Ok(false);
                };
                self.emit_operand(operand, frame, code)?;
                emit_u32_op(code, OP_CALL, fidx);
                Self::emit_call_print_packed_str(print_str_idx, scratch, code);
                Ok(true)
            }
            HrType::Ref(inner, _) | HrType::RefMut(inner, _)
                if matches!(
                    inner.as_ref(),
                    HrType::Int
                        | HrType::SizedInt(_)
                        | HrType::Float
                        | HrType::Bool
                        | HrType::Char
                        | HrType::Str
                ) =>
            {
                let Some(cat_idx) = self.helpers.str_concat_idx else {
                    return Ok(false);
                };
                let amp_packed = self.strings.intern_packed("&");
                emit_i64_const(code, amp_packed);
                self.emit_operand(operand, frame, code)?;
                code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, 0x00]);
                if **inner != HrType::Str {
                    self.emit_cast_to_str(inner, code)?;
                }
                emit_u32_op(code, OP_CALL, cat_idx);
                Self::emit_call_print_packed_str(print_str_idx, scratch, code);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub(super) fn emit_print_stmt(
        &mut self,
        operand: &MirOperand,
        ty: &HrType,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<(), String> {
        let scratch = frame.scratch;
        if self.try_emit_composite_print(operand, ty, frame, code)? {
            return Ok(());
        }
        match self.mode {
            WasmAbiMode::StandardI64 => {
                if *ty == HrType::Str {
                    if let Some(pidx) = self.host_imports.print_str_idx {
                        self.emit_unpack_str_ptr_len(operand, frame, code)?;
                        emit_u32_op(code, OP_CALL, pidx);
                    }
                } else if *ty == HrType::Bool || *ty == HrType::Char {
                    if let Some(pidx) = self.host_imports.print_str_idx {
                        self.emit_operand(operand, frame, code)?;
                        self.emit_cast_to_str(ty, code)?;
                        Self::emit_call_print_packed_str(pidx, scratch, code);
                    }
                } else if *ty == HrType::Float {
                    if let Some(pidx) = self.host_imports.print_f64_idx {
                        self.emit_operand(operand, frame, code)?;
                        code.push(OP_F64_REINTERPRET_I64);
                        emit_u32_op(code, OP_CALL, pidx);
                    }
                } else if ty.is_unsigned_int() {
                    if let Some(pidx) = self.host_imports.print_u64_idx {
                        self.emit_operand(operand, frame, code)?;
                        emit_u32_op(code, OP_CALL, pidx);
                    }
                } else if let Some(pidx) = self.host_imports.print_i64_idx {
                    self.emit_operand(operand, frame, code)?;
                    emit_u32_op(code, OP_CALL, pidx);
                }
            }
            WasmAbiMode::CompatI32 => {
                let Some(print_str_idx) = self.host_imports.print_str_idx else {
                    return Ok(());
                };
                let Some(print_i32_idx) = self.host_imports.print_i32_idx else {
                    return Ok(());
                };
                if *ty == HrType::Str {
                    self.emit_unpack_str_ptr_len(operand, frame, code)?;
                    emit_u32_op(code, OP_CALL, print_str_idx);
                } else if *ty == HrType::Float
                    || *ty == HrType::Bool
                    || *ty == HrType::Char
                    || matches!(ty, HrType::SizedInt(IntKind::U64 | IntKind::Usize))
                {
                    self.emit_operand(operand, frame, code)?;
                    self.emit_cast_to_str(ty, code)?;
                    Self::emit_call_print_packed_str(print_str_idx, scratch, code);
                } else {
                    self.emit_operand(operand, frame, code)?;
                    if let Some(i64_str_idx) = self.helpers.i64_to_str_idx {
                        emit_u32_op(code, OP_LOCAL_TEE, scratch.val);
                        emit_i64_const(code, i64::from(i32::MIN));
                        code.push(OP_I64_GE_S);
                        emit_u32_op(code, OP_LOCAL_GET, scratch.val);
                        emit_i64_const(code, i64::from(i32::MAX));
                        code.extend_from_slice(&[OP_I64_LE_S, OP_I32_ADD]);
                        emit_i32_const(code, 2);
                        code.extend_from_slice(&[OP_I32_EQ, OP_IF, BLOCKTYPE_EMPTY]);
                        emit_u32_op(code, OP_LOCAL_GET, scratch.val);
                        code.push(OP_I32_WRAP_I64);
                        emit_u32_op(code, OP_CALL, print_i32_idx);
                        code.push(OP_ELSE);
                        emit_u32_op(code, OP_LOCAL_GET, scratch.val);
                        emit_u32_op(code, OP_CALL, i64_str_idx);
                        emit_u32_op(code, OP_LOCAL_TEE, scratch.val);
                        code.push(OP_I32_WRAP_I64);
                        emit_u32_op(code, OP_LOCAL_GET, scratch.val);
                        emit_i64_const(code, 32);
                        code.extend_from_slice(&[OP_I64_SHR_U, OP_I32_WRAP_I64]);
                        emit_u32_op(code, OP_CALL, print_str_idx);
                        code.push(OP_END);
                    } else {
                        code.push(OP_I32_WRAP_I64);
                        emit_u32_op(code, OP_CALL, print_i32_idx);
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn try_emit_special_call(
        &mut self,
        fname: &str,
        args: &[MirOperand],
        dest: &MirPlace,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<bool, String> {
        if let Some(gname) = fname.strip_prefix(PSEUDO_GLOBAL_GET_PREFIX) {
            let Some(g) = self.user_globals.get(gname).copied() else {
                return Err(format!("Unknown WASM global '{gname}'"));
            };
            emit_u32_op(code, OP_GLOBAL_GET, g.idx);
            match g.repr {
                WasmGlobalRepr::I32Signed => code.push(OP_I64_EXTEND_I32_S),
                WasmGlobalRepr::I32Unsigned => code.push(OP_I64_EXTEND_I32_U),
                WasmGlobalRepr::F64 => code.push(OP_I64_REINTERPRET_F64),
                WasmGlobalRepr::I64 => {}
            }
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if let Some(gname) = fname.strip_prefix(PSEUDO_GLOBAL_SET_PREFIX) {
            let Some(g) = self.user_globals.get(gname).copied() else {
                return Err(format!("Unknown WASM global '{gname}'"));
            };
            let Some(val_arg) = args.first() else {
                return Err(format!("Global set '{gname}' missing value operand"));
            };
            self.emit_operand(val_arg, frame, code)?;
            match g.repr {
                WasmGlobalRepr::I32Signed | WasmGlobalRepr::I32Unsigned => {
                    code.push(OP_I32_WRAP_I64);
                }
                WasmGlobalRepr::F64 => code.push(OP_F64_REINTERPRET_I64),
                WasmGlobalRepr::I64 => {}
            }
            emit_u32_op(code, OP_GLOBAL_SET, g.idx);
            emit_i64_const(code, 0);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if fname == PSEUDO_READ_LINE {
            let Some(rl_idx) = self.helpers.read_line_idx else {
                return Err(String::from("Missing __hr_read_line helper"));
            };
            emit_u32_op(code, OP_CALL, rl_idx);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if matches!(fname, "hr_str_len" | "_len") && args.len() == 1 {
            let Some(len_idx) = self.helpers.str_len_idx else {
                return Err(String::from("Missing __hr_str_len helper"));
            };
            self.emit_operand(&args[0], frame, code)?;
            emit_u32_op(code, OP_CALL, len_idx);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if fname == "hr_str_eq" && args.len() == 2 {
            let Some(eq_idx) = self.helpers.str_eq_idx else {
                return Err(String::from("Missing __hr_str_eq helper"));
            };
            self.emit_operand(&args[0], frame, code)?;
            self.emit_operand(&args[1], frame, code)?;
            emit_u32_op(code, OP_CALL, eq_idx);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if fname == "hr_str_concat" && args.len() == 2 {
            let Some(cat_idx) = self.helpers.str_concat_idx else {
                return Err(String::from("Missing __hr_str_concat helper"));
            };
            self.emit_operand(&args[0], frame, code)?;
            self.emit_operand(&args[1], frame, code)?;
            emit_u32_op(code, OP_CALL, cat_idx);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if fname == crate::mir::MIR_FN_ARRAY_CLONE && args.len() == 1 {
            let Some(clone_idx) = self.helpers.array_clone_idx else {
                return Err(String::from("Missing __hr_mir_array_clone helper"));
            };
            self.emit_operand(&args[0], frame, code)?;
            emit_u32_op(code, OP_CALL, clone_idx);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if fname == crate::mir::MIR_FN_ARRAY_PUSH && args.len() == 2 {
            let Some(push_idx) = self.helpers.array_push_idx else {
                return Err(String::from("Missing __hr_mir_array_push helper"));
            };
            self.emit_operand(&args[0], frame, code)?;
            self.emit_operand(&args[1], frame, code)?;
            emit_u32_op(code, OP_CALL, push_idx);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }
        if fname == crate::mir::MIR_FN_ARRAY_POP && args.len() == 1 {
            let Some(pop_idx) = self.helpers.array_pop_idx else {
                return Err(String::from("Missing __hr_mir_array_pop helper"));
            };
            self.emit_operand(&args[0], frame, code)?;
            emit_u32_op(code, OP_CALL, pop_idx);
            self.emit_store_stack_top_to_place(dest, frame, code);
            return Ok(true);
        }

        if self.mode == WasmAbiMode::CompatI32 && is_inline_compat_intrinsic(fname) {
            return self.emit_compat_intrinsic_call(fname, args, dest, frame, code);
        }

        if self.mode == WasmAbiMode::CompatI32 {
            if let Some(ext) = self.compat_externs.get(fname) {
                let fidx = ext.fidx;
                let param_tys = ext.param_tys.clone();
                let ret_ty = ext.ret_ty.clone();
                for (idx, arg) in args.iter().enumerate() {
                    self.emit_operand(arg, frame, code)?;
                    if param_tys.get(idx) == Some(&HrType::Float) {
                        code.push(OP_F64_REINTERPRET_I64);
                    } else {
                        code.push(OP_I32_WRAP_I64);
                    }
                }
                emit_u32_op(code, OP_CALL, fidx);
                if ret_ty == HrType::Float {
                    code.push(OP_I64_REINTERPRET_F64);
                } else if ret_ty == HrType::Str {
                    if let Some(pack_idx) = self.helpers.cstr_pack_idx {
                        emit_u32_op(code, OP_CALL, pack_idx);
                    } else {
                        code.push(OP_I64_EXTEND_I32_U);
                    }
                } else if ret_ty.is_unsigned_int() {
                    code.push(OP_I64_EXTEND_I32_U);
                } else {
                    code.push(OP_I64_EXTEND_I32_S);
                }
                self.emit_store_stack_top_to_place(dest, frame, code);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn emit_compat_intrinsic_call(
        &mut self,
        fname: &str,
        args: &[MirOperand],
        dest: &MirPlace,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<bool, String> {
        match fname {
            "hr_memory_read_u32" | "can_haz_mem32" => {
                let Some(addr) = args.first() else {
                    return Err(format!("{fname} requires 1 address argument"));
                };
                self.emit_operand(addr, frame, code)?;
                code.extend_from_slice(&[
                    OP_I32_WRAP_I64,
                    OP_I32_LOAD,
                    0x00,
                    0x00,
                    OP_I64_EXTEND_I32_S,
                ]);
            }
            "hr_memory_read_i64" => {
                let Some(addr) = args.first() else {
                    return Err(format!("{fname} requires 1 address argument"));
                };
                self.emit_operand(addr, frame, code)?;
                code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x00, 0x00]);
            }
            "hr_memory_read_u16" | "can_haz_mem16" => {
                let Some(addr) = args.first() else {
                    return Err(format!("{fname} requires 1 address argument"));
                };
                self.emit_operand(addr, frame, code)?;
                code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD16_U, 0x00, 0x00]);
            }
            "hr_memory_read_u8" | "can_haz_mem8" => {
                let Some(addr) = args.first() else {
                    return Err(format!("{fname} requires 1 address argument"));
                };
                self.emit_operand(addr, frame, code)?;
                code.extend_from_slice(&[
                    OP_I32_WRAP_I64,
                    OP_I32_LOAD8_U,
                    0x00,
                    0x00,
                    OP_I64_EXTEND_I32_U,
                ]);
            }
            "hr_memory_write_u32" | "iz_mem32" => {
                if args.len() < 2 {
                    return Err(format!("{fname} requires 2 arguments (addr, value)"));
                }
                self.emit_operand(&args[0], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                self.emit_operand(&args[1], frame, code)?;
                code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I32_STORE, 0x00, 0x00]);
                emit_i64_const(code, 0);
            }
            "hr_memory_write_i64" => {
                if args.len() < 2 {
                    return Err(format!("{fname} requires 2 arguments (addr, value)"));
                }
                self.emit_operand(&args[0], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                self.emit_operand(&args[1], frame, code)?;
                code.extend_from_slice(&[OP_I64_STORE, 0x00, 0x00]);
                emit_i64_const(code, 0);
            }
            "hr_memory_write_u16" | "iz_mem16" => {
                if args.len() < 2 {
                    return Err(format!("{fname} requires 2 arguments (addr, value)"));
                }
                self.emit_operand(&args[0], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                self.emit_operand(&args[1], frame, code)?;
                code.extend_from_slice(&[OP_I64_STORE16, 0x00, 0x00]);
                emit_i64_const(code, 0);
            }
            "hr_memory_write_u8" | "iz_mem8" => {
                if args.len() < 2 {
                    return Err(format!("{fname} requires 2 arguments (addr, value)"));
                }
                self.emit_operand(&args[0], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                self.emit_operand(&args[1], frame, code)?;
                code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I32_STORE8, 0x00, 0x00]);
                emit_i64_const(code, 0);
            }
            "hr_memcpy" => {
                if args.len() < 3 {
                    return Err(String::from(
                        "hr_memcpy requires 3 arguments (dst, src, byte_len)",
                    ));
                }
                self.emit_operand(&args[0], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                self.emit_operand(&args[1], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                self.emit_operand(&args[2], frame, code)?;
                code.extend_from_slice(&[
                    OP_I32_WRAP_I64,
                    OP_PREFIX_BULK_MEM,
                    SUBOP_MEMORY_COPY,
                    0x00,
                    0x00,
                ]);
                emit_i64_const(code, 0);
            }
            "port_create" => {
                for a in args {
                    self.emit_operand(a, frame, code)?;
                    code.push(OP_DROP);
                }
                emit_i64_const(code, i64::from(DEFAULT_IPC_PORT_ID));
            }
            "ui_set_text" => {
                let Some(idx) = self.host_imports.ui_set_text_idx else {
                    return Err(String::from("Missing env.ui_set_text import"));
                };
                if args.len() != 2 {
                    return Err(format!(
                        "ui_set_text expects 2 arguments, got {}",
                        args.len()
                    ));
                }
                self.emit_unpack_str_ptr_len(&args[0], frame, code)?;
                self.emit_operand(&args[1], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                emit_u32_op(code, OP_CALL, idx);
                emit_i64_const(code, 0);
            }
            "ui_notify" => {
                let Some(idx) = self.host_imports.ui_notify_idx else {
                    return Err(String::from("Missing env.ui_notify import"));
                };
                if args.len() != 1 {
                    return Err(format!("ui_notify expects 1 argument, got {}", args.len()));
                }
                self.emit_unpack_str_ptr_len(&args[0], frame, code)?;
                emit_u32_op(code, OP_CALL, idx);
                emit_i64_const(code, 0);
            }
            "vfs_sync" => {
                let Some(idx) = self.host_imports.vfs_sync_idx else {
                    return Err(String::from("Missing env.vfs_sync import"));
                };
                if args.len() != 2 {
                    return Err(format!("vfs_sync expects 2 arguments, got {}", args.len()));
                }
                self.emit_unpack_str_ptr_len(&args[0], frame, code)?;
                self.emit_operand(&args[1], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                emit_u32_op(code, OP_CALL, idx);
                emit_i64_const(code, 0);
            }
            "hr_print_i32" => {
                let Some(idx) = self.host_imports.print_i32_idx else {
                    return Err(String::from("Missing env.hr_print_i32 import"));
                };
                let Some(val) = args.first() else {
                    return Err(String::from("hr_print_i32 requires 1 argument"));
                };
                self.emit_operand(val, frame, code)?;
                code.push(OP_I32_WRAP_I64);
                emit_u32_op(code, OP_CALL, idx);
                emit_i64_const(code, 0);
            }
            "hr_print_str" => {
                let Some(idx) = self.host_imports.print_str_idx else {
                    return Err(String::from("Missing env.hr_print_str import"));
                };
                if args.len() < 2 {
                    return Err(String::from("hr_print_str requires 2 arguments (ptr, len)"));
                }
                self.emit_operand(&args[0], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                self.emit_operand(&args[1], frame, code)?;
                code.push(OP_I32_WRAP_I64);
                emit_u32_op(code, OP_CALL, idx);
                emit_i64_const(code, 0);
            }
            _ => return Ok(false),
        }
        self.emit_store_stack_top_to_place(dest, frame, code);
        Ok(true)
    }
}
