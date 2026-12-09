//! Standalone host `libc`-backed heap-string tracking, `hr_str_free`, and `hr_clone`
//! for GCC `--jit` / `--link-bin` builds when `libhr_runtime.a` is absent.

use super::{call_eval, call_rval};
use crate::{
    ast::types::HrType,
    gcc::{
        ffi::{
            GccJitBinaryOp, GccJitComparison, GccJitFunction, GccJitGlobalKind, GccJitLValue,
            GccJitRValue,
        },
        m68k_runtime::register_internal_fn,
        GccCodegen,
    },
};

const MUTEX_WORDS: std::ffi::c_ulong = 8;

fn new_internal_global(
    cg: &GccCodegen,
    ty: *mut crate::gcc::ffi::GccJitType,
    name: &str,
) -> *mut GccJitLValue {
    let c_name = cg.c_str(name);
    unsafe {
        (cg.lib.gcc_jit_context_new_global)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitGlobalKind::Internal,
            ty,
            c_name.as_ptr(),
        )
    }
}

fn global_addr_void(cg: &GccCodegen, glob: *mut GccJitLValue) -> *mut GccJitRValue {
    let addr = cg.lvalue_address(glob);
    unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), addr, cg.ptr_ty) }
}

fn ptr_to_i64(cg: &GccCodegen, ptr_rval: *mut GccJitRValue) -> *mut GccJitRValue {
    unsafe {
        let as_size_t = (cg.lib.gcc_jit_context_new_bitcast)(
            cg.ctxt,
            std::ptr::null_mut(),
            ptr_rval,
            cg.size_t_ty,
        );
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), as_size_t, cg.i64_ty)
    }
}

fn i64_to_str_ptr(cg: &GccCodegen, val_rval: *mut GccJitRValue) -> *mut GccJitRValue {
    unsafe {
        let as_size_t = (cg.lib.gcc_jit_context_new_cast)(
            cg.ctxt,
            std::ptr::null_mut(),
            val_rval,
            cg.size_t_ty,
        );
        (cg.lib.gcc_jit_context_new_bitcast)(
            cg.ctxt,
            std::ptr::null_mut(),
            as_size_t,
            cg.const_char_ptr_ty,
        )
    }
}

pub(super) struct StandaloneStringTracker {
    pub(super) track_fn: *mut GccJitFunction,
    pub(super) free_fn: *mut GccJitFunction,
    mtx_glob: *mut GccJitLValue,
    ptrs_glob: *mut GccJitLValue,
    len_glob: *mut GccJitLValue,
    mtx_lock_fn: *mut GccJitFunction,
    mtx_unlock_fn: *mut GccJitFunction,
}

