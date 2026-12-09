//! `cit` + Cranelift `0.138` Tier-1 MIR JIT backend for HR-Lang.
//!
//! Combines `hr-lang`'s unified typed CFG MIR (`src/mir/`) with `cit`'s cross-platform
//! W^X runtime primitives:
//! - Pooled `64 KiB` W^X slabs (`cit::JitPageArena` + `try_alloc_exec_batch_with`) with
//!   guard pages, trap-instruction padding, and unwind-safe scrubbing on failure/drop.
//! - Forward-edge CFI (`cit::FunctionKind::JitEntry` + 8-bit ABA generation check via
//!   `CompiledCode::verified_entry_addr` / `ExecutableSlabSlot::resolve_verified_typed`).
//! - Pure-Rust relocation patching (`cit::reloc`) for direct PC-relative inter-function calls.
//! - 16-shard singleflight byte-budgeted L2 cache (`cit::CompileCache` via `cit::JitEngine`)
//!   keyed by BLAKE3 digest of prepared MIR + overflow mode, plus `cit::DirectMappedCache` L1.
//! - Stack-headroom compilation guard (`cit::with_compile_stack`) and online two-arm tier
//!   arbitration (`cit::CostDuel`).

pub mod lower;
mod mir_hash;
pub mod runtime;
#[cfg(test)]
mod tests;

use std::{
    cell::RefCell,
    collections::BTreeSet,
    sync::{Arc, LazyLock},
};

use cit::{
    with_compile_stack, AllocError, BatchSlotLayout, BatchSlotSpec, CompiledCode, CompiledUnit,
    FunctionKind, InitError, JitEngine, JitFrontend, JitPageArena,
};
use cranelift_codegen::{
    binemit::Reloc,
    isa::TargetIsa,
    settings::{self, Configurable},
};
use rustc_hash::FxHashMap;

use self::{
    lower::{
        compile_entry_trampoline, compile_mir_function, compute_fn_can_trap, CapturedReloc,
        LowerModuleMeta,
    },
    runtime::{CitArena, CitTrapStatus, CitVmCtx, OutputSink, DEFAULT_CHECKED_CALL_DEPTH_LIMIT},
};
use crate::{
    ast::{types::HrType, Program},
    error::{ErrorKind, HrError, HrResult},
    mir::{
        lower_optimize_and_verify_with_fn_rets,
        wasm64::{prepare_program_for_jit, WasmAbiMode},
        MirConst, MirOverflowMode, MirProgram,
    },
};

/// Shared host Cranelift `TargetIsa` (`opt_level = "speed"`, `unwind_info = false`, verifier in debug/test).
static HOST_ISA: LazyLock<Result<Arc<dyn TargetIsa>, String>> = LazyLock::new(|| {
    let mut flag_builder = settings::builder();
    flag_builder
        .set("opt_level", "speed")
        .map_err(|e| format!("failed to configure opt_level: {e}"))?;
    flag_builder
        .set("unwind_info", "false")
        .map_err(|e| format!("failed to configure unwind_info: {e}"))?;
    // Cranelift 0.138 x86_64 `return_call` requires frame pointers to be preserved.
    flag_builder
        .set("preserve_frame_pointers", "true")
        .map_err(|e| format!("failed to configure preserve_frame_pointers: {e}"))?;
    let verify_flag = if cfg!(any(debug_assertions, test)) {
        "true"
    } else {
        "false"
    };
    flag_builder
        .set("enable_verifier", verify_flag)
        .map_err(|e| format!("failed to configure enable_verifier: {e}"))?;
    let isa_builder =
        cranelift_native::builder().map_err(|e| format!("unsupported host ISA: {e}"))?;
    isa_builder
        .finish(settings::Flags::new(flag_builder))
        .map_err(|e| format!("failed to finish TargetIsa: {e}"))
});

