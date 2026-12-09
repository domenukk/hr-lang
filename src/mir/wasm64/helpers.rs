//! Synthesized `#![no_std]` pure-WebAssembly runtime helper builders for the unified MIR emitter.
//!
//! Every helper (except the checked bump allocator `__hr_alloc`) is synthesized strictly on demand
//! when a module uses the corresponding feature (`^_^` pow, string ops, string formatting casts,
//! `<<<` `ReadIn`, `FnRef` closure thunks, or `CompatI32` boundary adapters).

use alloc::vec::Vec;

use super::{
    emit_f64_const, emit_i32_const, emit_i64_const, emit_u32_op, push_u32_leb, BLOCKTYPE_EMPTY,
    GLOBAL_HEAP_PTR, MAX_ALLOC_BYTES_I32, MAX_GROW_PAGES_I64, OP_BLOCK, OP_BR, OP_BR_IF, OP_CALL,
    OP_ELSE, OP_END, OP_F64_ABS, OP_F64_ADD, OP_F64_EQ, OP_F64_GE, OP_F64_GT, OP_F64_MUL,
    OP_F64_NE, OP_F64_REINTERPRET_I64, OP_F64_SUB, OP_F64_TRUNC, OP_GLOBAL_GET, OP_GLOBAL_SET,
    OP_I32_ADD, OP_I32_AND, OP_I32_EQ, OP_I32_EQZ, OP_I32_GE_U, OP_I32_GT_S, OP_I32_GT_U,
    OP_I32_LE_S, OP_I32_LOAD8_U, OP_I32_LT_S, OP_I32_LT_U, OP_I32_NE, OP_I32_OR, OP_I32_SHR_U,
    OP_I32_STORE8, OP_I32_SUB, OP_I32_WRAP_I64, OP_I64_ADD, OP_I64_AND, OP_I64_DIV_U, OP_I64_EQZ,
    OP_I64_EXTEND_I32_S, OP_I64_EXTEND_I32_U, OP_I64_GE_U, OP_I64_GT_U, OP_I64_LE_S, OP_I64_LOAD,
    OP_I64_LT_S, OP_I64_MUL, OP_I64_NE, OP_I64_OR, OP_I64_REINTERPRET_F64, OP_I64_REM_U,
    OP_I64_SHL, OP_I64_SHR_U, OP_I64_STORE, OP_I64_SUB, OP_I64_TRUNC_F64_U, OP_IF, OP_LOCAL_GET,
    OP_LOCAL_SET, OP_LOCAL_TEE, OP_LOOP, OP_MEMORY_GROW, OP_MEMORY_SIZE, OP_RETURN, OP_UNREACHABLE,
    VALTYPE_F64, VALTYPE_I32, VALTYPE_I64, WASM_PAGE_SIZE,
};
use crate::ast::types::HrType;

const WORD_COPY_BYTES: i32 = 8;
const WORD_COPY_ALIGN_MASK: i32 = -WORD_COPY_BYTES;

const READ_LINE_BUF_BYTES: i32 = 4096;
const READ_LINE_MAX_LEN: i32 = READ_LINE_BUF_BYTES - 1;
const INT_STR_BUF_BYTES: i32 = 24;
const INT_STR_NUL_OFFSET: i32 = INT_STR_BUF_BYTES - 1;
const FLOAT_STR_BUF_BYTES: i32 = 40;
const FLOAT_STR_NUL_OFFSET: i32 = FLOAT_STR_BUF_BYTES - 1;
const FLOAT_FRAC_SCALE: f64 = 1_000_000.0;
const FLOAT_FRAC_SCALE_I64: i64 = 1_000_000;
const FLOAT_FRAC_MAX_DIGITS: i32 = 6;
const FLOAT_U64_UPPER_BOUND: f64 = 18_446_744_073_709_551_616.0;
const ASCII_ZERO: i64 = 48;
const ASCII_MINUS: i32 = 45;
const ASCII_DOT: i32 = 46;

/// Pre-interned static packed `(len << 32) | ptr` strings used by `__hr_f64_to_str`.
#[derive(Clone, Copy)]
pub(super) struct FloatFmtStaticStrings {
    pub(super) nan_packed: i64,
    pub(super) inf_packed: i64,
    pub(super) neg_inf_packed: i64,
    pub(super) zero_packed: i64,
    pub(super) neg_zero_packed: i64,
}

