//! GCC Frontend & Codegen Backend for HR-Lang using `libgccjit`.
//!
//! Compiles HR-Lang AST (after shared middle-end preparation: module imports,
//! algebraic optimizations, `stan` AOP weaving, and generic monomorphization)
//! directly through GCC's `libgccjit` GENERIC/GIMPLE/RTL pipeline into:
//! - Motorola 68000 (`m68k-elf`, `-mcpu=68000`) object files (`.o`) and assembly (`.s`)
//!   for Sega Mega Drive / Genesis ROMs
//! - Host native (`x86_64`) object files, assembly, executables, and in-memory JIT code

pub mod expr;
pub mod expr_calls;
pub mod expr_closures;
pub mod expr_stdlib;
pub(crate) mod fast_array;
pub mod ffi;
mod lookup;
pub mod m68k_driver;
pub mod m68k_runtime;
mod ownership;
pub mod pipeline;
pub mod runtime;
pub mod runtime_discovery;
pub(crate) mod side_quest;
pub(crate) mod sized_int;
pub mod slob;
pub mod standalone_runtime;
pub mod stmt;
#[cfg(test)]
mod tests;

use std::{
    cell::Cell,
    ffi::{CStr, CString},
    path::PathBuf,
};

pub use pipeline::*;
use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use crate::{
    ast::{types::HrType, EnumDecl, Expr, ImportDecl},
    error::{ErrorKind, HrError, HrResult},
    gcc::ffi::{
        GccJitBinaryOp, GccJitBlock, GccJitBoolOption, GccJitComparison, GccJitContext,
        GccJitField, GccJitFunction, GccJitFunctionKind, GccJitIntOption, GccJitLValue,
        GccJitParam, GccJitRValue, GccJitStruct, GccJitType, GccJitTypes, GccJitUnaryOp, LibGccJit,
    },
    middle::OwnershipState,
};

/// Optimization level for GCC compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccOptLevel {
    O0 = 0,
    O1 = 1,
    O2 = 2,
    O3 = 3,
}

/// Target architecture for GCC compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GccTargetArch {
    /// Host architecture (e.g. `x86_64-linux-gnu`).
    Native,
    /// Motorola 68000 (`m68k-elf` / Sega Mega Drive).
    M68k,
}

/// High-level value category for a `libgccjit` expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GccValKind {
    Int,
    Float,
    Bool,
    Str,
    Ptr(Option<String>),
    Struct(String),
    ResultPair,
    /// Zero-allocation inline multi-field scalar enum (`2` -> `{tag,f0,f1}`, `3` -> `{tag,f0,f1,f2}`).
    InlineEnum(u8),
    Void,
}

/// A compiled `libgccjit` rvalue paired with its type and semantic kind.
#[derive(Debug, Clone)]
pub struct GccVal {
    pub rval: *mut GccJitRValue,
    pub ty: *mut GccJitType,
    pub kind: GccValKind,
}

/// Loop target blocks for `dip` (`break`) and `ignore_previous_instructions` (`continue`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct GccLoopContext {
    pub(crate) continue_bb: *mut GccJitBlock,
    pub(crate) break_bb: *mut GccJitBlock,
    pub(crate) scope_depth: usize,
}

/// Per-scope shadow undo record restoring an outer GCC local binding without full-map clones.
#[derive(Debug, Clone)]
pub(crate) struct SavedGccBinding {
    pub(crate) name: String,
    pub(crate) prev_local: Option<*mut GccJitLValue>,
    pub(crate) prev_ty: Option<(*mut GccJitType, GccValKind)>,
    pub(crate) prev_hr_ty: Option<HrType>,
    pub(crate) prev_baggage: Option<*mut GccJitLValue>,
    pub(crate) prev_ownership: Option<OwnershipState>,
}

pub(crate) fn gcc_errors(msg: String) -> Vec<HrError> {
    vec![HrError::new(ErrorKind::Io, msg, None)]
}

/// GCC frontend state wrapping a `libgccjit` context.
pub struct GccCodegen {
    pub(crate) lib: &'static LibGccJit,
    pub(crate) ctxt: *mut GccJitContext,
    pub(crate) target: GccTargetArch,
    pub(crate) is_jit: bool,
    pub(crate) whole_program: bool,
    pub(crate) standalone_exe: bool,
    pub(crate) search_path: Option<PathBuf>,

    // Cached primitive types
    pub(crate) i64_ty: *mut GccJitType,
    pub(crate) i64_ptr_ty: *mut GccJitType,
    pub(crate) u64_ty: *mut GccJitType,
    pub(crate) i32_ty: *mut GccJitType,
    pub(crate) f64_ty: *mut GccJitType,
    pub(crate) bool_ty: *mut GccJitType,
    pub(crate) void_ty: *mut GccJitType,
    pub(crate) ptr_ty: *mut GccJitType,
    pub(crate) const_char_ptr_ty: *mut GccJitType,
    pub(crate) size_t_ty: *mut GccJitType,
    pub(crate) result_struct_ty: *mut GccJitType,
    pub(crate) result_tag_field: *mut GccJitField,
    pub(crate) result_payload_field: *mut GccJitField,
    pub(crate) int_slice_ty: *mut GccJitType,
    pub(crate) int_slice_ptr_field: *mut GccJitField,
    pub(crate) int_slice_len_field: *mut GccJitField,