thread_local! {
    /// Reusable arena for zero-allocation pure-scalar CIT JIT calls.
    static FAST_SCALAR_ARENA: RefCell<CitArena> = RefCell::new(CitArena::new());
}

/// Typed error produced by the `cit` MIR JIT frontend.
#[derive(Debug, thiserror::Error)]
pub enum CitJitError {
    #[error("W^X allocation error: {0}")]
    Alloc(#[from] AllocError),
    #[error("CIT MIR JIT unsupported/compile error: {0}")]
    Compile(String),
}

/// Static string initializer attached to a lifted module global slot.
#[derive(Debug, Clone)]
pub struct CitGlobalStrInit {
    pub slot: usize,
    pub value: String,
}

/// Prepared compilation request passed through [`cit::JitEngine`].
pub struct CitMirRequest {
    pub mir: MirProgram,
    pub entry_name: String,
    pub global_names: Vec<String>,
    pub global_inits: Vec<i64>,
    pub global_str_inits: Vec<CitGlobalStrInit>,
    pub slob_exempt_fns: BTreeSet<String>,
    pub cache_digest: [u8; 32],
    pub cache_hash64: u64,
}

/// Metadata stored alongside published W^X code slots inside [`cit::CompiledUnit`].
pub struct CitModuleMeta {
    pub entry_slot_index: usize,
    pub param_count: usize,
    pub global_inits: Vec<i64>,
    pub global_str_inits: Vec<CitGlobalStrInit>,
    pub string_pool: Vec<String>,
    pub fn_count: usize,
    pub overflow_mode: MirOverflowMode,
    pub fn_addrs: Vec<usize>,
}

/// `cit::JitFrontend` implementation compiling verified `hr-mir` modules to native W^X slabs.
pub struct HrMirCitFrontend;

impl JitFrontend for HrMirCitFrontend {
    type Key = [u8; 32];
    type Source = CitMirRequest;
    type Meta = CitModuleMeta;
    type Error = CitJitError;

    fn cache_key(&self, source: &Self::Source) -> (Self::Key, u64) {
        (source.cache_digest, source.cache_hash64)
    }

    fn meta_footprint_bytes(&self, meta: &Self::Meta) -> usize {
        let str_bytes: usize = meta.string_pool.iter().map(String::len).sum();
        128 + str_bytes + meta.global_inits.len() * 8 + meta.fn_addrs.len() * 8
    }