/// Optional function indices of synthesized pure-Wasm runtime helpers in a module.
#[derive(Clone, Copy, Default)]
pub(super) struct WasmHelperIds {
    pub(super) alloc_idx: u32,
    pub(super) pow_i64_idx: Option<u32>,
    pub(super) cstr_len_idx: Option<u32>,
    pub(super) cstr_pack_idx: Option<u32>,
    pub(super) str_len_idx: Option<u32>,
    pub(super) str_eq_idx: Option<u32>,
    pub(super) str_concat_idx: Option<u32>,
    pub(super) u64_to_str_idx: Option<u32>,
    pub(super) i64_to_str_idx: Option<u32>,
    pub(super) f64_to_str_idx: Option<u32>,
    pub(super) char_to_str_idx: Option<u32>,
    pub(super) read_line_idx: Option<u32>,
    pub(super) array_clone_idx: Option<u32>,
    pub(super) array_push_idx: Option<u32>,
    pub(super) array_pop_idx: Option<u32>,
    pub(super) array_i64_fmt_idx: Option<u32>,
    pub(super) array_u64_fmt_idx: Option<u32>,
    pub(super) array_str_fmt_idx: Option<u32>,
}

/// Builds `__hr_alloc(bytes: i32) -> i64`: checked 8-byte aligned bump allocator with `memory.grow`.
pub(super) fn build_alloc_helper_body() -> Vec<u8> {
    // local 0: bytes (i32)
    // local 1: ptr (i32)
    // local 2: next (i32)
    // local 3: next_64 (i64)
    // local 4: cur_bytes_64 (i64)
    // local 5: pages_64 (i64)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 2);
    push_u32_leb(&mut code, 2);
    code.push(VALTYPE_I32);
    push_u32_leb(&mut code, 3);
    code.push(VALTYPE_I64);

    // Reject negative or oversized byte requests (unsigned comparison catches both).
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_i32_const(&mut code, MAX_ALLOC_BYTES_I32);
    code.extend_from_slice(&[OP_I32_GT_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);

    // next = ptr + ((bytes + 7) & !7)
    emit_u32_op(&mut code, OP_GLOBAL_GET, GLOBAL_HEAP_PTR);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 1);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_i32_const(&mut code, 7);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, -8);
    code.extend_from_slice(&[OP_I32_AND, OP_I32_ADD]);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 2);

    // Trap on u32 addition overflow (`next <u ptr`).
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I32_LT_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);

    // Compute exact required page growth in i64 so large allocations never under-grow or wrap.
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_I64_EXTEND_I32_U);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 3);
    code.extend_from_slice(&[OP_MEMORY_SIZE, 0x00, OP_I64_EXTEND_I32_U]);
    emit_i64_const(&mut code, 16);
    code.push(OP_I64_SHL);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 4);
    code.extend_from_slice(&[OP_I64_GT_U, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    code.push(OP_I64_SUB);
    emit_i64_const(&mut code, i64::from(WASM_PAGE_SIZE - 1));
    code.push(OP_I64_ADD);
    emit_i64_const(&mut code, 16);
    code.push(OP_I64_SHR_U);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 5);
    emit_i64_const(&mut code, MAX_GROW_PAGES_I64);
    code.extend_from_slice(&[OP_I64_GT_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.extend_from_slice(&[OP_I32_WRAP_I64, OP_MEMORY_GROW, 0x00]);
    emit_i32_const(&mut code, -1);
    code.extend_from_slice(&[
        OP_I32_EQ,
        OP_IF,
        BLOCKTYPE_EMPTY,
        OP_UNREACHABLE,
        OP_END,
        OP_END,
    ]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_GLOBAL_SET, GLOBAL_HEAP_PTR);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I64_EXTEND_I32_U, OP_END]);
    code
}

/// Builds `__hr_pow_i64(base: i64, exp: i64) -> i64`: O(log exp) binary exponentiation.
pub(super) fn build_pow_i64_body() -> Vec<u8> {
    // local 0: base (i64), local 1: exp (i64), local 2: acc (i64)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I64);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_I64_LT_S, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_i64_const(&mut code, 1);
    emit_u32_op(&mut code, OP_LOCAL_SET, 2);

    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i64_const(&mut code, 0);
    code.push(OP_I64_LE_S);
    emit_u32_op(&mut code, OP_BR_IF, 1);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i64_const(&mut code, 1);
    code.push(OP_I64_AND);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_I64_NE, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I64_MUL);
    emit_u32_op(&mut code, OP_LOCAL_SET, 2);
    code.push(OP_END);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I64_MUL);
    emit_u32_op(&mut code, OP_LOCAL_SET, 0);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i64_const(&mut code, 1);
    code.push(OP_I64_SHR_U);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    emit_u32_op(&mut code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_END);
    code
}