/// Emits mutex-synchronized heap-string registration (`__hr_standalone_str_track`) and
/// safe tracked `hr_str_free` for standalone host GCC binaries.
pub(super) fn emit_standalone_string_tracker(
    cg: &mut GccCodegen,
    libc_free_fn: *mut GccJitFunction,
) -> StandaloneStringTracker {
    let i64_ty = cg.i64_ty;
    let size_t_ty = cg.size_t_ty;
    let void_ty = cg.void_ty;
    let ptr_ty = cg.ptr_ty;
    let str_ty = cg.const_char_ptr_ty;
    let i64_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(i64_ty) };

    let mtx_lock_fn = *cg
        .functions
        .get("pthread_mutex_lock")
        .expect("pthread_mutex_lock");
    let mtx_unlock_fn = *cg
        .functions
        .get("pthread_mutex_unlock")
        .expect("pthread_mutex_unlock");
    let checked_realloc_fn = *cg
        .functions
        .get("__hr_checked_realloc")
        .expect("__hr_checked_realloc");

    let mtx_arr_ty = unsafe {
        (cg.lib.gcc_jit_context_new_array_type)(cg.ctxt, std::ptr::null_mut(), i64_ty, MUTEX_WORDS)
    };
    let mtx_glob = new_internal_global(cg, mtx_arr_ty, "__hr_str_reg_mtx");
    let ptrs_glob = new_internal_global(cg, i64_ptr_ty, "__hr_str_reg_ptrs");
    let len_glob = new_internal_global(cg, i64_ty, "__hr_str_reg_len");
    let cap_glob = new_internal_global(cg, i64_ty, "__hr_str_reg_cap");

    // __hr_standalone_str_track(p: *mut c_void)
    let track_fn = {
        let func = register_internal_fn(
            cg,
            "__hr_standalone_str_track",
            void_ty,
            &[("p", ptr_ty)],
            HrType::Void,
        );
        let entry_bb = cg.new_block(func, "entry");
        let lock_bb = cg.new_block(func, "lock");
        let grow_bb = cg.new_block(func, "grow");
        let init_cap_bb = cg.new_block(func, "init_cap");
        let dbl_cap_bb = cg.new_block(func, "dbl_cap");
        let realloc_bb = cg.new_block(func, "do_realloc");
        let push_bb = cg.new_block(func, "push");
        let exit_bb = cg.new_block(func, "exit");

        let p_param = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_param) };
        let null_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, ptr_ty) };
        let is_null = cg.new_comparison(GccJitComparison::Eq, p_rval, null_ptr);
        cg.end_with_conditional(entry_bb, is_null, exit_bb, lock_bb);

        let mtx_ptr = global_addr_void(cg, mtx_glob);
        call_eval(cg, lock_bb, mtx_lock_fn, &[mtx_ptr]);
        let need_grow = cg.new_comparison(
            GccJitComparison::Ge,
            cg.lvalue_as_rvalue(len_glob),
            cg.lvalue_as_rvalue(cap_glob),
        );
        cg.end_with_conditional(lock_bb, need_grow, grow_bb, push_bb);

        let new_cap = cg.new_local(func, i64_ty, "new_cap");
        let cap_is_zero = cg.new_comparison(
            GccJitComparison::Le,
            cg.lvalue_as_rvalue(cap_glob),
            cg.const_i64(0),
        );
        cg.end_with_conditional(grow_bb, cap_is_zero, init_cap_bb, dbl_cap_bb);

        cg.add_assign(init_cap_bb, new_cap, cg.const_i64(64));
        cg.end_with_jump(init_cap_bb, realloc_bb);

        cg.add_assign(
            dbl_cap_bb,
            new_cap,
            cg.new_binary_op(
                GccJitBinaryOp::Mult,
                i64_ty,
                cg.lvalue_as_rvalue(cap_glob),
                cg.const_i64(2),
            ),
        );
        cg.end_with_jump(dbl_cap_bb, realloc_bb);

        let bytes_i64 = cg.new_binary_op(
            GccJitBinaryOp::Mult,
            i64_ty,
            cg.lvalue_as_rvalue(new_cap),
            cg.const_i64(8),
        );
        let bytes_sz = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), bytes_i64, size_t_ty)
        };
        let old_void = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(ptrs_glob),
                ptr_ty,
            )
        };
        let grown = call_rval(cg, checked_realloc_fn, &[old_void, bytes_sz]);
        let grown_i64_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), grown, i64_ptr_ty)
        };
        cg.add_assign(realloc_bb, ptrs_glob, grown_i64_ptr);
        cg.add_assign(realloc_bb, cap_glob, cg.lvalue_as_rvalue(new_cap));
        cg.end_with_jump(realloc_bb, push_bb);

        let p_i64 = ptr_to_i64(cg, p_rval);
        let slot = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(ptrs_glob),
                cg.lvalue_as_rvalue(len_glob),
            )
        };
        cg.add_assign(push_bb, slot, p_i64);
        let next_len = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(len_glob),
            cg.const_i64(1),
        );
        cg.add_assign(push_bb, len_glob, next_len);
        call_eval(cg, push_bb, mtx_unlock_fn, &[mtx_ptr]);
        cg.end_with_jump(push_bb, exit_bb);

        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(exit_bb, std::ptr::null_mut());
        }
        func
    };

    // Tracked hr_str_free(s: *const c_char): frees only live tracked heap strings,
    // safely ignoring null, `.rodata` pointers, or duplicate frees.
    let free_fn = {
        let func = register_internal_fn(cg, "hr_str_free", void_ty, &[("s", str_ty)], HrType::Void);
        let entry_bb = cg.new_block(func, "entry");
        let lock_bb = cg.new_block(func, "lock");
        let cond_bb = cg.new_block(func, "cond");
        let check_bb = cg.new_block(func, "check");
        let found_bb = cg.new_block(func, "found");
        let step_bb = cg.new_block(func, "step");
        let unlock_bb = cg.new_block(func, "unlock");
        let do_free_bb = cg.new_block(func, "do_free");
        let exit_bb = cg.new_block(func, "exit");

        let p_s = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let s_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_s) };
        let null_str = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, str_ty) };
        let is_non_null = cg.new_comparison(GccJitComparison::Ne, s_rval, null_str);
        cg.end_with_conditional(entry_bb, is_non_null, lock_bb, exit_bb);

        let target_i64 = ptr_to_i64(cg, s_rval);
        let mtx_ptr = global_addr_void(cg, mtx_glob);
        call_eval(cg, lock_bb, mtx_lock_fn, &[mtx_ptr]);
        let idx = cg.new_local(func, i64_ty, "idx");
        let found = cg.new_local(func, i64_ty, "found");
        cg.add_assign(lock_bb, found, cg.const_i64(0));
        cg.add_assign(
            lock_bb,
            idx,
            cg.new_binary_op(
                GccJitBinaryOp::Minus,
                i64_ty,
                cg.lvalue_as_rvalue(len_glob),
                cg.const_i64(1),
            ),
        );
        cg.end_with_jump(lock_bb, cond_bb);

        let has_more = cg.new_comparison(
            GccJitComparison::Ge,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(0),
        );
        cg.end_with_conditional(cond_bb, has_more, check_bb, unlock_bb);

        let cur_slot = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(ptrs_glob),
                cg.lvalue_as_rvalue(idx),
            )
        };
        let matches = cg.new_comparison(
            GccJitComparison::Eq,
            cg.lvalue_as_rvalue(cur_slot),
            target_i64,
        );
        cg.end_with_conditional(check_bb, matches, found_bb, step_bb);

        let last_idx = cg.new_binary_op(
            GccJitBinaryOp::Minus,
            i64_ty,
            cg.lvalue_as_rvalue(len_glob),
            cg.const_i64(1),
        );
        let last_slot = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(ptrs_glob),
                last_idx,
            )
        };
        cg.add_assign(found_bb, cur_slot, cg.lvalue_as_rvalue(last_slot));
        cg.add_assign(found_bb, len_glob, last_idx);
        cg.add_assign(found_bb, found, cg.const_i64(1));
        cg.end_with_jump(found_bb, unlock_bb);

        cg.add_assign(
            step_bb,
            idx,
            cg.new_binary_op(
                GccJitBinaryOp::Minus,
                i64_ty,
                cg.lvalue_as_rvalue(idx),
                cg.const_i64(1),
            ),
        );
        cg.end_with_jump(step_bb, cond_bb);

        call_eval(cg, unlock_bb, mtx_unlock_fn, &[mtx_ptr]);
        let should_free = cg.new_comparison(
            GccJitComparison::Ne,
            cg.lvalue_as_rvalue(found),
            cg.const_i64(0),
        );
        cg.end_with_conditional(unlock_bb, should_free, do_free_bb, exit_bb);

        let s_void_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), s_rval, ptr_ty)
        };
        call_eval(cg, do_free_bb, libc_free_fn, &[s_void_ptr]);
        cg.end_with_jump(do_free_bb, exit_bb);

        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(exit_bb, std::ptr::null_mut());
        }
        func
    };

    StandaloneStringTracker {
        track_fn,
        free_fn,
        mtx_glob,
        ptrs_glob,
        len_glob,
        mtx_lock_fn,
        mtx_unlock_fn,
    }
}