    fn compile_native(
        &self,
        source: &Self::Source,
        arena: &JitPageArena,
    ) -> Result<(CompiledCode, Self::Meta), Self::Error> {
        let isa = HOST_ISA
            .as_ref()
            .map_err(|msg| CitJitError::Compile(msg.clone()))?;

        let mut fn_indices = FxHashMap::default();
        let mut fn_param_counts = FxHashMap::default();
        let mut fn_first_param_is_ref = FxHashMap::default();
        for (idx, f) in source.mir.functions.iter().enumerate() {
            let fidx = u32::try_from(idx)
                .map_err(|err| CitJitError::Compile(format!("function index overflow: {err}")))?;
            fn_indices.insert(f.name.clone(), fidx);
            fn_param_counts.insert(f.name.clone(), f.param_count);
            let first_ref = f.param_count >= 1
                && f.locals
                    .get(1)
                    .is_some_and(|l| matches!(l.ty, HrType::Ref(..) | HrType::RefMut(..)));
            fn_first_param_is_ref.insert(f.name.clone(), first_ref);
        }

        let Some(&entry_fn_idx) = fn_indices.get(&source.entry_name) else {
            return Err(CitJitError::Compile(format!(
                "entry function '{}' not found in MIR module",
                source.entry_name
            )));
        };
        let Some(&param_count) = fn_param_counts.get(&source.entry_name) else {
            return Err(CitJitError::Compile(format!(
                "missing parameter count for entry function '{}'",
                source.entry_name
            )));
        };

        let mut global_indices = FxHashMap::default();
        for (idx, gname) in source.global_names.iter().enumerate() {
            global_indices.insert(gname.clone(), idx);
        }

        let fn_can_trap = compute_fn_can_trap(&source.mir, &fn_indices, &source.slob_exempt_fns);

        let mut string_pool = Vec::new();
        let mut string_index = FxHashMap::default();
        let mut blobs = Vec::with_capacity(source.mir.functions.len() + 1);
        for (idx, f) in source.mir.functions.iter().enumerate() {
            let mut meta = LowerModuleMeta {
                overflow_mode: source.mir.overflow_mode,
                fn_indices: &fn_indices,
                fn_param_counts: &fn_param_counts,
                fn_first_param_is_ref: &fn_first_param_is_ref,
                fn_can_trap: &fn_can_trap,
                global_indices: &global_indices,
                slob_exempt_fns: &source.slob_exempt_fns,
                string_pool: &mut string_pool,
                string_index: &mut string_index,
            };
            let blob = compile_mir_function(isa.as_ref(), f, idx as u32, &mut meta)
                .map_err(CitJitError::Compile)?;
            blobs.push(blob);
        }

        let tramp_blob = compile_entry_trampoline(isa.as_ref(), entry_fn_idx, param_count)
            .map_err(CitJitError::Compile)?;
        let entry_slot_index = blobs.len();
        blobs.push(tramp_blob);

        let specs: Vec<BatchSlotSpec> = blobs
            .iter()
            .enumerate()
            .map(|(idx, b)| BatchSlotSpec {
                len: b.code.len().max(1),
                kind: if idx == entry_slot_index {
                    FunctionKind::HostTrampoline
                } else {
                    FunctionKind::JitEntry
                },
            })
            .collect();

        let slots = arena
            .try_alloc_exec_batch_with(&specs, |slot_idx, dst, layouts| {
                let blob = &blobs[slot_idx];
                dst[..blob.code.len()].copy_from_slice(&blob.code);
                let my_rx = layouts[slot_idx].rx_ptr as usize;
                patch_blob_relocs(&blob.name, dst, my_rx, &blob.relocs, layouts)
            })
            .map_err(|init_err| match init_err {
                InitError::Alloc(ae) => CitJitError::Alloc(ae),
                InitError::Init(msg) => CitJitError::Compile(msg),
            })?;

        let fn_count = source.mir.functions.len();
        let mut fn_addrs = Vec::with_capacity(fn_count);
        for slot in slots.iter().take(fn_count) {
            let rx = slot
                .resolve_verified_typed(FunctionKind::JitEntry)
                .ok_or_else(|| {
                    CitJitError::Compile(String::from("CFI verification failed on published slot"))
                })?;
            fn_addrs.push(rx as usize);
        }

        let code = CompiledCode::from_native_slots(slots);
        let meta = CitModuleMeta {
            entry_slot_index,
            param_count,
            global_inits: source.global_inits.clone(),
            global_str_inits: source.global_str_inits.clone(),
            string_pool,
            fn_count,
            overflow_mode: source.mir.overflow_mode,
            fn_addrs,
        };
        Ok((code, meta))
    }
}

fn patch_blob_relocs(
    fn_name: &str,
    dst: &mut [u8],
    my_rx: usize,
    relocs: &[CapturedReloc],
    layouts: &[BatchSlotLayout],
) -> Result<(), String> {
    for r in relocs {
        let Some(target_layout) = layouts.get(r.target_fn_index as usize) else {
            return Err(format!(
                "relocation target index {} out of range in '{fn_name}'",
                r.target_fn_index
            ));
        };
        let target_rx = target_layout.rx_ptr as usize;
        match r.kind {
            #[cfg(target_arch = "x86_64")]
            Reloc::X86CallPCRel4 | Reloc::X86PCRel4 => {
                cit::reloc::patch_x86_64_pcrel32(dst, r.offset, my_rx, target_rx, r.addend)
                    .map_err(|e| format!("x86_64 reloc patch failed in '{fn_name}': {e}"))?;
            }
            #[cfg(target_arch = "aarch64")]
            Reloc::Arm64Call => {
                if r.addend != 0 {
                    return Err(format!(
                        "non-zero aarch64 call addend {} in '{fn_name}'",
                        r.addend
                    ));
                }
                cit::reloc::patch_aarch64_branch26(dst, r.offset, my_rx, target_rx)
                    .map_err(|e| format!("aarch64 reloc patch failed in '{fn_name}': {e}"))?;
            }
            #[cfg(target_arch = "riscv64")]
            Reloc::RiscvCallPlt => {
                if r.addend != 0 {
                    return Err(format!(
                        "non-zero riscv64 call addend {} in '{fn_name}'",
                        r.addend
                    ));
                }
                cit::reloc::patch_riscv64_auipc_addi(dst, r.offset, my_rx, target_rx)
                    .map_err(|e| format!("riscv64 reloc patch failed in '{fn_name}': {e}"))?;
            }
            Reloc::Abs8 => {
                cit::reloc::patch_abs64(dst, r.offset, target_rx, r.addend)
                    .map_err(|e| format!("abs64 reloc patch failed in '{fn_name}': {e}"))?;
            }
            other => {
                return Err(format!(
                    "unsupported relocation kind {other:?} in '{fn_name}'"
                ));
            }
        }
    }
    Ok(())
}

/// Process-wide singleflight cached `cit::JitEngine` over `HrMirCitFrontend`.
static GLOBAL_CIT_ENGINE: LazyLock<JitEngine<HrMirCitFrontend>> =
    LazyLock::new(|| JitEngine::with_defaults(HrMirCitFrontend));

/// Handle to a compiled, W^X-sealed, CFI-verified MIR module stored inside `GLOBAL_CIT_ENGINE`.
#[derive(Clone)]
pub struct CitCompiledProgram {
    unit: Arc<CompiledUnit<CitModuleMeta>>,
}

impl CitCompiledProgram {
    /// Returns the number of parameters expected by the compiled entrypoint.
    #[must_use]
    pub fn param_count(&self) -> usize {
        self.unit.meta().param_count
    }

