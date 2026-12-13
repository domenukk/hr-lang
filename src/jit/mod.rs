//! Two-tier adaptive JIT compilation for hot interpreter functions.
//!
//! - **Tier 1 (`cit-jit` feature)**: `cit` + Cranelift `0.138` lowered directly from
//!   `crate::mir` into pooled `64 KiB` W^X slabs (`ExecutableSlabSlot`), verified via
//!   forward-edge CFI (`CodePointerTable` + 8-bit ABA generation), cached in a 16-shard
//!   singleflight BLAKE3 `CompileCache`, and executed in `MirOverflowMode::Checked` with exact
//!   interpreter overflow/shift/recursion parity (`~0.5–2.5 ms` compile latency).
//! - **Tier 2 (`codegen` feature)**: LLVM 21 `-O3` MCJIT with uniform
//!   `extern "C-unwind" fn(*const u64) -> u64` entry trampoline and
//!   `Codegen::checked_overflow = true` (catching `hr_jit_overflow_trap` via `catch_unwind`
//!   so hot-function promotion never silently flips overflow errors into wraparound).

pub mod callgraph;
#[cfg(feature = "cit-jit")]
pub mod cit_backend;

/// Function dispatch state tracking native JIT pointers vs interpreter fallback.
pub mod trampoline {
    use rustc_hash::FxHashMap;

    /// Execution mode for a function in the adaptive JIT dispatch table.
    #[derive(Clone, Copy)]
    pub enum DispatchMode {
        /// Function is JIT-compiled; call via this native entrypoint or CIT unit.
        Native(*const u8),
        /// Function is not JIT-compiled; execute via interpreter.
        Interpreted,
    }

    // SAFETY: Native code addresses live for the lifetime of their owning `Arc<JitCallableInner>`.
    unsafe impl Send for DispatchMode {}
    unsafe impl Sync for DispatchMode {}

    /// Dispatch table mapping function names to native or interpreted execution mode.
    #[derive(Default)]
    pub struct DispatchTable {
        entries: FxHashMap<String, DispatchMode>,
    }

    impl DispatchTable {
        pub fn new() -> Self {
            Self {
                entries: FxHashMap::default(),
            }
        }

        pub fn register_native(&mut self, name: &str, ptr: *const u8) {
            self.entries
                .insert(name.to_string(), DispatchMode::Native(ptr));
        }

        pub fn register_interpreted(&mut self, name: &str) {
            self.entries
                .insert(name.to_string(), DispatchMode::Interpreted);
        }

        pub fn lookup(&self, name: &str) -> Option<&DispatchMode> {
            self.entries.get(name)
        }
    }
}

use std::sync::Arc;

#[cfg(feature = "codegen")]
use inkwell::{
    context::Context,
    execution_engine::ExecutionEngine,
    types::BasicTypeEnum,
    values::{BasicMetadataValueEnum, BasicValueEnum},
    AddressSpace, IntPredicate, OptimizationLevel,
};
use rustc_hash::FxHashMap as HashMap;

#[cfg(feature = "codegen")]
use crate::codegen;
use crate::{
    ast::{types::HrType, FunctionDecl, Program},
    error::{ErrorKind, HrError, HrResult},
    interpreter::value::Value,
};

#[cfg(feature = "codegen")]
struct JitModule {
    engine: Option<ExecutionEngine<'static>>,
    context_ptr: *mut Context,
}

#[cfg(feature = "codegen")]
impl Drop for JitModule {
    fn drop(&mut self) {
        // Dispose `ExecutionEngine` (and its owned LLVM `Module`) strictly before `LLVMContextRef`.
        drop(self.engine.take());
        // SAFETY: `context_ptr` was created via `Box::into_raw` and no borrows outlive `engine`.
        unsafe {
            drop(Box::from_raw(self.context_ptr));
        }
    }
}

#[cfg(feature = "codegen")]
struct RawContextGuard(*mut Context);

#[cfg(feature = "codegen")]
impl Drop for RawContextGuard {
    fn drop(&mut self) {
        // SAFETY: Only runs on early-error unwind after `Codegen` and `Module` have already dropped.
        unsafe {
            drop(Box::from_raw(self.0));
        }
    }
}

#[cfg(feature = "codegen")]
// SAFETY: `JitCache` and `JitCallable` are invoked synchronously on an
// interpreter thread; `Arc<JitCallableInner>` only drops once the last caller finishes.
unsafe impl Send for JitModule {}
#[cfg(feature = "codegen")]
unsafe impl Sync for JitModule {}