/// Builds `__hr_cstr_len(ptr: i32) -> i32`: NUL-terminated byte length scan.
pub(super) fn build_cstr_len_body() -> Vec<u8> {
    // local 0: ptr (i32), local 1: len (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I32);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I32_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I32_ADD, OP_I32_LOAD8_U, 0x00, 0x00, OP_I32_EQZ]);
    emit_u32_op(&mut code, OP_BR_IF, 1);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_ADD);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    emit_u32_op(&mut code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.push(OP_END);
    code
}

/// Builds `__hr_cstr_pack(ptr: i32) -> i64`: packs `(strlen(ptr) << 32) | ptr`.
pub(super) fn build_cstr_pack_body(cstr_len_idx: u32) -> Vec<u8> {
    let mut code = Vec::new();
    push_u32_leb(&mut code, 0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_u32_op(&mut code, OP_CALL, cstr_len_idx);
    code.push(OP_I64_EXTEND_I32_U);
    emit_i64_const(&mut code, 32);
    code.push(OP_I64_SHL);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I64_EXTEND_I32_U, OP_I64_OR, OP_END]);
    code
}

/// Builds `__hr_str_len(s: i64) -> i64`: O(1) upper-32 length extract, falling back to C-string scan
/// only when upper 32 bits are zero and the pointer is non-null.
pub(super) fn build_str_len_body(cstr_len_idx: u32) -> Vec<u8> {
    // local 0: s (i64), local 1: hi (i64), local 2: ptr (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 2);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I64);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I32);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_i64_const(&mut code, 32);
    code.push(OP_I64_SHR_U);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 1);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_I64_NE, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 2);
    code.extend_from_slice(&[OP_I32_EQZ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_CALL, cstr_len_idx);
    code.extend_from_slice(&[OP_I64_EXTEND_I32_U, OP_END]);
    code
}

/// Builds `__hr_str_eq(a: i64, b: i64) -> i64`: byte-exact string equality returning 1 or 0.
pub(super) fn build_str_eq_body(str_len_idx: u32) -> Vec<u8> {
    // params: 0=a (i64), 1=b (i64)
    // locals: 2=la (i32), 3=lb (i32), 4=pa (i32), 5=pb (i32), 6=i (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 5);
    code.push(VALTYPE_I32);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_u32_op(&mut code, OP_CALL, str_len_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 2);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_u32_op(&mut code, OP_CALL, str_len_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 3);
    code.extend_from_slice(&[OP_I32_NE, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 4);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 5);
    code.extend_from_slice(&[OP_I32_EQ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 1);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    // Compare 8 bytes per iteration via unaligned-safe i64.load (align=0), reusing local 3 as limit8.
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, WORD_COPY_ALIGN_MASK);
    code.push(OP_I32_AND);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);

    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    code.push(OP_I32_GE_U);
    emit_u32_op(&mut code, OP_BR_IF, 1);

    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.extend_from_slice(&[OP_I32_ADD, OP_I64_LOAD, 0x00, 0x00]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.extend_from_slice(&[
        OP_I32_ADD,
        OP_I64_LOAD,
        0x00,
        0x00,
        OP_I64_NE,
        OP_IF,
        BLOCKTYPE_EMPTY,
    ]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    emit_i32_const(&mut code, WORD_COPY_BYTES);
    code.push(OP_I32_ADD);
    emit_u32_op(&mut code, OP_LOCAL_SET, 6);
    emit_u32_op(&mut code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);

    // Compare remaining < 8 tail bytes.
    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_I32_GE_U);
    emit_u32_op(&mut code, OP_BR_IF, 1);

    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.extend_from_slice(&[OP_I32_ADD, OP_I32_LOAD8_U, 0x00, 0x00]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.extend_from_slice(&[
        OP_I32_ADD,
        OP_I32_LOAD8_U,
        0x00,
        0x00,
        OP_I32_NE,
        OP_IF,
        BLOCKTYPE_EMPTY,
    ]);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_ADD);
    emit_u32_op(&mut code, OP_LOCAL_SET, 6);
    emit_u32_op(&mut code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);

    emit_i64_const(&mut code, 1);
    code.push(OP_END);
    code
}

struct ByteCopyLocals {
    dst: u32,
    dst_off: Option<u32>,
    src: u32,
    len: u32,
    idx: u32,
    limit8: u32,
    dst_base: u32,
}