    /// Returns total published native machine-code bytes across all functions + trampoline.
    #[must_use]
    pub fn code_bytes(&self) -> usize {
        self.unit.code_bytes()
    }

    /// Returns `true` when this compiled unit needs no interned strings or global slots per call,
    /// allowing zero-allocation invocation through [`Self::call_scalar_fast`].
    #[inline]
    #[must_use]
    pub fn is_pure_scalar_fast(&self) -> bool {
        let meta = self.unit.meta();
        meta.string_pool.is_empty()
            && meta.global_inits.is_empty()
            && meta.global_str_inits.is_empty()
    }

    /// Invokes a pure-scalar compiled unit with stack-only [`CitVmCtx`] and a reusable
    /// thread-local [`CitArena`] (zero heap allocation when JIT code does not allocate),
    /// while still enforcing forward-edge CFI on every call.
    #[inline]
    pub fn call_scalar_fast(&self, args: &[i64], max_call_depth: u64) -> HrResult<i64> {
        if !self.is_pure_scalar_fast() {
            let mut sink = OutputSink::Stdio;
            return self.call_with_sink(args, max_call_depth, &mut sink);
        }
        let meta = self.unit.meta();
        if args.len() != meta.param_count {
            return Err(vec![HrError::new(
                ErrorKind::Runtime,
                format!(
                    "💥 CIT JIT call: expected {} args, got {}",
                    meta.param_count,
                    args.len()
                ),
                None,
            )]);
        }
        let tramp_addr = self
            .unit
            .verified_entry_addr(meta.entry_slot_index, FunctionKind::HostTrampoline)
            .ok_or_else(|| {
                vec![HrError::new(
                    ErrorKind::Runtime,
                    "💥 CIT JIT forward-edge CFI check failed",
                    None,
                )]
            })?;

        let invoke = |arena: &mut CitArena| -> HrResult<i64> {
            struct ResetOnDrop<'a>(&'a mut CitArena);
            impl Drop for ResetOnDrop<'_> {
                #[inline]
                fn drop(&mut self) {
                    self.0.reset();
                }
            }
            let guard = ResetOnDrop(arena);
            let mut sink = OutputSink::Stdio;
            let mut ctx = CitVmCtx::new(
                max_call_depth,
                &mut [],
                &meta.fn_addrs,
                &[],
                guard.0,
                &mut sink,
            );
            // SAFETY: `tramp_addr` passed `CodePointerTable` CFI + ABA verification for
            // `FunctionKind::HostTrampoline` and implements `extern "C" fn(*mut CitVmCtx, *const i64) -> i64`.
            let tramp: unsafe extern "C" fn(*mut CitVmCtx, *const i64) -> i64 =
                unsafe { core::mem::transmute(tramp_addr) };
            let res = unsafe { tramp(core::ptr::from_mut(&mut ctx), args.as_ptr()) };
            let status = ctx.trap_status();
            if status != CitTrapStatus::Ok {
                return Err(vec![HrError::new(
                    ErrorKind::Runtime,
                    status.message(),
                    None,
                )]);
            }
            Ok(res)
        };

