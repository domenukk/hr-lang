//! WebAssembly binary opcodes, LEB128/section encoders, type/string pools, and global layout.

use alloc::{
    collections::BTreeMap,
    string::{String, ToString},
    vec::Vec,
};

use super::{prep::PreparedGlobal, WasmAbiMode};
use crate::{ast::types::IntKind, mir::MirConst};

pub(super) const WASM_MAGIC: [u8; 4] = [0x00, 0x61, 0x73, 0x6d];
pub(super) const WASM_VERSION: [u8; 4] = [0x01, 0x00, 0x00, 0x00];

pub(super) const SEC_TYPE: u8 = 1;
pub(super) const SEC_IMPORT: u8 = 2;
pub(super) const SEC_FUNCTION: u8 = 3;
pub(super) const SEC_TABLE: u8 = 4;
pub(super) const SEC_MEMORY: u8 = 5;
pub(super) const SEC_GLOBAL: u8 = 6;
pub(super) const SEC_EXPORT: u8 = 7;
pub(super) const SEC_ELEMENT: u8 = 9;
pub(super) const SEC_CODE: u8 = 10;
pub(super) const SEC_DATA: u8 = 11;

pub(super) const FUNC_TYPE_TAG: u8 = 0x60;
pub(super) const FUNCREF_TYPE: u8 = 0x70;
pub(super) const VALTYPE_I32: u8 = 0x7f;
pub(super) const VALTYPE_I64: u8 = 0x7e;
pub(super) const VALTYPE_F64: u8 = 0x7c;
pub(super) const BLOCKTYPE_EMPTY: u8 = 0x40;

pub(super) const EXPORT_KIND_FUNC: u8 = 0x00;
pub(super) const EXPORT_KIND_MEMORY: u8 = 0x02;
pub(super) const EXPORT_KIND_GLOBAL: u8 = 0x03;

