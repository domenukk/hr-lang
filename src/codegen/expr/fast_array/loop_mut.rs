//! Register-cached loop-body mutation fast paths for LLVM codegen:
//! - Owned-string append (`s ~> s o_o "lit"`) backed by `GrowableHeader { len, cap }` (`-16`, `-8`).
//! - Unboxed TLS integer-array push (`yeet arr / val //`) backed by `FastIntSlot { ptr, len, cap }`.
//!
//! Both use a single hot-path unsigned comparison that simultaneously covers the uninitialized /
//! non-fast state (`len = 0, cap = 0`) and capacity exhaustion, flushing back to runtime memory
//! only on cold growth calls and at the loop exit block.

use rustc_hash::FxHashMap as HashMap;

use inkwell::{
    values::{FunctionValue, IntValue, PointerValue},
    AddressSpace, IntPredicate,
};

use super::{super::resolve_codegen_alias, emit_ptr_is_non_null, expr_err, Codegen};
use crate::{
    ast::{types::HrType, Expr, Stmt},
    error::HrError,
    middle::loop_fast::{
        inline_append_literal_bytes, is_loop_cached_int_push_var, is_loop_cached_str_append_var,
        is_unboxed_push_elem_ty, loop_may_invoke_crashout, INT_SLOT_CAP_OFFSET,
        INT_SLOT_LEN_OFFSET, INT_SLOT_PTR_OFFSET, STR_HDR_CAP_OFFSET, STR_HDR_LEN_OFFSET,
    },
};

/// Active loop-scoped mutation caches stored on [`Codegen`].
#[derive(Default)]
pub(crate) struct LlvmLoopMutCaches<'ctx> {
    pub(crate) strs: HashMap<String, CachedLlvmGrowableStr<'ctx>>,
    pub(crate) int_pushes: HashMap<String, CachedLlvmIntPushSlot<'ctx>>,
}

impl LlvmLoopMutCaches<'_> {
    pub(crate) fn clear(&mut self) {
        self.strs.clear();
        self.int_pushes.clear();
    }
}

/// Entry-block allocas mirroring a write-only growable string inside a loop.
/// Invariant: when `*is_growable == false`, `*len == 0 && *cap == 0`; when `true`, `*len < *cap`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CachedLlvmGrowableStr<'ctx> {
    pub(crate) acc_slot: PointerValue<'ctx>,
    pub(crate) is_growable: PointerValue<'ctx>,
    pub(crate) len: PointerValue<'ctx>,
    pub(crate) cap: PointerValue<'ctx>,
}

/// Entry-block allocas mirroring a write-only unboxed TLS `FastIntSlot` inside a loop.
/// Invariant: when `*slot == null`, `*len == 0 && *cap == 0`; when non-null, `*len <= *cap`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CachedLlvmIntPushSlot<'ctx> {
    pub(crate) slot: PointerValue<'ctx>,
    pub(crate) ptr: PointerValue<'ctx>,
    pub(crate) len: PointerValue<'ctx>,
    pub(crate) cap: PointerValue<'ctx>,
}

/// Guard holding variable names registered for a single loop so `exit_loop_mut_caches` flushes
/// and removes them at `exit_bb`.
pub(crate) struct LlvmLoopMutGuard {
    strs: Vec<String>,
    int_pushes: Vec<String>,
}

fn supports_64bit_inline_runtime(cg: &Codegen<'_>) -> bool {
    if !cfg!(target_pointer_width = "64")
        || cg.has_freestanding_mmio
        || (!cg.standalone_exe && !cg.is_jit)
    {
        return false;
    }
    let triple = cg.module.get_triple();
    let t = triple.as_str().to_string_lossy();
    !(t.starts_with("m68k")
        || t.starts_with("i386")
        || t.starts_with("i686")
        || t.starts_with("wasm32")
        || t.starts_with("arm-")
        || t.starts_with("armv"))
}

fn is_unboxed_push_array_ty(cg: &Codegen<'_>, ty: &HrType) -> bool {
    let HrType::Array(inner) = resolve_codegen_alias(cg, ty) else {
        return false;
    };
    is_unboxed_push_elem_ty(resolve_codegen_alias(cg, inner))
}