        FAST_SCALAR_ARENA.with(|cell| match cell.try_borrow_mut() {
            Ok(mut arena) => invoke(&mut arena),
            Err(_busy) => {
                let mut local_arena = CitArena::new();
                invoke(&mut local_arena)
            }
        })
    }

    /// Invokes the compiled entrypoint with `args` and live stdio output.
    pub fn call_stdio(&self, args: &[i64], max_call_depth: u64) -> HrResult<i64> {
        if self.is_pure_scalar_fast() {
            return self.call_scalar_fast(args, max_call_depth);
        }
        let mut sink = OutputSink::Stdio;
        self.call_with_sink(args, max_call_depth, &mut sink)
    }

    /// Invokes the compiled entrypoint with `args` and captures stdout/stderr lines.
    pub fn call_captured(
        &self,
        args: &[i64],
        max_call_depth: u64,
    ) -> HrResult<(i64, Vec<String>, Vec<String>)> {
        let mut sink = OutputSink::Captured {
            stdout: Vec::new(),
            stderr: Vec::new(),
        };
        let val = self.call_with_sink(args, max_call_depth, &mut sink)?;
        match sink {
            OutputSink::Captured { stdout, stderr } => Ok((val, stdout, stderr)),
            OutputSink::Stdio => Ok((val, Vec::new(), Vec::new())),
        }
    }

    fn call_with_sink(
        &self,
        args: &[i64],
        max_call_depth: u64,
        sink: &mut OutputSink,
    ) -> HrResult<i64> {
        let meta = self.unit.meta();
        if args.len() != meta.param_count {
            return Err(vec![HrError::new(
                ErrorKind::Runtime,
                format!(
                    "💥 CIT JIT call: expected {} args, got {}",
                    meta.param_count,
                    args.len()
                ),
                None,
            )]);
        }
        let tramp_addr = self
            .unit
            .verified_entry_addr(meta.entry_slot_index, FunctionKind::HostTrampoline)
            .ok_or_else(|| {
                vec![HrError::new(
                    ErrorKind::Runtime,
                    "💥 CIT JIT forward-edge CFI check failed",
                    None,
                )]
            })?;

        let mut arena = CitArena::new();
        let mut interned = Vec::with_capacity(meta.string_pool.len());
        for s in &meta.string_pool {
            let ptr = arena.alloc_str(s.as_bytes()).ok_or_else(|| {
                vec![HrError::new(
                    ErrorKind::Runtime,
                    CitTrapStatus::AllocationLimit.message(),
                    None,
                )]
            })?;
            interned.push(ptr);
        }
        let mut globals = meta.global_inits.clone();
        for entry in &meta.global_str_inits {
            let ptr = arena.alloc_str(entry.value.as_bytes()).ok_or_else(|| {
                vec![HrError::new(
                    ErrorKind::Runtime,
                    CitTrapStatus::AllocationLimit.message(),
                    None,
                )]
            })?;
            if let Some(slot) = globals.get_mut(entry.slot) {
                *slot = ptr;
            }
        }
        let mut ctx = CitVmCtx::new(
            max_call_depth,
            &mut globals,
            &meta.fn_addrs,
            &interned,
            &mut arena,
            sink,
        );

        // SAFETY: `tramp_addr` passed `CodePointerTable` CFI + ABA verification for
        // `FunctionKind::HostTrampoline` and implements `extern "C" fn(*mut CitVmCtx, *const i64) -> i64`.
        let tramp: unsafe extern "C" fn(*mut CitVmCtx, *const i64) -> i64 =
            unsafe { core::mem::transmute(tramp_addr) };
        let res = unsafe { tramp(core::ptr::from_mut(&mut ctx), args.as_ptr()) };

        let status = ctx.trap_status();
        if status != CitTrapStatus::Ok {
            return Err(vec![HrError::new(
                ErrorKind::Runtime,
                status.message(),
                None,
            )]);
        }
        Ok(res)
    }
}

