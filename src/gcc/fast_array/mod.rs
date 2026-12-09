//! Direct `{ ptr, len }` TLS slice lowering, bulk integer array construction, and atomic
//! try-pop lowering for the GCC (`libgccjit`) backend.

mod boxed_and_loops;
mod loop_mut;

pub(crate) use boxed_and_loops::*;
pub(crate) use loop_mut::{
    enter_gcc_loop_mut_caches, exit_and_flush_gcc_loop_mut_caches, try_emit_gcc_cached_int_push,
    try_emit_gcc_cached_str_append, GccCachedStrAppendArgs, GccLoopMutCaches,
};

use crate::{
    ast::{types::HrType, Expr, Stmt},
    error::HrError,
    gcc::{
        ffi::{GccJitComparison, GccJitFunction, GccJitRValue},
        GccCodegen, GccVal,
    },
};

/// Function-scoped cached `{ ptr, len }` slice metadata for an array parameter proven strictly
/// non-resizing across the entire function body (including self-recursion).
#[derive(Debug, Clone, Copy)]
pub(crate) struct CachedGccIntSlice {
    pub(crate) handle: *mut GccJitRValue,
    pub(crate) ptr: *mut GccJitRValue,
    pub(crate) len: *mut GccJitRValue,
    pub(crate) is_fast: *mut GccJitRValue,
}

/// Populates `cg.cached_int_slices` at function entry for every inductively slice-invariant array param.
pub(crate) fn populate_gcc_fn_cached_slices(
    cg: &mut GccCodegen,
    f: &crate::ast::FunctionDecl,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    if f.is_plz_follow || !has_gcc_fast_slice(cg) {
        return Ok(());
    }
    for param in &f.params {
        if !is_gcc_static_int_array(cg, Some(&param.ty)) {
            continue;
        }
        if !gcc_fn_body_preserves_param_slice(&f.name, &param.name, &f.body) {
            continue;
        }
        let Some(&local) = cg.locals.get(&param.name) else {
            continue;
        };
        let Some((lty, lkind)) = cg.local_types.get(&param.name).cloned() else {
            continue;
        };
        let raw_val = GccVal {
            rval: cg.lvalue_as_rvalue(local),
            ty: lty,
            kind: lkind,
        };
        let deref = crate::gcc::expr_stdlib::deref_gcc_refs(cg, raw_val, Some(param.ty.clone()));
        let h_raw = cg.coerce_to_i64(deref);
        let h_loc = cg.new_local(func, cg.i64_ty, &cg.unique_name("cached_arr_h"));
        cg.emit_assign(h_loc, h_raw);
        let handle = cg.lvalue_as_rvalue(h_loc);
        let (ptr, len, is_fast) = emit_gcc_int_array_slice(cg, handle, func)?;
        cg.cached_int_slices.insert(
            param.name.clone(),
            CachedGccIntSlice {
                handle,
                ptr,
                len,
                is_fast,
            },
        );
    }
    Ok(())
}

pub(super) fn gcc_fn_body_preserves_param_slice(
    fn_name: &str,
    param_name: &str,
    body: &[Stmt],
) -> bool {
    body.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, param_name))
}

fn gcc_fn_stmt_inv(stmt: &Stmt, fn_name: &str, param_name: &str) -> bool {
    match stmt {
        Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
            name != param_name && gcc_fn_expr_inv(value, fn_name)
        }
        Stmt::Assignment { target, value, .. } => match target.as_ref() {
            Expr::Ident { name, .. } => name != param_name && gcc_fn_expr_inv(value, fn_name),
            Expr::Index { object, index, .. } => {
                gcc_fn_expr_inv(object, fn_name)
                    && gcc_fn_expr_inv(index, fn_name)
                    && gcc_fn_expr_inv(value, fn_name)
            }
            Expr::FieldAccess { object, .. } => {
                gcc_fn_expr_inv(object, fn_name) && gcc_fn_expr_inv(value, fn_name)
            }
            _ => false,
        },
        Stmt::ExprStmt { expr, .. } => gcc_fn_expr_inv(expr, fn_name),
        Stmt::Return { value, .. } => value.as_ref().is_none_or(|e| gcc_fn_expr_inv(e, fn_name)),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            gcc_fn_expr_inv(condition, fn_name)
                && then_body
                    .iter()
                    .all(|s| gcc_fn_stmt_inv(s, fn_name, param_name))
                && else_if_clauses.iter().all(|(c, b)| {
                    gcc_fn_expr_inv(c, fn_name)
                        && b.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, param_name))
                })
                && else_body
                    .as_ref()
                    .is_none_or(|b| b.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, param_name)))
        }
        Stmt::While {
            condition, body, ..
        } => {
            gcc_fn_expr_inv(condition, fn_name)
                && body.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, param_name))
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            body.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, param_name))
        }
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            variable != param_name
                && gcc_fn_expr_inv(iterable, fn_name)
                && body.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, param_name))
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => true,
        _ => false,
    }
}