fn byte_gep<'ctx>(
    cg: &Codegen<'ctx>,
    base: PointerValue<'ctx>,
    offset: IntValue<'ctx>,
    name: &str,
) -> Result<PointerValue<'ctx>, Vec<HrError>> {
    // SAFETY: Callers guarantee `base + offset` stays within the verified header/slot/payload allocation.
    unsafe {
        cg.builder
            .build_gep(cg.context.i8_type(), base, &[offset], name)
    }
    .map_err(|e| expr_err(format!("byte gep {name} failed: {e}")))
}

fn load_slot_fields<'ctx>(
    cg: &Codegen<'ctx>,
    slot_ptr: PointerValue<'ctx>,
    cached: CachedLlvmIntPushSlot<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let non_null = emit_ptr_is_non_null(cg, slot_ptr, "push_slot_ok")?;
    let load_bb = cg.context.append_basic_block(function, "push_slot_load");
    let null_bb = cg.context.append_basic_block(function, "push_slot_null");
    let done_bb = cg.context.append_basic_block(function, "push_slot_done");
    cg.builder
        .build_conditional_branch(non_null, load_bb, null_bb)
        .map_err(|e| expr_err(format!("push slot br failed: {e}")))?;

    cg.builder.position_at_end(load_bb);
    let p_addr = byte_gep(
        cg,
        slot_ptr,
        i64_ty.const_int(INT_SLOT_PTR_OFFSET as u64, false),
        "sp",
    )?;
    let l_addr = byte_gep(
        cg,
        slot_ptr,
        i64_ty.const_int(INT_SLOT_LEN_OFFSET as u64, false),
        "sl",
    )?;
    let c_addr = byte_gep(
        cg,
        slot_ptr,
        i64_ty.const_int(INT_SLOT_CAP_OFFSET as u64, false),
        "sc",
    )?;
    let data_p = cg
        .builder
        .build_load(ptr_ty, p_addr, "s_ptr")
        .map_err(|e| expr_err(format!("{e}")))?;
    let len_v = cg
        .builder
        .build_load(i64_ty, l_addr, "s_len")
        .map_err(|e| expr_err(format!("{e}")))?;
    let cap_v = cg
        .builder
        .build_load(i64_ty, c_addr, "s_cap")
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.ptr, data_p)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.len, len_v)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.cap, cap_v)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(null_bb);
    let zero = i64_ty.const_zero();
    cg.builder
        .build_store(cached.len, zero)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.cap, zero)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(done_bb);
    Ok(())
}

fn emit_flush_str<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmGrowableStr<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let active = cg
        .builder
        .build_load(cg.bool_type(), cached.is_growable, "str_flush_on")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_int_value();
    let flush_bb = cg.context.append_basic_block(function, "str_flush");
    let done_bb = cg.context.append_basic_block(function, "str_flush_done");
    cg.builder
        .build_conditional_branch(active, flush_bb, done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(flush_bb);
    let acc = cg
        .builder
        .build_load(ptr_ty, cached.acc_slot, "flush_acc")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_pointer_value();
    let len = cg
        .builder
        .build_load(i64_ty, cached.len, "flush_len")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_int_value();
    let nul_ptr = byte_gep(cg, acc, len, "flush_nul")?;
    cg.builder
        .build_store(nul_ptr, cg.context.i8_type().const_zero())
        .map_err(|e| expr_err(format!("{e}")))?;
    let hdr_len = byte_gep(
        cg,
        acc,
        i64_ty.const_int(STR_HDR_LEN_OFFSET as u64, true),
        "flush_hlen",
    )?;
    cg.builder
        .build_store(hdr_len, len)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(done_bb);
    Ok(())
}

fn emit_flush_push_slot<'ctx>(
    cg: &Codegen<'ctx>,
    cached: CachedLlvmIntPushSlot<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let slot = cg
        .builder
        .build_load(ptr_ty, cached.slot, "flush_slot")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_pointer_value();
    let ok = emit_ptr_is_non_null(cg, slot, "flush_slot_ok")?;
    let flush_bb = cg.context.append_basic_block(function, "push_flush");
    let done_bb = cg.context.append_basic_block(function, "push_flush_done");
    cg.builder
        .build_conditional_branch(ok, flush_bb, done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(flush_bb);
    let len = cg
        .builder
        .build_load(i64_ty, cached.len, "flush_plen")
        .map_err(|e| expr_err(format!("{e}")))?;
    let l_addr = byte_gep(
        cg,
        slot,
        i64_ty.const_int(INT_SLOT_LEN_OFFSET as u64, false),
        "flush_sl",
    )?;
    cg.builder
        .build_store(l_addr, len)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(done_bb);
    Ok(())
}

