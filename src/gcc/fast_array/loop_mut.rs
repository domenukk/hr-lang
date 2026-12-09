//! Register-cached loop-body mutation fast paths for the GCC (`libgccjit`) backend.
//!
//! Mirrors the LLVM fast path and shares eligibility & layout constants from
//! [`crate::middle::loop_fast`]:
//! - Owned-string append (`s ~> s o_o "lit"`) backed by `GrowableHeader { len, cap }`.
//! - Unboxed TLS integer-array push (`yeet arr / val //`) backed by `FastIntSlot { ptr, len, cap }`.

use rustc_hash::FxHashMap as HashMap;

use super::emit_gcc_unsigned_lt;
use crate::{
    ast::{types::HrType, Expr, Stmt},
    error::HrError,
    gcc::{
        ffi::{
            GccJitBinaryOp, GccJitComparison, GccJitFunction, GccJitLValue, GccJitRValue,
            GccJitType, GccJitTypes,
        },
        GccCodegen, GccTargetArch,
    },
    middle::loop_fast::{
        inline_append_literal_bytes, is_loop_cached_int_push_var, is_loop_cached_str_append_var,
        is_unboxed_push_elem_ty, loop_may_invoke_crashout, INT_SLOT_CAP_OFFSET,
        INT_SLOT_LEN_OFFSET, INT_SLOT_PTR_OFFSET, STR_HDR_CAP_OFFSET, STR_HDR_LEN_OFFSET,
    },
};

const WORD_BYTES: i64 = 8;
const STR_HDR_LEN_WORD: i64 = STR_HDR_LEN_OFFSET / WORD_BYTES;
const STR_HDR_CAP_WORD: i64 = STR_HDR_CAP_OFFSET / WORD_BYTES;
const INT_SLOT_PTR_WORD: i64 = INT_SLOT_PTR_OFFSET / WORD_BYTES;
const INT_SLOT_LEN_WORD: i64 = INT_SLOT_LEN_OFFSET / WORD_BYTES;
const INT_SLOT_CAP_WORD: i64 = INT_SLOT_CAP_OFFSET / WORD_BYTES;
/// Upper bound on literal bytes emitted as direct byte stores (GCC `-O3` merges them into wide moves).
const MAX_GCC_INLINE_LITERAL_BYTES: usize = 32;

/// Active loop-scoped mutation caches stored on [`GccCodegen`].
#[derive(Default)]
pub(crate) struct GccLoopMutCaches {
    pub(crate) strs: HashMap<String, CachedGccGrowableStr>,
    pub(crate) int_pushes: HashMap<String, CachedGccIntPushSlot>,
}

impl GccLoopMutCaches {
    pub(crate) fn clear(&mut self) {
        self.strs.clear();
        self.int_pushes.clear();
    }
}

/// Locals mirroring a write-only growable string inside a loop (`!is_growable => len == cap == 0`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CachedGccGrowableStr {
    pub(crate) acc_local: *mut GccJitLValue,
    pub(crate) is_growable: *mut GccJitLValue,
    pub(crate) len: *mut GccJitLValue,
    pub(crate) cap: *mut GccJitLValue,
}

/// Locals mirroring a write-only unboxed TLS `FastIntSlot` inside a loop (`slot == null => len == cap == 0`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CachedGccIntPushSlot {
    pub(crate) slot: *mut GccJitLValue,
    pub(crate) ptr: *mut GccJitLValue,
    pub(crate) len: *mut GccJitLValue,
    pub(crate) cap: *mut GccJitLValue,
}

/// Guard holding variable names registered for a single GCC loop.
pub(crate) struct GccLoopMutGuard {
    strs: Vec<String>,
    int_pushes: Vec<String>,
}

