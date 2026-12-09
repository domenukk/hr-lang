//! Synthesized `#![no_std]` pure-WebAssembly array helpers (`clone`, `push`, `pop`, `[e0, e1, ...]`).
//!
//! Single-source-of-truth array layout shared with [`super::emit`]:
//! - byte `+0`  (`ARRAY_HDR_LEN_OFF`): element count (`i64`)
//! - byte `+8`  (`ARRAY_HDR_CAP_OFF`): backing-buffer capacity in elements (`i64`)
//! - byte `+16` (`ARRAY_HDR_DATA_OFF`): linear-memory byte pointer (`i64`) to `cap` `i64` elements
//!
//! Because length, capacity, and data pointer live behind a stable header allocation, `yeet`
//! mutates arrays in place (matching `jk [T]` mutable-parameter and module-global semantics) in
//! amortized O(1) time while `rebound` deep-copies both header and elements.

use alloc::vec::Vec;

use super::{
    emit_i32_const, emit_i64_const, emit_u32_op, push_u32_leb, BLOCKTYPE_EMPTY, OP_BLOCK, OP_BR,
    OP_BR_IF, OP_CALL, OP_ELSE, OP_END, OP_I32_ADD, OP_I32_SHL, OP_I32_WRAP_I64, OP_I64_ADD,
    OP_I64_EQZ, OP_I64_GE_S, OP_I64_GE_U, OP_I64_GT_S, OP_I64_GT_U, OP_I64_LE_S, OP_I64_LOAD,
    OP_I64_STORE, OP_I64_SUB, OP_IF, OP_LOCAL_GET, OP_LOCAL_SET, OP_LOCAL_TEE, OP_LOOP, OP_RETURN,
    OP_UNREACHABLE, VALTYPE_I32, VALTYPE_I64,
};

/// Number of 8-byte words in an array header (`len`, `cap`, `data_ptr`).
pub(super) const ARRAY_HDR_WORDS: i64 = 3;
/// Byte size of an array header (`ARRAY_HDR_WORDS * 8`).
pub(super) const ARRAY_HDR_BYTES: i64 = ARRAY_HDR_WORDS * 8;
/// Byte offset of the `len` word inside an array header.
pub(super) const ARRAY_HDR_LEN_OFF: u8 = 0x00;
/// Byte offset of the `cap` word inside an array header.
pub(super) const ARRAY_HDR_CAP_OFF: u8 = 0x08;
/// Byte offset of the `data_ptr` word inside an array header.
pub(super) const ARRAY_HDR_DATA_OFF: u8 = 0x10;
/// Initial element capacity allocated when growing an empty array.
const ARRAY_INIT_GROW_CAP: i64 = 4;
/// Upper bound on array elements so `(ARRAY_HDR_WORDS + len) * 8` cannot overflow signed `i32`.
const MAX_ARRAY_ELEMS: i64 = 16_777_216;

/// Pre-interned packed `(len << 32) | ptr` punctuation strings for formatting arrays.
#[derive(Clone, Copy)]
pub(super) struct ArrayFmtStatics {
    pub(super) lbracket_packed: i64,
    pub(super) sep_packed: i64,
    pub(super) rbracket_packed: i64,
}

/// Emits `(i32.shl (i32.wrap_i64 idx_local) 3)`.
fn emit_word_byte_offset(idx_local: u32, code: &mut Vec<u8>) {
    emit_u32_op(code, OP_LOCAL_GET, idx_local);
    code.push(OP_I32_WRAP_I64);
    emit_i32_const(code, 3);
    code.push(OP_I32_SHL);
}