/// Initializes loop-scoped register caches in the loop preheader before branching to `cond_bb`.
pub(crate) fn enter_llvm_loop_mut_caches<'ctx>(
    cg: &mut Codegen<'ctx>,
    cond: Option<&Expr>,
    excluded_var: Option<&str>,
    body: &[Stmt],
    function: FunctionValue<'ctx>,
) -> Result<LlvmLoopMutGuard, Vec<HrError>> {
    let mut guard = LlvmLoopMutGuard {
        strs: Vec::new(),
        int_pushes: Vec::new(),
    };
    if !supports_64bit_inline_runtime(cg) {
        return Ok(guard);
    }
    let i64_ty = cg.i64_type();
    let bool_ty = cg.bool_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());

    if cg.module.get_function("hr_str_append_owned").is_some()
        && cg.module.get_function("hr_str_is_growable").is_some()
    {
        let mut names: Vec<String> = cg
            .var_hr_types
            .iter()
            .filter_map(|(name, ty)| {
                if excluded_var.is_some_and(|ex| ex == name)
                    || cg.loop_mut_caches.strs.contains_key(name)
                    || cg.resolve_var_name(name) != *name
                    || !cg.variables.contains_key(name)
                    || *resolve_codegen_alias(cg, ty) != HrType::Str
                {
                    return None;
                }
                is_loop_cached_str_append_var(name, cond, body).then(|| name.clone())
            })
            .collect();
        names.sort();
        for name in names {
            let acc_slot = cg.variables[&name];
            let cached = CachedLlvmGrowableStr {
                acc_slot,
                is_growable: cg.create_entry_alloca(function, "lstr_grow", bool_ty.into()),
                len: cg.create_entry_alloca(function, "lstr_len", i64_ty.into()),
                cap: cg.create_entry_alloca(function, "lstr_cap", i64_ty.into()),
            };
            cg.builder
                .build_store(cached.is_growable, bool_ty.const_zero())
                .map_err(|e| expr_err(format!("{e}")))?;
            cg.builder
                .build_store(cached.len, i64_ty.const_zero())
                .map_err(|e| expr_err(format!("{e}")))?;
            cg.builder
                .build_store(cached.cap, i64_ty.const_zero())
                .map_err(|e| expr_err(format!("{e}")))?;
            cg.loop_mut_caches.strs.insert(name.clone(), cached);
            guard.strs.push(name);
        }
    }

    if let Some(slot_fn) = cg.module.get_function("hr_int_array_slot_ptr") {
        let may_crashout = !cg.crashout_types.is_empty()
            && loop_may_invoke_crashout(
                body,
                &|name| {
                    // Non-range `for` passes `Some(iterable)` before binding its loop variable,
                    // so avoid mistaking it for an outer shadowed scalar of the same name.
                    if cond.is_some() && excluded_var.is_some_and(|ex| ex == name) {
                        return false;
                    }
                    let resolved = cg.resolve_var_name(name);
                    cg.variables.contains_key(&resolved)
                        && cg.var_hr_types.get(&resolved).is_some_and(|ty| {
                            is_unboxed_push_elem_ty(resolve_codegen_alias(cg, ty))
                        })
                },
                &|ty| is_unboxed_push_elem_ty(resolve_codegen_alias(cg, ty)),
            );
        if !may_crashout && cg.module.get_function("hr_array_push_int").is_some() {
            let mut names: Vec<String> = cg
                .var_hr_types
                .iter()
                .filter_map(|(name, ty)| {
                    if excluded_var.is_some_and(|ex| ex == name)
                        || cg.loop_mut_caches.int_pushes.contains_key(name)
                        || cg.cached_int_slices.contains_key(name)
                        || cg.resolve_var_name(name) != *name
                        || !cg.variables.contains_key(name)
                        || !is_unboxed_push_array_ty(cg, ty)
                    {
                        return None;
                    }
                    is_loop_cached_int_push_var(name, cond, body).then(|| name.clone())
                })
                .collect();
            names.sort();
            for name in names {
                let handle_slot = cg.variables[&name];
                let handle = cg
                    .builder
                    .build_load(i64_ty, handle_slot, "lpush_h")
                    .map_err(|e| expr_err(format!("{e}")))?;
                let raw_slot = cg
                    .builder
                    .build_call(slot_fn, &[handle.into()], "lpush_slot")
                    .map_err(|e| expr_err(format!("{e}")))?
                    .try_as_basic_value()
                    .basic()
                    .ok_or_else(|| expr_err("hr_int_array_slot_ptr returned void".to_string()))?
                    .into_pointer_value();
                let cached = CachedLlvmIntPushSlot {
                    slot: cg.create_entry_alloca(function, "lpush_s", ptr_ty.into()),
                    ptr: cg.create_entry_alloca(function, "lpush_p", ptr_ty.into()),
                    len: cg.create_entry_alloca(function, "lpush_l", i64_ty.into()),
                    cap: cg.create_entry_alloca(function, "lpush_c", i64_ty.into()),
                };
                cg.builder
                    .build_store(cached.slot, raw_slot)
                    .map_err(|e| expr_err(format!("{e}")))?;
                cg.builder
                    .build_store(cached.ptr, ptr_ty.const_null())
                    .map_err(|e| expr_err(format!("{e}")))?;
                load_slot_fields(cg, raw_slot, cached, function)?;
                cg.loop_mut_caches.int_pushes.insert(name.clone(), cached);
                guard.int_pushes.push(name);
            }
        }
    }

    Ok(guard)
}