/// Arguments for a single GCC cached string append term.
pub(crate) struct GccCachedStrAppendArgs<'a> {
    pub(crate) resolved_name: &'a str,
    pub(crate) rhs_expr: &'a Expr,
    pub(crate) rhs_ptr: *mut GccJitRValue,
    pub(crate) dst_flag: Option<*mut GccJitLValue>,
    pub(crate) is_owned: *mut GccJitRValue,
    pub(crate) func: *mut GccJitFunction,
}

#[inline]
fn gcc_cast(cg: &GccCodegen, rv: *mut GccJitRValue, ty: *mut GccJitType) -> *mut GccJitRValue {
    // SAFETY: `cg.ctxt`, `rv`, and `ty` are live handles created in the current libgccjit context.
    unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), rv, ty) }
}

#[inline]
fn gcc_u8_ty(cg: &GccCodegen) -> *mut GccJitType {
    // SAFETY: `cg.ctxt` is a live libgccjit context.
    unsafe { (cg.lib.gcc_jit_context_get_type)(cg.ctxt, GccJitTypes::UnsignedChar) }
}

#[inline]
fn gcc_ptr_to(cg: &GccCodegen, ty: *mut GccJitType) -> *mut GccJitType {
    // SAFETY: `ty` is a live non-null libgccjit type in `cg.ctxt`.
    unsafe { (cg.lib.gcc_jit_type_get_pointer)(ty) }
}

#[inline]
fn gcc_arr_elem(
    cg: &GccCodegen,
    ptr: *mut GccJitRValue,
    idx: *mut GccJitRValue,
) -> *mut GccJitLValue {
    // SAFETY: `ptr` is a pointer-typed rvalue and `idx` is an integer rvalue in `cg.ctxt`.
    unsafe { (cg.lib.gcc_jit_context_new_array_access)(cg.ctxt, std::ptr::null_mut(), ptr, idx) }
}

#[inline]
fn gcc_bin_i64(
    cg: &GccCodegen,
    op: GccJitBinaryOp,
    a: *mut GccJitRValue,
    b: *mut GccJitRValue,
) -> *mut GccJitRValue {
    // SAFETY: `a` and `b` are `i64`-typed rvalues in `cg.ctxt`.
    unsafe {
        (cg.lib.gcc_jit_context_new_binary_op)(cg.ctxt, std::ptr::null_mut(), op, cg.i64_ty, a, b)
    }
}

#[inline]
fn gcc_ptr_non_null(
    cg: &GccCodegen,
    ptr: *mut GccJitRValue,
    ty: *mut GccJitType,
) -> *mut GccJitRValue {
    // SAFETY: `ty` is a pointer type belonging to `cg.ctxt`.
    let null_p = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, ty) };
    cg.new_comparison(GccJitComparison::Ne, ptr, null_p)
}

fn is_unboxed_gcc_push_array(cg: &GccCodegen, ty: &HrType) -> bool {
    let HrType::Array(inner) = crate::gcc::expr_stdlib::resolve_gcc_alias(cg, ty.clone()) else {
        return false;
    };
    is_unboxed_push_elem_ty(&crate::gcc::expr_stdlib::resolve_gcc_alias(cg, *inner))
}