fn emit_byte_copy_loop(code: &mut Vec<u8>, loc: ByteCopyLocals) {
    emit_u32_op(code, OP_LOCAL_GET, loc.dst);
    if let Some(off) = loc.dst_off {
        emit_u32_op(code, OP_LOCAL_GET, off);
        code.push(OP_I32_ADD);
    }
    emit_u32_op(code, OP_LOCAL_SET, loc.dst_base);

    emit_u32_op(code, OP_LOCAL_GET, loc.len);
    emit_i32_const(code, WORD_COPY_ALIGN_MASK);
    code.push(OP_I32_AND);
    emit_u32_op(code, OP_LOCAL_SET, loc.limit8);

    emit_i32_const(code, 0);
    emit_u32_op(code, OP_LOCAL_SET, loc.idx);

    // Copy 8 bytes per iteration via unaligned-safe i64.load/i64.store (align=0).
    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    emit_u32_op(code, OP_LOCAL_GET, loc.limit8);
    code.push(OP_I32_GE_U);
    emit_u32_op(code, OP_BR_IF, 1);

    emit_u32_op(code, OP_LOCAL_GET, loc.dst_base);
    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    code.push(OP_I32_ADD);

    emit_u32_op(code, OP_LOCAL_GET, loc.src);
    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    code.extend_from_slice(&[
        OP_I32_ADD,
        OP_I64_LOAD,
        0x00,
        0x00,
        OP_I64_STORE,
        0x00,
        0x00,
    ]);

    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    emit_i32_const(code, WORD_COPY_BYTES);
    code.push(OP_I32_ADD);
    emit_u32_op(code, OP_LOCAL_SET, loc.idx);
    emit_u32_op(code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);

    // Copy remaining < 8 tail bytes.
    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    emit_u32_op(code, OP_LOCAL_GET, loc.len);
    code.push(OP_I32_GE_U);
    emit_u32_op(code, OP_BR_IF, 1);

    emit_u32_op(code, OP_LOCAL_GET, loc.dst_base);
    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    code.push(OP_I32_ADD);

    emit_u32_op(code, OP_LOCAL_GET, loc.src);
    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    code.extend_from_slice(&[
        OP_I32_ADD,
        OP_I32_LOAD8_U,
        0x00,
        0x00,
        OP_I32_STORE8,
        0x00,
        0x00,
    ]);

    emit_u32_op(code, OP_LOCAL_GET, loc.idx);
    emit_i32_const(code, 1);
    code.push(OP_I32_ADD);
    emit_u32_op(code, OP_LOCAL_SET, loc.idx);
    emit_u32_op(code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);
}

/// Builds `__hr_str_concat(a: i64, b: i64) -> i64`: allocates NUL-terminated concatenation.
pub(super) fn build_str_concat_body(str_len_idx: u32, alloc_idx: u32) -> Vec<u8> {
    // params: 0=a (i64), 1=b (i64)
    // locals: 2=pa (i32), 3=pb (i32), 4=la (i32), 5=lb (i32), 6=total (i32),
    //         7=dst (i32), 8=i (i32), 9=limit8 (i32), 10=dst_base (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 9);
    code.push(VALTYPE_I32);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_SET, 2);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_u32_op(&mut code, OP_CALL, str_len_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_u32_op(&mut code, OP_CALL, str_len_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_SET, 5);

    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.push(OP_I32_ADD);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 6);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    code.extend_from_slice(&[OP_I32_LT_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);
    // Guard `total + 1` against u32 wraparound (`0xFFFF_FFFF + 1 -> 0`) and exceeding allocator cap.
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    emit_i32_const(&mut code, MAX_ALLOC_BYTES_I32);
    code.extend_from_slice(&[OP_I32_GE_U, OP_IF, BLOCKTYPE_EMPTY, OP_UNREACHABLE, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_ADD);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_SET, 7);

    emit_byte_copy_loop(
        &mut code,
        ByteCopyLocals {
            dst: 7,
            dst_off: None,
            src: 2,
            len: 4,
            idx: 8,
            limit8: 9,
            dst_base: 10,
        },
    );
    emit_byte_copy_loop(
        &mut code,
        ByteCopyLocals {
            dst: 7,
            dst_off: Some(4),
            src: 3,
            len: 5,
            idx: 8,
            limit8: 9,
            dst_base: 10,
        },
    );

    emit_u32_op(&mut code, OP_LOCAL_GET, 7);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.push(OP_I64_EXTEND_I32_U);
    emit_i64_const(&mut code, 32);
    code.push(OP_I64_SHL);
    emit_u32_op(&mut code, OP_LOCAL_GET, 7);
    code.extend_from_slice(&[OP_I64_EXTEND_I32_U, OP_I64_OR, OP_END]);
    code
}

