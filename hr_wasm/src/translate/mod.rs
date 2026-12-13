//! WebAssembly to Cranelift IR translation.
//!
//! Parses a `.wasm` binary using `wasmparser` and translates each function body
//! into Cranelift IR using `FunctionBuilder`. The resulting IR is then compiled
//! to native x86_64 or AArch64 machine code.

mod body;
mod libcalls;
mod ops;
#[cfg(test)]
mod tests;

use alloc::{string::String, vec::Vec};

use cranelift_codegen::{
    ir::{instructions::BlockArg, types, Block, TrapCode, Type, Value},
    settings::{self, Configurable},
};
use target_lexicon::triple;
use wasmparser::{
    BlockType, FuncType, FuncValidatorAllocations, Parser, Payload, ValType, ValidPayload,
    Validator, WasmFeatures,
};

/// Bytes per WebAssembly linear memory page (64 KiB).
pub const WASM_PAGE_BYTES: u64 = 65_536;
/// Maximum number of 64 KiB pages per Wasm instance (64 MiB ceiling).
pub const MAX_WASM_MEMORY_PAGES: u64 = 1024;
/// Maximum active Wasm call depth per instance before deterministic trap unwind.
pub const MAX_CALL_DEPTH: u32 = 512;

/// Allowed WebAssembly `import.module` namespace for a registered [`HostFunc`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportModule {
    /// Standard WASI Preview 1 / legacy namespaces (`"wasi_snapshot_preview1"`, `"wasi_unstable"`, `"env"`).
    WasiPreview1,
    /// WASI Preview 3 package prefix (e.g. `"wasi:sockets"`), also callable via WASI Preview 1 / `"env"`.
    WasiNamespace(&'static str),
    /// Exact custom module namespace (e.g. `"host"`).
    Exact(&'static str),
}

impl ImportModule {
    /// Returns `true` when `import_module` is authorized to bind this host function.
    pub fn matches(self, import_module: &str) -> bool {
        match self {
            Self::WasiPreview1 => is_core_wasi_or_env_module(import_module),
            Self::WasiNamespace(prefix) => {
                is_core_wasi_or_env_module(import_module)
                    || matches_wasi_package_prefix(import_module, prefix)
            }
            Self::Exact(expected) => import_module == expected,
        }
    }
}

#[inline]
fn is_core_wasi_or_env_module(module: &str) -> bool {
    matches!(module, "wasi_snapshot_preview1" | "wasi_unstable" | "env")
}

#[inline]
fn matches_wasi_package_prefix(module: &str, prefix: &str) -> bool {
    let Some(rest) = module.strip_prefix(prefix) else {
        return false;
    };
    rest.is_empty() || rest.starts_with('/') || rest.starts_with('@')
}

#[inline]
fn is_valid_any_wasi_namespace(module: &str) -> bool {
    let Some(rest) = module.strip_prefix("wasi:") else {
        return false;
    };
    !rest.is_empty()
        && rest.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'/' | b'@' | b'.' | b'+')
        })
}

/// Validated ABI return signature of a 0-parameter WebAssembly entry function.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryReturnKind {
    Void,
    I32,
    I64,
}

/// A host function that the WASI shim (or other host) provides.
#[derive(Clone)]
pub struct HostFunc {
    /// Authorized WebAssembly import module namespace.
    pub module: ImportModule,
    /// Name (e.g. "fd_write")
    pub name: &'static str,
    /// Native function pointer address
    pub addr: u64,
    /// Wasm-level type signature
    pub params: Vec<ValType>,
    pub results: Vec<ValType>,
}

/// Compiled wasm module ready for execution.
pub struct CompiledModule {
    /// Raw native machine code
    pub code: Vec<u8>,
    /// Offset of the entry point within `code`
    pub entry_offset: usize,
    /// True if the module has a valid callable 0-arg integer/void entry point
    pub has_valid_entry: bool,
    /// Validated ABI return kind of the entry function
    pub entry_return_kind: EntryReturnKind,
    /// Optional rejection reason when a candidate entry point has an invalid ABI (e.g. float/multi-value)
    pub entry_error: Option<&'static str>,
    /// Optional Wasm `StartSection` function index (`() -> ()`) to run on instantiation
    pub start_func_idx: Option<u32>,
    /// True when `entry_offset` mirrors `start_func_idx` solely because no separate entry exists
    pub entry_is_start_only: bool,
    /// Required linear memory size in bytes (initial)
    pub memory_min_bytes: u64,
    /// Maximum allowed linear memory pages (capped to `MAX_WASM_MEMORY_PAGES`)
    pub memory_max_pages: u64,
    /// Initial values of globals: (index, value, type_id)
    pub initial_globals: Vec<(usize, u64, u8)>,
    /// Table initializers: (slot_index, func_index, canonical_type_index)
    pub initial_table: Vec<(usize, usize, u32)>,
    /// Function absolute addresses (mapped by function index)
    pub func_addrs: Vec<u64>,
    /// Active data segments: (memory_offset, data_bytes)
    pub data_segments: Vec<(u64, Vec<u8>)>,
    /// Map of exported function names to function indices
    pub export_map: Vec<(String, u32)>,
}