pub(super) const OP_UNREACHABLE: u8 = 0x00;
pub(super) const OP_BLOCK: u8 = 0x02;
pub(super) const OP_LOOP: u8 = 0x03;
pub(super) const OP_IF: u8 = 0x04;
pub(super) const OP_ELSE: u8 = 0x05;
pub(super) const OP_END: u8 = 0x0b;
pub(super) const OP_BR: u8 = 0x0c;
pub(super) const OP_BR_IF: u8 = 0x0d;
pub(super) const OP_BR_TABLE: u8 = 0x0e;
pub(super) const OP_RETURN: u8 = 0x0f;
pub(super) const OP_CALL: u8 = 0x10;
pub(super) const OP_CALL_INDIRECT: u8 = 0x11;
pub(super) const OP_DROP: u8 = 0x1a;
pub(super) const OP_LOCAL_GET: u8 = 0x20;
pub(super) const OP_LOCAL_SET: u8 = 0x21;
pub(super) const OP_LOCAL_TEE: u8 = 0x22;
pub(super) const OP_GLOBAL_GET: u8 = 0x23;
pub(super) const OP_GLOBAL_SET: u8 = 0x24;
pub(super) const OP_I32_LOAD: u8 = 0x28;
pub(super) const OP_I64_LOAD: u8 = 0x29;
pub(super) const OP_I32_LOAD8_U: u8 = 0x2d;
pub(super) const OP_I64_LOAD16_U: u8 = 0x33;
pub(super) const OP_I32_STORE: u8 = 0x36;
pub(super) const OP_I64_STORE: u8 = 0x37;
pub(super) const OP_I32_STORE8: u8 = 0x3a;
pub(super) const OP_I64_STORE16: u8 = 0x3d;
pub(super) const OP_MEMORY_SIZE: u8 = 0x3f;
pub(super) const OP_MEMORY_GROW: u8 = 0x40;
pub(super) const OP_I32_CONST: u8 = 0x41;
pub(super) const OP_I64_CONST: u8 = 0x42;
pub(super) const OP_F64_CONST: u8 = 0x44;
pub(super) const OP_I32_EQZ: u8 = 0x45;
pub(super) const OP_I32_EQ: u8 = 0x46;
pub(super) const OP_I32_NE: u8 = 0x47;
pub(super) const OP_I32_LT_S: u8 = 0x48;
pub(super) const OP_I32_LT_U: u8 = 0x49;
pub(super) const OP_I32_GT_S: u8 = 0x4a;
pub(super) const OP_I32_GT_U: u8 = 0x4b;
pub(super) const OP_I32_LE_S: u8 = 0x4c;
pub(super) const OP_I32_GE_U: u8 = 0x4f;
pub(super) const OP_I32_ADD: u8 = 0x6a;
pub(super) const OP_I32_SUB: u8 = 0x6b;
pub(super) const OP_I32_AND: u8 = 0x71;
pub(super) const OP_I32_OR: u8 = 0x72;
pub(super) const OP_I32_SHL: u8 = 0x74;
pub(super) const OP_I32_SHR_U: u8 = 0x76;
pub(super) const OP_I64_EQZ: u8 = 0x50;
pub(super) const OP_I64_EQ: u8 = 0x51;
pub(super) const OP_I64_NE: u8 = 0x52;
pub(super) const OP_I64_LT_S: u8 = 0x53;
pub(super) const OP_I64_LT_U: u8 = 0x54;
pub(super) const OP_I64_GT_S: u8 = 0x55;
pub(super) const OP_I64_GT_U: u8 = 0x56;
pub(super) const OP_I64_LE_S: u8 = 0x57;
pub(super) const OP_I64_LE_U: u8 = 0x58;
pub(super) const OP_I64_GE_S: u8 = 0x59;
pub(super) const OP_I64_GE_U: u8 = 0x5a;
pub(super) const OP_F64_EQ: u8 = 0x61;
pub(super) const OP_F64_NE: u8 = 0x62;
pub(super) const OP_F64_LT: u8 = 0x63;
pub(super) const OP_F64_GT: u8 = 0x64;
pub(super) const OP_F64_LE: u8 = 0x65;
pub(super) const OP_F64_GE: u8 = 0x66;
pub(super) const OP_I64_ADD: u8 = 0x7c;
pub(super) const OP_I64_SUB: u8 = 0x7d;
pub(super) const OP_I64_MUL: u8 = 0x7e;
pub(super) const OP_I64_DIV_S: u8 = 0x7f;
pub(super) const OP_I64_DIV_U: u8 = 0x80;
pub(super) const OP_I64_REM_S: u8 = 0x81;
pub(super) const OP_I64_REM_U: u8 = 0x82;
pub(super) const OP_I64_AND: u8 = 0x83;
pub(super) const OP_I64_OR: u8 = 0x84;
pub(super) const OP_I64_XOR: u8 = 0x85;
pub(super) const OP_I64_SHL: u8 = 0x86;
pub(super) const OP_I64_SHR_S: u8 = 0x87;
pub(super) const OP_I64_SHR_U: u8 = 0x88;
pub(super) const OP_F64_ABS: u8 = 0x99;
pub(super) const OP_F64_NEG: u8 = 0x9a;
pub(super) const OP_F64_TRUNC: u8 = 0x9d;
pub(super) const OP_F64_ADD: u8 = 0xa0;
pub(super) const OP_F64_SUB: u8 = 0xa1;
pub(super) const OP_F64_MUL: u8 = 0xa2;
pub(super) const OP_F64_DIV: u8 = 0xa3;
pub(super) const OP_I32_WRAP_I64: u8 = 0xa7;
pub(super) const OP_I64_EXTEND_I32_S: u8 = 0xac;
pub(super) const OP_I64_EXTEND_I32_U: u8 = 0xad;
pub(super) const OP_I64_TRUNC_F64_S: u8 = 0xb0;
pub(super) const OP_I64_TRUNC_F64_U: u8 = 0xb1;
pub(super) const OP_F64_CONVERT_I64_S: u8 = 0xb9;
pub(super) const OP_F64_CONVERT_I64_U: u8 = 0xba;
pub(super) const OP_I64_REINTERPRET_F64: u8 = 0xbd;
pub(super) const OP_F64_REINTERPRET_I64: u8 = 0xbf;
pub(super) const OP_PREFIX_BULK_MEM: u8 = 0xfc;
pub(super) const SUBOP_MEMORY_COPY: u8 = 0x0a;

pub(super) const DATA_BASE_ADDR: u32 = 4096;
pub(super) const MIN_HEAP_BASE_ADDR: u32 = 65_536;
pub(super) const KERNEL_WASM_MEMORY_PAGES: u32 = 352;
pub(super) const WASM_PAGE_SIZE: u32 = 65_536;
pub(super) const MAX_ALLOC_BYTES_I32: i32 = 0x7FFF_FFF0;
pub(super) const MAX_GROW_PAGES_I64: i64 = 65_535;
pub(super) const DEFAULT_IPC_PORT_ID: i32 = 3;
pub(super) const GLOBAL_HEAP_PTR: u32 = 0;
pub(super) const GLOBAL_SLOB_STEPS: u32 = 1;
pub(super) const GLOBAL_SLOB_ACTIVE: u32 = 2;
pub(super) const RESERVED_GLOBAL_COUNT: u32 = 3;
pub(super) const CLOSURE_FN_PREFIX: &str = "__hr_closure_";
pub(super) const MIR_MAIN_FN_NAME: &str = "__hr_main";
pub(super) const COMPAT_START_EXPORT: &str = "_start";
pub(super) const ARENA_PTR_EXPORT: &str = "__hr_arena_ptr";