pub(super) fn gcc_fn_expr_inv(expr: &Expr, fn_name: &str) -> bool {
    match expr {
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::BoolLit { .. }
        | Expr::CharLit { .. }
        | Expr::Ident { .. }
        | Expr::SelfRef { .. }
        | Expr::None { .. } => true,
        Expr::UnaryOp { operand, .. }
        | Expr::Length { value: operand, .. }
        | Expr::Cast { value: operand, .. }
        | Expr::Ref { value: operand, .. }
        | Expr::RefMut { value: operand, .. }
        | Expr::Deref { value: operand, .. }
        | Expr::FieldAccess {
            object: operand, ..
        } => gcc_fn_expr_inv(operand, fn_name),
        Expr::BinaryOp { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
            ..
        }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            ..
        } => gcc_fn_expr_inv(left, fn_name) && gcc_fn_expr_inv(right, fn_name),
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            matches!(method.as_str(), "len" | "is_empty" | "contains")
                && gcc_fn_expr_inv(receiver, fn_name)
                && args.iter().all(|a| gcc_fn_expr_inv(a, fn_name))
        }
        Expr::Call { callee, args, .. } => {
            let ok = match callee.as_ref() {
                Expr::Ident { name, .. } => name == fn_name,
                Expr::PathExpr { segments, .. } => segments.len() == 2 && segments[0] == "math",
                _ => false,
            };
            ok && args.iter().all(|a| gcc_fn_expr_inv(a, fn_name))
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            gcc_fn_expr_inv(condition, fn_name)
                && then_body.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, ""))
                && else_body.iter().all(|s| gcc_fn_stmt_inv(s, fn_name, ""))
        }
        _ => false,
    }
}

/// Resolves the concrete host `-march=<cpu>` flag once per process via the `gcc` driver, since
/// in-process `libgccjit.so` (`cc1`) requires the driver-expanded microarchitecture name rather
/// than literal `-march=native`.
pub(crate) fn detect_gcc_native_march() -> Option<&'static str> {
    static NATIVE_MARCH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NATIVE_MARCH
        .get_or_init(|| {
            let out = match std::process::Command::new("gcc")
                .args(["-march=native", "-Q", "--help=target"])
                .output()
            {
                Ok(output) => output,
                Err(_spawn_err) => return None,
            };
            if !out.status.success() {
                return None;
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("-march=") {
                    let cpu = rest.trim();
                    if !cpu.is_empty()
                        && cpu != "native"
                        && cpu.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'+'
                        })
                    {
                        return Some(format!("-march={cpu}"));
                    }
                }
            }
            None
        })
        .as_deref()
}