/// Removes cache entries and emits `len` (and NUL) flushes. Must be called with `cg.builder`
/// positioned at the start of the loop's `exit_bb` BEFORE any post-loop statements or cleanups.
pub(crate) fn exit_and_flush_llvm_loop_mut_caches<'ctx>(
    cg: &mut Codegen<'ctx>,
    guard: LlvmLoopMutGuard,
    function: FunctionValue<'ctx>,
) -> Result<(), Vec<HrError>> {
    for name in guard.strs {
        if let Some(cached) = cg.loop_mut_caches.strs.remove(&name) {
            emit_flush_str(cg, cached, function)?;
        }
    }
    for name in guard.int_pushes {
        if let Some(cached) = cg.loop_mut_caches.int_pushes.remove(&name) {
            emit_flush_push_slot(cg, cached, function)?;
        }
    }
    Ok(())
}

/// Arguments describing a single `s ~> s o_o rhs` append step for [`try_emit_llvm_cached_str_append`].
pub(crate) struct CachedStrAppendArgs<'a, 'ctx> {
    pub(crate) resolved_name: &'a str,
    pub(crate) rhs_expr: &'a Expr,
    pub(crate) rhs_str: PointerValue<'ctx>,
    pub(crate) flag_slot: Option<PointerValue<'ctx>>,
    pub(crate) is_owned: IntValue<'ctx>,
    pub(crate) append_fn: FunctionValue<'ctx>,
    pub(crate) function: FunctionValue<'ctx>,
}