fn emit_pack_buf_slice(code: &mut Vec<u8>, buf_local: u32, pos_local: u32, nul_offset: i32) {
    emit_i32_const(code, nul_offset);
    emit_u32_op(code, OP_LOCAL_GET, pos_local);
    code.extend_from_slice(&[OP_I32_SUB, OP_I64_EXTEND_I32_U]);
    emit_i64_const(code, 32);
    code.push(OP_I64_SHL);
    emit_u32_op(code, OP_LOCAL_GET, buf_local);
    emit_u32_op(code, OP_LOCAL_GET, pos_local);
    code.extend_from_slice(&[OP_I32_ADD, OP_I64_EXTEND_I32_U, OP_I64_OR]);
}

fn emit_u64_digits_rev(code: &mut Vec<u8>, val_local: u32, buf_local: u32, pos_local: u32) {
    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(code, OP_LOCAL_GET, pos_local);
    emit_i32_const(code, 1);
    code.push(OP_I32_SUB);
    emit_u32_op(code, OP_LOCAL_SET, pos_local);

    emit_u32_op(code, OP_LOCAL_GET, buf_local);
    emit_u32_op(code, OP_LOCAL_GET, pos_local);
    code.push(OP_I32_ADD);
    emit_u32_op(code, OP_LOCAL_GET, val_local);
    emit_i64_const(code, 10);
    code.push(OP_I64_REM_U);
    emit_i64_const(code, ASCII_ZERO);
    code.extend_from_slice(&[OP_I64_ADD, OP_I32_WRAP_I64, OP_I32_STORE8, 0x00, 0x00]);

    emit_u32_op(code, OP_LOCAL_GET, val_local);
    emit_i64_const(code, 10);
    code.push(OP_I64_DIV_U);
    emit_u32_op(code, OP_LOCAL_TEE, val_local);
    code.push(OP_I64_EQZ);
    emit_u32_op(code, OP_BR_IF, 1);
    emit_u32_op(code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);
}

/// Builds `__hr_u64_to_str(val: i64) -> i64`: unsigned decimal string formatting.
pub(super) fn build_u64_to_str_body(alloc_idx: u32) -> Vec<u8> {
    // param 0: val (i64); locals: 1=buf (i32), 2=pos (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 2);
    code.push(VALTYPE_I32);

    emit_i32_const(&mut code, INT_STR_BUF_BYTES);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 1);
    emit_i32_const(&mut code, INT_STR_NUL_OFFSET);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00]);

    emit_i32_const(&mut code, INT_STR_NUL_OFFSET);
    emit_u32_op(&mut code, OP_LOCAL_SET, 2);

    emit_u64_digits_rev(&mut code, 0, 1, 2);
    emit_pack_buf_slice(&mut code, 1, 2, INT_STR_NUL_OFFSET);
    code.push(OP_END);
    code
}

/// Builds `__hr_i64_to_str(val: i64) -> i64`: signed decimal string formatting (including `i64::MIN`).
pub(super) fn build_i64_to_str_body(alloc_idx: u32) -> Vec<u8> {
    // param 0: val (i64); locals: 1=mag (i64), 2=buf (i32), 3=pos (i32), 4=is_neg (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 2);
    push_u32_leb(&mut code, 1);
    code.push(VALTYPE_I64);
    push_u32_leb(&mut code, 3);
    code.push(VALTYPE_I32);

    emit_i32_const(&mut code, INT_STR_BUF_BYTES);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 2);
    emit_i32_const(&mut code, INT_STR_NUL_OFFSET);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00]);

    emit_i32_const(&mut code, INT_STR_NUL_OFFSET);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_i64_const(&mut code, 0);
    code.push(OP_I64_LT_S);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 4);
    code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, 0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I64_SUB);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    code.push(OP_ELSE);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    code.push(OP_END);

    emit_u64_digits_rev(&mut code, 1, 2, 3);

    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_SUB);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 3);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, ASCII_MINUS);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00, OP_END]);

    emit_pack_buf_slice(&mut code, 2, 3, INT_STR_NUL_OFFSET);
    code.push(OP_END);
    code
}