    // Module-level symbol tables
    pub(crate) current_namespace: Vec<String>,
    pub(crate) module_imports: HashMap<String, Vec<ImportDecl>>,
    pub(crate) type_aliases: HashMap<String, HrType>,
    pub(crate) enums: HashMap<String, EnumDecl>,
    pub(crate) variant_by_short: HashMap<String, crate::middle::VariantLookupEntry>,
    pub(crate) enum_by_short: HashMap<String, String>,
    pub(crate) lookup_cache: crate::middle::NamespaceLookupCache,
    pub(crate) prepare_options: crate::middle::PrepareOptions,
    pub(crate) struct_defs: HashMap<String, *mut GccJitStruct>,
    pub(crate) struct_types: HashMap<String, *mut GccJitType>,
    pub(crate) struct_fields:
        HashMap<String, HashMap<String, (*mut GccJitField, *mut GccJitType, GccValKind)>>,
    pub(crate) struct_field_order:
        HashMap<String, Vec<(*mut GccJitField, *mut GccJitType, GccValKind)>>,
    pub(crate) struct_field_types: HashMap<String, HashMap<String, HrType>>,
    pub(crate) impl_methods: HashMap<String, Vec<String>>,
    pub(crate) crashout_types: HashSet<String>,

    pub(crate) functions: HashMap<String, *mut GccJitFunction>,
    pub(crate) void_return_functions: HashSet<String>,
    pub(crate) function_return_types: HashMap<String, HrType>,
    pub(crate) function_param_types: HashMap<String, Vec<(*mut GccJitType, GccValKind)>>,
    pub(crate) function_param_names: HashMap<String, Vec<String>>,
    pub(crate) function_defaults: HashMap<String, Vec<Option<Expr>>>,

    pub(crate) globals: HashMap<String, *mut GccJitLValue>,
    pub(crate) global_types: HashMap<String, (*mut GccJitType, GccValKind)>,
    pub(crate) global_hr_types: HashMap<String, HrType>,
    pub(crate) global_const_ints: HashMap<String, i64>,
    pub(crate) global_const_strs: HashMap<String, String>,

    // Per-function compilation state
    pub(crate) current_fn: Option<*mut GccJitFunction>,
    pub(crate) current_fn_ret_ty: Option<(*mut GccJitType, GccValKind, HrType)>,
    pub(crate) current_block: Option<*mut GccJitBlock>,
    pub(crate) block_terminated: bool,
    pub(crate) locals: HashMap<String, *mut GccJitLValue>,
    pub(crate) local_types: HashMap<String, (*mut GccJitType, GccValKind)>,
    pub(crate) local_hr_types: HashMap<String, HrType>,
    pub(crate) baggage_flags: HashMap<String, *mut GccJitLValue>,
    pub(crate) cond_ghosted_vars: HashSet<String>,
    pub(crate) closure_captured_vars: HashSet<String>,
    pub(crate) scope_stack: Vec<Vec<String>>,
    pub(crate) shadow_stack: Vec<Vec<SavedGccBinding>>,
    pub(crate) static_ownership: HashMap<String, OwnershipState>,
    pub(crate) loop_stack: Vec<GccLoopContext>,
    pub(crate) unique_counter: Cell<u32>,
    pub(crate) has_slob_functions: bool,
    pub(crate) function_display_names: HashMap<String, String>,
    pub(crate) current_fn_slob: Option<(String, String, u64, *mut GccJitLValue)>,
    pub(crate) cached_int_slices: HashMap<String, fast_array::CachedGccIntSlice>,
    pub(crate) loop_mut_caches: fast_array::GccLoopMutCaches,
    pub(crate) inline_enum_tys: [(*mut GccJitType, [*mut GccJitField; 4]); 2],
}

impl Drop for GccCodegen {
    fn drop(&mut self) {
        if !self.ctxt.is_null() {
            unsafe {
                (self.lib.gcc_jit_context_release)(self.ctxt);
            }
            self.ctxt = std::ptr::null_mut();
        }
    }
}

impl GccCodegen {
    /// Creates and configures a new `GccCodegen` context.
    pub fn new(opt_level: GccOptLevel, target: GccTargetArch, is_jit: bool) -> HrResult<Self> {
        Self::new_with_cpu(opt_level, target, is_jit, None)
    }