/// Emits a loop copying `count_local` 8-byte words from `src_data_local` to `dst_data_local`.
fn emit_copy_words(
    src_data_local: u32,
    dst_data_local: u32,
    count_local: u32,
    idx_local: u32,
    off_local: u32,
    code: &mut Vec<u8>,
) {
    emit_i64_const(code, 0);
    emit_u32_op(code, OP_LOCAL_SET, idx_local);
    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(code, OP_LOCAL_GET, idx_local);
    emit_u32_op(code, OP_LOCAL_GET, count_local);
    code.push(OP_I64_GE_U);
    emit_u32_op(code, OP_BR_IF, 1);
    emit_word_byte_offset(idx_local, code);
    emit_u32_op(code, OP_LOCAL_SET, off_local);
    emit_u32_op(code, OP_LOCAL_GET, dst_data_local);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(code, OP_LOCAL_GET, off_local);
    code.push(OP_I32_ADD);
    emit_u32_op(code, OP_LOCAL_GET, src_data_local);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(code, OP_LOCAL_GET, off_local);
    code.extend_from_slice(&[
        OP_I32_ADD,
        OP_I64_LOAD,
        0x03,
        0x00,
        OP_I64_STORE,
        0x03,
        0x00,
    ]);
    emit_u32_op(code, OP_LOCAL_GET, idx_local);
    emit_i64_const(code, 1);
    code.push(OP_I64_ADD);
    emit_u32_op(code, OP_LOCAL_SET, idx_local);
    emit_u32_op(code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);
}

/// Builds `__hr_mir_array_clone(hdr: i64) -> i64`: deep-copies header and `len` element words.
pub(super) fn build_array_clone_body(alloc_idx: u32) -> Vec<u8> {
    // locals: 0=src:i64, 1=len:i64, 2=dst:i64, 3=src_data:i64, 4=dst_data:i64, 5=i:i64, 6=off:i32
    let mut code = Vec::new();
    push_u32_leb(&mut code, 2);
    push_u32_leb(&mut code, 5);
    code.push(VALTYPE_I64);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I32);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I64_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    // len = src.len; trap if len >_u MAX_ARRAY_ELEMS.
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_LEN_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 1);
    emit_i64_const(&mut code, MAX_ARRAY_ELEMS);
    code.extend_from_slice(&[OP_I64_GT_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);

    // src_data = src.data_ptr
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_DATA_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);

    // dst = alloc((ARRAY_HDR_WORDS + len) * 8); dst_data = dst + ARRAY_HDR_BYTES
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i64_const(&mut code, ARRAY_HDR_WORDS);
    code.extend_from_slice(&[OP_I64_ADD, OP_I32_WRAP_I64]);
    emit_i32_const(&mut code, 3);
    code.push(OP_I32_SHL);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 2);
    emit_i64_const(&mut code, ARRAY_HDR_BYTES);
    code.push(OP_I64_ADD);
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);

    // dst.len = len; dst.cap = len; dst.data_ptr = dst_data
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_LEN_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_CAP_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_DATA_OFF]);

    emit_copy_words(3, 4, 1, 5, 6, &mut code);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_END);
    code
}