/// Builds `__hr_f64_to_str(bits: i64) -> i64`: IEEE-754 `f64` formatting with NaN/inf/-0 handling.
pub(super) fn build_f64_to_str_body(alloc_idx: u32, statics: FloatFmtStaticStrings) -> Vec<u8> {
    // param 0: bits (i64)
    // locals: 1=f (f64), 2=abs_f (f64), 3=int_part (i64), 4=frac_part (i64),
    //         5=is_neg (i32), 6=buf (i32), 7=pos (i32), 8=digits (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 3);
    push_u32_leb(&mut code, 2);
    code.push(VALTYPE_F64);
    push_u32_leb(&mut code, 2);
    code.push(VALTYPE_I64);
    push_u32_leb(&mut code, 4);
    code.push(VALTYPE_I32);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_F64_REINTERPRET_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 1);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_F64_NE, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, statics.nan_packed);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_i64_const(&mut code, 63);
    code.extend_from_slice(&[OP_I64_SHR_U, OP_I32_WRAP_I64]);
    emit_u32_op(&mut code, OP_LOCAL_SET, 5);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.push(OP_F64_ABS);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 2);
    emit_f64_const(&mut code, f64::MAX);
    code.extend_from_slice(&[OP_F64_GT, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, statics.neg_inf_packed);
    code.extend_from_slice(&[OP_RETURN, OP_END]);
    emit_i64_const(&mut code, statics.inf_packed);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_f64_const(&mut code, 0.0);
    code.extend_from_slice(&[OP_F64_EQ, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, statics.neg_zero_packed);
    code.extend_from_slice(&[OP_RETURN, OP_END]);
    emit_i64_const(&mut code, statics.zero_packed);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    // Guard values >= 2^64 from trapping `i64.trunc_f64_u`.
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_f64_const(&mut code, FLOAT_U64_UPPER_BOUND);
    code.extend_from_slice(&[OP_F64_GE, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
    emit_i64_const(&mut code, statics.neg_inf_packed);
    code.extend_from_slice(&[OP_RETURN, OP_END]);
    emit_i64_const(&mut code, statics.inf_packed);
    code.extend_from_slice(&[OP_RETURN, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.extend_from_slice(&[OP_F64_TRUNC, OP_I64_TRUNC_F64_U]);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.extend_from_slice(&[OP_F64_TRUNC, OP_F64_SUB]);
    emit_f64_const(&mut code, FLOAT_FRAC_SCALE);
    code.push(OP_F64_MUL);
    emit_f64_const(&mut code, 0.5);
    code.extend_from_slice(&[OP_F64_ADD, OP_I64_TRUNC_F64_U]);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 4);
    emit_i64_const(&mut code, FLOAT_FRAC_SCALE_I64);
    code.extend_from_slice(&[OP_I64_GE_U, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    emit_i64_const(&mut code, 1);
    code.push(OP_I64_ADD);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_i64_const(&mut code, FLOAT_FRAC_SCALE_I64);
    code.push(OP_I64_SUB);
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);
    code.push(OP_END);

    emit_i32_const(&mut code, FLOAT_STR_BUF_BYTES);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 6);
    emit_i32_const(&mut code, FLOAT_STR_NUL_OFFSET);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00]);

    emit_i32_const(&mut code, FLOAT_STR_NUL_OFFSET);
    emit_u32_op(&mut code, OP_LOCAL_SET, 7);

    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_i64_const(&mut code, 0);
    code.extend_from_slice(&[OP_I64_NE, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i32_const(&mut code, FLOAT_FRAC_MAX_DIGITS);
    emit_u32_op(&mut code, OP_LOCAL_SET, 8);

    // Strip trailing fractional zeros.
    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_i64_const(&mut code, 10);
    code.push(OP_I64_REM_U);
    emit_i64_const(&mut code, 0);
    code.push(OP_I64_NE);
    emit_u32_op(&mut code, OP_BR_IF, 1);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_i64_const(&mut code, 10);
    code.push(OP_I64_DIV_U);
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);
    emit_u32_op(&mut code, OP_LOCAL_GET, 8);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_SUB);
    emit_u32_op(&mut code, OP_LOCAL_SET, 8);
    emit_u32_op(&mut code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);

    // Write `digits` fractional digits in reverse (preserves leading fractional zeros).
    code.extend_from_slice(&[OP_BLOCK, BLOCKTYPE_EMPTY, OP_LOOP, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 8);
    emit_i32_const(&mut code, 0);
    code.push(OP_I32_LE_S);
    emit_u32_op(&mut code, OP_BR_IF, 1);

    emit_u32_op(&mut code, OP_LOCAL_GET, 7);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_SUB);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 7);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.push(OP_I32_ADD);
    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_i64_const(&mut code, 10);
    code.push(OP_I64_REM_U);
    emit_i64_const(&mut code, ASCII_ZERO);
    code.extend_from_slice(&[OP_I64_ADD, OP_I32_WRAP_I64, OP_I32_STORE8, 0x00, 0x00]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 4);
    emit_i64_const(&mut code, 10);
    code.push(OP_I64_DIV_U);
    emit_u32_op(&mut code, OP_LOCAL_SET, 4);
    emit_u32_op(&mut code, OP_LOCAL_GET, 8);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_SUB);
    emit_u32_op(&mut code, OP_LOCAL_SET, 8);
    emit_u32_op(&mut code, OP_BR, 0);
    code.extend_from_slice(&[OP_END, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 7);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_SUB);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 7);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, ASCII_DOT);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00, OP_END]);

    emit_u64_digits_rev(&mut code, 3, 6, 7);

    emit_u32_op(&mut code, OP_LOCAL_GET, 5);
    code.extend_from_slice(&[OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 7);
    emit_i32_const(&mut code, 1);
    code.push(OP_I32_SUB);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 7);
    emit_u32_op(&mut code, OP_LOCAL_GET, 6);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, ASCII_MINUS);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00, OP_END]);

    emit_pack_buf_slice(&mut code, 6, 7, FLOAT_STR_NUL_OFFSET);
    code.push(OP_END);
    code
}