/// Storage representation of a module-level Wasm global.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WasmGlobalRepr {
    I32Signed,
    I32Unsigned,
    I64,
    F64,
}

/// Constant initializer for a module-level Wasm global.
#[derive(Clone, Copy)]
pub(super) enum WasmGlobalInit {
    I32(i32),
    I64(i64),
    F64(f64),
}

/// Metadata for a user/module Wasm global emitted in Section 6.
#[derive(Clone, Copy)]
pub(super) struct WasmGlobalEntry {
    pub(super) idx: u32,
    pub(super) repr: WasmGlobalRepr,
    pub(super) mutable: bool,
    pub(super) init: WasmGlobalInit,
}

pub(super) fn push_u32_leb(out: &mut Vec<u8>, mut v: u32) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

pub(super) fn push_i32_leb(out: &mut Vec<u8>, mut v: i32) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

pub(super) fn push_i64_leb(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        let done = (v == 0 && (byte & 0x40) == 0) || (v == -1 && (byte & 0x40) != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done {
            break;
        }
    }
}

pub(super) fn push_str(out: &mut Vec<u8>, s: &str) {
    push_u32_leb(out, s.len() as u32);
    out.extend_from_slice(s.as_bytes());
}

pub(super) fn push_section(out: &mut Vec<u8>, id: u8, body: &[u8]) {
    out.push(id);
    push_u32_leb(out, body.len() as u32);
    out.extend_from_slice(body);
}

pub(super) fn emit_u32_op(code: &mut Vec<u8>, op: u8, arg: u32) {
    code.push(op);
    push_u32_leb(code, arg);
}

pub(super) fn emit_i32_const(code: &mut Vec<u8>, v: i32) {
    code.push(OP_I32_CONST);
    push_i32_leb(code, v);
}

pub(super) fn emit_i64_const(code: &mut Vec<u8>, v: i64) {
    code.push(OP_I64_CONST);
    push_i64_leb(code, v);
}

pub(super) fn emit_f64_const(code: &mut Vec<u8>, f: f64) {
    code.push(OP_F64_CONST);
    code.extend_from_slice(&f.to_le_bytes());
}

pub(super) fn emit_f64_bits(code: &mut Vec<u8>, f: f64) {
    emit_f64_const(code, f);
    code.push(OP_I64_REINTERPRET_F64);
}

pub(super) fn emit_normalize_int_kind(code: &mut Vec<u8>, kind: IntKind) {
    match kind {
        IntKind::U8 | IntKind::U16 | IntKind::U32 => {
            emit_i64_const(code, kind.mask_u64() as i64);
            code.push(OP_I64_AND);
        }
        IntKind::I8 | IntKind::I16 | IntKind::I32 => {
            let sh = i64::from(64 - kind.bit_width());
            emit_i64_const(code, sh);
            code.push(OP_I64_SHL);
            emit_i64_const(code, sh);
            code.push(OP_I64_SHR_S);
        }
        IntKind::U64 | IntKind::Usize => {}
    }
}

#[derive(Default)]
pub(super) struct TypePool {
    pub(super) sigs: Vec<(Vec<u8>, Vec<u8>)>,
}

impl TypePool {
    pub(super) fn intern(&mut self, params: Vec<u8>, results: Vec<u8>) -> u32 {
        if let Some(pos) = self
            .sigs
            .iter()
            .position(|(p, r)| *p == params && *r == results)
        {
            return pos as u32;
        }
        let idx = self.sigs.len() as u32;
        self.sigs.push((params, results));
        idx
    }
}

pub(super) struct StringPool {
    pub(super) bytes: Vec<u8>,
    map: BTreeMap<String, (u32, u32)>,
}

impl StringPool {
    pub(super) fn new() -> Self {
        Self {
            bytes: Vec::new(),
            map: BTreeMap::new(),
        }
    }

    pub(super) fn intern(&mut self, s: &str) -> (u32, u32) {
        if let Some(&entry) = self.map.get(s) {
            return entry;
        }
        while !self.bytes.len().is_multiple_of(8) {
            self.bytes.push(0);
        }
        let ptr = DATA_BASE_ADDR + (self.bytes.len() as u32);
        let len = s.len() as u32;
        self.bytes.extend_from_slice(s.as_bytes());
        self.bytes.push(0);
        while !self.bytes.len().is_multiple_of(8) {
            self.bytes.push(0);
        }
        self.map.insert(s.to_string(), (ptr, len));
        (ptr, len)
    }

