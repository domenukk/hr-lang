//! Type-directed place indexing, bounds-checked addressing, and SPEC §5 signed div/rem helpers
//! for the unified `#![no_std]` MIR WebAssembly emitter.

use alloc::{collections::BTreeMap, string::String, vec::Vec};

use super::{
    array_helpers::{ARRAY_HDR_DATA_OFF, ARRAY_HDR_LEN_OFF},
    emit::{EmitFrame, FuncScratchLocals},
    emit_i32_const, emit_i64_const, emit_u32_op, push_u32_leb, BLOCKTYPE_EMPTY, OP_ELSE, OP_END,
    OP_I32_ADD, OP_I32_AND, OP_I32_LOAD8_U, OP_I32_SHL, OP_I32_STORE8, OP_I32_WRAP_I64,
    OP_I64_DIV_S, OP_I64_EQ, OP_I64_EXTEND_I32_U, OP_I64_GE_U, OP_I64_LE_U, OP_I64_LOAD,
    OP_I64_REM_S, OP_I64_SHR_U, OP_I64_STORE, OP_IF, OP_LOCAL_GET, OP_LOCAL_SET, OP_LOCAL_TEE,
    OP_UNREACHABLE, VALTYPE_I64,
};
use crate::{
    ast::types::HrType,
    mir::{LocalId, MirFunction, MirOperand, MirPlace, MirProjection},
};

pub(super) fn step_place_ty(
    ty: HrType,
    proj: &MirProjection,
    struct_field_tys: &BTreeMap<String, Vec<HrType>>,
) -> HrType {
    match proj {
        MirProjection::Deref => match ty {
            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => *inner,
            other => other,
        },
        MirProjection::Index(_) => match ty {
            HrType::Array(inner) => *inner,
            HrType::Str => HrType::Char,
            HrType::Tuple(elems) => match elems.into_iter().next() {
                Some(t) => t,
                None => HrType::Int,
            },
            _ => HrType::Int,
        },
        MirProjection::Field(idx, _) => match ty {
            HrType::Tuple(ts) => match ts.into_iter().nth(*idx) {
                Some(t) => t,
                None => HrType::Int,
            },
            HrType::Named(sname) | HrType::Generic(sname, _) => match struct_field_tys
                .get(&sname)
                .and_then(|fields| fields.get(*idx))
            {
                Some(t) => t.clone(),
                None => HrType::Int,
            },
            _ => HrType::Int,
        },
    }
}

pub(super) fn operand_ty(
    op: &MirOperand,
    func: &MirFunction,
    struct_field_tys: &BTreeMap<String, Vec<HrType>>,
) -> HrType {
    match op {
        MirOperand::Const(c) => c.ty(),
        MirOperand::Copy(place) | MirOperand::Move(place) => {
            place_ty(place, func, struct_field_tys)
        }
    }
}

pub(super) fn place_ty(
    place: &MirPlace,
    func: &MirFunction,
    struct_field_tys: &BTreeMap<String, Vec<HrType>>,
) -> HrType {
    let mut ty = match func.locals.get(place.local.0) {
        Some(l) => l.ty.clone(),
        None => HrType::Int,
    };
    for proj in &place.projections {
        ty = step_place_ty(ty, proj, struct_field_tys);
    }
    ty
}

pub(super) fn emit_get_local_val(loc: LocalId, frame: EmitFrame<'_>, code: &mut Vec<u8>) {
    emit_u32_op(code, OP_LOCAL_GET, frame.local_map[loc.0]);
    if frame.addr_taken[loc.0] {
        code.push(OP_I32_WRAP_I64);
        code.extend_from_slice(&[OP_I64_LOAD, 0x03, 0x00]);
    }
}

fn emit_bounds_checked_index_addr(idx_local: LocalId, frame: EmitFrame<'_>, code: &mut Vec<u8>) {
    // Stack top on entry: array header pointer (i64). Leaves element byte address (i32) on stack.
    // Traps with `unreachable` when `idx >=_u hdr.len`.
    let scratch = frame.scratch;
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(code, OP_LOCAL_SET, scratch.idx_arr);
    emit_get_local_val(idx_local, frame, code);
    emit_u32_op(code, OP_LOCAL_TEE, scratch.idx_val);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_arr);
    code.extend_from_slice(&[
        OP_I64_LOAD,
        0x03,
        ARRAY_HDR_LEN_OFF,
        OP_I64_GE_U,
        OP_IF,
        BLOCKTYPE_EMPTY,
        OP_UNREACHABLE,
        OP_END,
    ]);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_arr);
    code.extend_from_slice(&[OP_I64_LOAD, 0x03, ARRAY_HDR_DATA_OFF, OP_I32_WRAP_I64]);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_val);
    code.push(OP_I32_WRAP_I64);
    emit_i32_const(code, 3);
    code.extend_from_slice(&[OP_I32_SHL, OP_I32_ADD]);
}