/// Builds `__hr_char_to_str(cp: i64) -> i64`: UTF-8 encodes one Unicode scalar into a heap string.
pub(super) fn build_char_to_str_body(alloc_idx: u32) -> Vec<u8> {
    // param 0: cp (i64); locals: 1=c (i32), 2=buf (i32), 3=len (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 3);
    code.push(VALTYPE_I32);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);

    emit_i32_const(&mut code, 8);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_SET, 2);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 0x80);
    code.extend_from_slice(&[OP_I32_LT_U, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00]);
    emit_i32_const(&mut code, 1);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);
    code.push(OP_ELSE);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 0x800);
    code.extend_from_slice(&[OP_I32_LT_U, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0xC0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 6);
    code.extend_from_slice(&[OP_I32_SHR_U, OP_I32_OR, OP_I32_STORE8, 0x00, 0x00]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0x80);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 0x3F);
    code.extend_from_slice(&[OP_I32_AND, OP_I32_OR, OP_I32_STORE8, 0x00, 0x01]);
    emit_i32_const(&mut code, 2);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);
    code.push(OP_ELSE);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 0x1_0000);
    code.extend_from_slice(&[OP_I32_LT_U, OP_IF, BLOCKTYPE_EMPTY]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0xE0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 12);
    code.extend_from_slice(&[OP_I32_SHR_U, OP_I32_OR, OP_I32_STORE8, 0x00, 0x00]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0x80);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 6);
    code.push(OP_I32_SHR_U);
    emit_i32_const(&mut code, 0x3F);
    code.extend_from_slice(&[OP_I32_AND, OP_I32_OR, OP_I32_STORE8, 0x00, 0x01]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0x80);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 0x3F);
    code.extend_from_slice(&[OP_I32_AND, OP_I32_OR, OP_I32_STORE8, 0x00, 0x02]);
    emit_i32_const(&mut code, 3);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);
    code.push(OP_ELSE);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0xF0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 18);
    code.extend_from_slice(&[OP_I32_SHR_U, OP_I32_OR, OP_I32_STORE8, 0x00, 0x00]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0x80);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 12);
    code.push(OP_I32_SHR_U);
    emit_i32_const(&mut code, 0x3F);
    code.extend_from_slice(&[OP_I32_AND, OP_I32_OR, OP_I32_STORE8, 0x00, 0x01]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0x80);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 6);
    code.push(OP_I32_SHR_U);
    emit_i32_const(&mut code, 0x3F);
    code.extend_from_slice(&[OP_I32_AND, OP_I32_OR, OP_I32_STORE8, 0x00, 0x02]);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_i32_const(&mut code, 0x80);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, 0x3F);
    code.extend_from_slice(&[OP_I32_AND, OP_I32_OR, OP_I32_STORE8, 0x00, 0x03]);
    emit_i32_const(&mut code, 4);
    emit_u32_op(&mut code, OP_LOCAL_SET, 3);
    code.extend_from_slice(&[OP_END, OP_END, OP_END]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 3);
    code.push(OP_I64_EXTEND_I32_U);
    emit_i64_const(&mut code, 32);
    code.push(OP_I64_SHL);
    emit_u32_op(&mut code, OP_LOCAL_GET, 2);
    code.extend_from_slice(&[OP_I64_EXTEND_I32_U, OP_I64_OR, OP_END]);
    code
}