/// Builds `__hr_mir_array_push(hdr: i64, val: i64) -> i64`: appends `val` in place with doubling growth.
pub(super) fn build_array_push_body(alloc_idx: u32) -> Vec<u8> {
    // locals: 0=hdr:i64, 1=val:i64, 2=len:i64, 3=cap:i64, 4=data:i64,
    //         5=new_cap:i64, 6=new_data:i64, 7=i:i64, 8=off:i32
    let mut code = Vec::new();
    push_u32_leb(&mut code, 2);
    push_u32_leb(&mut code, 6);
    code.push(VALTYPE_I64);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I32);

    // Null header allocates a fresh inline header + initial capacity buffer.
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I64_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i32_const(
        &mut code,
        ((ARRAY_HDR_WORDS + ARRAY_INIT_GROW_CAP) * 8) as i32,
    );
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 0);
    code.push(OP_I32_WRAP_I64);
    emit_i64_const(&mut code, 1);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_LEN_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_i64_const(&mut code, ARRAY_INIT_GROW_CAP);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_CAP_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_i64_const(&mut code, ARRAY_HDR_BYTES);
    code.extend_from_slice(&[OP_I64_ADD, OP_I64_STORE, 0x03, ARRAY_HDR_DATA_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_BYTES as u8]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    // len = hdr.len; cap = hdr.cap; data = hdr.data_ptr
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_LEN_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 2);
    emit_i64_const(&mut code, MAX_ARRAY_ELEMS);
    code.extend_from_slice(&[OP_I64_GE_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_CAP_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_DATA_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);

    // Grow backing buffer if len >=_u cap.
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    code.extend_from_slice(&[OP_I64_GE_U, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    code.extend_from_slice(&[OP_I64_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, ARRAY_INIT_GROW_CAP);
    emit_u32_op(&mut code, OP_LOCAL_SET, 5);
    code.push(OP_ELSE);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    code.push(OP_I64_ADD);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 5);
    emit_i64_const(&mut code, MAX_ARRAY_ELEMS);
    code.extend_from_slice(&[OP_I64_GT_U, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, MAX_ARRAY_ELEMS);
    emit_u32_op(&mut code, OP_LOCAL_SET, 5);
    code.extend_from_slice(&[OP_END, OP_END]);

    // new_data = alloc(new_cap * 8)
    emit_word_byte_offset(5, &mut code);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    emit_u32_op(&mut code, OP_LOCAL_SET, 6);
    emit_copy_words(4, 6, 2, 7, 8, &mut code);

    // hdr.cap = new_cap; hdr.data_ptr = new_data; data = new_data
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_CAP_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_DATA_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);
    code.push(OP_END);

    // data[len] = val; hdr.len = len + 1
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    code.push(OP_I32_WRAP_I64);
    emit_word_byte_offset(2, &mut code);
    code.push(OP_I32_ADD);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, 0x00]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i64_const(&mut code, 1);
    code.extend_from_slice(&[OP_I64_ADD, OP_I64_STORE, 0x03, ARRAY_HDR_LEN_OFF]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_END);
    code
}

/// Builds `__hr_mir_array_pop(hdr: i64) -> i64`: decrements length in place and returns last word (or 0 if empty).
pub(super) fn build_array_pop_body() -> Vec<u8> {
    // locals: 0=hdr:i64, 1=len:i64
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I64);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I64_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_LEN_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 1);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_I64_LE_S, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    // new_len = len - 1; hdr.len = new_len; return hdr.data_ptr[new_len]
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i64_const(&mut code, 1);
    code.push(OP_I64_SUB);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I64_STORE, 0x03, ARRAY_HDR_LEN_OFF]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[
        OP_I32_WRAP_I64,
        OP_I64_LOAD,
        0x03,
        ARRAY_HDR_DATA_OFF,
        OP_I32_WRAP_I64,
    ]);
    emit_word_byte_offset(1, &mut code);
    code.extend_from_slice(&[OP_I32_ADD, OP_I64_LOAD, 0x03, 0x00, OP_END]);
    code
}

/// Builds `__hr_mir_array_fmt(hdr: i64) -> i64`: formats `[e0, e1, ...]` as a packed string.
pub(super) fn build_array_fmt_body(
    str_concat_idx: u32,
    elem_fmt_idx: Option<u32>,
    statics: ArrayFmtStatics,
) -> Vec<u8> {
    // locals: 0=hdr:i64, 1=len:i64, 2=i:i64, 3=acc:i64, 4=elem:i64, 5=data:i64
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 5);
    code.push(VALTYPE_I64);

    emit_i64_const(&mut code, statics.lbracket_packed);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I64_EQZ, OP_IF, BLOCKTYPE_EMPTY, OP_ELSE]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_LEN_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_I64_LOAD, 0x03, ARRAY_HDR_DATA_OFF]);
    emit_u32_op(&mut code, OP_LOCAL_SET, 5);
    emit_i64_const(&mut code, 0);
    emit_u32_op(&mut code, OP_LOCAL_SET, 2);

    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.push(OP_I64_GE_S);
    emit_u32_op(&mut code, OP_BR_IF, 1);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_I64_GT_S, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    emit_i64_const(&mut code, statics.sep_packed);
    emit_u32_op(&mut code, OP_CALL, str_concat_idx);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);
    code.push(OP_END);

    // elem = data[i]
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.push(OP_I32_WRAP_I64);
    emit_word_byte_offset(2, &mut code);
    code.extend_from_slice(&[OP_I32_ADD, OP_I64_LOAD, 0x03, 0x00]);
    if let Some(fmt_idx) = elem_fmt_idx {
        emit_u32_op(&mut code, OP_CALL, fmt_idx);
    }
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);

    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_u32_op(&mut code, OP_CALL, str_concat_idx);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i64_const(&mut code, 1);
    code.push(OP_I64_ADD);
    emit_u32_op(&mut code, OP_LOCAL_SET, 2);
    emit_u32_op(&mut code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    emit_i64_const(&mut code, statics.rbracket_packed);
    emit_u32_op(&mut code, OP_CALL, str_concat_idx);
    code.push(OP_END);
    code
}