/// Declares the shared `hr-runtime` fast-slab & thread-flush C ABI symbols when linked.
pub(crate) fn declare_fast_array_runtime_fns(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let ptr_ty = cg.ptr_ty;
    let void_ty = cg.void_ty;
    let res_ty = cg.result_struct_ty;
    let slice_ty = cg.int_slice_ty;
    cg.declare_imported_fn(
        "hr_int_array_slice",
        slice_ty,
        &[("handle", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_int_array_slot_ptr",
        ptr_ty,
        &[("handle", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_array_from_ints",
        i64_ty,
        &[("ptr", ptr_ty), ("len", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_array_try_pop_int",
        res_ty,
        &[("handle", i64_ty)],
        HrType::Option(Box::new(HrType::Int)),
    );
    cg.declare_imported_fn("hr_thread_will_spawn", void_ty, &[], HrType::Void);
    cg.declare_imported_fn("hr_thread_spawn_failed", void_ty, &[], HrType::Void);
    cg.declare_imported_fn(
        "hr_oob_panic",
        void_ty,
        &[("index", i64_ty), ("len", i64_ty)],
        HrType::Void,
    );
}

/// Saturating IEEE-754 `f64 -> i64` conversion matching Rust `as i64` and `llvm.fptosi.sat.i64.f64`:
/// `NaN -> 0`, `>= 2^63 -> i64::MAX`, `<= -2^63 -> i64::MIN`, in-range -> truncated `i64`.
pub(crate) fn emit_gcc_fptosi_sat_i64(
    cg: &mut GccCodegen,
    fv: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> *mut GccJitRValue {
    const TWO_POW_63_F64: f64 = 9_223_372_036_854_775_808.0;
    let f_loc = cg.new_local(func, cg.f64_ty, &cg.unique_name("fptosi_in"));
    let out = cg.new_local(func, cg.i64_ty, &cg.unique_name("fptosi_out"));
    cg.emit_assign(f_loc, fv);
    cg.emit_assign(out, cg.const_i64(0));
    let x = cg.lvalue_as_rvalue(f_loc);

    let hi_bb = cg.new_block(func, &cg.unique_name("fptosi_chk_hi"));
    let lo_bb = cg.new_block(func, &cg.unique_name("fptosi_chk_lo"));
    let max_bb = cg.new_block(func, &cg.unique_name("fptosi_max"));
    let min_bb = cg.new_block(func, &cg.unique_name("fptosi_min"));
    let conv_bb = cg.new_block(func, &cg.unique_name("fptosi_conv"));
    let done_bb = cg.new_block(func, &cg.unique_name("fptosi_done"));

    let is_nan = cg.new_comparison(GccJitComparison::Ne, x, x);
    cg.emit_cond_br(is_nan, done_bb, hi_bb);

    cg.position_at(hi_bb);
    let ge_hi = cg.new_comparison(GccJitComparison::Ge, x, cg.const_f64(TWO_POW_63_F64));
    cg.emit_cond_br(ge_hi, max_bb, lo_bb);

    cg.position_at(max_bb);
    cg.emit_assign(out, cg.const_i64(i64::MAX));
    cg.emit_jump(done_bb);

    cg.position_at(lo_bb);
    let le_lo = cg.new_comparison(GccJitComparison::Le, x, cg.const_f64(-TWO_POW_63_F64));
    cg.emit_cond_br(le_lo, min_bb, conv_bb);

    cg.position_at(min_bb);
    cg.emit_assign(out, cg.const_i64(i64::MIN));
    cg.emit_jump(done_bb);

    cg.position_at(conv_bb);
    let casted =
        unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), x, cg.i64_ty) };
    cg.emit_assign(out, casted);
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    cg.lvalue_as_rvalue(out)
}

/// Returns `true` when the active GCC context links `hr-runtime` fast slice symbols.
#[inline]
pub(crate) fn has_gcc_fast_slice(cg: &GccCodegen) -> bool {
    cg.functions.contains_key("hr_int_array_slice") && cg.functions.contains_key("hr_oob_panic")
}

/// Emits `hr_int_array_slice(handle)` and stores its `(ptr, len)` fields into fresh locals.
pub(crate) fn emit_gcc_int_array_slice(
    cg: &mut GccCodegen,
    handle_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<(*mut GccJitRValue, *mut GccJitRValue, *mut GccJitRValue), Vec<HrError>> {
    let slice_rval = cg.emit_call("hr_int_array_slice", &[handle_i64])?;
    let slice_local = cg.new_local(func, cg.int_slice_ty, &cg.unique_name("arr_slice"));
    cg.emit_assign(slice_local, slice_rval);
    let sv = cg.lvalue_as_rvalue(slice_local);
    let ptr_rval = unsafe {
        (cg.lib.gcc_jit_rvalue_access_field)(sv, std::ptr::null_mut(), cg.int_slice_ptr_field)
    };
    let len_rval = unsafe {
        (cg.lib.gcc_jit_rvalue_access_field)(sv, std::ptr::null_mut(), cg.int_slice_len_field)
    };
    let ptr_local = cg.new_local(func, cg.i64_ptr_ty, &cg.unique_name("slice_ptr"));
    let len_local = cg.new_local(func, cg.i64_ty, &cg.unique_name("slice_len"));
    cg.emit_assign(ptr_local, ptr_rval);
    cg.emit_assign(len_local, len_rval);
    let null_i64_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, cg.i64_ptr_ty) };
    let is_fast = cg.new_comparison(
        GccJitComparison::Ne,
        cg.lvalue_as_rvalue(ptr_local),
        null_i64_ptr,
    );
    Ok((
        cg.lvalue_as_rvalue(ptr_local),
        cg.lvalue_as_rvalue(len_local),
        is_fast,
    ))
}

#[inline]
fn emit_gcc_unsigned_lt(
    cg: &GccCodegen,
    idx_i64: *mut GccJitRValue,
    len_i64: *mut GccJitRValue,
) -> *mut GccJitRValue {
    let idx_u = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), idx_i64, cg.u64_ty)
    };
    let len_u = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), len_i64, cg.u64_ty)
    };
    cg.new_comparison(GccJitComparison::Lt, idx_u, len_u)
}