/// Emits standalone host `hr_clone(val: i64) -> i64`: duplicates tracked heap strings via
/// `hr_str_dup` so cloned values never alias or double-free, while passing plain scalar
/// integers through unchanged without dereferencing invalid addresses.
pub(super) fn emit_standalone_host_clone(
    cg: &mut GccCodegen,
    tracker: &StandaloneStringTracker,
    str_dup_fn: *mut GccJitFunction,
) {
    let i64_ty = cg.i64_ty;

    let func = register_internal_fn(cg, "hr_clone", i64_ty, &[("val", i64_ty)], HrType::Int);
    let entry_bb = cg.new_block(func, "entry");
    let lock_bb = cg.new_block(func, "lock");
    let cond_bb = cg.new_block(func, "cond");
    let check_bb = cg.new_block(func, "check");
    let hit_bb = cg.new_block(func, "hit");
    let step_bb = cg.new_block(func, "step");
    let unlock_bb = cg.new_block(func, "unlock");
    let dup_bb = cg.new_block(func, "dup_str");
    let pass_bb = cg.new_block(func, "pass_through");

    let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
    let is_zero = cg.new_comparison(GccJitComparison::Eq, val_rval, cg.const_i64(0));
    cg.end_with_conditional(entry_bb, is_zero, pass_bb, lock_bb);

    let mtx_ptr = global_addr_void(cg, tracker.mtx_glob);
    call_eval(cg, lock_bb, tracker.mtx_lock_fn, &[mtx_ptr]);
    let idx = cg.new_local(func, i64_ty, "idx");
    let found = cg.new_local(func, i64_ty, "found");
    cg.add_assign(lock_bb, found, cg.const_i64(0));
    cg.add_assign(
        lock_bb,
        idx,
        cg.new_binary_op(
            GccJitBinaryOp::Minus,
            i64_ty,
            cg.lvalue_as_rvalue(tracker.len_glob),
            cg.const_i64(1),
        ),
    );
    cg.end_with_jump(lock_bb, cond_bb);

    let has_more = cg.new_comparison(
        GccJitComparison::Ge,
        cg.lvalue_as_rvalue(idx),
        cg.const_i64(0),
    );
    cg.end_with_conditional(cond_bb, has_more, check_bb, unlock_bb);

    let cur_slot = unsafe {
        (cg.lib.gcc_jit_context_new_array_access)(
            cg.ctxt,
            std::ptr::null_mut(),
            cg.lvalue_as_rvalue(tracker.ptrs_glob),
            cg.lvalue_as_rvalue(idx),
        )
    };
    let matches = cg.new_comparison(
        GccJitComparison::Eq,
        cg.lvalue_as_rvalue(cur_slot),
        val_rval,
    );
    cg.end_with_conditional(check_bb, matches, hit_bb, step_bb);

    cg.add_assign(hit_bb, found, cg.const_i64(1));
    cg.end_with_jump(hit_bb, unlock_bb);

    cg.add_assign(
        step_bb,
        idx,
        cg.new_binary_op(
            GccJitBinaryOp::Minus,
            i64_ty,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(1),
        ),
    );
    cg.end_with_jump(step_bb, cond_bb);

    call_eval(cg, unlock_bb, tracker.mtx_unlock_fn, &[mtx_ptr]);
    let is_tracked = cg.new_comparison(
        GccJitComparison::Ne,
        cg.lvalue_as_rvalue(found),
        cg.const_i64(0),
    );
    cg.end_with_conditional(unlock_bb, is_tracked, dup_bb, pass_bb);

    let as_str = i64_to_str_ptr(cg, val_rval);
    let dup_str = call_rval(cg, str_dup_fn, &[as_str]);
    let dup_i64 = ptr_to_i64(cg, dup_str);
    cg.end_with_return(dup_bb, dup_i64);

    cg.end_with_return(pass_bb, val_rval);
}