/// Compiles `program` with entrypoint `entry_name` into a cached, W^X-sealed CIT JIT unit.
pub fn compile_program_entry(
    program: &Program,
    entry_name: &str,
    overflow_mode: MirOverflowMode,
) -> Result<CitCompiledProgram, String> {
    with_compile_stack(|| {
        let prepared = prepare_program_for_jit(program, WasmAbiMode::StandardI64)?;
        let extra_fn_rets: Vec<(String, HrType)> = prepared
            .mut_globals
            .iter()
            .map(|g| (format!("__hr_wasm_gget_{}", g.name), g.ty.clone()))
            .collect();
        let mir = lower_optimize_and_verify_with_fn_rets(
            &prepared.program,
            overflow_mode,
            &extra_fn_rets,
        )
        .map_err(|errs| {
            errs.iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        })?;

        let global_names: Vec<String> = prepared
            .mut_globals
            .iter()
            .map(|g| g.name.clone())
            .collect();
        let mut global_str_inits = Vec::new();
        let global_inits: Vec<i64> = prepared
            .mut_globals
            .iter()
            .enumerate()
            .map(|(slot, g)| match &g.init {
                MirConst::Int(n) => *n,
                MirConst::SizedInt { bits, kind } => kind.normalize_bits(*bits) as i64,
                MirConst::Float(f) => f.to_bits() as i64,
                MirConst::Bool(b) => i64::from(*b),
                MirConst::Char(c) => i64::from(*c as u32),
                MirConst::Str(s) => {
                    global_str_inits.push(CitGlobalStrInit {
                        slot,
                        value: s.clone(),
                    });
                    0
                }
                MirConst::Unit | MirConst::FnRef(_) => 0,
            })
            .collect();

        let mut hasher = blake3::Hasher::new();
        hasher.update(&(entry_name.len() as u64).to_le_bytes());
        hasher.update(entry_name.as_bytes());
        hasher.update(&[0u8, u8::from(overflow_mode == MirOverflowMode::Checked)]);
        mir_hash::hash_mir_program(&mut hasher, &mir);
        hasher.update(&(prepared.slob_exempt_fns.len() as u64).to_le_bytes());
        for exempt in &prepared.slob_exempt_fns {
            hasher.update(&(exempt.len() as u64).to_le_bytes());
            hasher.update(exempt.as_bytes());
        }
        for g in &global_names {
            hasher.update(&(g.len() as u64).to_le_bytes());
            hasher.update(g.as_bytes());
        }
        for init in &global_inits {
            hasher.update(&init.to_le_bytes());
        }
        for entry in &global_str_inits {
            hasher.update(&(entry.slot as u64).to_le_bytes());
            hasher.update(&(entry.value.len() as u64).to_le_bytes());
            hasher.update(entry.value.as_bytes());
        }
        let digest = *hasher.finalize().as_bytes();
        let hash64 = u64::from_le_bytes([
            digest[0], digest[1], digest[2], digest[3], digest[4], digest[5], digest[6], digest[7],
        ]);

        let req = CitMirRequest {
            mir,
            entry_name: entry_name.to_string(),
            global_names,
            global_inits,
            global_str_inits,
            slob_exempt_fns: prepared.slob_exempt_fns,
            cache_digest: digest,
            cache_hash64: hash64,
        };
        let unit = GLOBAL_CIT_ENGINE
            .get_or_compile(&req)
            .map_err(|err| format!("{err}"))?;
        Ok(CitCompiledProgram { unit })
    })
}