impl CompiledModule {
    /// Look up the absolute address of an exported function by name.
    pub fn get_export_func_addr(&self, name: &str) -> Option<u64> {
        self.export_map
            .iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, idx)| self.func_addrs.get(*idx as usize).copied())
    }
}

/// Max number of global variables supported by the Wasm JIT.
pub const WASM_GLOBALS_LIMIT: usize = 256;
/// Global variables storage for JIT-compiled wasm modules.
pub static mut WASM_GLOBALS: [u64; WASM_GLOBALS_LIMIT] = [0; WASM_GLOBALS_LIMIT];
/// Types of the global variables (0=I32, 1=I64, 2=F32, 3=F64).
pub static mut WASM_GLOBAL_TYPES: [u8; WASM_GLOBALS_LIMIT] = [0; WASM_GLOBALS_LIMIT];

/// Max number of table slots supported by the Wasm JIT.
pub const WASM_TABLE_LIMIT: usize = 1024;
/// Function pointers table for call_indirect.
pub static mut WASM_TABLE: [u64; WASM_TABLE_LIMIT] = [0; WASM_TABLE_LIMIT];
/// Canonical type signature indices table for call_indirect validation.
pub static mut WASM_TABLE_TYPES: [u32; WASM_TABLE_LIMIT] = [0; WASM_TABLE_LIMIT];

/// Max number of functions (imports + defined) supported by the Wasm JIT.
pub const WASM_FUNC_ADDRS_LIMIT: usize = 2048;
/// Function address table populated after compilation.
/// Direct calls load the target address from this table at runtime,
/// which allows forward calls to functions not yet compiled.
pub static mut WASM_FUNC_ADDRS: [u64; WASM_FUNC_ADDRS_LIMIT] = [0; WASM_FUNC_ADDRS_LIMIT];

/// Returns the static function-address dispatch table address (`WASM_FUNC_ADDRS`).
///
/// Always returns `'static` storage guarded by the runtime execution lock and saved/restored by
/// `ActiveTaskGuard`, never baking transient stack `TaskContext` addresses into JIT code.
pub fn get_active_func_addrs_ptr() -> u64 {
    core::ptr::addr_of!(WASM_FUNC_ADDRS) as u64
}

/// Active WASM instance memory size in 64KB pages.
pub static mut ACTIVE_MEM_PAGES: u32 = 0;
/// Max number of pages allowed for the active WASM instance (64MB ceiling).
pub static mut ACTIVE_MEM_MAX_PAGES: u32 = MAX_WASM_MEMORY_PAGES as u32;
/// Serialized call/frame-budget counter for the active Wasm instance (saved/restored on nesting).
pub static mut WASM_CALL_DEPTH: u32 = 0;

/// Returns the `'static` call-depth budget counter address (`WASM_CALL_DEPTH`), never baking
/// stack-local `TaskContext` pointers into compiled machine code.
pub fn get_active_call_depth_ptr() -> u64 {
    core::ptr::addr_of_mut!(WASM_CALL_DEPTH) as u64
}

/// Custom user-defined trap codes for WASM runtime exceptions.
pub const TRAP_TABLE_OUT_OF_BOUNDS: TrapCode = TrapCode::unwrap_user(1);
pub const TRAP_INDIRECT_CALL_TO_NULL: TrapCode = TrapCode::unwrap_user(2);
pub const TRAP_BAD_SIGNATURE: TrapCode = TrapCode::unwrap_user(3);
pub const TRAP_INTEGER_DIV_BY_ZERO: TrapCode = TrapCode::unwrap_user(4);
pub const TRAP_INTEGER_OVERFLOW: TrapCode = TrapCode::unwrap_user(5);
pub const TRAP_UNREACHABLE: TrapCode = TrapCode::unwrap_user(6);
pub const TRAP_CALL_STACK_EXHAUSTED: TrapCode = TrapCode::unwrap_user(7);

/// Cold trap helper invoked when a Wasm instance reaches [`MAX_CALL_DEPTH`].
#[no_mangle]
pub extern "C" fn hr_wasm_trap_call_stack_exhausted() {
    unsafe {
        crate::runtime::raise_wasm_trap(crate::runtime::WasmTrapKind::CallStackExhausted);
    }
}

/// Bounds-checked bulk `memory.fill` runtime helper.
///
/// Returns `0` on success, or raises an out-of-bounds memory trap (returning `1` if no
/// `run_wasm` recovery buffer is armed so the caller's `trapnz` triggers immediately).
///
/// # Safety
/// `memory_base` must point to the start of the active Wasm linear memory mapping spanning at
/// least `ACTIVE_MEM_PAGES * WASM_PAGE_BYTES` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_memory_fill(
    memory_base: u64,
    dest: u32,
    val: u32,
    len: u32,
) -> i32 {
    let mem_bytes = (ACTIVE_MEM_PAGES as u64) * WASM_PAGE_BYTES;
    let end = (dest as u64) + (len as u64);
    if end > mem_bytes {
        crate::runtime::raise_wasm_trap(crate::runtime::WasmTrapKind::OutOfBoundsMemory);
        return 1;
    }
    if len > 0 && memory_base != 0 {
        let dst_ptr = (memory_base + dest as u64) as *mut u8;
        core::ptr::write_bytes(dst_ptr, val as u8, len as usize);
    }
    0
}