    pub(super) fn intern_packed(&mut self, s: &str) -> i64 {
        let (ptr, len) = self.intern(s);
        ((u64::from(len) << 32) | u64::from(ptr)) as i64
    }

    pub(super) fn intern_i64_word(&mut self, word: i64) -> u32 {
        while !self.bytes.len().is_multiple_of(8) {
            self.bytes.push(0);
        }
        let ptr = DATA_BASE_ADDR + (self.bytes.len() as u32);
        self.bytes.extend_from_slice(&word.to_le_bytes());
        ptr
    }
}

pub(super) fn lower_prepared_global(
    g: &PreparedGlobal,
    idx: u32,
    mode: WasmAbiMode,
    strings: &mut StringPool,
) -> WasmGlobalEntry {
    match &g.init {
        MirConst::Float(f) => WasmGlobalEntry {
            idx,
            repr: WasmGlobalRepr::F64,
            mutable: g.mutable,
            init: WasmGlobalInit::F64(*f),
        },
        MirConst::Str(s) => {
            let packed = strings.intern_packed(s);
            WasmGlobalEntry {
                idx,
                repr: WasmGlobalRepr::I64,
                mutable: g.mutable,
                init: WasmGlobalInit::I64(packed),
            }
        }
        MirConst::SizedInt { bits, kind } => {
            let norm = kind.normalize_bits(*bits);
            if mode == WasmAbiMode::CompatI32 && kind.bit_width() <= 32 {
                if kind.is_signed() {
                    WasmGlobalEntry {
                        idx,
                        repr: WasmGlobalRepr::I32Signed,
                        mutable: g.mutable,
                        init: WasmGlobalInit::I32(norm as i32),
                    }
                } else if norm <= i32::MAX as u64 {
                    WasmGlobalEntry {
                        idx,
                        repr: WasmGlobalRepr::I32Unsigned,
                        mutable: g.mutable,
                        init: WasmGlobalInit::I32(norm as i32),
                    }
                } else {
                    WasmGlobalEntry {
                        idx,
                        repr: WasmGlobalRepr::I64,
                        mutable: g.mutable,
                        init: WasmGlobalInit::I64(norm as i64),
                    }
                }
            } else {
                WasmGlobalEntry {
                    idx,
                    repr: WasmGlobalRepr::I64,
                    mutable: g.mutable,
                    init: WasmGlobalInit::I64(norm as i64),
                }
            }
        }
        MirConst::Int(v) => {
            if mode == WasmAbiMode::CompatI32
                && (i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(v)
            {
                WasmGlobalEntry {
                    idx,
                    repr: WasmGlobalRepr::I32Signed,
                    mutable: g.mutable,
                    init: WasmGlobalInit::I32(*v as i32),
                }
            } else {
                WasmGlobalEntry {
                    idx,
                    repr: WasmGlobalRepr::I64,
                    mutable: g.mutable,
                    init: WasmGlobalInit::I64(*v),
                }
            }
        }
        MirConst::Bool(b) => {
            if mode == WasmAbiMode::CompatI32 {
                WasmGlobalEntry {
                    idx,
                    repr: WasmGlobalRepr::I32Signed,
                    mutable: g.mutable,
                    init: WasmGlobalInit::I32(i32::from(*b)),
                }
            } else {
                WasmGlobalEntry {
                    idx,
                    repr: WasmGlobalRepr::I64,
                    mutable: g.mutable,
                    init: WasmGlobalInit::I64(i64::from(*b)),
                }
            }
        }
        MirConst::Char(ch) => {
            if mode == WasmAbiMode::CompatI32 {
                WasmGlobalEntry {
                    idx,
                    repr: WasmGlobalRepr::I32Unsigned,
                    mutable: g.mutable,
                    init: WasmGlobalInit::I32(*ch as i32),
                }
            } else {
                WasmGlobalEntry {
                    idx,
                    repr: WasmGlobalRepr::I64,
                    mutable: g.mutable,
                    init: WasmGlobalInit::I64(*ch as i64),
                }
            }
        }
        MirConst::Unit | MirConst::FnRef(_) => WasmGlobalEntry {
            idx,
            repr: WasmGlobalRepr::I64,
            mutable: g.mutable,
            init: WasmGlobalInit::I64(0),
        },
    }
}