/// Fast `#arr` / `arr's len` lowering via `hr_int_array_slice`, falling back to `hr_array_len`.
pub(crate) fn emit_gcc_fast_int_array_len(
    cg: &mut GccCodegen,
    handle_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    if !has_gcc_fast_slice(cg) {
        return cg.emit_call("hr_array_len", &[handle_i64]);
    }
    let (_ptr, slen, is_fast) = emit_gcc_int_array_slice(cg, handle_i64, func)?;
    let out = cg.new_local(func, cg.i64_ty, &cg.unique_name("arr_len_out"));
    cg.emit_assign(out, slen);
    let slow_bb = cg.new_block(func, &cg.unique_name("arr_len_slow"));
    let done_bb = cg.new_block(func, &cg.unique_name("arr_len_done"));
    cg.emit_cond_br(is_fast, done_bb, slow_bb);

    cg.position_at(slow_bb);
    let slow_len = cg.emit_call("hr_array_len", &[handle_i64])?;
    cg.emit_assign(out, slow_len);
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(cg.lvalue_as_rvalue(out))
}

pub(crate) fn emit_gcc_cached_int_array_get(
    cg: &mut GccCodegen,
    cached: CachedGccIntSlice,
    idx_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    emit_gcc_get_with_slice(cg, cached, idx_i64, func)
}

pub(crate) fn emit_gcc_cached_int_array_set(
    cg: &mut GccCodegen,
    cached: CachedGccIntSlice,
    idx_i64: *mut GccJitRValue,
    val_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    emit_gcc_set_with_slice(cg, cached, idx_i64, val_i64, func)
}

pub(crate) fn emit_gcc_cached_int_array_len(
    cg: &mut GccCodegen,
    cached: CachedGccIntSlice,
    func: *mut GccJitFunction,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    let out = cg.new_local(func, cg.i64_ty, &cg.unique_name("arr_len_out"));
    cg.emit_assign(out, cached.len);
    let slow_bb = cg.new_block(func, &cg.unique_name("arr_len_slow"));
    let done_bb = cg.new_block(func, &cg.unique_name("arr_len_done"));
    cg.emit_cond_br(cached.is_fast, done_bb, slow_bb);
    cg.position_at(slow_bb);
    let slow_len = cg.emit_call("hr_array_len", &[cached.handle])?;
    cg.emit_assign(out, slow_len);
    cg.emit_jump(done_bb);
    cg.position_at(done_bb);
    Ok(cg.lvalue_as_rvalue(out))
}

/// Fast `arr@idx` read via `hr_int_array_slice`, falling back to `hr_array_get_int`.
pub(crate) fn emit_gcc_fast_int_array_get(
    cg: &mut GccCodegen,
    handle_i64: *mut GccJitRValue,
    idx_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    if !has_gcc_fast_slice(cg) {
        return cg.emit_call("hr_array_get_int", &[handle_i64, idx_i64]);
    }
    let (ptr, len, is_fast) = emit_gcc_int_array_slice(cg, handle_i64, func)?;
    emit_gcc_get_with_slice(
        cg,
        CachedGccIntSlice {
            handle: handle_i64,
            ptr,
            len,
            is_fast,
        },
        idx_i64,
        func,
    )
}