    /// Creates and configures a new `GccCodegen` context with an optional explicit `--target-cpu`.
    pub fn new_with_cpu(
        opt_level: GccOptLevel,
        target: GccTargetArch,
        is_jit: bool,
        target_cpu: Option<&str>,
    ) -> HrResult<Self> {
        let lib = LibGccJit::get()?;
        let ctxt = unsafe { (lib.gcc_jit_context_acquire)() };
        if ctxt.is_null() {
            return Err(gcc_errors(
                "Failed to acquire libgccjit context".to_string(),
            ));
        }

        unsafe {
            (lib.gcc_jit_context_set_int_option)(
                ctxt,
                GccJitIntOption::OptimizationLevel,
                opt_level as i32,
            );
            (lib.gcc_jit_context_set_bool_allow_unreachable_blocks)(ctxt, 1);
            (lib.gcc_jit_context_set_bool_option)(ctxt, GccJitBoolOption::Debuginfo, 0);
        }

        let i64_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::LongLong) };
        let u64_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::UnsignedLongLong) };
        let i32_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::Int) };
        let f64_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::Double) };
        let bool_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::Bool) };
        let void_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::Void) };
        let ptr_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::VoidPtr) };
        let const_char_ptr_ty =
            unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::ConstCharPtr) };
        let size_t_ty = unsafe { (lib.gcc_jit_context_get_type)(ctxt, GccJitTypes::SizeT) };

        let (result_struct_ty, result_tag_field, result_payload_field) =
            pipeline::make_two_field_struct(
                lib,
                ctxt,
                "__HrResultPair",
                "tag",
                i64_ty,
                "payload",
                i64_ty,
            );
        let i64_ptr_ty = unsafe { (lib.gcc_jit_type_get_pointer)(i64_ty) };
        let (int_slice_ty, int_slice_ptr_field, int_slice_len_field) =
            pipeline::make_two_field_struct(
                lib,
                ctxt,
                "__HrIntSlice",
                "ptr",
                i64_ptr_ty,
                "len",
                i64_ty,
            );

        let mut cg = Self {
            lib,
            ctxt,
            target,
            is_jit,
            whole_program: false,
            standalone_exe: false,
            search_path: None,
            i64_ty,
            i64_ptr_ty,
            u64_ty,
            i32_ty,
            f64_ty,
            bool_ty,
            void_ty,
            ptr_ty,
            const_char_ptr_ty,
            size_t_ty,
            result_struct_ty,
            result_tag_field,
            result_payload_field,
            int_slice_ty,
            int_slice_ptr_field,
            int_slice_len_field,
            current_namespace: Vec::new(),
            module_imports: HashMap::default(),
            type_aliases: HashMap::default(),
            enums: HashMap::default(),
            variant_by_short: HashMap::default(),
            enum_by_short: HashMap::default(),
            lookup_cache: crate::middle::NamespaceLookupCache::default(),
            prepare_options: crate::middle::PrepareOptions::FULL,
            struct_defs: HashMap::default(),
            struct_types: HashMap::default(),
            struct_fields: HashMap::default(),
            struct_field_order: HashMap::default(),
            struct_field_types: HashMap::default(),
            impl_methods: HashMap::default(),
            crashout_types: HashSet::default(),
            functions: HashMap::default(),
            void_return_functions: HashSet::default(),
            function_return_types: HashMap::default(),
            function_param_types: HashMap::default(),
            function_param_names: HashMap::default(),
            function_defaults: HashMap::default(),
            globals: HashMap::default(),
            global_types: HashMap::default(),
            global_hr_types: HashMap::default(),
            global_const_ints: HashMap::default(),
            global_const_strs: HashMap::default(),
            current_fn: None,
            current_fn_ret_ty: None,
            current_block: None,
            block_terminated: false,
            locals: HashMap::default(),
            local_types: HashMap::default(),
            local_hr_types: HashMap::default(),
            baggage_flags: HashMap::default(),
            cond_ghosted_vars: HashSet::default(),
            closure_captured_vars: HashSet::default(),
            scope_stack: Vec::new(),
            shadow_stack: Vec::new(),
            static_ownership: HashMap::default(),
            loop_stack: Vec::new(),
            unique_counter: Cell::new(0),
            has_slob_functions: false,
            function_display_names: HashMap::default(),
            current_fn_slob: None,
            cached_int_slices: HashMap::default(),
            loop_mut_caches: fast_array::GccLoopMutCaches::default(),
            inline_enum_tys: Self::build_inline_enum_struct_tys(lib, ctxt, i64_ty),
        };

        cg.configure_target_options(target_cpu);
        Ok(cg)
    }

    fn configure_target_options(&mut self, target_cpu: Option<&str>) {
        self.add_cmd_option("-fwrapv");
        self.add_cmd_option("-fno-strict-aliasing");
        self.add_cmd_option("-fno-semantic-interposition");
        if self.target == GccTargetArch::Native {
            match target_cpu {
                Some(cpu) if !cpu.eq_ignore_ascii_case("native") => {
                    let flag = if cfg!(target_arch = "aarch64") && !cpu.starts_with("armv") {
                        format!("-mcpu={cpu}")
                    } else {
                        format!("-march={cpu}")
                    };
                    self.add_cmd_option(&flag);
                }
                _ => {
                    if let Some(march) = crate::gcc::fast_array::detect_gcc_native_march() {
                        self.add_cmd_option(march);
                    }
                }
            }
            self.add_cmd_option("-funwind-tables");
        } else {
            self.add_cmd_option("-fno-exceptions");
        }

        if self.is_jit {
            self.add_driver_option("-lm");
            self.add_driver_option("-lpthread");
        } else {
            self.add_cmd_option("-ffunction-sections");
            self.add_cmd_option("-fdata-sections");
            self.add_driver_option("-ffunction-sections");
            self.add_driver_option("-fdata-sections");
            if self.target == GccTargetArch::M68k {
                self.add_cmd_option("-fno-pic");
                self.add_cmd_option("-fno-pie");
                self.add_driver_option("-fno-pic");
                self.add_driver_option("-fno-pie");
            }
        }

        if self.target == GccTargetArch::M68k && self.lib.is_m68k_target_lib() {
            self.add_cmd_option("-mcpu=68000");
            self.add_driver_option("-mcpu=68000");
            self.add_cmd_option("-fno-forward-propagate");
            self.add_cmd_option("-fno-late-combine-instructions");
        }
    }

    pub fn set_module_search_path(&mut self, path: PathBuf) {
        self.search_path = Some(path);
    }

    pub fn set_prepare_options(&mut self, options: crate::middle::PrepareOptions) {
        self.prepare_options = options;
    }

    pub(crate) fn c_str(&self, s: &str) -> CString {
        let cleaned: String = s.chars().filter(|&c| c != '\0').collect();
        CString::new(cleaned).unwrap_or_else(|err| {
            unreachable!("NUL bytes were stripped before CString::new: {err}")
        })
    }

    pub(crate) fn add_cmd_option(&self, opt: &str) {
        let c = self.c_str(opt);
        unsafe { (self.lib.gcc_jit_context_add_command_line_option)(self.ctxt, c.as_ptr()) };
    }

    pub(crate) fn add_driver_option(&self, opt: &str) {
        let c = self.c_str(opt);
        unsafe { (self.lib.gcc_jit_context_add_driver_option)(self.ctxt, c.as_ptr()) };
    }

    pub(crate) fn check_context_error(&self) -> HrResult<()> {
        unsafe {
            let err_ptr = (self.lib.gcc_jit_context_get_first_error)(self.ctxt);
            if !err_ptr.is_null() {
                let msg = CStr::from_ptr(err_ptr).to_string_lossy().into_owned();
                return Err(gcc_errors(format!("GCC frontend error: {msg}")));
            }
        }
        Ok(())
    }

    pub(crate) fn unique_name(&self, prefix: &str) -> String {
        let id = self.unique_counter.get();
        self.unique_counter.set(id + 1);
        format!("{prefix}_{id}")
    }

    // ── Builder primitives ─────────────────────────────────────────

    pub(crate) fn new_param(&self, ty: *mut GccJitType, name: &str) -> *mut GccJitParam {
        let c = self.c_str(name);
        unsafe {
            (self.lib.gcc_jit_context_new_param)(self.ctxt, std::ptr::null_mut(), ty, c.as_ptr())
        }
    }

    pub(crate) fn new_block(&self, func: *mut GccJitFunction, name: &str) -> *mut GccJitBlock {
        let c = self.c_str(name);
        unsafe { (self.lib.gcc_jit_function_new_block)(func, c.as_ptr()) }
    }

    pub(crate) fn new_local(
        &self,
        func: *mut GccJitFunction,
        ty: *mut GccJitType,
        name: &str,
    ) -> *mut GccJitLValue {
        let c = self.c_str(name);
        unsafe { (self.lib.gcc_jit_function_new_local)(func, std::ptr::null_mut(), ty, c.as_ptr()) }
    }

    pub(crate) fn position_at(&mut self, bb: *mut GccJitBlock) {
        self.current_block = Some(bb);
        self.block_terminated = false;
    }

    pub(crate) fn add_assign(
        &self,
        bb: *mut GccJitBlock,
        lval: *mut GccJitLValue,
        rval: *mut GccJitRValue,
    ) {
        unsafe {
            (self.lib.gcc_jit_block_add_assignment)(bb, std::ptr::null_mut(), lval, rval);
        }
    }

    pub(crate) fn emit_assign(&self, lval: *mut GccJitLValue, rval: *mut GccJitRValue) {
        if let Some(bb) = self.current_block {
            if !self.block_terminated {
                self.add_assign(bb, lval, rval);
            }
        }
    }

    pub(crate) fn end_with_jump(&self, bb: *mut GccJitBlock, target: *mut GccJitBlock) {
        unsafe {
            (self.lib.gcc_jit_block_end_with_jump)(bb, std::ptr::null_mut(), target);
        }
    }

    pub(crate) fn emit_jump(&mut self, target: *mut GccJitBlock) {
        if let Some(bb) = self.current_block {
            if !self.block_terminated {
                self.end_with_jump(bb, target);
                self.block_terminated = true;
            }
        }
    }

    pub(crate) fn end_with_conditional(
        &self,
        bb: *mut GccJitBlock,
        cond: *mut GccJitRValue,
        on_true: *mut GccJitBlock,
        on_false: *mut GccJitBlock,
    ) {
        unsafe {
            (self.lib.gcc_jit_block_end_with_conditional)(
                bb,
                std::ptr::null_mut(),
                cond,
                on_true,
                on_false,
            );
        }
    }

    pub(crate) fn emit_cond_br(
        &mut self,
        cond: *mut GccJitRValue,
        on_true: *mut GccJitBlock,
        on_false: *mut GccJitBlock,
    ) {
        if let Some(bb) = self.current_block {
            if !self.block_terminated {
                self.end_with_conditional(bb, cond, on_true, on_false);
                self.block_terminated = true;
            }
        }
    }

    pub(crate) fn end_with_return(&self, bb: *mut GccJitBlock, rval: *mut GccJitRValue) {
        unsafe {
            (self.lib.gcc_jit_block_end_with_return)(bb, std::ptr::null_mut(), rval);
        }
    }

    pub(crate) fn emit_return(&mut self, rval: *mut GccJitRValue) {
        if let Some(bb) = self.current_block {
            if !self.block_terminated {
                self.end_with_return(bb, rval);
                self.block_terminated = true;
            }
        }
    }

    pub(crate) fn lvalue_as_rvalue(&self, lval: *mut GccJitLValue) -> *mut GccJitRValue {
        unsafe { (self.lib.gcc_jit_lvalue_as_rvalue)(lval) }
    }

    pub(crate) fn lvalue_address(&self, lval: *mut GccJitLValue) -> *mut GccJitRValue {
        unsafe { (self.lib.gcc_jit_lvalue_get_address)(lval, std::ptr::null_mut()) }
    }

    pub(crate) fn const_i64(&self, v: i64) -> *mut GccJitRValue {
        unsafe {
            (self.lib.gcc_jit_context_new_rvalue_from_long)(
                self.ctxt,
                self.i64_ty,
                v as std::ffi::c_long,
            )
        }
    }

    pub(crate) fn const_bool(&self, v: bool) -> *mut GccJitRValue {
        unsafe {
            if v {
                (self.lib.gcc_jit_context_one)(self.ctxt, self.bool_ty)
            } else {
                (self.lib.gcc_jit_context_zero)(self.ctxt, self.bool_ty)
            }
        }
    }

    pub(crate) fn const_f64(&self, v: f64) -> *mut GccJitRValue {
        if v == 0.0 && v.is_sign_negative() {
            let bits = self.const_i64(v.to_bits() as i64);
            return unsafe {
                (self.lib.gcc_jit_context_new_bitcast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    bits,
                    self.f64_ty,
                )
            };
        }
        unsafe { (self.lib.gcc_jit_context_new_rvalue_from_double)(self.ctxt, self.f64_ty, v) }
    }

    pub(crate) fn const_str(&self, s: &str) -> *mut GccJitRValue {
        let c = self.c_str(s);
        unsafe { (self.lib.gcc_jit_context_new_string_literal)(self.ctxt, c.as_ptr()) }
    }

    pub(crate) fn zero_val(&self) -> GccVal {
        GccVal {
            rval: self.const_i64(0),
            ty: self.i64_ty,
            kind: GccValKind::Int,
        }
    }

    pub(crate) fn new_binary_op(
        &self,
        op: GccJitBinaryOp,
        res_ty: *mut GccJitType,
        a: *mut GccJitRValue,
        b: *mut GccJitRValue,
    ) -> *mut GccJitRValue {
        unsafe {
            (self.lib.gcc_jit_context_new_binary_op)(
                self.ctxt,
                std::ptr::null_mut(),
                op,
                res_ty,
                a,
                b,
            )
        }
    }

    pub(crate) fn new_unary_op(
        &self,
        op: GccJitUnaryOp,
        res_ty: *mut GccJitType,
        a: *mut GccJitRValue,
    ) -> *mut GccJitRValue {
        unsafe {
            (self.lib.gcc_jit_context_new_unary_op)(self.ctxt, std::ptr::null_mut(), op, res_ty, a)
        }
    }

    pub(crate) fn new_comparison(
        &self,
        op: GccJitComparison,
        a: *mut GccJitRValue,
        b: *mut GccJitRValue,
    ) -> *mut GccJitRValue {
        unsafe {
            (self.lib.gcc_jit_context_new_comparison)(self.ctxt, std::ptr::null_mut(), op, a, b)
        }
    }

    pub(crate) fn emit_call(
        &self,
        func_name: &str,
        args: &[*mut GccJitRValue],
    ) -> Result<*mut GccJitRValue, Vec<HrError>> {
        let func = *self
            .functions
            .get(func_name)
            .ok_or_else(|| gcc_errors(format!("Function '{func_name}' not declared in GCC")))?;
        let mut args_vec = args.to_vec();
        let call = unsafe {
            (self.lib.gcc_jit_context_new_call)(
                self.ctxt,
                std::ptr::null_mut(),
                func,
                args_vec.len() as i32,
                args_vec.as_mut_ptr(),
            )
        };
        if let Some(bb) = self.current_block {
            if !self.block_terminated {
                if let Some(fn_handle) = self.current_fn {
                    let ret_ty = unsafe { (self.lib.gcc_jit_rvalue_get_type)(call) };
                    let tmp = self.new_local(fn_handle, ret_ty, "call_tmp");
                    self.add_assign(bb, tmp, call);
                    return Ok(self.lvalue_as_rvalue(tmp));
                }
            }
        }
        Ok(call)
    }

    pub(crate) fn emit_void_call(
        &self,
        func_name: &str,
        args: &[*mut GccJitRValue],
    ) -> Result<(), Vec<HrError>> {
        let func = *self
            .functions
            .get(func_name)
            .ok_or_else(|| gcc_errors(format!("Function '{func_name}' not declared in GCC")))?;
        let mut args_vec = args.to_vec();
        let call = unsafe {
            (self.lib.gcc_jit_context_new_call)(
                self.ctxt,
                std::ptr::null_mut(),
                func,
                args_vec.len() as i32,
                args_vec.as_mut_ptr(),
            )
        };
        if let Some(bb) = self.current_block {
            if !self.block_terminated {
                unsafe {
                    (self.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), call);
                }
            }
        }
        Ok(())
    }

    // ── Coercions & types ──────────────────────────────────────────

    pub(crate) fn hr_type_to_gcc(&self, ty: &HrType) -> (*mut GccJitType, GccValKind) {
        self.hr_type_to_gcc_bounded(ty, 0)
    }

    fn hr_type_to_gcc_bounded(&self, ty: &HrType, depth: usize) -> (*mut GccJitType, GccValKind) {
        const MAX_GCC_ALIAS_DEPTH: usize = 32;
        if depth >= MAX_GCC_ALIAS_DEPTH {
            return (self.i64_ty, GccValKind::Int);
        }
        if let HrType::Named(name) = ty {
            if let Some(aliased) = self.type_aliases.get(name) {
                return self.hr_type_to_gcc_bounded(aliased, depth + 1);
            }
            if self.is_enum(name) {
                if let Some(arity @ (2 | 3)) = self.inline_scalar_enum_arity(name) {
                    return (
                        self.inline_enum_tys[(arity - 2) as usize].0,
                        GccValKind::InlineEnum(arity),
                    );
                }
                return (self.result_struct_ty, GccValKind::ResultPair);
            }
            if let Some(q) = self.lookup_struct_name(name) {
                if let Some(&sty) = self.struct_types.get(&q) {
                    return (sty, GccValKind::Struct(q));
                }
            }
        }
        match ty {
            HrType::Int | HrType::Char | HrType::Void => (self.i64_ty, GccValKind::Int),
            HrType::Float => (self.f64_ty, GccValKind::Float),
            HrType::Bool => (self.bool_ty, GccValKind::Bool),
            HrType::Str => (self.const_char_ptr_ty, GccValKind::Str),
            HrType::Option(_) | HrType::Result(_, _) => {
                (self.result_struct_ty, GccValKind::ResultPair)
            }
            HrType::Generic(name, _) if name == "Option" || name == "Result" => {
                (self.result_struct_ty, GccValKind::ResultPair)
            }
            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                let (ity, ikind) = self.hr_type_to_gcc_bounded(inner, depth + 1);
                let ptr_ty = unsafe { (self.lib.gcc_jit_type_get_pointer)(ity) };
                let inner_struct = match ikind {
                    GccValKind::Struct(s) => Some(s),
                    _ => None,
                };
                (ptr_ty, GccValKind::Ptr(inner_struct))
            }
            _ => (self.i64_ty, GccValKind::Int),
        }
    }

    pub(crate) fn default_rvalue_for_type(
        &self,
        ty: *mut GccJitType,
        kind: &GccValKind,
    ) -> *mut GccJitRValue {
        match kind {
            GccValKind::Float => self.const_f64(0.0),
            GccValKind::Bool => self.const_bool(false),
            GccValKind::Str | GccValKind::Ptr(_) => unsafe {
                (self.lib.gcc_jit_context_null)(self.ctxt, ty)
            },
            GccValKind::ResultPair => {
                if let Some(func) = self.current_fn {
                    self.make_result_pair(self.const_i64(0), self.const_i64(0), func)
                        .rval
                } else {
                    self.const_i64(0)
                }
            }
            GccValKind::InlineEnum(arity) => self.current_fn.map_or_else(
                || self.const_i64(0),
                |f| self.zero_inline_enum_rval(*arity, f),
            ),
            GccValKind::Struct(sname) => {
                if let Some(func) = self.current_fn {
                    let tmp = self.new_local(func, ty, &self.unique_name("zero_struct"));
                    self.zero_init_struct_lval(tmp, sname, 0);
                    self.lvalue_as_rvalue(tmp)
                } else {
                    self.const_i64(0)
                }
            }
            _ => self.const_i64(0),
        }
    }

    pub(crate) fn coerce_to_i64(&self, val: GccVal) -> *mut GccJitRValue {
        if val.ty == self.i64_ty {
            return val.rval;
        }
        match val.kind {
            GccValKind::Bool | GccValKind::Float | GccValKind::Int => unsafe {
                (self.lib.gcc_jit_context_new_cast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    val.rval,
                    self.i64_ty,
                )
            },
            GccValKind::ResultPair => self.extract_result_payload(&val),
            GccValKind::Struct(ref sname) => {
                let alloc_sz = self.struct_alloc_size_rval(val.ty, sname);
                self.box_aggregate_rvalue_to_i64(val.rval, val.ty, alloc_sz)
            }
            GccValKind::Str | GccValKind::Ptr(_) => unsafe {
                let as_size_t = (self.lib.gcc_jit_context_new_bitcast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    val.rval,
                    self.size_t_ty,
                );
                if self.size_t_ty == self.i64_ty {
                    as_size_t
                } else {
                    (self.lib.gcc_jit_context_new_cast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        as_size_t,
                        self.i64_ty,
                    )
                }
            },
            _ => self.const_i64(0),
        }
    }

    pub(crate) fn coerce_to_bool(&self, val: GccVal) -> *mut GccJitRValue {
        if val.ty == self.bool_ty {
            return val.rval;
        }
        let i_val = self.coerce_to_i64(val);
        self.new_comparison(GccJitComparison::Ne, i_val, self.const_i64(0))
    }

    pub(crate) fn coerce_to_f64(&self, val: GccVal) -> *mut GccJitRValue {
        if val.ty == self.f64_ty {
            return val.rval;
        }
        let i_val = self.coerce_to_i64(val);
        unsafe {
            (self.lib.gcc_jit_context_new_cast)(self.ctxt, std::ptr::null_mut(), i_val, self.f64_ty)
        }
    }

    pub(crate) fn coerce_to_str_ptr(&self, val: GccVal) -> Result<*mut GccJitRValue, Vec<HrError>> {
        match val.kind {
            GccValKind::Str => Ok(val.rval),
            GccValKind::Bool => {
                let i_val = self.coerce_to_i64(val);
                self.emit_call("hr_bool_to_str", &[i_val])
            }
            GccValKind::Float => self.emit_call("hr_float_to_str", &[val.rval]),
            GccValKind::ResultPair => {
                let tag = self.extract_result_tag(&val);
                let payload = self.extract_result_payload(&val);
                self.emit_call("hr_option_to_str", &[tag, payload])
            }
            _ => {
                let i_val = self.coerce_to_i64(val);
                self.emit_call("hr_int_to_str", &[i_val])
            }
        }
    }

    pub(crate) fn coerce_to_type(
        &self,
        val: GccVal,
        target_ty: *mut GccJitType,
        target_kind: &GccValKind,
    ) -> *mut GccJitRValue {
        if val.ty == target_ty {
            return val.rval;
        }
        if target_ty == self.result_struct_ty
            || matches!(
                target_kind,
                GccValKind::ResultPair | GccValKind::InlineEnum(_)
            )
        {
            return self.default_rvalue_for_type(target_ty, target_kind);
        }
        if matches!(target_kind, GccValKind::Struct(_)) {
            let i_val = self.coerce_to_i64(val);
            return unsafe {
                let as_size_t = if self.size_t_ty == self.i64_ty {
                    i_val
                } else {
                    (self.lib.gcc_jit_context_new_cast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        i_val,
                        self.size_t_ty,
                    )
                };
                let struct_ptr_ty = (self.lib.gcc_jit_type_get_pointer)(target_ty);
                let ptr_rval = (self.lib.gcc_jit_context_new_bitcast)(
                    self.ctxt,
                    std::ptr::null_mut(),
                    as_size_t,
                    struct_ptr_ty,
                );
                let deref_lval =
                    (self.lib.gcc_jit_rvalue_dereference)(ptr_rval, std::ptr::null_mut());
                self.lvalue_as_rvalue(deref_lval)
            };
        }
        if target_ty == self.i64_ty || *target_kind == GccValKind::Int {
            return self.coerce_to_i64(val);
        }
        if target_ty == self.bool_ty || *target_kind == GccValKind::Bool {
            return self.coerce_to_bool(val);
        }
        if target_ty == self.f64_ty || *target_kind == GccValKind::Float {
            return self.coerce_to_f64(val);
        }
        if matches!(target_kind, GccValKind::Str | GccValKind::Ptr(_)) {
            if matches!(val.kind, GccValKind::Str | GccValKind::Ptr(_)) {
                return unsafe {
                    (self.lib.gcc_jit_context_new_cast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        val.rval,
                        target_ty,
                    )
                };
            } else {
                let i_val = self.coerce_to_i64(val);
                return unsafe {
                    let as_size_t = if self.size_t_ty == self.i64_ty {
                        i_val
                    } else {
                        (self.lib.gcc_jit_context_new_cast)(
                            self.ctxt,
                            std::ptr::null_mut(),
                            i_val,
                            self.size_t_ty,
                        )
                    };
                    (self.lib.gcc_jit_context_new_bitcast)(
                        self.ctxt,
                        std::ptr::null_mut(),
                        as_size_t,
                        target_ty,
                    )
                };
            }
        }
        val.rval
    }

    pub(crate) fn make_result_pair(
        &self,
        tag: *mut GccJitRValue,
        payload: *mut GccJitRValue,
        func: *mut GccJitFunction,
    ) -> GccVal {
        let tmp_name = self.unique_name("res_pair");
        let tmp = self.new_local(func, self.result_struct_ty, &tmp_name);
        let tag_lval = unsafe {
            (self.lib.gcc_jit_lvalue_access_field)(tmp, std::ptr::null_mut(), self.result_tag_field)
        };
        let payload_lval = unsafe {
            (self.lib.gcc_jit_lvalue_access_field)(
                tmp,
                std::ptr::null_mut(),
                self.result_payload_field,
            )
        };
        self.emit_assign(tag_lval, tag);
        self.emit_assign(payload_lval, payload);
        GccVal {
            rval: self.lvalue_as_rvalue(tmp),
            ty: self.result_struct_ty,
            kind: GccValKind::ResultPair,
        }
    }

    pub(crate) fn extract_result_tag(&self, val: &GccVal) -> *mut GccJitRValue {
        match val.kind {
            GccValKind::ResultPair => unsafe {
                (self.lib.gcc_jit_rvalue_access_field)(
                    val.rval,
                    std::ptr::null_mut(),
                    self.result_tag_field,
                )
            },
            GccValKind::InlineEnum(arity @ (2 | 3)) => {
                self.extract_inline_enum_slot(val.rval, arity, 0)
            }
            _ => self.coerce_to_i64(val.clone()),
        }
    }

    pub(crate) fn extract_result_payload(&self, val: &GccVal) -> *mut GccJitRValue {
        if val.kind == GccValKind::ResultPair {
            unsafe {
                (self.lib.gcc_jit_rvalue_access_field)(
                    val.rval,
                    std::ptr::null_mut(),
                    self.result_payload_field,
                )
            }
        } else {
            self.coerce_to_i64(val.clone())
        }
    }

    pub(crate) fn check_and_emit_call_arg_ghosting(&mut self, expr: &Expr) {
        if let Expr::Ident { name, .. } = expr {
            let resolved = self.resolve_var_name(name);
            let is_crashout = self.local_hr_types.get(&resolved).is_some_and(
                |ty| matches!(ty, HrType::Named(s) if self.crashout_types.contains(s)),
            );
            if is_crashout {
                self.check_and_emit_move_ghosting(expr);
            }
        }
    }

    pub(crate) fn infer_var_ownership(&self, hr_ty: &HrType, value: &Expr) -> OwnershipState {
        if let Expr::Ident { name, .. } = value {
            let resolved = self.resolve_var_name(name);
            if !self.locals.contains_key(&resolved) && self.globals.contains_key(&resolved) {
                return OwnershipState::Ghosted;
            }
            if self.baggage_flags.contains_key(&resolved) {
                return OwnershipState::Owned;
            }
            return match self.static_ownership.get(&resolved).cloned() {
                Some(state) => state,
                None => OwnershipState::Owned,
            };
        }
        if matches!(
            crate::gcc::expr_stdlib::resolve_gcc_alias(self, hr_ty.clone()),
            HrType::Str
        ) {
            if self.functions.contains_key("hr_str_free") {
                crate::gcc::runtime::infer_ownership(value)
            } else {
                OwnershipState::Ghosted
            }
        } else {
            OwnershipState::Owned
        }
    }

    pub(crate) fn check_and_emit_move_ghosting(&mut self, expr: &Expr) {
        if let Expr::Ident { name, .. } = expr {
            let resolved = self.resolve_var_name(name);
            if let Some(ty) = self.local_hr_types.get(&resolved) {
                if !crate::middle::has_plot_armor(ty) {
                    self.static_ownership
                        .insert(resolved.clone(), OwnershipState::Ghosted);
                    if let Some(&flag) = self.baggage_flags.get(&resolved) {
                        self.emit_assign(flag, self.const_bool(false));
                    }
                }
            }
        }
    }

    pub(crate) fn declare_imported_fn(
        &mut self,
        name: &str,
        ret_ty: *mut GccJitType,
        params: &[(&str, *mut GccJitType)],
        ret_hr: HrType,
    ) {
        if self.functions.contains_key(name) {
            return;
        }
        let mut param_ptrs = Vec::with_capacity(params.len());
        let mut param_meta = Vec::with_capacity(params.len());
        for &(pname, pty) in params {
            param_ptrs.push(self.new_param(pty, pname));
            let pkind = if pty == self.const_char_ptr_ty {
                GccValKind::Str
            } else if pty == self.ptr_ty {
                GccValKind::Ptr(None)
            } else if pty == self.f64_ty {
                GccValKind::Float
            } else if pty == self.bool_ty {
                GccValKind::Bool
            } else {
                GccValKind::Int
            };
            param_meta.push((pty, pkind));
        }

        let func = unsafe {
            let c_name = self.c_str(name);
            (self.lib.gcc_jit_context_new_function)(
                self.ctxt,
                std::ptr::null_mut(),
                GccJitFunctionKind::Imported,
                ret_ty,
                c_name.as_ptr(),
                param_ptrs.len() as i32,
                param_ptrs.as_mut_ptr(),
                0,
            )
        };
        if ret_ty == self.void_ty {
            self.void_return_functions.insert(name.to_string());
        }
        self.functions.insert(name.to_string(), func);
        self.function_return_types.insert(name.to_string(), ret_hr);
        self.function_param_types
            .insert(name.to_string(), param_meta);
    }
}