/// Bounds-checked, overlap-safe (`memmove`) bulk `memory.copy` runtime helper.
///
/// Returns `0` on success, or raises an out-of-bounds memory trap (returning `1` if no
/// `run_wasm` recovery buffer is armed so the caller's `trapnz` triggers immediately).
///
/// # Safety
/// `memory_base` must point to the start of the active Wasm linear memory mapping spanning at
/// least `ACTIVE_MEM_PAGES * WASM_PAGE_BYTES` readable and writable bytes.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_memory_copy(
    memory_base: u64,
    dest: u32,
    src: u32,
    len: u32,
) -> i32 {
    let mem_bytes = (ACTIVE_MEM_PAGES as u64) * WASM_PAGE_BYTES;
    let dest_end = (dest as u64) + (len as u64);
    let src_end = (src as u64) + (len as u64);
    if dest_end > mem_bytes || src_end > mem_bytes {
        crate::runtime::raise_wasm_trap(crate::runtime::WasmTrapKind::OutOfBoundsMemory);
        return 1;
    }
    if len > 0 && dest != src && memory_base != 0 {
        let src_ptr = (memory_base + src as u64) as *const u8;
        let dst_ptr = (memory_base + dest as u64) as *mut u8;
        core::ptr::copy(src_ptr, dst_ptr, len as usize);
    }
    0
}

#[no_mangle]
pub extern "C" fn hr_wasm_memory_size() -> i32 {
    unsafe { ACTIVE_MEM_PAGES as i32 }
}

#[no_mangle]
pub extern "C" fn hr_wasm_memory_grow(delta: i32) -> i32 {
    unsafe {
        if delta < 0 {
            return -1;
        }
        let old = ACTIVE_MEM_PAGES;
        let Some(new_pages) = old.checked_add(delta as u32) else {
            return -1;
        };
        if new_pages > ACTIVE_MEM_MAX_PAGES {
            return -1;
        }
        let old_bytes = (old as u64) * WASM_PAGE_BYTES;
        let new_bytes = (new_pages as u64) * WASM_PAGE_BYTES;

        let task_ctx = crate::runtime::get_active_task_context();
        let wasi_ctx_ptr = if !task_ctx.is_null() && !(*task_ctx).wasi_ctx.is_null() {
            (*task_ctx).wasi_ctx
        } else {
            crate::wasi::get_wasi_ctx_raw()
        };

        if !wasi_ctx_ptr.is_null() {
            let mem_base = (*wasi_ctx_ptr).memory_base;
            if delta > 0 && mem_base != 0 {
                let zero_ptr = (mem_base + old_bytes) as *mut u8;
                core::ptr::write_bytes(zero_ptr, 0, (new_bytes - old_bytes) as usize);
            }
            (*wasi_ctx_ptr).memory_size = new_bytes.min(crate::wasi::MAX_WASI_MEMORY_BYTES);
        }

        ACTIVE_MEM_PAGES = new_pages;
        core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
        old as i32
    }
}

#[cold]
#[inline(never)]
pub(super) fn log_compile_err<E: core::fmt::Debug>(msg: &'static str, err: E) -> &'static str {
    let detail = alloc::format!("[WASM-CC] {msg}: {err:?}\n");
    crate::platform::debug(detail.as_bytes());
    msg
}

/// Evaluate a constant expression to extract its initial value without touching global state.
fn eval_const_expr(
    expr: &wasmparser::ConstExpr<'_>,
    global_vals: &[u64],
) -> Result<u64, &'static str> {
    let mut reader = expr.get_operators_reader();
    let op = reader
        .read()
        .map_err(|err| log_compile_err("failed to read const expr op", err))?;
    match op {
        wasmparser::Operator::I32Const { value } => Ok(value as u32 as u64),
        wasmparser::Operator::I64Const { value } => Ok(value as u64),
        wasmparser::Operator::F32Const { value } => Ok(value.bits() as u64),
        wasmparser::Operator::F64Const { value } => Ok(value.bits()),
        wasmparser::Operator::RefNull { .. } => Ok(0),
        wasmparser::Operator::RefFunc { function_index } => Ok(function_index as u64),
        wasmparser::Operator::GlobalGet { global_index } => {
            let idx = global_index as usize;
            global_vals
                .get(idx)
                .copied()
                .ok_or("global index out of bounds in const expr")
        }
        _ => {
            crate::platform::debug(b"[WASM-CC] unsupported init_expr operator\n");
            Err("unsupported init_expr operator in global")
        }
    }
}

/// Convert a wasm `ValType` to a Cranelift `Type`.
pub(super) fn wasm_ty(vt: ValType) -> Type {
    match vt {
        ValType::I32 => types::I32,
        ValType::I64 => types::I64,
        ValType::F32 => types::F32,
        ValType::F64 => types::F64,
        _ => types::I64, // funcref/externref -> pointer-sized
    }
}

/// Map `type_idx` to the lowest index in `func_types` with an identical signature
/// so structural signature checks in `call_indirect` work across duplicate types.
pub(super) fn canonical_sig_index(type_idx: u32, func_types: &[FuncType]) -> u32 {
    let Some(target) = func_types.get(type_idx as usize) else {
        return type_idx;
    };
    func_types
        .iter()
        .position(|ft| ft == target)
        .map_or(type_idx, |pos| pos as u32)
}

