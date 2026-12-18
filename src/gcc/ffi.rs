//! Dynamic FFI bindings to `libgccjit.so` (`gcc_jit_*` C API).
//!
//! Dynamically loads `libgccjit` at runtime via `libc::dlopen` / `libc::dlsym`
//! so the GCC frontend works seamlessly across:
//! - Host Debian/Ubuntu systems (`/usr/lib/x86_64-linux-gnu/libgccjit.so.15`, `.so.14`, `.so.0`)
//! - The `mega` M68000 cross-compilation container (`/usr/local/lib/libgccjit.so`)
//! - Custom `HR_GCCJIT_PATH` overrides

use std::{
    ffi::{c_char, c_double, c_int, c_long, c_uint, c_ulong, c_void, CStr, CString},
    sync::OnceLock,
};

use crate::error::{ErrorKind, HrError, HrResult};

// ── Opaque libgccjit C handles ───────────────────────────────────

#[repr(C)]
pub struct GccJitContext {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitResult {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitObject {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitLocation {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitType {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitField {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitStruct {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitFunction {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitBlock {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitRValue {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitLValue {
    _priv: [u8; 0],
}

#[repr(C)]
pub struct GccJitParam {
    _priv: [u8; 0],
}

// ── libgccjit C enums ────────────────────────────────────────────

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitStrOption {
    Progname = 0,
    SpecialCharsInFuncNames = 1,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitIntOption {
    OptimizationLevel = 0,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitBoolOption {
    Debuginfo = 0,
    DumpInitialTree = 1,
    DumpInitialGimple = 2,
    DumpGeneratedCode = 3,
    DumpSummary = 4,
    DumpEverything = 5,
    SelfcheckGc = 6,
    KeepIntermediates = 7,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitOutputKind {
    Assembler = 0,
    ObjectFile = 1,
    DynamicLibrary = 2,
    Executable = 3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitTypes {
    Void = 0,
    VoidPtr = 1,
    Bool = 2,
    Char = 3,
    SignedChar = 4,
    UnsignedChar = 5,
    Short = 6,
    UnsignedShort = 7,
    Int = 8,
    UnsignedInt = 9,
    Long = 10,
    UnsignedLong = 11,
    LongLong = 12,
    UnsignedLongLong = 13,
    Float = 14,
    Double = 15,
    LongDouble = 16,
    ConstCharPtr = 17,
    SizeT = 18,
    FilePtr = 19,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitFunctionKind {
    Exported = 0,
    Internal = 1,
    Imported = 2,
    AlwaysInline = 3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitGlobalKind {
    Exported = 0,
    Internal = 1,
    Imported = 2,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitUnaryOp {
    Minus = 0,
    BitwiseNegate = 1,
    LogicalNegate = 2,
    Abs = 3,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitBinaryOp {
    Plus = 0,
    Minus = 1,
    Mult = 2,
    Divide = 3,
    Modulo = 4,
    BitwiseAnd = 5,
    BitwiseXor = 6,
    BitwiseOr = 7,
    LogicalAnd = 8,
    LogicalOr = 9,
    LShift = 10,
    RShift = 11,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccJitComparison {
    Eq = 0,
    Ne = 1,
    Lt = 2,
    Le = 3,
    Gt = 4,
    Ge = 5,
}

/// Environment variable overriding the `libgccjit.so` library path.
pub const ENV_HR_GCCJIT_PATH: &str = "HR_GCCJIT_PATH";

/// Path to the M68000 `libgccjit.so` inside the `mega` container.
pub const MEGA_M68K_LIBGCCJIT_PATH: &str = "/usr/local/lib/libgccjit.so";

/// Path to the M68000 `m68k-elf-gcc` driver inside the `mega` container.
pub const MEGA_M68K_GCC_BIN: &str = "/usr/local/bin/m68k-elf-gcc";

/// Candidate shared library paths searched when loading `libgccjit` across Linux and macOS.
const LIBGCCJIT_CANDIDATES: &[&str] = &[
    "/usr/local/lib/libgccjit.so",
    "/usr/local/lib/libgccjit.so.0",
    "/usr/lib/x86_64-linux-gnu/libgccjit.so",
    "/usr/lib/x86_64-linux-gnu/libgccjit.so.15",
    "/usr/lib/x86_64-linux-gnu/libgccjit.so.14",
    "/usr/lib/x86_64-linux-gnu/libgccjit.so.13",
    "/usr/lib/x86_64-linux-gnu/libgccjit.so.12",
    "/usr/lib/x86_64-linux-gnu/libgccjit.so.0",
    "/usr/lib/gcc/x86_64-linux-gnu/15/libgccjit.so",
    "/usr/lib/gcc/x86_64-linux-gnu/14/libgccjit.so",
    "/usr/lib/gcc/x86_64-linux-gnu/13/libgccjit.so",
    "/usr/lib/gcc/x86_64-linux-gnu/12/libgccjit.so",
    "/usr/lib/aarch64-linux-gnu/libgccjit.so",
    "/usr/lib/aarch64-linux-gnu/libgccjit.so.15",
    "/usr/lib/aarch64-linux-gnu/libgccjit.so.14",
    "/usr/lib/aarch64-linux-gnu/libgccjit.so.13",
    "/usr/lib/aarch64-linux-gnu/libgccjit.so.12",
    "/usr/lib/aarch64-linux-gnu/libgccjit.so.0",
    "/usr/lib/gcc/aarch64-linux-gnu/15/libgccjit.so",
    "/usr/lib/gcc/aarch64-linux-gnu/14/libgccjit.so",
    "/usr/lib/gcc/aarch64-linux-gnu/13/libgccjit.so",
    "/usr/lib/gcc/aarch64-linux-gnu/12/libgccjit.so",
    "/usr/lib64/libgccjit.so.0",
    "/usr/lib64/libgccjit.so",
    "/opt/homebrew/lib/gcc/current/libgccjit.0.dylib",
    "/opt/homebrew/lib/gcc/current/libgccjit.dylib",
    "/usr/local/lib/gcc/current/libgccjit.0.dylib",
    "/usr/local/lib/gcc/current/libgccjit.dylib",
    "libgccjit.so.0",
    "libgccjit.so",
    "libgccjit.0.dylib",
    "libgccjit.dylib",
];

// ── Dynamic function table ───────────────────────────────────────

pub struct LibGccJit {
    pub loaded_path: String,
    pub gcc_jit_context_acquire: unsafe extern "C" fn() -> *mut GccJitContext,
    pub gcc_jit_context_release: unsafe extern "C" fn(*mut GccJitContext),
    pub gcc_jit_context_set_str_option:
        unsafe extern "C" fn(*mut GccJitContext, GccJitStrOption, *const c_char),
    pub gcc_jit_context_set_int_option:
        unsafe extern "C" fn(*mut GccJitContext, GccJitIntOption, c_int),
    pub gcc_jit_context_set_bool_option:
        unsafe extern "C" fn(*mut GccJitContext, GccJitBoolOption, c_int),
    pub gcc_jit_context_set_bool_allow_unreachable_blocks:
        unsafe extern "C" fn(*mut GccJitContext, c_int),
    pub gcc_jit_context_add_command_line_option:
        unsafe extern "C" fn(*mut GccJitContext, *const c_char),
    pub gcc_jit_context_add_driver_option: unsafe extern "C" fn(*mut GccJitContext, *const c_char),
    pub gcc_jit_context_compile: unsafe extern "C" fn(*mut GccJitContext) -> *mut GccJitResult,
    pub gcc_jit_context_compile_to_file:
        unsafe extern "C" fn(*mut GccJitContext, GccJitOutputKind, *const c_char),
    pub gcc_jit_context_dump_to_file:
        unsafe extern "C" fn(*mut GccJitContext, *const c_char, c_int),
    pub gcc_jit_context_dump_reproducer_to_file:
        unsafe extern "C" fn(*mut GccJitContext, *const c_char),
    pub gcc_jit_context_get_first_error: unsafe extern "C" fn(*mut GccJitContext) -> *const c_char,
    pub gcc_jit_context_get_last_error: unsafe extern "C" fn(*mut GccJitContext) -> *const c_char,
    pub gcc_jit_result_get_code:
        unsafe extern "C" fn(*mut GccJitResult, *const c_char) -> *mut c_void,
    pub gcc_jit_result_get_global:
        unsafe extern "C" fn(*mut GccJitResult, *const c_char) -> *mut c_void,
    pub gcc_jit_result_release: unsafe extern "C" fn(*mut GccJitResult),
    pub gcc_jit_context_new_location: unsafe extern "C" fn(
        *mut GccJitContext,
        *const c_char,
        c_int,
        c_int,
    ) -> *mut GccJitLocation,
    pub gcc_jit_context_get_type:
        unsafe extern "C" fn(*mut GccJitContext, GccJitTypes) -> *mut GccJitType,
    pub gcc_jit_context_get_int_type:
        unsafe extern "C" fn(*mut GccJitContext, c_int, c_int) -> *mut GccJitType,
    pub gcc_jit_type_get_pointer: unsafe extern "C" fn(*mut GccJitType) -> *mut GccJitType,
    pub gcc_jit_type_get_const: unsafe extern "C" fn(*mut GccJitType) -> *mut GccJitType,
    pub gcc_jit_type_get_volatile: unsafe extern "C" fn(*mut GccJitType) -> *mut GccJitType,
    pub gcc_jit_context_new_array_type: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *mut GccJitType,
        c_ulong,
    ) -> *mut GccJitType,
    pub gcc_jit_context_new_field: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *mut GccJitType,
        *const c_char,
    ) -> *mut GccJitField,
    pub gcc_jit_context_new_struct_type: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *const c_char,
        c_int,
        *mut *mut GccJitField,
    ) -> *mut GccJitStruct,
    pub gcc_jit_context_new_opaque_struct: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *const c_char,
    ) -> *mut GccJitStruct,
    pub gcc_jit_struct_as_type: unsafe extern "C" fn(*mut GccJitStruct) -> *mut GccJitType,
    pub gcc_jit_struct_set_fields:
        unsafe extern "C" fn(*mut GccJitStruct, *mut GccJitLocation, c_int, *mut *mut GccJitField),
    pub gcc_jit_struct_get_field:
        unsafe extern "C" fn(*mut GccJitStruct, usize) -> *mut GccJitField,
    pub gcc_jit_context_new_param: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *mut GccJitType,
        *const c_char,
    ) -> *mut GccJitParam,
    pub gcc_jit_param_as_lvalue: unsafe extern "C" fn(*mut GccJitParam) -> *mut GccJitLValue,
    pub gcc_jit_param_as_rvalue: unsafe extern "C" fn(*mut GccJitParam) -> *mut GccJitRValue,
    pub gcc_jit_context_new_function: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        GccJitFunctionKind,
        *mut GccJitType,
        *const c_char,
        c_int,
        *mut *mut GccJitParam,
        c_int,
    ) -> *mut GccJitFunction,
    pub gcc_jit_function_get_param:
        unsafe extern "C" fn(*mut GccJitFunction, c_int) -> *mut GccJitParam,
    pub gcc_jit_function_new_block:
        unsafe extern "C" fn(*mut GccJitFunction, *const c_char) -> *mut GccJitBlock,
    pub gcc_jit_function_new_local: unsafe extern "C" fn(
        *mut GccJitFunction,
        *mut GccJitLocation,
        *mut GccJitType,
        *const c_char,
    ) -> *mut GccJitLValue,
    pub gcc_jit_context_new_global: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        GccJitGlobalKind,
        *mut GccJitType,
        *const c_char,
    ) -> *mut GccJitLValue,
    pub gcc_jit_global_set_initializer_rvalue:
        unsafe extern "C" fn(*mut GccJitLValue, *mut GccJitRValue) -> *mut GccJitLValue,
    pub gcc_jit_lvalue_as_rvalue: unsafe extern "C" fn(*mut GccJitLValue) -> *mut GccJitRValue,
    pub gcc_jit_lvalue_get_address:
        unsafe extern "C" fn(*mut GccJitLValue, *mut GccJitLocation) -> *mut GccJitRValue,
    pub gcc_jit_lvalue_access_field: unsafe extern "C" fn(
        *mut GccJitLValue,
        *mut GccJitLocation,
        *mut GccJitField,
    ) -> *mut GccJitLValue,
    pub gcc_jit_rvalue_access_field: unsafe extern "C" fn(
        *mut GccJitRValue,
        *mut GccJitLocation,
        *mut GccJitField,
    ) -> *mut GccJitRValue,
    pub gcc_jit_rvalue_dereference_field: unsafe extern "C" fn(
        *mut GccJitRValue,
        *mut GccJitLocation,
        *mut GccJitField,
    ) -> *mut GccJitLValue,
    pub gcc_jit_rvalue_dereference:
        unsafe extern "C" fn(*mut GccJitRValue, *mut GccJitLocation) -> *mut GccJitLValue,
    pub gcc_jit_rvalue_get_type: unsafe extern "C" fn(*mut GccJitRValue) -> *mut GccJitType,
    pub gcc_jit_context_new_rvalue_from_int:
        unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType, c_int) -> *mut GccJitRValue,
    pub gcc_jit_context_new_rvalue_from_long:
        unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType, c_long) -> *mut GccJitRValue,
    pub gcc_jit_context_new_rvalue_from_double:
        unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType, c_double) -> *mut GccJitRValue,
    pub gcc_jit_context_new_rvalue_from_ptr:
        unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType, *mut c_void) -> *mut GccJitRValue,
    pub gcc_jit_context_zero:
        unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType) -> *mut GccJitRValue,
    pub gcc_jit_context_one:
        unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType) -> *mut GccJitRValue,
    pub gcc_jit_context_null:
        unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType) -> *mut GccJitRValue,
    pub gcc_jit_context_new_string_literal:
        unsafe extern "C" fn(*mut GccJitContext, *const c_char) -> *mut GccJitRValue,
    pub gcc_jit_context_new_unary_op: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        GccJitUnaryOp,
        *mut GccJitType,
        *mut GccJitRValue,
    ) -> *mut GccJitRValue,
    pub gcc_jit_context_new_binary_op: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        GccJitBinaryOp,
        *mut GccJitType,
        *mut GccJitRValue,
        *mut GccJitRValue,
    ) -> *mut GccJitRValue,
    pub gcc_jit_context_new_comparison: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        GccJitComparison,
        *mut GccJitRValue,
        *mut GccJitRValue,
    ) -> *mut GccJitRValue,
    pub gcc_jit_context_new_call: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *mut GccJitFunction,
        c_int,
        *mut *mut GccJitRValue,
    ) -> *mut GccJitRValue,
    pub gcc_jit_context_new_cast: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *mut GccJitRValue,
        *mut GccJitType,
    ) -> *mut GccJitRValue,
    pub gcc_jit_context_new_bitcast: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *mut GccJitRValue,
        *mut GccJitType,
    ) -> *mut GccJitRValue,
    pub gcc_jit_context_new_array_access: unsafe extern "C" fn(
        *mut GccJitContext,
        *mut GccJitLocation,
        *mut GccJitRValue,
        *mut GccJitRValue,
    ) -> *mut GccJitLValue,
    pub gcc_jit_block_add_eval:
        unsafe extern "C" fn(*mut GccJitBlock, *mut GccJitLocation, *mut GccJitRValue),
    pub gcc_jit_block_add_assignment: unsafe extern "C" fn(
        *mut GccJitBlock,
        *mut GccJitLocation,
        *mut GccJitLValue,
        *mut GccJitRValue,
    ),
    pub gcc_jit_block_add_assignment_op: unsafe extern "C" fn(
        *mut GccJitBlock,
        *mut GccJitLocation,
        *mut GccJitLValue,
        GccJitBinaryOp,
        *mut GccJitRValue,
    ),
    pub gcc_jit_block_add_comment:
        unsafe extern "C" fn(*mut GccJitBlock, *mut GccJitLocation, *const c_char),
    pub gcc_jit_block_end_with_conditional: unsafe extern "C" fn(
        *mut GccJitBlock,
        *mut GccJitLocation,
        *mut GccJitRValue,
        *mut GccJitBlock,
        *mut GccJitBlock,
    ),
    pub gcc_jit_block_end_with_jump:
        unsafe extern "C" fn(*mut GccJitBlock, *mut GccJitLocation, *mut GccJitBlock),
    pub gcc_jit_block_end_with_return:
        unsafe extern "C" fn(*mut GccJitBlock, *mut GccJitLocation, *mut GccJitRValue),
    pub gcc_jit_block_end_with_void_return:
        unsafe extern "C" fn(*mut GccJitBlock, *mut GccJitLocation),
    pub gcc_jit_lvalue_set_alignment: Option<unsafe extern "C" fn(*mut GccJitLValue, c_uint)>,
    pub gcc_jit_function_get_address:
        Option<unsafe extern "C" fn(*mut GccJitFunction, *mut GccJitLocation) -> *mut GccJitRValue>,
    pub gcc_jit_context_new_sizeof:
        Option<unsafe extern "C" fn(*mut GccJitContext, *mut GccJitType) -> *mut GccJitRValue>,
}