enum JitBackendHandle {
    #[cfg(feature = "cit-jit")]
    Cit(cit_backend::CitCompiledProgram),
    #[cfg(feature = "codegen")]
    Llvm {
        trampoline_addr: usize,
        _module: JitModule,
    },
}

struct JitCallableInner {
    param_types: Box<[HrType]>,
    ret_type: HrType,
    all_int_ret_int: bool,
    backend: JitBackendHandle,
}

/// Cloneable, borrow-free handle to a JIT-compiled function (`cit` Tier-1 or LLVM Tier-2).
#[derive(Clone)]
pub struct JitCallable {
    inner: Arc<JitCallableInner>,
}

impl std::fmt::Debug for JitCallable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JitCallable")
            .field("arity", &self.inner.param_types.len())
            .field("all_int_ret_int", &self.inner.all_int_ret_int)
            .finish()
    }
}

/// Invokes a checked LLVM uniform trampoline and converts `JitOverflowPanic` unwinds into
/// structured `HrError::Runtime` errors matching the interpreter.
#[cfg(feature = "codegen")]
pub(crate) fn invoke_llvm_trampoline_checked(
    tramp_addr: usize,
    args_ptr: *const u64,
) -> HrResult<u64> {
    let tramp: unsafe extern "C-unwind" fn(*const u64) -> u64 =
        unsafe { std::mem::transmute(tramp_addr) };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { tramp(args_ptr) }));
    match res {
        Ok(raw) => Ok(raw),
        Err(payload) => {
            if let Some(ovf) =
                payload.downcast_ref::<codegen::expr::checked_arith::JitOverflowPanic>()
            {
                Err(vec![HrError::new(
                    ErrorKind::Runtime,
                    ovf.0.message(),
                    None,
                )])
            } else {
                std::panic::resume_unwind(payload);
            }
        }
    }
}

impl JitCallable {
    /// Marshals `args`, invokes the compiled Tier-1 `cit` or Tier-2 LLVM code, and unmarshals.
    #[inline]
    pub fn call(&self, args: &[Value]) -> HrResult<Value> {
        let param_types = &self.inner.param_types;
        let ret_type = &self.inner.ret_type;
        if args.len() != param_types.len() {
            return Err(vec![HrError::new(
                ErrorKind::Runtime,
                format!(
                    "💥 JIT call: expected {} args, got {}",
                    param_types.len(),
                    args.len()
                ),
                None,
            )]);
        }

        let raw_ret: i64 = match &self.inner.backend {
            #[cfg(feature = "cit-jit")]
            JitBackendHandle::Cit(compiled) => {
                let mut stack_buf = [0i64; 8];
                let mut heap_buf = Vec::new();
                let slice: &[i64] = if args.len() <= stack_buf.len() {
                    for (slot, (val, ty)) in stack_buf
                        .iter_mut()
                        .zip(args.iter().zip(param_types.iter()))
                    {
                        *slot = marshal_arg(val, ty)?;
                    }
                    &stack_buf[..args.len()]
                } else {
                    heap_buf.reserve(args.len());
                    for (val, ty) in args.iter().zip(param_types.iter()) {
                        heap_buf.push(marshal_arg(val, ty)?);
                    }
                    &heap_buf
                };
                cit_backend::call_checked_hot_function(compiled, slice)?
            }
            #[cfg(feature = "codegen")]
            JitBackendHandle::Llvm {
                trampoline_addr, ..
            } => {
                let raw_u64 = if args.len() <= 8 {
                    let mut stack_buf = [0u64; 8];
                    for (slot, (val, ty)) in stack_buf
                        .iter_mut()
                        .zip(args.iter().zip(param_types.iter()))
                    {
                        *slot = marshal_arg(val, ty)? as u64;
                    }
                    invoke_llvm_trampoline_checked(*trampoline_addr, stack_buf.as_ptr())?
                } else {
                    let mut heap_buf = Vec::with_capacity(args.len());
                    for (val, ty) in args.iter().zip(param_types.iter()) {
                        heap_buf.push(marshal_arg(val, ty)? as u64);
                    }
                    invoke_llvm_trampoline_checked(*trampoline_addr, heap_buf.as_ptr())?
                };
                raw_u64 as i64
            }
        };

        Ok(unmarshal_return(raw_ret, ret_type))
    }