fn emit_str_slow_append<'ctx>(
    cg: &mut Codegen<'ctx>,
    cached: CachedLlvmGrowableStr<'ctx>,
    args: &CachedStrAppendArgs<'_, 'ctx>,
    is_grow_fn: FunctionValue<'ctx>,
) -> Result<PointerValue<'ctx>, Vec<HrError>> {
    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    emit_flush_str(cg, cached, args.function)?;
    let cur_acc = cg
        .builder
        .build_load(ptr_ty, cached.acc_slot, "sappend_acc")
        .map_err(|e| expr_err(format!("{e}")))?;
    let new_ptr = cg
        .builder
        .build_call(
            args.append_fn,
            &[cur_acc.into(), args.is_owned.into(), args.rhs_str.into()],
            "sappend_new",
        )
        .map_err(|e| expr_err(format!("{e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err("hr_str_append_owned returned void".to_string()))?
        .into_pointer_value();
    cg.builder
        .build_store(cached.acc_slot, new_ptr)
        .map_err(|e| expr_err(format!("{e}")))?;
    if let Some(fslot) = args.flag_slot {
        cg.builder
            .build_store(fslot, cg.bool_type().const_int(1, false))
            .map_err(|e| expr_err(format!("{e}")))?;
    }
    let grow_i64 = cg
        .builder
        .build_call(is_grow_fn, &[new_ptr.into()], "sappend_isg")
        .map_err(|e| expr_err(format!("{e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err("hr_str_is_growable returned void".to_string()))?
        .into_int_value();
    let now_grow = cg
        .builder
        .build_int_compare(IntPredicate::NE, grow_i64, i64_ty.const_zero(), "now_grow")
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.is_growable, now_grow)
        .map_err(|e| expr_err(format!("{e}")))?;

    let reload_bb = cg
        .context
        .append_basic_block(args.function, "sappend_reload");
    let clear_bb = cg
        .context
        .append_basic_block(args.function, "sappend_clear");
    let done_bb = cg
        .context
        .append_basic_block(args.function, "sappend_rdone");
    cg.builder
        .build_conditional_branch(now_grow, reload_bb, clear_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(reload_bb);
    let hl = byte_gep(
        cg,
        new_ptr,
        i64_ty.const_int(STR_HDR_LEN_OFFSET as u64, true),
        "hl",
    )?;
    let hc = byte_gep(
        cg,
        new_ptr,
        i64_ty.const_int(STR_HDR_CAP_OFFSET as u64, true),
        "hc",
    )?;
    let lv = cg
        .builder
        .build_load(i64_ty, hl, "new_len")
        .map_err(|e| expr_err(format!("{e}")))?;
    let cv = cg
        .builder
        .build_load(i64_ty, hc, "new_cap")
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.len, lv)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.cap, cv)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(clear_bb);
    cg.builder
        .build_store(cached.len, i64_ty.const_zero())
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.cap, i64_ty.const_zero())
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(done_bb);
    Ok(new_ptr)
}

/// Emits one cached append term for a loop-cached growable string. Always returns `Some(ptr)` when
/// `args.resolved_name` is cached so cached `len`/`cap` stay coherent even for dynamic RHS terms.
pub(crate) fn try_emit_llvm_cached_str_append<'ctx>(
    cg: &mut Codegen<'ctx>,
    args: &CachedStrAppendArgs<'_, 'ctx>,
) -> Result<Option<PointerValue<'ctx>>, Vec<HrError>> {
    let Some(&cached) = cg.loop_mut_caches.strs.get(args.resolved_name) else {
        return Ok(None);
    };
    let Some(is_grow_fn) = cg.module.get_function("hr_str_is_growable") else {
        return Ok(None);
    };
    let Some(lit_bytes) = inline_append_literal_bytes(args.rhs_expr) else {
        let p = emit_str_slow_append(cg, cached, args, is_grow_fn)?;
        return Ok(Some(p));
    };

    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let rhs_len = i64_ty.const_int(lit_bytes.len() as u64, false);
    let len = cg
        .builder
        .build_load(i64_ty, cached.len, "ca_len")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_int_value();
    let cap = cg
        .builder
        .build_load(i64_ty, cached.cap, "ca_cap")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_int_value();
    // Single branch: when uninitialized (`len=cap=0`), `rem=0` and `0 >_u rhs_len` (>=1) is false.
    let rem = cg
        .builder
        .build_int_sub(cap, len, "ca_rem")
        .map_err(|e| expr_err(format!("{e}")))?;
    let fits = cg
        .builder
        .build_int_compare(IntPredicate::UGT, rem, rhs_len, "ca_fits")
        .map_err(|e| expr_err(format!("{e}")))?;

    let fast_bb = cg.context.append_basic_block(args.function, "str_app_fast");
    let slow_bb = cg.context.append_basic_block(args.function, "str_app_slow");
    let done_bb = cg.context.append_basic_block(args.function, "str_app_done");
    cg.builder
        .build_conditional_branch(fits, fast_bb, slow_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(fast_bb);
    let fast_acc = cg
        .builder
        .build_load(ptr_ty, cached.acc_slot, "ca_acc")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_pointer_value();
    let dst = byte_gep(cg, fast_acc, len, "ca_dst")?;
    cg.builder
        .build_memcpy(dst, 1, args.rhs_str, 1, rhs_len)
        .map_err(|e| expr_err(format!("cached str memcpy failed: {e}")))?;
    let new_len = cg
        .builder
        .build_int_nuw_add(len, rhs_len, "ca_nlen")
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.len, new_len)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(slow_bb);
    let slow_acc = emit_str_slow_append(cg, cached, args, is_grow_fn)?;
    let slow_end_bb = cg
        .builder
        .get_insert_block()
        .ok_or_else(|| expr_err("missing slow append block".to_string()))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(done_bb);
    let phi = cg
        .builder
        .build_phi(ptr_ty, "ca_res")
        .map_err(|e| expr_err(format!("{e}")))?;
    phi.add_incoming(&[(&fast_acc, fast_bb), (&slow_acc, slow_end_bb)]);
    Ok(Some(phi.as_basic_value().into_pointer_value()))
}