fn load_gcc_slot_fields(
    cg: &mut GccCodegen,
    slot_ptr: *mut GccJitRValue,
    cached: CachedGccIntPushSlot,
    func: *mut GccJitFunction,
) {
    let non_null = gcc_ptr_non_null(cg, slot_ptr, cg.ptr_ty);
    let load_bb = cg.new_block(func, &cg.unique_name("gpush_sload"));
    let null_bb = cg.new_block(func, &cg.unique_name("gpush_snull"));
    let done_bb = cg.new_block(func, &cg.unique_name("gpush_sdone"));
    cg.emit_cond_br(non_null, load_bb, null_bb);

    cg.position_at(load_bb);
    let ptr_ptr_ty = gcc_ptr_to(cg, cg.i64_ptr_ty);
    let as_ptr_arr = gcc_cast(cg, slot_ptr, ptr_ptr_ty);
    let as_i64_arr = gcc_cast(cg, slot_ptr, cg.i64_ptr_ty);
    let data_p = cg.lvalue_as_rvalue(gcc_arr_elem(
        cg,
        as_ptr_arr,
        cg.const_i64(INT_SLOT_PTR_WORD),
    ));
    let len_v = cg.lvalue_as_rvalue(gcc_arr_elem(
        cg,
        as_i64_arr,
        cg.const_i64(INT_SLOT_LEN_WORD),
    ));
    let cap_v = cg.lvalue_as_rvalue(gcc_arr_elem(
        cg,
        as_i64_arr,
        cg.const_i64(INT_SLOT_CAP_WORD),
    ));
    cg.emit_assign(cached.ptr, data_p);
    cg.emit_assign(cached.len, len_v);
    cg.emit_assign(cached.cap, cap_v);
    cg.emit_jump(done_bb);

    cg.position_at(null_bb);
    cg.emit_assign(cached.len, cg.const_i64(0));
    cg.emit_assign(cached.cap, cg.const_i64(0));
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
}

fn emit_gcc_flush_str(
    cg: &mut GccCodegen,
    cached: CachedGccGrowableStr,
    func: *mut GccJitFunction,
) {
    let flush_bb = cg.new_block(func, &cg.unique_name("gstr_flush"));
    let done_bb = cg.new_block(func, &cg.unique_name("gstr_fdone"));
    cg.emit_cond_br(cg.lvalue_as_rvalue(cached.is_growable), flush_bb, done_bb);

    cg.position_at(flush_bb);
    let acc = cg.lvalue_as_rvalue(cached.acc_local);
    let len = cg.lvalue_as_rvalue(cached.len);
    let u8_ty = gcc_u8_ty(cg);
    let bytes_p = gcc_cast(cg, acc, gcc_ptr_to(cg, u8_ty));
    cg.emit_assign(
        gcc_arr_elem(cg, bytes_p, len),
        gcc_cast(cg, cg.const_i64(0), u8_ty),
    );
    let words_p = gcc_cast(cg, acc, cg.i64_ptr_ty);
    cg.emit_assign(
        gcc_arr_elem(cg, words_p, cg.const_i64(STR_HDR_LEN_WORD)),
        len,
    );
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
}

fn emit_gcc_flush_push_slot(
    cg: &mut GccCodegen,
    cached: CachedGccIntPushSlot,
    func: *mut GccJitFunction,
) {
    let slot = cg.lvalue_as_rvalue(cached.slot);
    let flush_bb = cg.new_block(func, &cg.unique_name("gpush_flush"));
    let done_bb = cg.new_block(func, &cg.unique_name("gpush_fdone"));
    cg.emit_cond_br(gcc_ptr_non_null(cg, slot, cg.ptr_ty), flush_bb, done_bb);

    cg.position_at(flush_bb);
    let words_p = gcc_cast(cg, slot, cg.i64_ptr_ty);
    cg.emit_assign(
        gcc_arr_elem(cg, words_p, cg.const_i64(INT_SLOT_LEN_WORD)),
        cg.lvalue_as_rvalue(cached.len),
    );
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
}