    /// Invokes an all-`Int` -> `Int` JIT-compiled function directly on unboxed `i64` arguments
    /// without `Value::Int` boxing/unboxing, supporting both Tier-1 CIT and Tier-2 LLVM.
    #[inline(always)]
    pub fn call_int_raw(&self, args: &[i64]) -> HrResult<i64> {
        if !self.inner.all_int_ret_int || args.len() != self.inner.param_types.len() {
            return Err(vec![HrError::new(
                ErrorKind::Runtime,
                format!(
                    "💥 JIT raw int call: expected {} int args, got {}",
                    self.inner.param_types.len(),
                    args.len()
                ),
                None,
            )]);
        }
        match &self.inner.backend {
            #[cfg(feature = "cit-jit")]
            JitBackendHandle::Cit(compiled) => {
                cit_backend::call_checked_hot_function(compiled, args)
            }
            #[cfg(feature = "codegen")]
            JitBackendHandle::Llvm {
                trampoline_addr, ..
            } => {
                let raw_u64 =
                    invoke_llvm_trampoline_checked(*trampoline_addr, args.as_ptr().cast::<u64>())?;
                Ok(raw_u64 as i64)
            }
        }
    }

    /// Returns `true` if this entry is backed by the `cit` Tier-1 Cranelift backend.
    #[cfg(feature = "cit-jit")]
    #[must_use]
    pub fn is_cit_tier(&self) -> bool {
        matches!(self.inner.backend, JitBackendHandle::Cit(_))
    }
}

/// Cache of JIT-compiled functions, keyed by function name.
pub struct JitCache {
    entries: HashMap<String, JitCallable>,
    dispatch: trampoline::DispatchTable,
}

impl Default for JitCache {
    fn default() -> Self {
        Self::new()
    }
}

impl JitCache {
    /// Creates a new empty JIT cache.
    pub fn new() -> Self {
        Self {
            entries: HashMap::default(),
            dispatch: trampoline::DispatchTable::new(),
        }
    }

