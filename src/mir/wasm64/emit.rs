//! Function body, place, rvalue, intrinsic, SLOB, and CFG bytecode emission for the unified
//! MIR WebAssembly backend (`StandardI64` and `CompatI32`).

use alloc::{
    collections::{BTreeMap, BTreeSet},
    format,
    string::String,
    vec,
    vec::Vec,
};

use super::{
    array_helpers::{
        ARRAY_HDR_BYTES, ARRAY_HDR_CAP_OFF, ARRAY_HDR_DATA_OFF, ARRAY_HDR_LEN_OFF, ARRAY_HDR_WORDS,
    },
    emit_f64_bits, emit_i32_const, emit_i64_const, emit_normalize_int_kind, emit_u32_op,
    helpers::WasmHelperIds,
    places::{
        emit_get_local_val, emit_project_load, emit_project_store, emit_signed_div_or_rem,
        emit_typed_index_addr, operand_ty, step_place_ty,
    },
    push_u32_leb, StringPool, TypePool, WasmAbiMode, WasmGlobalEntry, BLOCKTYPE_EMPTY,
    GLOBAL_SLOB_ACTIVE, GLOBAL_SLOB_STEPS, OP_BLOCK, OP_BR, OP_BR_IF, OP_BR_TABLE, OP_CALL,
    OP_CALL_INDIRECT, OP_DROP, OP_END, OP_F64_ADD, OP_F64_CONVERT_I64_S, OP_F64_CONVERT_I64_U,
    OP_F64_DIV, OP_F64_EQ, OP_F64_GE, OP_F64_GT, OP_F64_LE, OP_F64_LT, OP_F64_MUL, OP_F64_NE,
    OP_F64_NEG, OP_F64_REINTERPRET_I64, OP_F64_SUB, OP_GLOBAL_GET, OP_GLOBAL_SET, OP_I32_EQZ,
    OP_I32_WRAP_I64, OP_I64_ADD, OP_I64_AND, OP_I64_DIV_U, OP_I64_EQ, OP_I64_EQZ,
    OP_I64_EXTEND_I32_U, OP_I64_GE_S, OP_I64_GE_U, OP_I64_GT_S, OP_I64_GT_U, OP_I64_LE_S,
    OP_I64_LE_U, OP_I64_LOAD, OP_I64_LOAD16_U, OP_I64_LT_S, OP_I64_LT_U, OP_I64_MUL, OP_I64_NE,
    OP_I64_OR, OP_I64_REINTERPRET_F64, OP_I64_REM_U, OP_I64_SHL, OP_I64_SHR_S, OP_I64_SHR_U,
    OP_I64_STORE, OP_I64_STORE16, OP_I64_SUB, OP_I64_TRUNC_F64_S, OP_I64_TRUNC_F64_U, OP_I64_XOR,
    OP_IF, OP_LOCAL_GET, OP_LOCAL_SET, OP_LOCAL_TEE, OP_LOOP, OP_RETURN, OP_UNREACHABLE,
    VALTYPE_I32, VALTYPE_I64,
};
use crate::{
    ast::{types::HrType, BinOp, UnaryOp},
    mir::{
        BlockId, LocalId, MirAggregateKind, MirConst, MirFunction, MirOperand, MirPlace,
        MirProjection, MirRvalue, MirStmt, MirTerminator,
    },
};

/// Signature metadata for a `CompatI32` imported `jailbreak` extern function.
pub(super) struct CompatExternInfo {
    pub(super) fidx: u32,
    pub(super) param_tys: Vec<HrType>,
    pub(super) ret_ty: HrType,
}

/// Optional host import indices for `CompatI32` UI/print hooks and `StandardI64` print hooks.
#[derive(Clone, Copy, Default)]
pub(super) struct HostImportIds {
    pub(super) ui_set_text_idx: Option<u32>,
    pub(super) ui_notify_idx: Option<u32>,
    pub(super) vfs_sync_idx: Option<u32>,
    pub(super) print_i32_idx: Option<u32>,
    pub(super) print_i64_idx: Option<u32>,
    pub(super) print_u64_idx: Option<u32>,
    pub(super) print_f64_idx: Option<u32>,
    pub(super) print_str_idx: Option<u32>,
}

pub(super) struct ModuleEmitCtx {
    pub(super) mode: WasmAbiMode,
    pub(super) types: TypePool,
    pub(super) strings: StringPool,
    pub(super) fn_indices: BTreeMap<String, u32>,
    pub(super) fn_first_param_is_ref: BTreeMap<String, bool>,
    pub(super) fn_table_slots: BTreeMap<String, u32>,
    pub(super) fnref_env_addrs: BTreeMap<String, u32>,
    pub(super) table_funcs: Vec<u32>,
    pub(super) compat_externs: BTreeMap<String, CompatExternInfo>,
    pub(super) user_globals: BTreeMap<String, WasmGlobalEntry>,
    pub(super) struct_field_tys: BTreeMap<String, Vec<HrType>>,
    pub(super) slob_exempt_fns: BTreeSet<String>,
    pub(super) host_imports: HostImportIds,
    pub(super) helpers: WasmHelperIds,
}