/// Builds `__hr_read_line() -> i64`: calls host `env.hr_read_line(ptr, cap)` and packs result.
pub(super) fn build_read_line_body(alloc_idx: u32, host_read_line_idx: u32) -> Vec<u8> {
    // locals: 0=buf (i32), 1=n (i32)
    let mut code = Vec::new();
    push_u32_leb(&mut code, 1);
    push_u32_leb(&mut code, 2);
    code.push(VALTYPE_I32);

    emit_i32_const(&mut code, READ_LINE_BUF_BYTES);
    emit_u32_op(&mut code, OP_CALL, alloc_idx);
    code.push(OP_I32_WRAP_I64);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 0);
    emit_i32_const(&mut code, READ_LINE_MAX_LEN);
    emit_u32_op(&mut code, OP_CALL, host_read_line_idx);
    emit_u32_op(&mut code, OP_LOCAL_TEE, 1);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_I32_LT_S, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i32_const(&mut code, 0);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    code.push(OP_END);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    emit_i32_const(&mut code, READ_LINE_MAX_LEN);
    code.extend_from_slice(&[OP_I32_GT_S, OP_IF, BLOCKTYPE_EMPTY]);
    emit_i32_const(&mut code, READ_LINE_MAX_LEN);
    emit_u32_op(&mut code, OP_LOCAL_SET, 1);
    code.push(OP_END);

    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.push(OP_I32_ADD);
    emit_i32_const(&mut code, 0);
    code.extend_from_slice(&[OP_I32_STORE8, 0x00, 0x00]);

    emit_u32_op(&mut code, OP_LOCAL_GET, 1);
    code.push(OP_I64_EXTEND_I32_U);
    emit_i64_const(&mut code, 32);
    code.push(OP_I64_SHL);
    emit_u32_op(&mut code, OP_LOCAL_GET, 0);
    code.extend_from_slice(&[OP_I64_EXTEND_I32_U, OP_I64_OR, OP_END]);
    code
}

/// Builds a 0-capture closure-ABI thunk `(__env: i64, p0..pN: i64) -> i64` forwarding to `target_fidx`.
pub(super) fn build_fnref_thunk_body(target_fidx: u32, param_count: usize) -> Vec<u8> {
    let mut code = Vec::new();
    push_u32_leb(&mut code, 0);
    for p in 0..param_count {
        emit_u32_op(&mut code, OP_LOCAL_GET, (p + 1) as u32);
    }
    emit_u32_op(&mut code, OP_CALL, target_fidx);
    code.push(OP_END);
    code
}

/// Returns the `CompatI32` external Wasm value type (`f64` for floats, `i32` otherwise).
#[inline]
pub(super) fn compat_valtype(ty: &HrType) -> u8 {
    if *ty == HrType::Float {
        VALTYPE_F64
    } else {
        VALTYPE_I32
    }
}

/// Builds a `CompatI32` boundary export wrapper thunk converting JS `number` (`i32`/`f64`)
/// parameters and return values into/out of the unified internal 64-bit MIR calling convention.
pub(super) fn build_compat_export_thunk_body(
    target_fidx: u32,
    param_tys: &[HrType],
    ret_ty: &HrType,
    cstr_pack_idx: Option<u32>,
) -> Vec<u8> {
    let mut code = Vec::new();
    push_u32_leb(&mut code, 0);
    for (idx, pty) in param_tys.iter().enumerate() {
        emit_u32_op(&mut code, OP_LOCAL_GET, idx as u32);
        if *pty == HrType::Float {
            code.push(OP_I64_REINTERPRET_F64);
        } else if *pty == HrType::Str {
            if let Some(pack_idx) = cstr_pack_idx {
                emit_u32_op(&mut code, OP_CALL, pack_idx);
            } else {
                code.push(OP_I64_EXTEND_I32_U);
            }
        } else if pty.is_unsigned_int() {
            code.push(OP_I64_EXTEND_I32_U);
        } else {
            code.push(OP_I64_EXTEND_I32_S);
        }
    }
    emit_u32_op(&mut code, OP_CALL, target_fidx);
    if *ret_ty == HrType::Float {
        code.push(OP_F64_REINTERPRET_I64);
    } else {
        code.push(OP_I32_WRAP_I64);
    }
    code.push(OP_END);
    code
}