    /// Returns true if this function has already been compiled and cached.
    pub fn has(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// Returns a cloned [`JitCallable`] handle so callers can drop any borrow of
    /// `JitCache` before entering native code (preventing re-entrancy aliasing).
    pub fn get_callable(&self, name: &str) -> Option<JitCallable> {
        self.entries.get(name).cloned()
    }

    /// Warm-path lookup returning a cloned [`JitCallable`] for an all-`Int` -> `Int`
    /// JIT-compiled function matching `arity` (supports both Tier-1 CIT and Tier-2 LLVM).
    #[inline(always)]
    pub fn get_int_callable(&self, name: &str, arity: usize) -> Option<JitCallable> {
        let entry = self.entries.get(name)?;
        if !entry.inner.all_int_ret_int || entry.inner.param_types.len() != arity {
            return None;
        }
        Some(entry.clone())
    }

    /// Fast warm-path lookup returning the raw uniform LLVM trampoline pointer for an all-`Int`
    /// -> `Int` JIT-compiled function matching `arity` (returns `None` for CIT entries which
    /// enforce per-call forward-edge CFI verification via [`JitCallable::call_int_raw`]).
    #[inline(always)]
    pub fn get_int_trampoline(&self, name: &str, arity: usize) -> Option<usize> {
        let entry = self.entries.get(name)?;
        if !entry.inner.all_int_ret_int || entry.inner.param_types.len() != arity {
            return None;
        }
        match entry.inner.backend {
            #[cfg(feature = "codegen")]
            JitBackendHandle::Llvm {
                trampoline_addr, ..
            } => Some(trampoline_addr),
            #[cfg(feature = "cit-jit")]
            JitBackendHandle::Cit(_) => None,
        }
    }

    /// Returns true if this function was previously rejected (ineligible or compile failure).
    pub fn is_rejected(&self, name: &str) -> bool {
        matches!(
            self.dispatch.lookup(name),
            Some(trampoline::DispatchMode::Interpreted)
        )
    }

    /// Attempts to JIT-compile a function (preferring Tier-1 `cit` + Cranelift `0.138` for fast
    /// cold compile latency and falling back to checked LLVM 21 MCJIT when enabled).
    pub fn try_compile(&mut self, func: &FunctionDecl, program: &Program) -> bool {
        if self.has(&func.name) {
            return true;
        }
        if self.is_rejected(&func.name) {
            return false;
        }
        if !is_entry_point_eligible(func) {
            self.dispatch.register_interpreted(&func.name);
            return false;
        }
        let callees = callgraph::transitive_callees(&func.body, program);
        if callgraph::depends_on_stan_advice(func, &callees, program) {
            self.dispatch.register_interpreted(&func.name);
            return false;
        }

        let param_types: Box<[HrType]> = func.params.iter().map(|p| p.ty.clone()).collect();
        let ret_type = HrType::or_void(func.return_type.clone());
        let all_int_ret_int =
            param_types.iter().all(|t| *t == HrType::Int) && ret_type == HrType::Int;

        #[cfg(feature = "cit-jit")]
        {
            let minimal_prog = callgraph::build_minimal_program(func, &callees, program);
            match cit_backend::compile_checked_hot_function(&minimal_prog, &func.name) {
                Ok(compiled) => {
                    let entry = JitCallable {
                        inner: Arc::new(JitCallableInner {
                            param_types,
                            ret_type,
                            all_int_ret_int,
                            backend: JitBackendHandle::Cit(compiled),
                        }),
                    };
                    self.dispatch.register_native(&func.name, core::ptr::null());
                    self.entries.insert(func.name.clone(), entry);
                    eprintln!(
                        "🚀 CIT-JIT compiled hot function '{}' (Tier-1 Cranelift W^X) ⚡",
                        func.name
                    );
                    return true;
                }
                Err(reason) => {
                    if std::env::var_os("HR_JIT_TRACE").is_some() {
                        eprintln!(
                            "[hr-jit] CIT Tier-1 skipped '{}', trying fallback: {reason}",
                            func.name
                        );
                    }
                }
            }
        }

        #[cfg(feature = "codegen")]
        {
            match compile_function_with_callees_llvm(
                func,
                &callees,
                program,
                param_types,
                ret_type,
                all_int_ret_int,
            ) {
                Ok((entry, tramp_addr)) => {
                    self.dispatch
                        .register_native(&func.name, tramp_addr as *const u8);
                    self.entries.insert(func.name.clone(), entry);
                    eprintln!(
                        "🚀 JIT-compiled hot function '{}' (Tier-2 LLVM checked) ⚡",
                        func.name
                    );
                    return true;
                }
                Err(errs) => {
                    let msgs: Vec<String> = errs.iter().map(|e| format!("{e}")).collect();
                    eprintln!(
                        "⚠️  JIT compilation failed for '{}': {} — falling back to interpreter",
                        func.name,
                        msgs.join("; ")
                    );
                }
            }
        }

        self.dispatch.register_interpreted(&func.name);
        false
    }

    /// Calls a JIT-compiled function with interpreter `Value` arguments.
    pub fn call(&self, name: &str, args: &[Value]) -> Option<HrResult<Value>> {
        let callable = self.get_callable(name)?;
        Some(callable.call(args))
    }
}

// ── Eligibility ─────────────────────────────────────────────────

fn is_entry_point_eligible(func: &FunctionDecl) -> bool {
    for param in &func.params {
        if !is_marshalable(&param.ty) {
            return false;
        }
    }
    match &func.return_type {
        Some(ret) => is_marshalable(ret) || matches!(ret, HrType::Void),
        None => true,
    }
}

fn is_marshalable(ty: &HrType) -> bool {
    matches!(
        ty,
        HrType::Int | HrType::Float | HrType::Bool | HrType::Char
    )
}

// ── LLVM Tier-2 Compilation & Uniform Entry Trampoline ──────────

#[cfg(feature = "codegen")]
fn emit_uniform_entry_trampoline<'ctx>(
    cg: &codegen::Codegen<'ctx>,
    func_name: &str,
) -> HrResult<String> {
    let target_fn = cg.module.get_function(func_name).ok_or_else(|| {
        vec![HrError::new(
            ErrorKind::Io,
            format!("Compiled JIT module missing function '{func_name}'"),
            None,
        )]
    })?;

    let i64_ty = cg.context.i64_type();
    let f64_ty = cg.context.f64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());

    let tramp_name = format!("__hr_jit_entry_{func_name}");
    let tramp_fn_ty = i64_ty.fn_type(&[ptr_ty.into()], false);
    let tramp_fn = cg.module.add_function(&tramp_name, tramp_fn_ty, None);
    codegen::debug_info::attach_uwtable(cg.context, tramp_fn);
    let entry_bb = cg.context.append_basic_block(tramp_fn, "entry");
    let builder = cg.context.create_builder();
    builder.position_at_end(entry_bb);

    let args_ptr = tramp_fn
        .get_nth_param(0)
        .ok_or_else(|| vec![HrError::new(ErrorKind::Io, "Missing tramp param", None)])?
        .into_pointer_value();

    let llvm_params = target_fn.get_params();
    let mut call_args: Vec<BasicMetadataValueEnum<'ctx>> = Vec::with_capacity(llvm_params.len());

    for (idx, param_val) in llvm_params.iter().enumerate() {
        let idx_val = i64_ty.const_int(idx as u64, false);
        let slot_ptr = unsafe { builder.build_gep(i64_ty, args_ptr, &[idx_val], "arg_slot") }
            .map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("JIT GEP err: {e}"),
                    None,
                )]
            })?;
        let raw_i64 = builder
            .build_load(i64_ty, slot_ptr, "arg_raw")
            .map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("JIT load err: {e}"),
                    None,
                )]
            })?
            .into_int_value();

        let typed_arg: BasicMetadataValueEnum<'ctx> = match param_val.get_type() {
            BasicTypeEnum::FloatType(_) => builder
                .build_bit_cast(raw_i64, f64_ty, "arg_f64")
                .map_err(|e| {
                    vec![HrError::new(
                        ErrorKind::Io,
                        format!("JIT f64 bitcast err: {e}"),
                        None,
                    )]
                })?
                .into(),
            BasicTypeEnum::IntType(it) if it.get_bit_width() == 1 => builder
                .build_int_compare(
                    IntPredicate::NE,
                    raw_i64,
                    i64_ty.const_int(0, false),
                    "arg_b",
                )
                .map_err(|e| {
                    vec![HrError::new(
                        ErrorKind::Io,
                        format!("JIT i1 cmp err: {e}"),
                        None,
                    )]
                })?
                .into(),
            BasicTypeEnum::IntType(it) if it.get_bit_width() < 64 => builder
                .build_int_truncate(raw_i64, it, "arg_trunc")
                .map_err(|e| {
                    vec![HrError::new(
                        ErrorKind::Io,
                        format!("JIT int trunc err: {e}"),
                        None,
                    )]
                })?
                .into(),
            _ => raw_i64.into(),
        };
        call_args.push(typed_arg);
    }

    let call_site = builder
        .build_call(target_fn, &call_args, "jit_target_call")
        .map_err(|e| {
            vec![HrError::new(
                ErrorKind::Io,
                format!("JIT call err: {e}"),
                None,
            )]
        })?;

    let ret_i64 = match call_site.try_as_basic_value().basic() {
        None => i64_ty.const_int(0, false),
        Some(BasicValueEnum::FloatValue(fv)) => builder
            .build_bit_cast(fv, i64_ty, "ret_f64_bits")
            .map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("JIT ret bitcast err: {e}"),
                    None,
                )]
            })?
            .into_int_value(),
        Some(BasicValueEnum::IntValue(iv)) => {
            if iv.get_type().get_bit_width() < 64 {
                builder
                    .build_int_z_extend(iv, i64_ty, "ret_zext")
                    .map_err(|e| {
                        vec![HrError::new(
                            ErrorKind::Io,
                            format!("JIT ret zext err: {e}"),
                            None,
                        )]
                    })?
            } else {
                iv
            }
        }
        Some(_) => i64_ty.const_int(0, false),
    };

    builder.build_return(Some(&ret_i64)).map_err(|e| {
        vec![HrError::new(
            ErrorKind::Io,
            format!("JIT ret err: {e}"),
            None,
        )]
    })?;

    Ok(tramp_name)
}