fn emit_bounds_checked_str_index_addr(
    idx_local: LocalId,
    frame: EmitFrame<'_>,
    code: &mut Vec<u8>,
) {
    // Stack top on entry: packed string `(len << 32) | ptr` (i64).
    // Leaves byte address `ptr + idx` (i32); traps when `idx >=_u len`.
    let scratch = frame.scratch;
    emit_u32_op(code, OP_LOCAL_TEE, scratch.idx_val);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(code, OP_LOCAL_SET, scratch.idx_arr);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_val);
    emit_i64_const(code, 32);
    code.push(OP_I64_SHR_U);
    emit_get_local_val(idx_local, frame, code);
    emit_u32_op(code, OP_LOCAL_TEE, scratch.idx_val);
    code.extend_from_slice(&[OP_I64_LE_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_arr);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_val);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I32_ADD]);
}

fn emit_bounds_checked_tuple_index_addr(
    idx_local: LocalId,
    tuple_len: usize,
    frame: EmitFrame<'_>,
    code: &mut Vec<u8>,
) {
    // Stack top on entry: tuple heap pointer (i64, no header).
    // Leaves element byte address `tuple_ptr + idx * 8` (i32); traps when `idx >=_u tuple_len`.
    let scratch = frame.scratch;
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(code, OP_LOCAL_SET, scratch.idx_arr);
    emit_get_local_val(idx_local, frame, code);
    emit_u32_op(code, OP_LOCAL_TEE, scratch.idx_val);
    emit_i64_const(code, tuple_len as i64);
    code.extend_from_slice(&[OP_I64_GE_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_arr);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_val);
    code.push(OP_I32_WRAP_I64);
    emit_i32_const(code, 3);
    code.extend_from_slice(&[OP_I32_SHL, OP_I32_ADD]);
}

pub(super) fn emit_typed_index_addr(
    idx_local: LocalId,
    base_ty: &HrType,
    frame: EmitFrame<'_>,
    code: &mut Vec<u8>,
) {
    match base_ty {
        HrType::Str => {
            emit_bounds_checked_str_index_addr(idx_local, frame, code);
        }
        HrType::Tuple(elems) => {
            emit_bounds_checked_tuple_index_addr(idx_local, elems.len(), frame, code);
        }
        _ => {
            emit_bounds_checked_index_addr(idx_local, frame, code);
        }
    }
}

pub(super) fn emit_project_load(
    proj: &MirProjection,
    base_ty: &HrType,
    frame: EmitFrame<'_>,
    code: &mut Vec<u8>,
) {
    match proj {
        MirProjection::Deref => {
            code.push(OP_I32_WRAP_I64);
            code.extend_from_slice(&[OP_I64_LOAD, 0x03, 0x00]);
        }
        MirProjection::Field(idx, _) => {
            code.push(OP_I32_WRAP_I64);
            code.push(OP_I64_LOAD);
            code.push(0x03);
            push_u32_leb(code, (*idx as u32) * 8);
        }
        MirProjection::Index(idx_local) => {
            emit_typed_index_addr(*idx_local, base_ty, frame, code);
            if *base_ty == HrType::Str {
                code.extend_from_slice(&[OP_I32_LOAD8_U, 0x00, 0x00, OP_I64_EXTEND_I32_U]);
            } else {
                code.extend_from_slice(&[OP_I64_LOAD, 0x03, 0x00]);
            }
        }
    }
}

pub(super) fn emit_project_store(
    proj: &MirProjection,
    base_ty: &HrType,
    val_local: u32,
    frame: EmitFrame<'_>,
    code: &mut Vec<u8>,
) {
    match proj {
        MirProjection::Deref => {
            code.push(OP_I32_WRAP_I64);
            emit_u32_op(code, OP_LOCAL_GET, val_local);
            code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
        }
        MirProjection::Field(idx, _) => {
            code.push(OP_I32_WRAP_I64);
            emit_u32_op(code, OP_LOCAL_GET, val_local);
            code.push(OP_I64_STORE);
            code.push(0x03);
            push_u32_leb(code, (*idx as u32) * 8);
        }
        MirProjection::Index(idx_local) => {
            emit_typed_index_addr(*idx_local, base_ty, frame, code);
            emit_u32_op(code, OP_LOCAL_GET, val_local);
            if *base_ty == HrType::Str {
                code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I32_STORE8, 0x00, 0x00]);
            } else {
                code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
            }
        }
    }
}

/// SPEC §5: `i64::MIN /_/ -1` wraps to `i64::MIN`, `i64::MIN %_% -1` yields `0`; `/ 0` traps.
pub(super) fn emit_signed_div_or_rem(is_rem: bool, scratch: FuncScratchLocals, code: &mut Vec<u8>) {
    emit_u32_op(code, OP_LOCAL_SET, scratch.idx_val);
    emit_u32_op(code, OP_LOCAL_SET, scratch.val);
    emit_u32_op(code, OP_LOCAL_GET, scratch.val);
    emit_i64_const(code, i64::MIN);
    code.push(OP_I64_EQ);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_val);
    emit_i64_const(code, -1);
    code.extend_from_slice(&[OP_I64_EQ, OP_I32_AND, OP_IF, VALTYPE_I64]);
    emit_i64_const(code, if is_rem { 0 } else { i64::MIN });
    code.push(OP_ELSE);
    emit_u32_op(code, OP_LOCAL_GET, scratch.val);
    emit_u32_op(code, OP_LOCAL_GET, scratch.idx_val);
    code.push(if is_rem { OP_I64_REM_S } else { OP_I64_DIV_S });
    code.push(OP_END);
}