/// Create the Cranelift ISA for the current target architecture.
fn make_isa() -> Result<alloc::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>, &'static str> {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("opt_level", "speed")
        .map_err(|err| log_compile_err("failed to set opt_level", err))?;
    flag_builder
        .set("is_pic", "false")
        .map_err(|err| log_compile_err("failed to set is_pic", err))?;
    flag_builder
        .set("enable_verifier", "true")
        .map_err(|err| log_compile_err("failed to set enable_verifier", err))?;
    flag_builder
        .set("enable_multi_ret_implicit_sret", "true")
        .map_err(|err| log_compile_err("failed to set enable_multi_ret_implicit_sret", err))?;
    let flags = settings::Flags::new(flag_builder);

    #[cfg(target_arch = "x86_64")]
    let triple_str = "x86_64-unknown-none";
    #[cfg(target_arch = "aarch64")]
    let triple_str = "aarch64-unknown-none";
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    compile_error!("unsupported target architecture for WASM JIT");

    let isa_builder = cranelift_codegen::isa::lookup(triple!(triple_str))
        .map_err(|err| log_compile_err("ISA not available for target architecture", err))?;

    isa_builder
        .finish(flags)
        .map_err(|err| log_compile_err("failed to finish ISA", err))
}

/// State for translating control flow — tracks blocks and entry stack heights
/// for WebAssembly structured control flow.
#[derive(Clone)]
pub(super) enum ControlFrame {
    Block {
        exit: Block,
        result_types: Vec<ValType>,
        stack_len: usize,
    },
    Loop {
        header: Block,
        exit: Block,
        result_types: Vec<ValType>,
        stack_len: usize,
    },
    If {
        exit: Block,
        else_block: Block,
        has_else: bool,
        result_types: Vec<ValType>,
        stack_len: usize,
    },
}

impl ControlFrame {
    /// Block targeted when a `br` / `br_if` / `br_table` jumps to this frame.
    pub(super) fn br_target(&self) -> Block {
        match self {
            ControlFrame::Block { exit, .. } => *exit,
            ControlFrame::Loop { header, .. } => *header,
            ControlFrame::If { exit, .. } => *exit,
        }
    }

    /// Merge/exit block reached at `End` of this frame.
    pub(super) fn exit_block(&self) -> Block {
        match self {
            ControlFrame::Block { exit, .. }
            | ControlFrame::Loop { exit, .. }
            | ControlFrame::If { exit, .. } => *exit,
        }
    }

    /// Number of branch operand values carried by a branch targeting this frame.
    pub(super) fn br_arity(&self) -> usize {
        match self {
            ControlFrame::Loop { .. } => 0,
            ControlFrame::Block { result_types, .. } | ControlFrame::If { result_types, .. } => {
                result_types.len()
            }
        }
    }

    /// Result types produced when exiting this frame.
    pub(super) fn result_types(&self) -> &[ValType] {
        match self {
            ControlFrame::Block { result_types, .. }
            | ControlFrame::Loop { result_types, .. }
            | ControlFrame::If { result_types, .. } => result_types,
        }
    }

    /// Operand stack height saved upon entering this frame.
    pub(super) fn stack_len(&self) -> usize {
        match self {
            ControlFrame::Block { stack_len, .. }
            | ControlFrame::Loop { stack_len, .. }
            | ControlFrame::If { stack_len, .. } => *stack_len,
        }
    }
}

/// Resolve block result types from a `BlockType`, rejecting unsupported block input params.
pub(super) fn resolve_block_type(
    blockty: BlockType,
    func_types: &[FuncType],
) -> Result<Vec<ValType>, &'static str> {
    match blockty {
        BlockType::Empty => Ok(Vec::new()),
        BlockType::Type(vt) => Ok(alloc::vec![vt]),
        BlockType::FuncType(idx) => {
            let ft = func_types
                .get(idx as usize)
                .ok_or("invalid block function type index")?;
            if !ft.params().is_empty() {
                return Err("parameterized multi-value blocks are not supported");
            }
            Ok(ft.results().to_vec())
        }
    }
}

fn supported_wasm_features() -> WasmFeatures {
    WasmFeatures::MUTABLE_GLOBAL
        | WasmFeatures::SATURATING_FLOAT_TO_INT
        | WasmFeatures::SIGN_EXTENSION
        | WasmFeatures::BULK_MEMORY
        | WasmFeatures::FLOATS
        | WasmFeatures::MULTI_VALUE
        | WasmFeatures::REFERENCE_TYPES
        | WasmFeatures::GC_TYPES
}

/// The wasm value stack — tracks Cranelift `Value`s corresponding to the wasm operand stack.
pub(super) struct ValueStack {
    stack: Vec<Value>,
}

impl ValueStack {
    pub(super) fn new() -> Self {
        Self { stack: Vec::new() }
    }

    pub(super) fn push(&mut self, val: Value) {
        self.stack.push(val);
    }