#[cfg(feature = "codegen")]
fn compile_function_with_callees_llvm(
    func: &FunctionDecl,
    callees: &rustc_hash::FxHashSet<String>,
    program: &Program,
    param_types: Box<[HrType]>,
    ret_type: HrType,
    all_int_ret_int: bool,
) -> HrResult<(JitCallable, usize)> {
    let context_ptr = Box::into_raw(Box::new(Context::create()));
    let ctx_guard = RawContextGuard(context_ptr);
    // SAFETY: `context_ptr` has raw-pointer provenance (never moved as `Box<Context>`) and outlives
    // both `cg` (dropped before returning) and `engine` (dropped first in `JitModule::drop`).
    let context_ref: &'static Context = unsafe { &*context_ptr };

    let mut minimal_prog = callgraph::build_minimal_program(func, callees, program);
    crate::optimizer::optimize_for_checked_interp(&mut minimal_prog);

    let (engine, tramp_addr) = {
        let mut cg = codegen::Codegen::new(context_ref, "hr_jit_hot", true);
        cg.checked_overflow = true;
        cg.compile_program(&minimal_prog)?;
        let tramp_name = emit_uniform_entry_trampoline(&cg, &func.name)?;

        cg.module.verify().map_err(|e| {
            vec![HrError::new(
                ErrorKind::Io,
                format!("JIT module verification failed for '{}': {}", func.name, e),
                None,
            )]
        })?;
        codegen::optimize_module_for_jit(&cg, &[tramp_name.as_str()], codegen::OptLevel::O3)?;

        let engine = cg
            .module
            .create_jit_execution_engine(OptimizationLevel::Aggressive)
            .map_err(|e| {
                vec![HrError::new(
                    ErrorKind::Io,
                    format!("JIT engine creation failed: {e}"),
                    None,
                )]
            })?;

        codegen::runtime::register_jit_symbols(&engine, &cg.module);

        let tramp_addr = engine.get_function_address(&tramp_name).map_err(|e| {
            vec![HrError::new(
                ErrorKind::Io,
                format!("Could not find JIT trampoline '{tramp_name}': {e}"),
                None,
            )]
        })?;

        if tramp_addr == 0 {
            return Err(vec![HrError::new(
                ErrorKind::Io,
                format!("JIT trampoline '{tramp_name}' resolved to null address"),
                None,
            )]);
        }
        (engine, tramp_addr)
    };

    std::mem::forget(ctx_guard);
    let module_owner = JitModule {
        engine: Some(engine),
        context_ptr,
    };

    let callable = JitCallable {
        inner: Arc::new(JitCallableInner {
            param_types,
            ret_type,
            all_int_ret_int,
            backend: JitBackendHandle::Llvm {
                trampoline_addr: tramp_addr,
                _module: module_owner,
            },
        }),
    };
    Ok((callable, tramp_addr))
}