#[derive(Clone, Copy)]
pub(super) struct FuncScratchLocals {
    pub(super) val: u32,
    pub(super) ptr: u32,
    pub(super) idx_val: u32,
    pub(super) pc: u32,
    pub(super) idx_arr: u32,
    pub(super) slob_save: Option<(u32, u32)>, // (prev_steps: i64, prev_active: i32)
}

/// Per-function MIR context, Wasm local index map, and scratch register bundle.
#[derive(Clone, Copy)]
pub(super) struct EmitFrame<'a> {
    pub(super) func: &'a MirFunction,
    pub(super) local_map: &'a [u32],
    pub(super) addr_taken: &'a [bool],
    pub(super) scratch: FuncScratchLocals,
}

fn collect_addr_taken_locals(func: &MirFunction) -> Vec<bool> {
    let mut addr_taken = vec![false; func.locals.len()];
    for bb in &func.blocks {
        for stmt in &bb.stmts {
            if let MirStmt::Assign {
                rvalue: MirRvalue::Ref { place, .. },
                ..
            } = stmt
            {
                if place.projections.is_empty() && place.local.0 < addr_taken.len() {
                    addr_taken[place.local.0] = true;
                }
            }
        }
    }
    addr_taken
}

fn rvalue_is_canonical_bool(rv: &MirRvalue) -> bool {
    match rv {
        MirRvalue::Use(MirOperand::Const(MirConst::Bool(_))) => true,
        MirRvalue::UnaryOp {
            op: UnaryOp::Not, ..
        } => true,
        MirRvalue::BinaryOp { op, .. } => matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge
        ),
        MirRvalue::Cast {
            to_ty: HrType::Bool,
            ..
        } => true,
        _ => false,
    }
}