unsafe impl Send for LibGccJit {}
unsafe impl Sync for LibGccJit {}

const RTLD_LAZY: c_int = 0x00001;
const RTLD_LOCAL: c_int = 0;

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlerror() -> *mut c_char;
}

static LIBGCCJIT_INSTANCE: OnceLock<Result<LibGccJit, String>> = OnceLock::new();

unsafe fn load_sym<T>(handle: *mut c_void, name: &str) -> Result<T, String> {
    let c_name = CString::new(name).map_err(|e| format!("Invalid symbol name {name}: {e}"))?;
    let sym = dlsym(handle, c_name.as_ptr());
    if sym.is_null() {
        let err_ptr = dlerror();
        let detail = if err_ptr.is_null() {
            "symbol not found".to_string()
        } else {
            CStr::from_ptr(err_ptr).to_string_lossy().into_owned()
        };
        return Err(format!("Missing symbol '{name}' in libgccjit: {detail}"));
    }
    Ok(std::mem::transmute_copy(&sym))
}

unsafe fn load_sym_opt<T>(handle: *mut c_void, name: &str) -> Option<T> {
    let c_name = match CString::new(name) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("warning: libgccjit symbol '{name}' contains interior NUL: {err}");
            return None;
        }
    };
    let sym = dlsym(handle, c_name.as_ptr());
    if sym.is_null() {
        None
    } else {
        Some(std::mem::transmute_copy(&sym))
    }
}