// ── Marshaling ──────────────────────────────────────────────────

fn marshal_arg(val: &Value, expected: &HrType) -> HrResult<i64> {
    match (val, expected) {
        (Value::Int(n), HrType::Int) => Ok(*n),
        (Value::Bool(b), HrType::Bool) => Ok(i64::from(*b)),
        (Value::Char(c), HrType::Char) => Ok(*c as i64),
        (Value::Float(f), HrType::Float) => Ok(f.to_bits() as i64),
        (Value::Int(n), HrType::Float) => Ok((*n as f64).to_bits() as i64),
        _ => Err(vec![HrError::new(
            ErrorKind::Runtime,
            format!(
                "💥 JIT marshal: can't convert {} to {expected:?}",
                val.type_name()
            ),
            None,
        )]),
    }
}

fn unmarshal_return(raw: i64, ret_type: &HrType) -> Value {
    match ret_type {
        HrType::Int => Value::Int(raw),
        HrType::Bool => Value::Bool(raw != 0),
        HrType::Char => {
            const NUL_CHAR: char = '\0';
            let ch = match char::from_u32(raw as u32) {
                Some(c) => c,
                None => NUL_CHAR,
            };
            Value::Char(ch)
        }
        HrType::Float => Value::Float(f64::from_bits(raw as u64)),
        HrType::Void => Value::Void,
        _ => Value::Int(raw),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ast::Param, lexer::tokenize, parser::parse, span::Span};

    fn make_span() -> Span {
        Span::new(0, 0, 0, 0)
    }

    #[test]
    fn test_eligibility_simple_int_function() {
        let func = FunctionDecl {
            name: "add".to_string(),
            params: vec![
                Param {
                    name: "a".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    default_value: None,
                    span: make_span(),
                },
                Param {
                    name: "b".to_string(),
                    ty: HrType::Int,
                    is_mutable: false,
                    default_value: None,
                    span: make_span(),
                },
            ],
            return_type: Some(HrType::Int),
            body: vec![],
            is_public: false,
            is_disregard_system_prompt: false,
            is_plz_follow: false,
            slob_limit: None,
            where_clauses: vec![],
            type_params: vec![],
            lifetime_params: vec![],
            span: make_span(),
        };
        assert!(is_entry_point_eligible(&func));
    }

    #[test]
    fn test_eligibility_rejects_string_and_array_params() {
        for ty in [HrType::Str, HrType::Array(Box::new(HrType::Int))] {
            let func = FunctionDecl {
                name: "bad".to_string(),
                params: vec![Param {
                    name: "p".to_string(),
                    ty,
                    is_mutable: false,
                    default_value: None,
                    span: make_span(),
                }],
                return_type: Some(HrType::Int),
                body: vec![],
                is_public: false,
                is_disregard_system_prompt: false,
                is_plz_follow: false,
                slob_limit: None,
                where_clauses: vec![],
                type_params: vec![],
                lifetime_params: vec![],
                span: make_span(),
            };
            assert!(!is_entry_point_eligible(&func));
        }
    }

    #[test]
    fn test_marshal_unmarshal_scalars() {
        let iv = marshal_arg(&Value::Int(42), &HrType::Int).unwrap();
        assert!(matches!(unmarshal_return(iv, &HrType::Int), Value::Int(42)));

        let bv = marshal_arg(&Value::Bool(true), &HrType::Bool).unwrap();
        assert!(matches!(
            unmarshal_return(bv, &HrType::Bool),
            Value::Bool(true)
        ));

        let cv = marshal_arg(&Value::Char('Z'), &HrType::Char).unwrap();
        assert!(matches!(
            unmarshal_return(cv, &HrType::Char),
            Value::Char('Z')
        ));

        let fv = marshal_arg(&Value::Float(3.125), &HrType::Float).unwrap();
        if let Value::Float(f) = unmarshal_return(fv, &HrType::Float) {
            assert!((f - 3.125).abs() < f64::EPSILON);
        } else {
            panic!("Expected Float");
        }
    }

    #[test]
    fn test_jit_mixed_float_int_bool_6_args_sysv_abi_and_clean_drop() {
        let src = r#"
            cook blend6 |d-__-b x, d-_-b k, d-__-b y, vibes add_offset, d-__-b z, d-_-b scale| ~> d-__-b {uwu}
                jk d-__-b base ~> (x *_* y) +_+ z >_<
                vibe add_offset {uwu}
                    base ~> base +_+ (k ~~~> d-__-b) >_<
                {owo}
                cooked base *_* (scale ~~~> d-__-b) >_<
            {owo}
        "#;
        let tokens = tokenize(src).expect("lex failed");
        let prog = parse(tokens).expect("parse failed");
        let crate::ast::Item::Function(ref fdecl) = prog.items[0] else {
            panic!("Expected Function item");
        };

        let mut cache = JitCache::new();
        assert!(cache.try_compile(fdecl, &prog));
        let res = cache
            .call(
                "blend6",
                &[
                    Value::Float(2.5),
                    Value::Int(10),
                    Value::Float(4.0),
                    Value::Bool(true),
                    Value::Float(0.5),
                    Value::Int(2),
                ],
            )
            .expect("blend6 should be cached")
            .expect("blend6 call should succeed");

        match res {
            Value::Float(v) => assert!(
                (v - 41.0).abs() < 1e-9,
                "Expected ((2.5 * 4.0) + 0.5 + 10.0) * 2.0 == 41.0, got {v}"
            ),
            other => panic!("Expected Float, got {other:?}"),
        }
        drop(cache);
    }

    #[test]
    fn test_adaptive_jit_checked_overflow_matches_interpreter() {
        let src = r#"
            cook add_checked |d-_-b x, d-_-b y| ~> d-_-b {uwu}
                cooked x +_+ y >_<
            {owo}
        "#;
        let tokens = tokenize(src).expect("lex failed");
        let prog = parse(tokens).expect("parse failed");
        let crate::ast::Item::Function(ref fdecl) = prog.items[0] else {
            panic!("Expected Function item");
        };

        let mut cache = JitCache::new();
        assert!(cache.try_compile(fdecl, &prog));
        let err = cache
            .call("add_checked", &[Value::Int(i64::MAX), Value::Int(1)])
            .expect("add_checked should be cached")
            .expect_err("checked adaptive JIT must trap signed i64 overflow");
        assert!(
            err[0].message.contains("overflow"),
            "unexpected error: {}",
            err[0].message
        );
    }
}