fn emit_slob_epilogue(scratch: FuncScratchLocals, code: &mut Vec<u8>) {
    if let Some((prev_steps, prev_active)) = scratch.slob_save {
        emit_u32_op(code, OP_LOCAL_GET, prev_active);
        emit_u32_op(code, OP_GLOBAL_SET, GLOBAL_SLOB_ACTIVE);
        emit_u32_op(code, OP_LOCAL_GET, prev_active);
        code.extend_from_slice(&[OP_I32_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
        emit_u32_op(code, OP_LOCAL_GET, prev_steps);
        emit_u32_op(code, OP_GLOBAL_SET, GLOBAL_SLOB_STEPS);
        code.push(OP_END);
    }
}

impl ModuleEmitCtx {
    pub(super) fn emit_operand(
        &mut self,
        op: &MirOperand,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<(), String> {
        match op {
            MirOperand::Copy(place) | MirOperand::Move(place) => {
                self.emit_load_place(place, frame, code);
                Ok(())
            }
            MirOperand::Const(c) => match c {
                MirConst::Int(v) => {
                    emit_i64_const(code, *v);
                    Ok(())
                }
                MirConst::SizedInt { bits, kind } => {
                    emit_i64_const(code, kind.normalize_bits(*bits) as i64);
                    Ok(())
                }
                MirConst::Float(f) => {
                    emit_f64_bits(code, *f);
                    Ok(())
                }
                MirConst::Bool(b) => {
                    emit_i64_const(code, i64::from(*b));
                    Ok(())
                }
                MirConst::Char(ch) => {
                    emit_i64_const(code, *ch as i64);
                    Ok(())
                }
                MirConst::Str(s) => {
                    let packed = self.strings.intern_packed(s);
                    emit_i64_const(code, packed);
                    Ok(())
                }
                MirConst::Unit => {
                    emit_i64_const(code, 0);
                    Ok(())
                }
                MirConst::FnRef(name) => match self.fnref_env_addrs.get(name) {
                    Some(&addr) => {
                        emit_i64_const(code, i64::from(addr));
                        Ok(())
                    }
                    None => Err(format!(
                        "Undefined identifier or function reference '{name}' in WASM emitter"
                    )),
                },
            },
        }
    }

    fn emit_load_place(&self, place: &MirPlace, frame: EmitFrame<'_>, code: &mut Vec<u8>) {
        emit_get_local_val(place.local, frame, code);
        let mut cur_ty = match frame.func.locals.get(place.local.0) {
            Some(l) => l.ty.clone(),
            None => HrType::Int,
        };
        for proj in &place.projections {
            emit_project_load(proj, &cur_ty, frame, code);
            cur_ty = step_place_ty(cur_ty, proj, &self.struct_field_tys);
        }
    }

    /// Consumes the `i64` value currently on top of the Wasm operand stack and stores it into
    /// `place`, emitting a single `local.set` for bare non-address-taken locals.
    pub(super) fn emit_store_stack_top_to_place(
        &self,
        place: &MirPlace,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) {
        if place.projections.is_empty() && !frame.addr_taken[place.local.0] {
            emit_u32_op(code, OP_LOCAL_SET, frame.local_map[place.local.0]);
            return;
        }
        emit_u32_op(code, OP_LOCAL_SET, frame.scratch.val);
        self.emit_store_place(place, frame.scratch.val, frame, code);
    }

    fn emit_store_place(
        &self,
        place: &MirPlace,
        val_local: u32,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) {
        if place.projections.is_empty() {
            if frame.addr_taken[place.local.0] {
                emit_u32_op(code, OP_LOCAL_GET, frame.local_map[place.local.0]);
                code.push(OP_I32_WRAP_I64);
                emit_u32_op(code, OP_LOCAL_GET, val_local);
                code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
            } else {
                emit_u32_op(code, OP_LOCAL_GET, val_local);
                emit_u32_op(code, OP_LOCAL_SET, frame.local_map[place.local.0]);
            }
            return;
        }
        emit_get_local_val(place.local, frame, code);
        let mut cur_ty = match frame.func.locals.get(place.local.0) {
            Some(l) => l.ty.clone(),
            None => HrType::Int,
        };
        let last_idx = place.projections.len() - 1;
        for proj in &place.projections[..last_idx] {
            emit_project_load(proj, &cur_ty, frame, code);
            cur_ty = step_place_ty(cur_ty, proj, &self.struct_field_tys);
        }
        emit_project_store(
            &place.projections[last_idx],
            &cur_ty,
            val_local,
            frame,
            code,
        );
    }

    fn emit_rvalue(
        &mut self,
        rv: &MirRvalue,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<(), String> {
        let func = frame.func;
        let scratch = frame.scratch;
        match rv {
            MirRvalue::Use(op) => self.emit_operand(op, frame, code)?,
            MirRvalue::UnaryOp { op, operand, ty } => {
                self.emit_operand(operand, frame, code)?;
                match op {
                    UnaryOp::Not => {
                        code.extend_from_slice(&[OP_I64_EQZ, OP_I64_EXTEND_I32_U]);
                    }
                    UnaryOp::Neg if *ty == HrType::Float => {
                        code.extend_from_slice(&[
                            OP_F64_REINTERPRET_I64,
                            OP_F64_NEG,
                            OP_I64_REINTERPRET_F64,
                        ]);
                    }
                    UnaryOp::Neg => {
                        emit_u32_op(code, OP_LOCAL_SET, scratch.ptr);
                        emit_i64_const(code, 0);
                        emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                        code.push(OP_I64_SUB);
                        if let Some(kind) = ty.sized_int_kind() {
                            emit_normalize_int_kind(code, kind);
                        }
                    }
                    UnaryOp::BitNot => {
                        emit_i64_const(code, -1);
                        code.push(OP_I64_XOR);
                        if let Some(kind) = ty.sized_int_kind() {
                            emit_normalize_int_kind(code, kind);
                        }
                    }
                }
            }
            MirRvalue::BinaryOp { op, lhs, rhs, ty } => {
                if *op == BinOp::Concat {
                    let Some(cat_idx) = self.helpers.str_concat_idx else {
                        return Err(String::from("Missing __hr_str_concat helper"));
                    };
                    self.emit_operand(lhs, frame, code)?;
                    self.emit_operand(rhs, frame, code)?;
                    emit_u32_op(code, OP_CALL, cat_idx);
                    return Ok(());
                }
                let is_str_cmp = matches!(op, BinOp::Eq | BinOp::Ne)
                    && (*ty == HrType::Str
                        || operand_ty(lhs, func, &self.struct_field_tys) == HrType::Str
                        || operand_ty(rhs, func, &self.struct_field_tys) == HrType::Str);
                if is_str_cmp {
                    let Some(eq_idx) = self.helpers.str_eq_idx else {
                        return Err(String::from("Missing __hr_str_eq helper"));
                    };
                    self.emit_operand(lhs, frame, code)?;
                    self.emit_operand(rhs, frame, code)?;
                    emit_u32_op(code, OP_CALL, eq_idx);
                    if *op == BinOp::Ne {
                        code.extend_from_slice(&[OP_I64_EQZ, OP_I64_EXTEND_I32_U]);
                    }
                    return Ok(());
                }
                if *ty == HrType::Float {
                    self.emit_operand(lhs, frame, code)?;
                    code.push(OP_F64_REINTERPRET_I64);
                    self.emit_operand(rhs, frame, code)?;
                    code.push(OP_F64_REINTERPRET_I64);
                    match op {
                        BinOp::Add => {
                            code.extend_from_slice(&[OP_F64_ADD, OP_I64_REINTERPRET_F64]);
                        }
                        BinOp::Sub => {
                            code.extend_from_slice(&[OP_F64_SUB, OP_I64_REINTERPRET_F64]);
                        }
                        BinOp::Mul => {
                            code.extend_from_slice(&[OP_F64_MUL, OP_I64_REINTERPRET_F64]);
                        }
                        BinOp::Div => {
                            code.extend_from_slice(&[OP_F64_DIV, OP_I64_REINTERPRET_F64]);
                        }
                        BinOp::Eq => code.extend_from_slice(&[OP_F64_EQ, OP_I64_EXTEND_I32_U]),
                        BinOp::Ne => code.extend_from_slice(&[OP_F64_NE, OP_I64_EXTEND_I32_U]),
                        BinOp::Lt => code.extend_from_slice(&[OP_F64_LT, OP_I64_EXTEND_I32_U]),
                        BinOp::Gt => code.extend_from_slice(&[OP_F64_GT, OP_I64_EXTEND_I32_U]),
                        BinOp::Le => code.extend_from_slice(&[OP_F64_LE, OP_I64_EXTEND_I32_U]),
                        BinOp::Ge => code.extend_from_slice(&[OP_F64_GE, OP_I64_EXTEND_I32_U]),
                        other => {
                            return Err(format!("Unsupported f64 binary op in wasm: {other:?}"));
                        }
                    }
                    return Ok(());
                }
                let kind_opt = ty.sized_int_kind();
                let unsigned = ty.is_unsigned_int();
                self.emit_operand(lhs, frame, code)?;
                if let Some(k) = kind_opt {
                    emit_normalize_int_kind(code, k);
                }
                self.emit_operand(rhs, frame, code)?;
                if !matches!(op, BinOp::Shl | BinOp::Shr) {
                    if let Some(k) = kind_opt {
                        emit_normalize_int_kind(code, k);
                    }
                } else if let Some(k) = kind_opt {
                    emit_i64_const(code, i64::from(k.bit_width() - 1));
                    code.push(OP_I64_AND);
                }
                let mut normalize_res = true;
                match op {
                    BinOp::Add => code.push(OP_I64_ADD),
                    BinOp::Sub => code.push(OP_I64_SUB),
                    BinOp::Mul => code.push(OP_I64_MUL),
                    BinOp::Div => {
                        if unsigned {
                            code.push(OP_I64_DIV_U);
                        } else {
                            emit_signed_div_or_rem(false, scratch, code);
                        }
                    }
                    BinOp::Mod => {
                        if unsigned {
                            code.push(OP_I64_REM_U);
                        } else {
                            emit_signed_div_or_rem(true, scratch, code);
                        }
                    }
                    BinOp::Pow => {
                        let Some(pow_idx) = self.helpers.pow_i64_idx else {
                            return Err(String::from("Missing __hr_pow_i64 helper"));
                        };
                        emit_u32_op(code, OP_CALL, pow_idx);
                    }
                    BinOp::BitAnd | BinOp::And => code.push(OP_I64_AND),
                    BinOp::BitOr | BinOp::Or => code.push(OP_I64_OR),
                    BinOp::BitXor => code.push(OP_I64_XOR),
                    BinOp::Shl => code.push(OP_I64_SHL),
                    BinOp::Shr => code.push(if unsigned { OP_I64_SHR_U } else { OP_I64_SHR_S }),
                    BinOp::Eq => {
                        code.extend_from_slice(&[OP_I64_EQ, OP_I64_EXTEND_I32_U]);
                        normalize_res = false;
                    }
                    BinOp::Ne => {
                        code.extend_from_slice(&[OP_I64_NE, OP_I64_EXTEND_I32_U]);
                        normalize_res = false;
                    }
                    BinOp::Lt => {
                        code.push(if unsigned { OP_I64_LT_U } else { OP_I64_LT_S });
                        code.push(OP_I64_EXTEND_I32_U);
                        normalize_res = false;
                    }
                    BinOp::Gt => {
                        code.push(if unsigned { OP_I64_GT_U } else { OP_I64_GT_S });
                        code.push(OP_I64_EXTEND_I32_U);
                        normalize_res = false;
                    }
                    BinOp::Le => {
                        code.push(if unsigned { OP_I64_LE_U } else { OP_I64_LE_S });
                        code.push(OP_I64_EXTEND_I32_U);
                        normalize_res = false;
                    }
                    BinOp::Ge => {
                        code.push(if unsigned { OP_I64_GE_U } else { OP_I64_GE_S });
                        code.push(OP_I64_EXTEND_I32_U);
                        normalize_res = false;
                    }
                    BinOp::Concat => unreachable!(),
                }
                if normalize_res {
                    if let Some(k) = kind_opt {
                        emit_normalize_int_kind(code, k);
                    }
                }
            }
            MirRvalue::Cast {
                operand,
                from_ty,
                to_ty,
            } => {
                self.emit_operand(operand, frame, code)?;
                if *to_ty == HrType::Str {
                    self.emit_cast_to_str(from_ty, code)?;
                } else if *to_ty == HrType::Float && *from_ty != HrType::Float {
                    code.push(if from_ty.is_unsigned_int() {
                        OP_F64_CONVERT_I64_U
                    } else {
                        OP_F64_CONVERT_I64_S
                    });
                    code.push(OP_I64_REINTERPRET_F64);
                } else if *from_ty == HrType::Float && to_ty.is_integer() {
                    code.push(OP_F64_REINTERPRET_I64);
                    code.push(if to_ty.is_unsigned_int() {
                        OP_I64_TRUNC_F64_U
                    } else {
                        OP_I64_TRUNC_F64_S
                    });
                    if let Some(k) = to_ty.sized_int_kind() {
                        emit_normalize_int_kind(code, k);
                    }
                } else if let Some(k) = to_ty.sized_int_kind() {
                    emit_normalize_int_kind(code, k);
                } else if *to_ty == HrType::Bool {
                    emit_i64_const(code, 0);
                    code.extend_from_slice(&[OP_I64_NE, OP_I64_EXTEND_I32_U]);
                }
            }
            MirRvalue::Ref { place, .. } => {
                if place.projections.is_empty() {
                    emit_u32_op(code, OP_LOCAL_GET, frame.local_map[place.local.0]);
                } else {
                    emit_get_local_val(place.local, frame, code);
                    let mut cur_ty = match func.locals.get(place.local.0) {
                        Some(l) => l.ty.clone(),
                        None => HrType::Int,
                    };
                    let last_idx = place.projections.len() - 1;
                    for proj in &place.projections[..last_idx] {
                        emit_project_load(proj, &cur_ty, frame, code);
                        cur_ty = step_place_ty(cur_ty, proj, &self.struct_field_tys);
                    }
                    match &place.projections[last_idx] {
                        MirProjection::Deref => {}
                        MirProjection::Field(idx, _) => {
                            if *idx != 0 {
                                emit_i64_const(code, (*idx as i64) * 8);
                                code.push(OP_I64_ADD);
                            }
                        }
                        MirProjection::Index(idx_local) => {
                            emit_typed_index_addr(*idx_local, &cur_ty, frame, code);
                            code.push(OP_I64_EXTEND_I32_U);
                        }
                    }
                }
            }
            MirRvalue::Len(op) => {
                self.emit_operand(op, frame, code)?;
                if operand_ty(op, func, &self.struct_field_tys) == HrType::Str {
                    if let Some(len_idx) = self.helpers.str_len_idx {
                        emit_u32_op(code, OP_CALL, len_idx);
                    } else {
                        emit_i64_const(code, 32);
                        code.push(OP_I64_SHR_U);
                    }
                } else {
                    code.push(OP_I32_WRAP_I64);
                    code.extend_from_slice(&[OP_I64_LOAD, 0x03, 0x00]);
                }
            }
            MirRvalue::Discriminant(op) => {
                self.emit_operand(op, frame, code)?;
                code.push(OP_I32_WRAP_I64);
                code.extend_from_slice(&[OP_I64_LOAD, 0x03, 0x00]);
            }
            MirRvalue::MemReadU16(op) => {
                self.emit_operand(op, frame, code)?;
                code.push(OP_I32_WRAP_I64);
                code.extend_from_slice(&[OP_I64_LOAD16_U, 0x00, 0x00]);
            }
            MirRvalue::Aggregate {
                kind: MirAggregateKind::Array(_),
                operands,
            } => {
                let hdr_words = ARRAY_HDR_WORDS as usize;
                let total_words = hdr_words + operands.len();
                let len_i64 = operands.len() as i64;
                emit_i32_const(code, (total_words as i32) * 8);
                emit_u32_op(code, OP_CALL, self.helpers.alloc_idx);
                emit_u32_op(code, OP_LOCAL_SET, scratch.ptr);
                // Header: { len, cap, data_ptr = hdr + ARRAY_HDR_BYTES }.
                emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                code.push(OP_I32_WRAP_I64);
                emit_i64_const(code, len_i64);
                code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_LEN_OFF]);
                emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                code.push(OP_I32_WRAP_I64);
                emit_i64_const(code, len_i64);
                code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_CAP_OFF]);
                emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                code.push(OP_I32_WRAP_I64);
                emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                emit_i64_const(code, ARRAY_HDR_BYTES);
                code.extend_from_slice(&[OP_I64_ADD, OP_I64_STORE, 0x03, ARRAY_HDR_DATA_OFF]);
                for (i, op) in operands.iter().enumerate() {
                    emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                    code.push(OP_I32_WRAP_I64);
                    self.emit_operand(op, frame, code)?;
                    code.push(OP_I64_STORE);
                    code.push(0x03);
                    push_u32_leb(code, ((i + hdr_words) as u32) * 8);
                }
                emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
            }
            MirRvalue::Aggregate { kind, operands } => {
                let (header_word, skip_header): (Option<i64>, usize) = match kind {
                    MirAggregateKind::Tuple | MirAggregateKind::Struct(_) => (None, 0),
                    MirAggregateKind::Array(_) => unreachable!(),
                    MirAggregateKind::Enum { tag, .. } => (Some(i64::from(*tag)), 1),
                    MirAggregateKind::OptionNone | MirAggregateKind::ResultErr => (Some(0), 1),
                    MirAggregateKind::OptionSome | MirAggregateKind::ResultOk => (Some(1), 1),
                    MirAggregateKind::Closure { fn_name } => {
                        let Some(&slot) = self.fn_table_slots.get(fn_name) else {
                            return Err(format!("Closure '{fn_name}' missing from wasm table"));
                        };
                        (Some(i64::from(slot)), 1)
                    }
                };
                let word_count = (operands.len() + skip_header).max(1);
                emit_i32_const(code, (word_count as i32) * 8);
                emit_u32_op(code, OP_CALL, self.helpers.alloc_idx);
                emit_u32_op(code, OP_LOCAL_SET, scratch.ptr);
                if let Some(hw) = header_word {
                    emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                    code.push(OP_I32_WRAP_I64);
                    emit_i64_const(code, hw);
                    code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
                }
                for (i, op) in operands.iter().enumerate() {
                    emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                    code.push(OP_I32_WRAP_I64);
                    self.emit_operand(op, frame, code)?;
                    code.push(OP_I64_STORE);
                    code.push(0x03);
                    push_u32_leb(code, ((i + skip_header) as u32) * 8);
                }
                emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
            }
        }
        Ok(())
    }

    fn emit_block_stmts(
        &mut self,
        stmts: &[MirStmt],
        is_slob_exempt: bool,
        frame: EmitFrame<'_>,
        code: &mut Vec<u8>,
    ) -> Result<(), String> {
        let func = frame.func;
        let local_map = frame.local_map;
        let addr_taken = frame.addr_taken;
        let scratch = frame.scratch;
        for stmt in stmts {
            match stmt {
                MirStmt::StorageLive(_) | MirStmt::StorageDead(_) | MirStmt::Nop => {}
                MirStmt::SlobStep { limit } => {
                    if !is_slob_exempt {
                        emit_u32_op(code, OP_GLOBAL_GET, GLOBAL_SLOB_STEPS);
                        emit_i64_const(code, 1);
                        code.push(OP_I64_ADD);
                        emit_u32_op(code, OP_GLOBAL_SET, GLOBAL_SLOB_STEPS);
                        emit_u32_op(code, OP_GLOBAL_GET, GLOBAL_SLOB_STEPS);
                        emit_i64_const(code, *limit as i64);
                        code.extend_from_slice(&[OP_I64_GT_U, OP_IF, BLOCKTYPE_EMPTY]);
                        emit_i64_const(code, 0);
                        emit_u32_op(code, OP_GLOBAL_SET, GLOBAL_SLOB_STEPS);
                        emit_i32_const(code, 0);
                        emit_u32_op(code, OP_GLOBAL_SET, GLOBAL_SLOB_ACTIVE);
                        code.extend_from_slice(&[OP_UNREACHABLE, OP_END]);
                    }
                }
                MirStmt::Assign { place, rvalue } => {
                    self.emit_rvalue(rvalue, frame, code)?;
                    let needs_bool_norm = place.projections.is_empty()
                        && func
                            .locals
                            .get(place.local.0)
                            .is_some_and(|l| l.ty == HrType::Bool)
                        && !rvalue_is_canonical_bool(rvalue);
                    if needs_bool_norm {
                        emit_i64_const(code, 0);
                        code.extend_from_slice(&[OP_I64_NE, OP_I64_EXTEND_I32_U]);
                    }
                    self.emit_store_stack_top_to_place(place, frame, code);
                }
                MirStmt::Drop { local, drop_fn } => {
                    if let Some(&fidx) = self.fn_indices.get(drop_fn) {
                        let wants_ref =
                            self.fn_first_param_is_ref.get(drop_fn).copied() == Some(true);
                        if wants_ref {
                            if addr_taken[local.0] {
                                emit_u32_op(code, OP_LOCAL_GET, local_map[local.0]);
                            } else {
                                emit_i32_const(code, 8);
                                emit_u32_op(code, OP_CALL, self.helpers.alloc_idx);
                                emit_u32_op(code, OP_LOCAL_TEE, scratch.ptr);
                                code.push(OP_I32_WRAP_I64);
                                emit_u32_op(code, OP_LOCAL_GET, local_map[local.0]);
                                code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
                                emit_u32_op(code, OP_LOCAL_GET, scratch.ptr);
                            }
                        } else {
                            emit_get_local_val(*local, frame, code);
                        }
                        emit_u32_op(code, OP_CALL, fidx);
                        code.push(OP_DROP);
                    }
                }
                MirStmt::Print { operand, ty, .. } => {
                    self.emit_print_stmt(operand, ty, frame, code)?;
                }
                MirStmt::MemWriteU16 { addr, value } => {
                    self.emit_operand(addr, frame, code)?;
                    code.push(OP_I32_WRAP_I64);
                    self.emit_operand(value, frame, code)?;
                    code.extend_from_slice(&[OP_I64_STORE16, 0x00, 0x00]);
                }
            }
        }
        Ok(())
    }

    pub(super) fn emit_function(&mut self, func: &MirFunction) -> Result<Vec<u8>, String> {
        // Wasm locals layout:
        //   0..param_count                   : parameters (maps to MIR locals 1..=param_count)
        //   param_count                      : return local (maps to MIR local 0)
        //   param_count+1 .. locals.len()    : remaining MIR locals
        //   locals.len()                     : scratch.val (i64)
        //   locals.len() + 1                 : scratch.ptr (i64)
        //   locals.len() + 2                 : scratch.idx_val (i64)
        //   [optional] locals.len() + 3      : slob prev_steps (i64)
        //   i32 group:
        //     [when multi-block / looping] pc (i32)
        //     idx_arr (i32)
        //     [optional] slob prev_active (i32)
        let n_blocks = func.blocks.len();
        let single_block_straight_line = n_blocks == 1
            && matches!(
                func.blocks[0].terminator,
                MirTerminator::Return | MirTerminator::Unreachable
            );
        let needs_pc_local = !single_block_straight_line;
        let addr_taken = collect_addr_taken_locals(func);
        let mut local_map = vec![0u32; func.locals.len()];
        for (i, slot) in local_map
            .iter_mut()
            .enumerate()
            .take(func.param_count + 1)
            .skip(1)
        {
            *slot = (i - 1) as u32;
        }
        local_map[0] = func.param_count as u32;
        for (i, slot) in local_map.iter_mut().enumerate().skip(func.param_count + 1) {
            *slot = i as u32;
        }
        let is_slob_exempt = self.slob_exempt_fns.contains(&func.name);
        let has_slob_frame = func.slob_limit.is_some() && !is_slob_exempt;
        let extra_i64_locals =
            (func.locals.len() - func.param_count) as u32 + 3 + u32::from(has_slob_frame);
        let scratch_val = func.locals.len() as u32;
        let scratch_ptr = scratch_val + 1;
        let scratch_idx_val = scratch_ptr + 1;
        let i32_base = scratch_idx_val + 1 + u32::from(has_slob_frame);
        let pc_local = i32_base;
        let idx_arr_local = i32_base + u32::from(needs_pc_local);
        let slob_save = has_slob_frame.then_some((scratch_idx_val + 1, idx_arr_local + 1));
        let extra_i32_locals = 1 + u32::from(needs_pc_local) + u32::from(has_slob_frame);

        let scratch = FuncScratchLocals {
            val: scratch_val,
            ptr: scratch_ptr,
            idx_val: scratch_idx_val,
            pc: pc_local,
            idx_arr: idx_arr_local,
            slob_save,
        };
        let frame = EmitFrame {
            func,
            local_map: &local_map,
            addr_taken: &addr_taken,
            scratch,
        };

        let mut code = Vec::new();
        push_u32_leb(&mut code, 2);
        push_u32_leb(&mut code, extra_i64_locals);
        code.push(VALTYPE_I64);
        push_u32_leb(&mut code, extra_i32_locals);
        code.push(VALTYPE_I32);

        if let Some((prev_steps, prev_active)) = scratch.slob_save {
            emit_u32_op(&mut code, OP_GLOBAL_GET, GLOBAL_SLOB_STEPS);
            emit_u32_op(&mut code, OP_LOCAL_SET, prev_steps);
            emit_u32_op(&mut code, OP_GLOBAL_GET, GLOBAL_SLOB_ACTIVE);
            emit_u32_op(&mut code, OP_LOCAL_TEE, prev_active);
            code.extend_from_slice(&[OP_I32_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
            emit_i64_const(&mut code, 0);
            emit_u32_op(&mut code, OP_GLOBAL_SET, GLOBAL_SLOB_STEPS);
            emit_i32_const(&mut code, 1);
            emit_u32_op(&mut code, OP_GLOBAL_SET, GLOBAL_SLOB_ACTIVE);
            code.push(OP_END);
        }

        // Allocate an 8-byte linear-memory slot at entry for each address-taken local.
        for (loc_idx, &is_taken) in addr_taken.iter().enumerate() {
            if !is_taken {
                continue;
            }
            let wasm_local = local_map[loc_idx];
            if loc_idx >= 1 && loc_idx <= func.param_count {
                emit_u32_op(&mut code, OP_LOCAL_GET, wasm_local);
                emit_u32_op(&mut code, OP_LOCAL_SET, scratch.val);
                emit_i32_const(&mut code, 8);
                emit_u32_op(&mut code, OP_CALL, self.helpers.alloc_idx);
                emit_u32_op(&mut code, OP_LOCAL_TEE, wasm_local);
                code.push(OP_I32_WRAP_I64);
                emit_u32_op(&mut code, OP_LOCAL_GET, scratch.val);
                code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
            } else {
                emit_i32_const(&mut code, 8);
                emit_u32_op(&mut code, OP_CALL, self.helpers.alloc_idx);
                emit_u32_op(&mut code, OP_LOCAL_TEE, wasm_local);
                code.push(OP_I32_WRAP_I64);
                emit_i64_const(&mut code, 0);
                code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
            }
        }

        if single_block_straight_line {
            let bb = &func.blocks[0];
            self.emit_block_stmts(&bb.stmts, is_slob_exempt, frame, &mut code)?;
            match bb.terminator {
                MirTerminator::Return => {
                    emit_slob_epilogue(scratch, &mut code);
                    emit_get_local_val(LocalId(0), frame, &mut code);
                }
                MirTerminator::Unreachable => code.push(OP_UNREACHABLE),
                _ => unreachable!(),
            }
            code.push(OP_END);
            return Ok(code);
        }

        emit_i32_const(&mut code, 0);
        emit_u32_op(&mut code, OP_LOCAL_SET, scratch.pc);

        code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
        for _ in 0..n_blocks {
            code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY]);
        }

        emit_u32_op(&mut code, OP_LOCAL_GET, scratch.pc);
        code.push(OP_BR_TABLE);
        push_u32_leb(&mut code, n_blocks as u32);
        for k in 0..n_blocks {
            push_u32_leb(&mut code, k as u32);
        }
        push_u32_leb(&mut code, 0);

        for (k, bb) in func.blocks.iter().enumerate() {
            code.push(OP_END);
            let dispatch_depth = (n_blocks - 1 - k) as u32;

            self.emit_block_stmts(&bb.stmts, is_slob_exempt, frame, &mut code)?;

            match &bb.terminator {
                MirTerminator::Goto(target) => {
                    emit_branch_to_target(*target, k, dispatch_depth, scratch.pc, &mut code);
                }
                MirTerminator::SwitchInt {
                    discr,
                    targets,
                    otherwise,
                } => {
                    if targets.is_empty() {
                        self.emit_operand(discr, frame, &mut code)?;
                        code.push(OP_DROP);
                    } else if targets.len() == 1 {
                        let (val, tgt) = targets[0];
                        self.emit_operand(discr, frame, &mut code)?;
                        if val == 0 {
                            code.push(OP_I64_EQZ);
                        } else {
                            emit_i64_const(&mut code, val);
                            code.push(OP_I64_EQ);
                        }
                        if tgt.0 > k {
                            emit_u32_op(&mut code, OP_BR_IF, (tgt.0 - k - 1) as u32);
                        } else {
                            code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
                            emit_i32_const(&mut code, tgt.0 as i32);
                            emit_u32_op(&mut code, OP_LOCAL_SET, scratch.pc);
                            emit_u32_op(&mut code, OP_BR, dispatch_depth + 1);
                            code.push(OP_END);
                        }
                    } else {
                        self.emit_operand(discr, frame, &mut code)?;
                        emit_u32_op(&mut code, OP_LOCAL_SET, scratch.val);
                        for (val, tgt) in targets {
                            emit_u32_op(&mut code, OP_LOCAL_GET, scratch.val);
                            if *val == 0 {
                                code.push(OP_I64_EQZ);
                            } else {
                                emit_i64_const(&mut code, *val);
                                code.push(OP_I64_EQ);
                            }
                            if tgt.0 > k {
                                emit_u32_op(&mut code, OP_BR_IF, (tgt.0 - k - 1) as u32);
                            } else {
                                code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
                                emit_i32_const(&mut code, tgt.0 as i32);
                                emit_u32_op(&mut code, OP_LOCAL_SET, scratch.pc);
                                emit_u32_op(&mut code, OP_BR, dispatch_depth + 1);
                                code.push(OP_END);
                            }
                        }
                    }
                    emit_branch_to_target(*otherwise, k, dispatch_depth, scratch.pc, &mut code);
                }
                MirTerminator::Call {
                    callee,
                    args,
                    dest,
                    target,
                    is_indirect,
                } => {
                    if *is_indirect {
                        self.emit_operand(callee, frame, &mut code)?;
                        emit_u32_op(&mut code, OP_LOCAL_TEE, scratch.ptr);
                        for arg in args {
                            self.emit_operand(arg, frame, &mut code)?;
                        }
                        emit_u32_op(&mut code, OP_LOCAL_GET, scratch.ptr);
                        code.push(OP_I32_WRAP_I64);
                        code.extend_from_slice(&[OP_I64_LOAD, 0x03, 0x00, OP_I32_WRAP_I64]);
                        let sig_idx = self
                            .types
                            .intern(vec![VALTYPE_I64; 1 + args.len()], vec![VALTYPE_I64]);
                        code.push(OP_CALL_INDIRECT);
                        push_u32_leb(&mut code, sig_idx);
                        code.push(0x00);
                        self.emit_store_stack_top_to_place(dest, frame, &mut code);
                    } else if let MirOperand::Const(MirConst::FnRef(fname)) = callee {
                        if !self.try_emit_special_call(fname, args, dest, frame, &mut code)? {
                            let Some(&fidx) = self.fn_indices.get(fname) else {
                                return Err(format!("Undefined callee '{fname}' in wasm emitter"));
                            };
                            let wants_ref =
                                self.fn_first_param_is_ref.get(fname).copied() == Some(true);
                            for (arg_idx, arg) in args.iter().enumerate() {
                                if arg_idx == 0 && wants_ref {
                                    let arg0_ty = operand_ty(arg, func, &self.struct_field_tys);
                                    if !matches!(arg0_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                                        // Auto-box by-value receiver for `&me` / `&jk me` method calls.
                                        self.emit_operand(arg, frame, &mut code)?;
                                        emit_u32_op(&mut code, OP_LOCAL_SET, scratch.val);
                                        emit_i32_const(&mut code, 8);
                                        emit_u32_op(&mut code, OP_CALL, self.helpers.alloc_idx);
                                        emit_u32_op(&mut code, OP_LOCAL_TEE, scratch.ptr);
                                        code.push(OP_I32_WRAP_I64);
                                        emit_u32_op(&mut code, OP_LOCAL_GET, scratch.val);
                                        code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
                                        emit_u32_op(&mut code, OP_LOCAL_GET, scratch.ptr);
                                        continue;
                                    }
                                }
                                self.emit_operand(arg, frame, &mut code)?;
                            }
                            emit_u32_op(&mut code, OP_CALL, fidx);
                            self.emit_store_stack_top_to_place(dest, frame, &mut code);
                        }
                    }
                    emit_branch_to_target(*target, k, dispatch_depth, scratch.pc, &mut code);
                }
                MirTerminator::Return => {
                    emit_slob_epilogue(scratch, &mut code);
                    emit_get_local_val(LocalId(0), frame, &mut code);
                    code.push(OP_RETURN);
                }
                MirTerminator::Unreachable => code.push(OP_UNREACHABLE),
            }
        }

        code.push(OP_END); // loop $dispatch
        code.push(OP_END); // block $exit
        emit_slob_epilogue(scratch, &mut code);
        emit_get_local_val(LocalId(0), frame, &mut code);
        code.push(OP_END); // end func
        Ok(code)
    }
}

fn emit_branch_to_target(
    target: BlockId,
    cur_bb: usize,
    dispatch_depth: u32,
    pc_local: u32,
    code: &mut Vec<u8>,
) {
    if target.0 == cur_bb + 1 {
        return;
    }
    if target.0 > cur_bb + 1 {
        emit_u32_op(code, OP_BR, (target.0 - cur_bb - 1) as u32);
        return;
    }
    emit_i32_const(code, target.0 as i32);
    emit_u32_op(code, OP_LOCAL_SET, pc_local);
    emit_u32_op(code, OP_BR, dispatch_depth);
}