/// Emits the single-branch inline `FastIntSlot` push when `collection` is a loop-cached local array.
pub(crate) fn try_emit_llvm_cached_int_push<'ctx>(
    cg: &mut Codegen<'ctx>,
    collection: &Expr,
    handle: IntValue<'ctx>,
    int_val: IntValue<'ctx>,
    push_int_fn: FunctionValue<'ctx>,
    function: FunctionValue<'ctx>,
) -> Result<bool, Vec<HrError>> {
    let Expr::Ident { name, .. } = collection else {
        return Ok(false);
    };
    let resolved = cg.resolve_var_name(name);
    let Some(&cached) = cg.loop_mut_caches.int_pushes.get(&resolved) else {
        return Ok(false);
    };
    let Some(slot_fn) = cg.module.get_function("hr_int_array_slot_ptr") else {
        return Ok(false);
    };

    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let len = cg
        .builder
        .build_load(i64_ty, cached.len, "cp_len")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_int_value();
    let cap = cg
        .builder
        .build_load(i64_ty, cached.cap, "cp_cap")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_int_value();
    let fits = cg
        .builder
        .build_int_compare(IntPredicate::ULT, len, cap, "cp_fits")
        .map_err(|e| expr_err(format!("{e}")))?;

    let fast_bb = cg.context.append_basic_block(function, "push_fast");
    let slow_bb = cg.context.append_basic_block(function, "push_slow");
    let done_bb = cg.context.append_basic_block(function, "push_done");
    cg.builder
        .build_conditional_branch(fits, fast_bb, slow_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(fast_bb);
    let data_ptr = cg
        .builder
        .build_load(ptr_ty, cached.ptr, "cp_ptr")
        .map_err(|e| expr_err(format!("{e}")))?
        .into_pointer_value();
    // SAFETY: `len < cap` guarantees `data_ptr[len]` lies within the live `Vec<i64>` allocation.
    let elem_ptr = unsafe {
        cg.builder
            .build_in_bounds_gep(i64_ty, data_ptr, &[len], "cp_ep")
    }
    .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(elem_ptr, int_val)
        .map_err(|e| expr_err(format!("{e}")))?;
    let next_len = cg
        .builder
        .build_int_nuw_add(len, i64_ty.const_int(1, false), "cp_nlen")
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_store(cached.len, next_len)
        .map_err(|e| expr_err(format!("{e}")))?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(slow_bb);
    emit_flush_push_slot(cg, cached, function)?;
    cg.builder
        .build_call(push_int_fn, &[handle.into(), int_val.into()], "cp_grow")
        .map_err(|e| expr_err(format!("{e}")))?;
    let new_slot = cg
        .builder
        .build_call(slot_fn, &[handle.into()], "cp_reslot")
        .map_err(|e| expr_err(format!("{e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err("hr_int_array_slot_ptr returned void".to_string()))?
        .into_pointer_value();
    cg.builder
        .build_store(cached.slot, new_slot)
        .map_err(|e| expr_err(format!("{e}")))?;
    load_slot_fields(cg, new_slot, cached, function)?;
    cg.builder
        .build_unconditional_branch(done_bb)
        .map_err(|e| expr_err(format!("{e}")))?;

    cg.builder.position_at_end(done_bb);
    Ok(true)
}