/// Initializes loop-scoped GCC mutation caches before branching into the loop header.
pub(crate) fn enter_gcc_loop_mut_caches(
    cg: &mut GccCodegen,
    cond: Option<&Expr>,
    excluded_var: Option<&str>,
    body: &[Stmt],
    func: *mut GccJitFunction,
) -> Result<GccLoopMutGuard, Vec<HrError>> {
    let mut guard = GccLoopMutGuard {
        strs: Vec::new(),
        int_pushes: Vec::new(),
    };
    if !cfg!(target_pointer_width = "64") || cg.target != GccTargetArch::Native {
        return Ok(guard);
    }
    if cg.functions.contains_key("hr_str_append_owned")
        && cg.functions.contains_key("hr_str_is_growable")
    {
        let mut names: Vec<String> = cg
            .local_hr_types
            .iter()
            .filter_map(|(name, ty)| {
                if excluded_var.is_some_and(|ex| ex == name)
                    || cg.loop_mut_caches.strs.contains_key(name)
                    || cg.resolve_var_name(name) != *name
                    || !cg.locals.contains_key(name)
                    || crate::gcc::expr_stdlib::resolve_gcc_alias(cg, ty.clone()) != HrType::Str
                {
                    return None;
                }
                is_loop_cached_str_append_var(name, cond, body).then(|| name.clone())
            })
            .collect();
        names.sort();
        for name in names {
            let cached = CachedGccGrowableStr {
                acc_local: cg.locals[&name],
                is_growable: cg.new_local(func, cg.bool_ty, &cg.unique_name("glstr_g")),
                len: cg.new_local(func, cg.i64_ty, &cg.unique_name("glstr_l")),
                cap: cg.new_local(func, cg.i64_ty, &cg.unique_name("glstr_c")),
            };
            cg.emit_assign(cached.is_growable, cg.const_bool(false));
            cg.emit_assign(cached.len, cg.const_i64(0));
            cg.emit_assign(cached.cap, cg.const_i64(0));
            cg.loop_mut_caches.strs.insert(name.clone(), cached);
            guard.strs.push(name);
        }
    }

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
                cg.locals.contains_key(&resolved)
                    && cg.local_hr_types.get(&resolved).is_some_and(|ty| {
                        is_unboxed_push_elem_ty(&crate::gcc::expr_stdlib::resolve_gcc_alias(
                            cg,
                            ty.clone(),
                        ))
                    })
            },
            &|ty| {
                is_unboxed_push_elem_ty(&crate::gcc::expr_stdlib::resolve_gcc_alias(cg, ty.clone()))
            },
        );
    if !may_crashout
        && cg.functions.contains_key("hr_int_array_slot_ptr")
        && cg.functions.contains_key("hr_array_push_int")
    {
        let mut names: Vec<String> = cg
            .local_hr_types
            .iter()
            .filter_map(|(name, ty)| {
                if excluded_var.is_some_and(|ex| ex == name)
                    || cg.loop_mut_caches.int_pushes.contains_key(name)
                    || cg.cached_int_slices.contains_key(name)
                    || cg.resolve_var_name(name) != *name
                    || !cg.locals.contains_key(name)
                    || !is_unboxed_gcc_push_array(cg, ty)
                {
                    return None;
                }
                is_loop_cached_int_push_var(name, cond, body).then(|| name.clone())
            })
            .collect();
        names.sort();
        for name in names {
            let handle = cg.lvalue_as_rvalue(cg.locals[&name]);
            let raw_slot = cg.emit_call("hr_int_array_slot_ptr", &[handle])?;
            let cached = CachedGccIntPushSlot {
                slot: cg.new_local(func, cg.ptr_ty, &cg.unique_name("glpush_s")),
                ptr: cg.new_local(func, cg.i64_ptr_ty, &cg.unique_name("glpush_p")),
                len: cg.new_local(func, cg.i64_ty, &cg.unique_name("glpush_l")),
                cap: cg.new_local(func, cg.i64_ty, &cg.unique_name("glpush_c")),
            };
            let null_i64_p = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, cg.i64_ptr_ty) };
            cg.emit_assign(cached.slot, raw_slot);
            cg.emit_assign(cached.ptr, null_i64_p);
            load_gcc_slot_fields(cg, cg.lvalue_as_rvalue(cached.slot), cached, func);
            cg.loop_mut_caches.int_pushes.insert(name.clone(), cached);
            guard.int_pushes.push(name);
        }
    }

    Ok(guard)
}