fn emit_gcc_get_with_slice(
    cg: &mut GccCodegen,
    cached: CachedGccIntSlice,
    idx_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<*mut GccJitRValue, Vec<HrError>> {
    let (handle_i64, sptr, slen, is_fast) = (cached.handle, cached.ptr, cached.len, cached.is_fast);
    let out = cg.new_local(func, cg.i64_ty, &cg.unique_name("arr_get_out"));
    let fast_bb = cg.new_block(func, &cg.unique_name("arr_get_fast"));
    let hit_bb = cg.new_block(func, &cg.unique_name("arr_get_hit"));
    let oob_bb = cg.new_block(func, &cg.unique_name("arr_get_oob"));
    let slow_bb = cg.new_block(func, &cg.unique_name("arr_get_slow"));
    let done_bb = cg.new_block(func, &cg.unique_name("arr_get_done"));
    cg.emit_cond_br(is_fast, fast_bb, slow_bb);

    cg.position_at(fast_bb);
    let in_bounds = emit_gcc_unsigned_lt(cg, idx_i64, slen);
    cg.emit_cond_br(in_bounds, hit_bb, oob_bb);

    cg.position_at(oob_bb);
    cg.emit_void_call("hr_oob_panic", &[idx_i64, slen])?;
    cg.emit_assign(out, cg.const_i64(0));
    cg.emit_jump(done_bb);

    cg.position_at(hit_bb);
    let elem_lv = unsafe {
        (cg.lib.gcc_jit_context_new_array_access)(cg.ctxt, std::ptr::null_mut(), sptr, idx_i64)
    };
    cg.emit_assign(out, cg.lvalue_as_rvalue(elem_lv));
    cg.emit_jump(done_bb);

    cg.position_at(slow_bb);
    let slow_v = cg.emit_call("hr_array_get_int", &[handle_i64, idx_i64])?;
    cg.emit_assign(out, slow_v);
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(cg.lvalue_as_rvalue(out))
}

/// Fast `arr@idx ~> val` store via `hr_int_array_slice`, falling back to `hr_array_set_int`.
pub(crate) fn emit_gcc_fast_int_array_set(
    cg: &mut GccCodegen,
    handle_i64: *mut GccJitRValue,
    idx_i64: *mut GccJitRValue,
    val_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    if !has_gcc_fast_slice(cg) {
        return cg.emit_void_call("hr_array_set_int", &[handle_i64, idx_i64, val_i64]);
    }
    let (ptr, len, is_fast) = emit_gcc_int_array_slice(cg, handle_i64, func)?;
    emit_gcc_set_with_slice(
        cg,
        CachedGccIntSlice {
            handle: handle_i64,
            ptr,
            len,
            is_fast,
        },
        idx_i64,
        val_i64,
        func,
    )
}

fn emit_gcc_set_with_slice(
    cg: &mut GccCodegen,
    cached: CachedGccIntSlice,
    idx_i64: *mut GccJitRValue,
    val_i64: *mut GccJitRValue,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    let (handle_i64, sptr, slen, is_fast) = (cached.handle, cached.ptr, cached.len, cached.is_fast);
    let fast_bb = cg.new_block(func, &cg.unique_name("arr_set_fast"));
    let hit_bb = cg.new_block(func, &cg.unique_name("arr_set_hit"));
    let oob_bb = cg.new_block(func, &cg.unique_name("arr_set_oob"));
    let slow_bb = cg.new_block(func, &cg.unique_name("arr_set_slow"));
    let done_bb = cg.new_block(func, &cg.unique_name("arr_set_done"));
    cg.emit_cond_br(is_fast, fast_bb, slow_bb);

    cg.position_at(fast_bb);
    let in_bounds = emit_gcc_unsigned_lt(cg, idx_i64, slen);
    cg.emit_cond_br(in_bounds, hit_bb, oob_bb);

    cg.position_at(oob_bb);
    cg.emit_void_call("hr_oob_panic", &[idx_i64, slen])?;
    cg.emit_jump(done_bb);

    cg.position_at(hit_bb);
    let elem_lv = unsafe {
        (cg.lib.gcc_jit_context_new_array_access)(cg.ctxt, std::ptr::null_mut(), sptr, idx_i64)
    };
    cg.emit_assign(elem_lv, val_i64);
    cg.emit_jump(done_bb);

    cg.position_at(slow_bb);
    cg.emit_void_call("hr_array_set_int", &[handle_i64, idx_i64, val_i64])?;
    cg.emit_jump(done_bb);

    cg.position_at(done_bb);
    Ok(())
}