/// Resolves the canonical zero-argument program entrypoint name (`__hr_main` when top-level
/// statements exist, otherwise `main` only when it declares 0 parameters).
pub fn resolve_program_entry_name(program: &Program) -> Result<Option<String>, String> {
    let has_exec_top = crate::middle::program_has_exec_top_level_stmts(&program.items);
    if has_exec_top {
        return Ok(Some(String::from("__hr_main")));
    }
    for item in &program.items {
        if let crate::ast::Item::Function(f) = item {
            if f.name == "main" {
                if !f.params.is_empty() {
                    return Err(format!(
                        "'main' declares {} parameter(s) and cannot be invoked implicitly as a program entrypoint",
                        f.params.len()
                    ));
                }
                return Ok(Some(String::from("main")));
            }
        }
    }
    Ok(None)
}

/// Compiles and immediately executes a whole HR-Lang [`Program`] using the `cit` + Cranelift
/// `0.138` MIR Tier-1 JIT (`MirOverflowMode::Wrapping`, matching native LLVM/GCC/Wasm).
pub fn jit_run_program(program: &Program) -> Result<HrResult<i64>, String> {
    let Some(entry_name) = resolve_program_entry_name(program)? else {
        return Ok(Ok(0));
    };
    let compiled = compile_program_entry(program, &entry_name, MirOverflowMode::Wrapping)?;
    Ok(compiled.call_stdio(&[], 0))
}

/// Compiles a checked hot function for `hr-lang run --jit` adaptive interpreter execution
/// (`MirOverflowMode::Checked` + exact recursion depth limit).
pub fn compile_checked_hot_function(
    program: &Program,
    func_name: &str,
) -> Result<CitCompiledProgram, String> {
    compile_program_entry(program, func_name, MirOverflowMode::Checked)
}

/// Executes a checked hot function under `DEFAULT_CHECKED_CALL_DEPTH_LIMIT` with live stdio.
#[inline]
pub fn call_checked_hot_function(compiled: &CitCompiledProgram, args: &[i64]) -> HrResult<i64> {
    if compiled.is_pure_scalar_fast() {
        compiled.call_scalar_fast(args, DEFAULT_CHECKED_CALL_DEPTH_LIMIT)
    } else {
        compiled.call_stdio(args, DEFAULT_CHECKED_CALL_DEPTH_LIMIT)
    }
}

/// Returns `true` when zero `RWX` memory mappings exist in `/proc/self/maps` (Linux audit).
pub fn verify_zero_rwx_mappings() -> Result<bool, String> {
    cit::find_rwx_mappings()
        .map(|maps| maps.is_empty())
        .map_err(|e| format!("RWX scan error: {e}"))
}