/// Removes cache entries and emits flushes; must be called right after `cg.position_at(exit_bb)`.
pub(crate) fn exit_and_flush_gcc_loop_mut_caches(
    cg: &mut GccCodegen,
    guard: GccLoopMutGuard,
    func: *mut GccJitFunction,
) {
    for name in guard.strs {
        if let Some(cached) = cg.loop_mut_caches.strs.remove(&name) {
            emit_gcc_flush_str(cg, cached, func);
        }
    }
    for name in guard.int_pushes {
        if let Some(cached) = cg.loop_mut_caches.int_pushes.remove(&name) {
            emit_gcc_flush_push_slot(cg, cached, func);
        }
    }
}

fn emit_gcc_str_slow_append(
    cg: &mut GccCodegen,
    cached: CachedGccGrowableStr,
    args: &GccCachedStrAppendArgs<'_>,
) -> Result<(), Vec<HrError>> {
    emit_gcc_flush_str(cg, cached, args.func);
    let cur_acc = cg.lvalue_as_rvalue(cached.acc_local);
    let next_ptr = cg.emit_call(
        "hr_str_append_owned",
        &[cur_acc, args.is_owned, args.rhs_ptr],
    )?;
    cg.emit_assign(cached.acc_local, next_ptr);
    if let Some(flag_lv) = args.dst_flag {
        cg.emit_assign(flag_lv, cg.const_bool(true));
    }
    let stored_acc = cg.lvalue_as_rvalue(cached.acc_local);
    let grow_i64 = cg.emit_call("hr_str_is_growable", &[stored_acc])?;
    let now_grow = cg.new_comparison(GccJitComparison::Ne, grow_i64, cg.const_i64(0));
    cg.emit_assign(cached.is_growable, now_grow);

    let reload_bb = cg.new_block(args.func, &cg.unique_name("gstr_reload"));
    let clear_bb = cg.new_block(args.func, &cg.unique_name("gstr_clear"));
    let done_bb = cg.new_block(args.func, &cg.unique_name("gstr_rdone"));
    cg.emit_cond_br(cg.lvalue_as_rvalue(cached.is_growable), reload_bb, clear_bb);

    cg.position_at(reload_bb);
    let words_p = gcc_cast(cg, cg.lvalue_as_rvalue(cached.acc_local), cg.i64_ptr_ty);
    cg.emit_assign(
        cached.len,
        cg.lvalue_as_rvalue(gcc_arr_elem(cg, words_p, cg.const_i64(STR_HDR_LEN_WORD))),
    );
    cg.emit_assign(
        cached.cap,
        cg.lvalue_as_rvalue(gcc_arr_elem(cg, words_p, cg.const_i64(STR_HDR_CAP_WORD))),
    );
    cg.emit_jump(done_bb);

    cg.position_at(clear_bb);
    cg.emit_assign(cached.len, cg.const_i64(0));
    cg.emit_assign(cached.cap, cg.const_i64(0));
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(())
}