    pub(super) fn pop(&mut self) -> Result<Value, &'static str> {
        self.stack.pop().ok_or("value stack underflow")
    }

    pub(super) fn pop_n(&mut self, count: usize) -> Result<Vec<Value>, &'static str> {
        if self.stack.len() < count {
            return Err("value stack underflow");
        }
        let split_at = self.stack.len() - count;
        Ok(self.stack.split_off(split_at))
    }

    pub(super) fn peek(&self) -> Result<Value, &'static str> {
        self.stack.last().copied().ok_or("value stack underflow")
    }

    pub(super) fn peek_n(&self, count: usize) -> Result<Vec<Value>, &'static str> {
        let start = self
            .stack
            .len()
            .checked_sub(count)
            .ok_or("value stack underflow")?;
        Ok(self.stack[start..].to_vec())
    }

    pub(super) fn len(&self) -> usize {
        self.stack.len()
    }

    pub(super) fn truncate(&mut self, len: usize) {
        self.stack.truncate(len);
    }
}

/// Convert a slice of Cranelift `Value`s into `BlockArg`s for jump/brif.
pub(super) fn values_to_block_args(vals: &[Value]) -> Vec<BlockArg> {
    vals.iter().map(|v| BlockArg::from(*v)).collect()
}

fn encode_val_type_id(vt: ValType) -> u8 {
    match vt {
        ValType::I32 => 0,
        ValType::I64 => 1,
        ValType::F32 => 2,
        ValType::F64 => 3,
        ValType::Ref(_) => 4,
        _ => 1,
    }
}

fn lookup_func_type<'a>(
    fidx: u32,
    import_count: u32,
    import_type_indices: &[u32],
    func_types: &'a [FuncType],
    type_indices: &[u32],
) -> Option<&'a FuncType> {
    let type_idx = if fidx < import_count {
        *import_type_indices.get(fidx as usize)?
    } else {
        *type_indices.get((fidx - import_count) as usize)?
    };
    func_types.get(type_idx as usize)
}

fn validate_start_func(parsed: &ParsedWasmSections<'_>, fidx: u32) -> Result<(), &'static str> {
    let ft = lookup_func_type(
        fidx,
        parsed.import_count,
        &parsed.import_type_indices,
        &parsed.func_types,
        &parsed.type_indices,
    )
    .ok_or("start function index out of bounds")?;
    if !ft.params().is_empty() || !ft.results().is_empty() {
        return Err("wasm start function must have () -> () signature");
    }
    Ok(())
}

/// Classify a candidate 0-parameter defined entry function, rejecting float or multi-value returns.
fn classify_entry_func(
    fidx: u32,
    import_count: u32,
    func_types: &[FuncType],
    type_indices: &[u32],
) -> Result<EntryReturnKind, &'static str> {
    let body_idx = fidx
        .checked_sub(import_count)
        .ok_or("wasm entry function cannot be an imported function")?;
    let &type_idx = type_indices
        .get(body_idx as usize)
        .ok_or("wasm entry function index out of bounds")?;
    let ft = func_types
        .get(type_idx as usize)
        .ok_or("wasm entry function type out of bounds")?;
    if !ft.params().is_empty() {
        return Err("wasm entry function must take zero parameters");
    }
    match ft.results() {
        [] => Ok(EntryReturnKind::Void),
        [ValType::I32] => Ok(EntryReturnKind::I32),
        [ValType::I64] => Ok(EntryReturnKind::I64),
        [ValType::F32] | [ValType::F64] => {
            Err("wasm entry function cannot return floating-point value")
        }
        [_] => Err("wasm entry function has unsupported non-integer return type"),
        [_, _, ..] => Err("wasm entry function cannot return multiple values"),
    }
}

fn resolve_entry_plan(
    parsed: &ParsedWasmSections<'_>,
) -> (Option<u32>, EntryReturnKind, bool, Option<&'static str>) {
    if let Some(idx) = parsed.export_start {
        return match classify_entry_func(
            idx,
            parsed.import_count,
            &parsed.func_types,
            &parsed.type_indices,
        ) {
            Ok(kind) => (Some(idx), kind, false, None),
            Err(reason) => (None, EntryReturnKind::Void, false, Some(reason)),
        };
    }

    let mut first_zero_arg_err: Option<&'static str> = None;
    for (_, idx) in &parsed.export_map {
        let idx = *idx;
        if Some(idx) == parsed.start_func {
            continue;
        }
        match classify_entry_func(
            idx,
            parsed.import_count,
            &parsed.func_types,
            &parsed.type_indices,
        ) {
            Ok(kind) => return (Some(idx), kind, false, None),
            Err(reason) => {
                if reason != "wasm entry function must take zero parameters"
                    && first_zero_arg_err.is_none()
                {
                    first_zero_arg_err = Some(reason);
                }
            }
        }
    }

    if let Some(start_idx) = parsed.start_func {
        if let Some(reason) = first_zero_arg_err {
            return (None, EntryReturnKind::Void, false, Some(reason));
        }
        return (Some(start_idx), EntryReturnKind::Void, true, None);
    }

    if let Some(reason) = first_zero_arg_err {
        return (None, EntryReturnKind::Void, false, Some(reason));
    }

    if !parsed.func_bodies.is_empty() {
        let first_def = parsed.import_count;
        match classify_entry_func(
            first_def,
            parsed.import_count,
            &parsed.func_types,
            &parsed.type_indices,
        ) {
            Ok(kind) => return (Some(first_def), kind, false, None),
            Err(reason) => {
                return (None, EntryReturnKind::Void, false, Some(reason));
            }
        }
    }

    (None, EntryReturnKind::Void, false, None)
}