impl LibGccJit {
    /// Returns the singleton loaded `LibGccJit` instance.
    pub fn get() -> HrResult<&'static LibGccJit> {
        let res = LIBGCCJIT_INSTANCE.get_or_init(|| unsafe { Self::load_dynamic() });
        match res {
            Ok(lib) => Ok(lib),
            Err(msg) => Err(vec![HrError::new(ErrorKind::Io, msg.clone(), None)]),
        }
    }

    /// Checks whether the currently loaded `libgccjit.so` is the M68000 cross-compiler
    /// inside the `mega` toolchain container.
    pub fn is_m68k_target_lib(&self) -> bool {
        self.loaded_path.starts_with("/usr/local/lib/libgccjit")
            && std::path::Path::new(MEGA_M68K_GCC_BIN).exists()
    }

    unsafe fn load_dynamic() -> Result<LibGccJit, String> {
        let mut candidates: Vec<String> = Vec::new();
        match std::env::var(ENV_HR_GCCJIT_PATH) {
            Ok(custom) if !custom.is_empty() => candidates.push(custom),
            Ok(_) | Err(std::env::VarError::NotPresent) => {}
            Err(std::env::VarError::NotUnicode(raw)) => {
                eprintln!("warning: {ENV_HR_GCCJIT_PATH} is not valid UTF-8: {raw:?}");
            }
        }
        for &cand in LIBGCCJIT_CANDIDATES {
            candidates.push(cand.to_string());
        }

        let mut last_err = String::new();
        for path in &candidates {
            let Ok(c_path) = CString::new(path.as_str()) else {
                continue;
            };
            let handle = dlopen(c_path.as_ptr(), RTLD_LAZY | RTLD_LOCAL);
            if !handle.is_null() {
                return Self::from_handle(handle, path.clone());
            }
            let err_ptr = dlerror();
            if !err_ptr.is_null() {
                last_err = CStr::from_ptr(err_ptr).to_string_lossy().into_owned();
            }
        }

        Err(format!(
            "Could not load libgccjit.so (searched {:?}; last error: {})",
            candidates, last_err
        ))
    }

    unsafe fn from_handle(handle: *mut c_void, loaded_path: String) -> Result<LibGccJit, String> {
        Ok(LibGccJit {
            loaded_path,
            gcc_jit_context_acquire: load_sym(handle, "gcc_jit_context_acquire")?,
            gcc_jit_context_release: load_sym(handle, "gcc_jit_context_release")?,
            gcc_jit_context_set_str_option: load_sym(handle, "gcc_jit_context_set_str_option")?,
            gcc_jit_context_set_int_option: load_sym(handle, "gcc_jit_context_set_int_option")?,
            gcc_jit_context_set_bool_option: load_sym(handle, "gcc_jit_context_set_bool_option")?,
            gcc_jit_context_set_bool_allow_unreachable_blocks: load_sym(
                handle,
                "gcc_jit_context_set_bool_allow_unreachable_blocks",
            )?,
            gcc_jit_context_add_command_line_option: load_sym(
                handle,
                "gcc_jit_context_add_command_line_option",
            )?,
            gcc_jit_context_add_driver_option: load_sym(
                handle,
                "gcc_jit_context_add_driver_option",
            )?,
            gcc_jit_context_compile: load_sym(handle, "gcc_jit_context_compile")?,
            gcc_jit_context_compile_to_file: load_sym(handle, "gcc_jit_context_compile_to_file")?,
            gcc_jit_context_dump_to_file: load_sym(handle, "gcc_jit_context_dump_to_file")?,
            gcc_jit_context_dump_reproducer_to_file: load_sym(
                handle,
                "gcc_jit_context_dump_reproducer_to_file",
            )?,
            gcc_jit_context_get_first_error: load_sym(handle, "gcc_jit_context_get_first_error")?,
            gcc_jit_context_get_last_error: load_sym(handle, "gcc_jit_context_get_last_error")?,
            gcc_jit_result_get_code: load_sym(handle, "gcc_jit_result_get_code")?,
            gcc_jit_result_get_global: load_sym(handle, "gcc_jit_result_get_global")?,
            gcc_jit_result_release: load_sym(handle, "gcc_jit_result_release")?,
            gcc_jit_context_new_location: load_sym(handle, "gcc_jit_context_new_location")?,
            gcc_jit_context_get_type: load_sym(handle, "gcc_jit_context_get_type")?,
            gcc_jit_context_get_int_type: load_sym(handle, "gcc_jit_context_get_int_type")?,
            gcc_jit_type_get_pointer: load_sym(handle, "gcc_jit_type_get_pointer")?,
            gcc_jit_type_get_const: load_sym(handle, "gcc_jit_type_get_const")?,
            gcc_jit_type_get_volatile: load_sym(handle, "gcc_jit_type_get_volatile")?,
            gcc_jit_context_new_array_type: load_sym(handle, "gcc_jit_context_new_array_type")?,
            gcc_jit_context_new_field: load_sym(handle, "gcc_jit_context_new_field")?,
            gcc_jit_context_new_struct_type: load_sym(handle, "gcc_jit_context_new_struct_type")?,
            gcc_jit_context_new_opaque_struct: load_sym(
                handle,
                "gcc_jit_context_new_opaque_struct",
            )?,
            gcc_jit_struct_as_type: load_sym(handle, "gcc_jit_struct_as_type")?,
            gcc_jit_struct_set_fields: load_sym(handle, "gcc_jit_struct_set_fields")?,
            gcc_jit_struct_get_field: load_sym(handle, "gcc_jit_struct_get_field")?,
            gcc_jit_context_new_param: load_sym(handle, "gcc_jit_context_new_param")?,
            gcc_jit_param_as_lvalue: load_sym(handle, "gcc_jit_param_as_lvalue")?,
            gcc_jit_param_as_rvalue: load_sym(handle, "gcc_jit_param_as_rvalue")?,
            gcc_jit_context_new_function: load_sym(handle, "gcc_jit_context_new_function")?,
            gcc_jit_function_get_param: load_sym(handle, "gcc_jit_function_get_param")?,
            gcc_jit_function_new_block: load_sym(handle, "gcc_jit_function_new_block")?,
            gcc_jit_function_new_local: load_sym(handle, "gcc_jit_function_new_local")?,
            gcc_jit_context_new_global: load_sym(handle, "gcc_jit_context_new_global")?,
            gcc_jit_global_set_initializer_rvalue: load_sym(
                handle,
                "gcc_jit_global_set_initializer_rvalue",
            )?,
            gcc_jit_lvalue_as_rvalue: load_sym(handle, "gcc_jit_lvalue_as_rvalue")?,
            gcc_jit_lvalue_get_address: load_sym(handle, "gcc_jit_lvalue_get_address")?,
            gcc_jit_lvalue_access_field: load_sym(handle, "gcc_jit_lvalue_access_field")?,
            gcc_jit_rvalue_access_field: load_sym(handle, "gcc_jit_rvalue_access_field")?,
            gcc_jit_rvalue_dereference_field: load_sym(handle, "gcc_jit_rvalue_dereference_field")?,
            gcc_jit_rvalue_dereference: load_sym(handle, "gcc_jit_rvalue_dereference")?,
            gcc_jit_rvalue_get_type: load_sym(handle, "gcc_jit_rvalue_get_type")?,
            gcc_jit_context_new_rvalue_from_int: load_sym(
                handle,
                "gcc_jit_context_new_rvalue_from_int",
            )?,
            gcc_jit_context_new_rvalue_from_long: load_sym(
                handle,
                "gcc_jit_context_new_rvalue_from_long",
            )?,
            gcc_jit_context_new_rvalue_from_double: load_sym(
                handle,
                "gcc_jit_context_new_rvalue_from_double",
            )?,
            gcc_jit_context_new_rvalue_from_ptr: load_sym(
                handle,
                "gcc_jit_context_new_rvalue_from_ptr",
            )?,
            gcc_jit_context_zero: load_sym(handle, "gcc_jit_context_zero")?,
            gcc_jit_context_one: load_sym(handle, "gcc_jit_context_one")?,
            gcc_jit_context_null: load_sym(handle, "gcc_jit_context_null")?,
            gcc_jit_context_new_string_literal: load_sym(
                handle,
                "gcc_jit_context_new_string_literal",
            )?,
            gcc_jit_context_new_unary_op: load_sym(handle, "gcc_jit_context_new_unary_op")?,
            gcc_jit_context_new_binary_op: load_sym(handle, "gcc_jit_context_new_binary_op")?,
            gcc_jit_context_new_comparison: load_sym(handle, "gcc_jit_context_new_comparison")?,
            gcc_jit_context_new_call: load_sym(handle, "gcc_jit_context_new_call")?,
            gcc_jit_context_new_cast: load_sym(handle, "gcc_jit_context_new_cast")?,
            gcc_jit_context_new_bitcast: load_sym(handle, "gcc_jit_context_new_bitcast")?,
            gcc_jit_context_new_array_access: load_sym(handle, "gcc_jit_context_new_array_access")?,
            gcc_jit_block_add_eval: load_sym(handle, "gcc_jit_block_add_eval")?,
            gcc_jit_block_add_assignment: load_sym(handle, "gcc_jit_block_add_assignment")?,
            gcc_jit_block_add_assignment_op: load_sym(handle, "gcc_jit_block_add_assignment_op")?,
            gcc_jit_block_add_comment: load_sym(handle, "gcc_jit_block_add_comment")?,
            gcc_jit_block_end_with_conditional: load_sym(
                handle,
                "gcc_jit_block_end_with_conditional",
            )?,
            gcc_jit_block_end_with_jump: load_sym(handle, "gcc_jit_block_end_with_jump")?,
            gcc_jit_block_end_with_return: load_sym(handle, "gcc_jit_block_end_with_return")?,
            gcc_jit_block_end_with_void_return: load_sym(
                handle,
                "gcc_jit_block_end_with_void_return",
            )?,
            gcc_jit_lvalue_set_alignment: load_sym_opt(handle, "gcc_jit_lvalue_set_alignment"),
            gcc_jit_function_get_address: load_sym_opt(handle, "gcc_jit_function_get_address"),
            gcc_jit_context_new_sizeof: load_sym_opt(handle, "gcc_jit_context_new_sizeof"),
        })
    }
}