/// Emits one cached string append term for a loop-cached GCC growable string.
pub(crate) fn try_emit_gcc_cached_str_append(
    cg: &mut GccCodegen,
    args: &GccCachedStrAppendArgs<'_>,
) -> Result<Option<*mut GccJitRValue>, Vec<HrError>> {
    let Some(&cached) = cg.loop_mut_caches.strs.get(args.resolved_name) else {
        return Ok(None);
    };
    let lit = inline_append_literal_bytes(args.rhs_expr)
        .filter(|b| b.len() <= MAX_GCC_INLINE_LITERAL_BYTES);
    let Some(lit_bytes) = lit else {
        emit_gcc_str_slow_append(cg, cached, args)?;
        return Ok(Some(cg.lvalue_as_rvalue(cached.acc_local)));
    };

    let len = cg.lvalue_as_rvalue(cached.len);
    let cap = cg.lvalue_as_rvalue(cached.cap);
    let rem = gcc_bin_i64(cg, GccJitBinaryOp::Minus, cap, len);
    let rhs_len = cg.const_i64(lit_bytes.len() as i64);
    let fits = cg.new_comparison(
        GccJitComparison::Gt,
        gcc_cast(cg, rem, cg.u64_ty),
        gcc_cast(cg, rhs_len, cg.u64_ty),
    );

    let fast_bb = cg.new_block(args.func, &cg.unique_name("gstr_fast"));
    let slow_bb = cg.new_block(args.func, &cg.unique_name("gstr_slow"));
    let done_bb = cg.new_block(args.func, &cg.unique_name("gstr_done"));
    cg.emit_cond_br(fits, fast_bb, slow_bb);

    cg.position_at(fast_bb);
    let u8_ty = gcc_u8_ty(cg);
    let bytes_p = gcc_cast(
        cg,
        cg.lvalue_as_rvalue(cached.acc_local),
        gcc_ptr_to(cg, u8_ty),
    );
    let base_len = cg.lvalue_as_rvalue(cached.len);
    for (idx, &byte) in lit_bytes.iter().enumerate() {
        let off = if idx == 0 {
            base_len
        } else {
            gcc_bin_i64(cg, GccJitBinaryOp::Plus, base_len, cg.const_i64(idx as i64))
        };
        cg.emit_assign(
            gcc_arr_elem(cg, bytes_p, off),
            gcc_cast(cg, cg.const_i64(i64::from(byte)), u8_ty),
        );
    }
    cg.emit_assign(
        cached.len,
        gcc_bin_i64(cg, GccJitBinaryOp::Plus, base_len, rhs_len),
    );
    cg.emit_jump(done_bb);

    cg.position_at(slow_bb);
    emit_gcc_str_slow_append(cg, cached, args)?;
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(Some(cg.lvalue_as_rvalue(cached.acc_local)))
}

/// Emits the single-branch inline `FastIntSlot` push when `collection` is a loop-cached GCC array.
pub(crate) fn try_emit_gcc_cached_int_push(
    cg: &mut GccCodegen,
    collection: &Expr,
    handle: *mut GccJitRValue,
    val_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<bool, Vec<HrError>> {
    let Expr::Ident { name, .. } = collection else {
        return Ok(false);
    };
    let resolved = cg.resolve_var_name(name);
    let Some(&cached) = cg.loop_mut_caches.int_pushes.get(&resolved) else {
        return Ok(false);
    };

    let len = cg.lvalue_as_rvalue(cached.len);
    let cap = cg.lvalue_as_rvalue(cached.cap);
    let fits = emit_gcc_unsigned_lt(cg, len, cap);

    let fast_bb = cg.new_block(func, &cg.unique_name("gpush_fast"));
    let slow_bb = cg.new_block(func, &cg.unique_name("gpush_slow"));
    let done_bb = cg.new_block(func, &cg.unique_name("gpush_done"));
    cg.emit_cond_br(fits, fast_bb, slow_bb);

    cg.position_at(fast_bb);
    let cur_len = cg.lvalue_as_rvalue(cached.len);
    cg.emit_assign(
        gcc_arr_elem(cg, cg.lvalue_as_rvalue(cached.ptr), cur_len),
        val_i64,
    );
    cg.emit_assign(
        cached.len,
        gcc_bin_i64(cg, GccJitBinaryOp::Plus, cur_len, cg.const_i64(1)),
    );
    cg.emit_jump(done_bb);

    cg.position_at(slow_bb);
    emit_gcc_flush_push_slot(cg, cached, func);
    cg.emit_void_call("hr_array_push_int", &[handle, val_i64])?;
    let new_slot = cg.emit_call("hr_int_array_slot_ptr", &[handle])?;
    cg.emit_assign(cached.slot, new_slot);
    load_gcc_slot_fields(cg, cg.lvalue_as_rvalue(cached.slot), cached, func);
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(true)
}