struct ParsedWasmSections<'a> {
    func_types: Vec<FuncType>,
    type_indices: Vec<u32>,
    import_count: u32,
    import_type_indices: Vec<u32>,
    import_modules: Vec<&'a str>,
    import_names: Vec<&'a str>,
    nonfunc_import_modules: Vec<&'a str>,
    global_types: Vec<u8>,
    global_vals: Vec<u64>,
    func_bodies: Vec<wasmparser::FunctionBody<'a>>,
    memory_min_pages: u64,
    memory_max_pages: u64,
    start_func: Option<u32>,
    export_start: Option<u32>,
    export_map: Vec<(String, u32)>,
    initial_globals: Vec<(usize, u64, u8)>,
    initial_table: Vec<(usize, usize, u32)>,
    data_segments: Vec<(u64, Vec<u8>)>,
}

impl<'a> ParsedWasmSections<'a> {
    fn new() -> Self {
        Self {
            func_types: Vec::new(),
            type_indices: Vec::new(),
            import_count: 0,
            import_type_indices: Vec::new(),
            import_modules: Vec::new(),
            import_names: Vec::new(),
            nonfunc_import_modules: Vec::new(),
            global_types: Vec::new(),
            global_vals: Vec::new(),
            func_bodies: Vec::new(),
            memory_min_pages: 1,
            memory_max_pages: MAX_WASM_MEMORY_PAGES,
            start_func: None,
            export_start: None,
            export_map: Vec::new(),
            initial_globals: Vec::new(),
            initial_table: Vec::new(),
            data_segments: Vec::new(),
        }
    }

    fn apply_element_section(
        &mut self,
        reader: wasmparser::ElementSectionReader<'a>,
    ) -> Result<(), &'static str> {
        for element in reader {
            let element = element.map_err(|err| log_compile_err("element section error", err))?;
            if let wasmparser::ElementKind::Active {
                table_index,
                offset_expr,
            } = element.kind
            {
                if matches!(table_index, Some(idx) if idx != 0) {
                    return Err("multi-table element segment not supported");
                }
                let offset = usize::try_from(eval_const_expr(&offset_expr, &self.global_vals)?)
                    .map_err(|err| log_compile_err("element segment offset overflow", err))?;
                if offset > WASM_TABLE_LIMIT {
                    return Err("element segment offset exceeds WASM_TABLE_LIMIT");
                }
                let wasmparser::ElementItems::Functions(items_reader) = element.items else {
                    return Err("element expression items are not supported");
                };
                for (i, fidx_res) in items_reader.into_iter().enumerate() {
                    let slot = offset
                        .checked_add(i)
                        .ok_or("element segment slot overflow")?;
                    if slot >= WASM_TABLE_LIMIT {
                        return Err("element segment slot exceeds WASM_TABLE_LIMIT");
                    }
                    let fidx =
                        fidx_res.map_err(|err| log_compile_err("read item error", err))? as usize;
                    let raw_type_idx = if fidx < self.import_count as usize {
                        *self
                            .import_type_indices
                            .get(fidx)
                            .ok_or("element import index out of bounds")?
                    } else {
                        *self
                            .type_indices
                            .get(fidx - self.import_count as usize)
                            .ok_or("element function index out of bounds")?
                    };
                    let canon_type_idx = canonical_sig_index(raw_type_idx, &self.func_types);
                    self.initial_table.push((slot, fidx, canon_type_idx));
                }
            } else if matches!(element.items, wasmparser::ElementItems::Expressions(_, _)) {
                return Err("element expression items are not supported");
            }
        }
        Ok(())
    }

    fn apply_import_section(
        &mut self,
        reader: wasmparser::ImportSectionReader<'a>,
    ) -> Result<(), &'static str> {
        for import in reader.into_imports() {
            let import = import.map_err(|err| log_compile_err("import section error", err))?;
            match import.ty {
                wasmparser::TypeRef::Func(type_idx) => {
                    self.import_count += 1;
                    self.import_type_indices.push(type_idx);
                    self.import_modules.push(import.module);
                    self.import_names.push(import.name);
                }
                wasmparser::TypeRef::Global(global_ty) => {
                    self.nonfunc_import_modules.push(import.module);
                    let gidx = self.global_types.len();
                    if gidx >= WASM_GLOBALS_LIMIT {
                        return Err("imported global count exceeds WASM_GLOBALS_LIMIT");
                    }
                    let ty_id = encode_val_type_id(global_ty.content_type);
                    self.global_types.push(ty_id);
                    self.global_vals.push(0);
                    self.initial_globals.push((gidx, 0, ty_id));
                }
                wasmparser::TypeRef::Memory(mem_ty) => {
                    self.nonfunc_import_modules.push(import.module);
                    self.memory_min_pages = mem_ty.initial;
                    self.memory_max_pages = mem_ty
                        .maximum
                        .map_or(MAX_WASM_MEMORY_PAGES, |m| m.min(MAX_WASM_MEMORY_PAGES));
                }
                _ => {
                    self.nonfunc_import_modules.push(import.module);
                }
            }
        }
        Ok(())
    }

    fn apply_payload(&mut self, payload: Payload<'a>) -> Result<(), &'static str> {
        match payload {
            Payload::TypeSection(reader) => {
                for rec_group in reader {
                    let rec_group =
                        rec_group.map_err(|err| log_compile_err("type section error", err))?;
                    for sub_ty in rec_group.into_types() {
                        match sub_ty.composite_type.inner {
                            wasmparser::CompositeInnerType::Func(func_ty) => {
                                self.func_types.push(func_ty);
                            }
                            _ => return Err("unsupported non-function composite type"),
                        }
                    }
                }
            }
            Payload::ImportSection(reader) => self.apply_import_section(reader)?,
            Payload::FunctionSection(reader) => {
                for type_idx in reader {
                    self.type_indices.push(
                        type_idx.map_err(|err| log_compile_err("function section error", err))?,
                    );
                }
            }
            Payload::MemorySection(reader) => {
                for memory in reader {
                    let mem_ty =
                        memory.map_err(|err| log_compile_err("memory section error", err))?;
                    self.memory_min_pages = mem_ty.initial;
                    self.memory_max_pages = mem_ty
                        .maximum
                        .map_or(MAX_WASM_MEMORY_PAGES, |m| m.min(MAX_WASM_MEMORY_PAGES));
                }
            }
            Payload::ExportSection(reader) => {
                for export in reader {
                    let export =
                        export.map_err(|err| log_compile_err("export section error", err))?;
                    if let wasmparser::ExternalKind::Func = export.kind {
                        if export.name == "_start" {
                            self.export_start = Some(export.index);
                        }
                        self.export_map
                            .push((String::from(export.name), export.index));
                    }
                }
            }
            Payload::StartSection { func, .. } => self.start_func = Some(func),
            Payload::GlobalSection(reader) => {
                for global in reader {
                    let global =
                        global.map_err(|err| log_compile_err("global section error", err))?;
                    let idx = self.global_types.len();
                    if idx >= WASM_GLOBALS_LIMIT {
                        return Err("global count exceeds WASM_GLOBALS_LIMIT");
                    }
                    let val = eval_const_expr(&global.init_expr, &self.global_vals)?;
                    let ty = encode_val_type_id(global.ty.content_type);
                    self.global_types.push(ty);
                    self.global_vals.push(val);
                    self.initial_globals.push((idx, val, ty));
                }
            }
            Payload::CodeSectionEntry(body) => self.func_bodies.push(body),
            Payload::ElementSection(reader) => self.apply_element_section(reader)?,
            Payload::DataSection(reader) => {
                for segment in reader {
                    let segment =
                        segment.map_err(|err| log_compile_err("data section error", err))?;
                    if let wasmparser::DataKind::Active { offset_expr, .. } = segment.kind {
                        let offset = eval_const_expr(&offset_expr, &self.global_vals)?;
                        self.data_segments.push((offset, segment.data.to_vec()));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn parse_and_validate_wasm(wasm_bytes: &[u8]) -> Result<ParsedWasmSections<'_>, &'static str> {
    let features = supported_wasm_features();
    let mut parser = Parser::new(0);
    parser.set_features(features);
    let mut validator = Validator::new_with_features(features);
    let mut func_validator_allocs = FuncValidatorAllocations::default();
    let mut saw_module_end = false;
    let mut parsed = ParsedWasmSections::new();

    for payload in parser.parse_all(wasm_bytes) {
        let payload = payload.map_err(|err| log_compile_err("wasm parse error", err))?;
        let valid_payload = validator
            .payload(&payload)
            .map_err(|err| log_compile_err("wasm validation error", err))?;
        match valid_payload {
            ValidPayload::Func(func_to_validate, body_to_validate) => {
                let mut func_validator = func_to_validate.into_validator(func_validator_allocs);
                func_validator
                    .validate(&body_to_validate)
                    .map_err(|err| log_compile_err("wasm function body validation error", err))?;
                func_validator_allocs = func_validator.into_allocations();
            }
            ValidPayload::End(_) => saw_module_end = true,
            ValidPayload::Parser(_) => {
                return Err("nested wasm components or modules are not supported");
            }
            ValidPayload::Ok => {}
        }
        parsed.apply_payload(payload)?;
    }

    if !saw_module_end || parsed.func_bodies.len() != parsed.type_indices.len() {
        return Err("incomplete wasm module sections");
    }
    Ok(parsed)
}

fn is_allowed_nonfunc_import_module(module: &str, host_funcs: &[HostFunc]) -> bool {
    is_core_wasi_or_env_module(module)
        || is_valid_any_wasi_namespace(module)
        || host_funcs
            .iter()
            .any(|hf| matches!(hf.module, ImportModule::Exact(m) if m == module))
}

fn resolve_and_validate_imports(
    parsed: &ParsedWasmSections<'_>,
    host_funcs: &[HostFunc],
    total_funcs: usize,
) -> Result<Vec<u64>, &'static str> {
    for &module in &parsed.nonfunc_import_modules {
        if !is_allowed_nonfunc_import_module(module, host_funcs) {
            crate::platform::debug(b"[WASM-CC] rejected import module: ");
            crate::platform::debug(module.as_bytes());
            crate::platform::debug(b"\n");
            return Err("unsupported wasm import module");
        }
    }

    let mut func_addrs: Vec<u64> = Vec::with_capacity(total_funcs);
    for i in 0..parsed.import_count as usize {
        let module = parsed
            .import_modules
            .get(i)
            .copied()
            .ok_or("missing imported module name")?;
        let name = parsed
            .import_names
            .get(i)
            .copied()
            .ok_or("missing imported function name")?;
        let type_idx = *parsed
            .import_type_indices
            .get(i)
            .ok_or("missing imported function type index")? as usize;
        let expected_ft = parsed
            .func_types
            .get(type_idx)
            .ok_or("imported function type index out of bounds")?;
        let Some(hf) = host_funcs
            .iter()
            .find(|hf| hf.name == name && hf.module.matches(module))
        else {
            if host_funcs.iter().any(|hf| hf.name == name) {
                crate::platform::debug(b"[WASM-CC] rejected import module: ");
                crate::platform::debug(module.as_bytes());
                crate::platform::debug(b"::");
                crate::platform::debug(name.as_bytes());
                crate::platform::debug(b"\n");
                return Err("unsupported wasm import module");
            }
            crate::platform::debug(b"[WASM-CC] unresolved import: ");
            crate::platform::debug(module.as_bytes());
            crate::platform::debug(b"::");
            crate::platform::debug(name.as_bytes());
            crate::platform::debug(b"\n");
            return Err("unresolved wasm host import");
        };
        if hf.addr == 0 {
            return Err("wasm host import has null address");
        }
        if expected_ft.params() != hf.params.as_slice()
            || expected_ft.results() != hf.results.as_slice()
        {
            crate::platform::debug(b"[WASM-CC] import signature mismatch: ");
            crate::platform::debug(name.as_bytes());
            crate::platform::debug(b"\n");
            return Err("wasm host import signature mismatch");
        }
        func_addrs.push(hf.addr);
    }
    Ok(func_addrs)
}

/// Compile a WebAssembly module to native machine code.
pub fn compile_wasm(
    wasm_bytes: &[u8],
    host_funcs: &[HostFunc],
    base_addr: u64,
    memory_base: u64,
) -> Result<CompiledModule, &'static str> {
    crate::platform::debug(b"[WASM-CC] enter compile_wasm\n");
    let isa = make_isa()?;
    let parsed = parse_and_validate_wasm(wasm_bytes)?;

    let total_funcs = parsed.import_count as usize + parsed.func_bodies.len();
    if total_funcs > WASM_FUNC_ADDRS_LIMIT {
        return Err("module function count exceeds WASM_FUNC_ADDRS_LIMIT");
    }
    if parsed.memory_min_pages > MAX_WASM_MEMORY_PAGES {
        return Err("wasm memory requirement exceeds 64MB ceiling (max 1024 pages)");
    }
    if let Some(start_idx) = parsed.start_func {
        validate_start_func(&parsed, start_idx)?;
    }

    let (entry_func, entry_return_kind, entry_is_start_only, entry_error) =
        resolve_entry_plan(&parsed);

    let mut func_addrs = resolve_and_validate_imports(&parsed, host_funcs, total_funcs)?;
    let mod_type_ctx = body::ModuleTypeCtx {
        all_types: &parsed.func_types,
        type_indices: &parsed.type_indices,
        import_type_indices: &parsed.import_type_indices,
        import_count: parsed.import_count,
        memory_base,
        global_types: &parsed.global_types,
    };

    let mut all_code: Vec<u8> = Vec::new();
    let mut entry_offset: usize = 0;
    for (body_idx, body_ir) in parsed.func_bodies.iter().enumerate() {
        let func_idx = parsed.import_count as usize + body_idx;
        let type_idx = *parsed
            .type_indices
            .get(body_idx)
            .ok_or("missing function type index")? as usize;
        let func_type = parsed
            .func_types
            .get(type_idx)
            .ok_or("function type index out of bounds")?;

        let func_base_addr = base_addr + all_code.len() as u64;
        func_addrs.push(func_base_addr);
        if Some(func_idx as u32) == entry_func {
            entry_offset = all_code.len();
        }
        let code =
            body::compile_function_body(body_ir, func_type, &mod_type_ctx, &*isa, func_base_addr)?;
        all_code.extend_from_slice(&code);
    }

    Ok(CompiledModule {
        code: all_code,
        entry_offset,
        has_valid_entry: entry_func.is_some(),
        entry_return_kind,
        entry_error,
        start_func_idx: parsed.start_func,
        entry_is_start_only,
        memory_min_bytes: parsed.memory_min_pages * WASM_PAGE_BYTES,
        memory_max_pages: parsed.memory_max_pages.max(parsed.memory_min_pages),
        initial_globals: parsed.initial_globals,
        initial_table: parsed.initial_table,
        func_addrs,
        data_segments: parsed.data_segments,
        export_map: parsed.export_map,
    })
}
