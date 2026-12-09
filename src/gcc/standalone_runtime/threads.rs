//! Standalone `libc`-backed 256-slot thread handle registry (`hr_thread_register`,
//! `hr_thread_join_take`), `hr_runtime_init`, and `hr_process_exit` for standalone
//! GCC native builds when `libhr_runtime.a` is not linked.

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

const STANDALONE_THREAD_SLOTS: i64 = 256;
const MUTEX_WORDS: std::ffi::c_ulong = 8;

fn global_addr_void(cg: &GccCodegen, glob: *mut GccJitLValue) -> *mut GccJitRValue {
    let addr = cg.lvalue_address(glob);
    unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), addr, cg.ptr_ty) }
}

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

pub(super) fn emit_host_thread_registry_and_init(
    cg: &mut GccCodegen,
    exit_fn: *mut GccJitFunction,
) {
    let i32_ty = cg.i32_ty;
    let i64_ty = cg.i64_ty;
    let u64_ty = cg.u64_ty;
    let void_ty = cg.void_ty;
    let ptr_ty = cg.ptr_ty;

    cg.declare_imported_fn(
        "pthread_mutex_init",
        i32_ty,
        &[("mtx", ptr_ty), ("attr", ptr_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "pthread_mutex_lock",
        i32_ty,
        &[("mtx", ptr_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "pthread_mutex_unlock",
        i32_ty,
        &[("mtx", ptr_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "pthread_join",
        i32_ty,
        &[("thread", i64_ty), ("retval", ptr_ty)],
        HrType::Int,
    );

    let mtx_init_fn = *cg.functions.get("pthread_mutex_init").unwrap();
    let mtx_lock_fn = *cg.functions.get("pthread_mutex_lock").unwrap();
    let mtx_unlock_fn = *cg.functions.get("pthread_mutex_unlock").unwrap();
    let join_fn = *cg.functions.get("pthread_join").unwrap();

    let mtx_arr_ty = unsafe {
        (cg.lib.gcc_jit_context_new_array_type)(cg.ctxt, std::ptr::null_mut(), i64_ty, MUTEX_WORDS)
    };
    let ids_arr_ty = unsafe {
        (cg.lib.gcc_jit_context_new_array_type)(
            cg.ctxt,
            std::ptr::null_mut(),
            i64_ty,
            STANDALONE_THREAD_SLOTS as std::ffi::c_ulong,
        )
    };
    let tids_arr_ty = unsafe {
        (cg.lib.gcc_jit_context_new_array_type)(
            cg.ctxt,
            std::ptr::null_mut(),
            u64_ty,
            STANDALONE_THREAD_SLOTS as std::ffi::c_ulong,
        )
    };

    let g_mtx = new_internal_global(cg, mtx_arr_ty, "__hr_standalone_thr_mtx");
    let g_ids = new_internal_global(cg, ids_arr_ty, "__hr_standalone_thr_ids");
    let g_tids = new_internal_global(cg, tids_arr_ty, "__hr_standalone_thr_tids");
    let g_next = new_internal_global(cg, i64_ty, "__hr_standalone_thr_next_id");

    let null_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, ptr_ty) };
    let zero_u64 = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, u64_ty, 0) };
    let zero_i32 = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, i32_ty, 0) };

    // hr_runtime_init(): initialize thread-table mutex portably
    {
        let func = register_internal_fn(cg, "hr_runtime_init", void_ty, &[], HrType::Void);
        let bb = cg.new_block(func, "entry");
        call_eval(
            cg,
            bb,
            mtx_init_fn,
            &[global_addr_void(cg, g_mtx), null_ptr],
        );
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    // hr_process_exit(code: i64) -> void
    {
        let func = register_internal_fn(
            cg,
            "hr_process_exit",
            void_ty,
            &[("code", i64_ty)],
            HrType::Void,
        );
        let bb = cg.new_block(func, "entry");
        let p_code = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let code_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_code) };
        let code_i32 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), code_rval, i32_ty)
        };
        call_eval(cg, bb, exit_fn, &[code_i32]);
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    // hr_thread_will_spawn() / hr_thread_spawn_failed() -> void (no-ops in standalone runtime)
    for name in ["hr_thread_will_spawn", "hr_thread_spawn_failed"] {
        let func = register_internal_fn(cg, name, void_ty, &[], HrType::Void);
        let bb = cg.new_block(func, "entry");
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    // hr_thread_register(raw_tid: u64) -> i64
    {
        let func = register_internal_fn(
            cg,
            "hr_thread_register",
            i64_ty,
            &[("raw_tid", u64_ty)],
            HrType::Int,
        );
        let entry_bb = cg.new_block(func, "entry");
        let zero_bb = cg.new_block(func, "ret_zero");
        let lock_bb = cg.new_block(func, "lock");
        let loop_cond_bb = cg.new_block(func, "loop_cond");
        let loop_body_bb = cg.new_block(func, "loop_body");
        let store_bb = cg.new_block(func, "store_slot");
        let step_bb = cg.new_block(func, "step");
        let unlock_bb = cg.new_block(func, "unlock");

        let p_tid = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let tid_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_tid) };
        let is_zero = cg.new_comparison(GccJitComparison::Eq, tid_rval, zero_u64);
        cg.end_with_conditional(entry_bb, is_zero, zero_bb, lock_bb);
        cg.end_with_return(zero_bb, cg.const_i64(0));

        let idx = cg.new_local(func, i64_ty, "idx");
        let out_id = cg.new_local(func, i64_ty, "out_id");
        call_eval(cg, lock_bb, mtx_lock_fn, &[global_addr_void(cg, g_mtx)]);
        cg.add_assign(lock_bb, idx, cg.const_i64(0));
        cg.add_assign(lock_bb, out_id, cg.const_i64(0));
        cg.end_with_jump(lock_bb, loop_cond_bb);

        let in_bounds = cg.new_comparison(
            GccJitComparison::Lt,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(STANDALONE_THREAD_SLOTS),
        );
        cg.end_with_conditional(loop_cond_bb, in_bounds, loop_body_bb, unlock_bb);

        let slot_id_lval = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(g_ids),
                cg.lvalue_as_rvalue(idx),
            )
        };
        let slot_free = cg.new_comparison(
            GccJitComparison::Eq,
            cg.lvalue_as_rvalue(slot_id_lval),
            cg.const_i64(0),
        );
        cg.end_with_conditional(loop_body_bb, slot_free, store_bb, step_bb);

        let next_val = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(g_next),
            cg.const_i64(1),
        );
        cg.add_assign(store_bb, g_next, next_val);
        let id_now = cg.lvalue_as_rvalue(g_next);
        let slot_id_w = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(g_ids),
                cg.lvalue_as_rvalue(idx),
            )
        };
        let slot_tid_w = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(g_tids),
                cg.lvalue_as_rvalue(idx),
            )
        };
        cg.add_assign(store_bb, slot_id_w, id_now);
        cg.add_assign(store_bb, slot_tid_w, tid_rval);
        cg.add_assign(store_bb, out_id, cg.lvalue_as_rvalue(g_next));
        cg.end_with_jump(store_bb, unlock_bb);

        let next_idx = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(1),
        );
        cg.add_assign(step_bb, idx, next_idx);
        cg.end_with_jump(step_bb, loop_cond_bb);

        call_eval(cg, unlock_bb, mtx_unlock_fn, &[global_addr_void(cg, g_mtx)]);
        cg.end_with_return(unlock_bb, cg.lvalue_as_rvalue(out_id));
    }

    // hr_thread_join_take(handle: i64, out_ok: ptr) -> ptr
    {
        let func = register_internal_fn(
            cg,
            "hr_thread_join_take",
            ptr_ty,
            &[("handle", i64_ty), ("out_ok", ptr_ty)],
            HrType::Int,
        );
        let entry_bb = cg.new_block(func, "entry");
        let init_ok_bb = cg.new_block(func, "init_ok");
        let check_pos_bb = cg.new_block(func, "check_pos");
        let ret_null_bb = cg.new_block(func, "ret_null");
        let lock_bb = cg.new_block(func, "lock");
        let loop_cond_bb = cg.new_block(func, "loop_cond");
        let loop_body_bb = cg.new_block(func, "loop_body");
        let take_bb = cg.new_block(func, "take_slot");
        let step_bb = cg.new_block(func, "step");
        let unlock_bb = cg.new_block(func, "unlock");
        let join_bb = cg.new_block(func, "do_join");
        let set_ok_bb = cg.new_block(func, "set_ok");
        let done_bb = cg.new_block(func, "done");

        let p_handle = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_out_ok = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
        let handle_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_handle) };
        let out_ok_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_out_ok) };
        let i64_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(i64_ty) };

        let ok_non_null = cg.new_comparison(GccJitComparison::Ne, out_ok_rval, null_ptr);
        cg.end_with_conditional(entry_bb, ok_non_null, init_ok_bb, check_pos_bb);

        let ok_typed_init = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                out_ok_rval,
                i64_ptr_ty,
            )
        };
        let ok_deref_init =
            unsafe { (cg.lib.gcc_jit_rvalue_dereference)(ok_typed_init, std::ptr::null_mut()) };
        cg.add_assign(init_ok_bb, ok_deref_init, cg.const_i64(0));
        cg.end_with_jump(init_ok_bb, check_pos_bb);

        let is_pos = cg.new_comparison(GccJitComparison::Gt, handle_rval, cg.const_i64(0));
        cg.end_with_conditional(check_pos_bb, is_pos, lock_bb, ret_null_bb);
        cg.end_with_return(ret_null_bb, null_ptr);

        let idx = cg.new_local(func, i64_ty, "idx");
        let found = cg.new_local(func, i64_ty, "found");
        let tid_local = cg.new_local(func, u64_ty, "tid");
        call_eval(cg, lock_bb, mtx_lock_fn, &[global_addr_void(cg, g_mtx)]);
        cg.add_assign(lock_bb, idx, cg.const_i64(0));
        cg.add_assign(lock_bb, found, cg.const_i64(0));
        cg.add_assign(lock_bb, tid_local, zero_u64);
        cg.end_with_jump(lock_bb, loop_cond_bb);

        let in_bounds = cg.new_comparison(
            GccJitComparison::Lt,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(STANDALONE_THREAD_SLOTS),
        );
        cg.end_with_conditional(loop_cond_bb, in_bounds, loop_body_bb, unlock_bb);

        let slot_id_lval = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(g_ids),
                cg.lvalue_as_rvalue(idx),
            )
        };
        let is_match = cg.new_comparison(
            GccJitComparison::Eq,
            cg.lvalue_as_rvalue(slot_id_lval),
            handle_rval,
        );
        cg.end_with_conditional(loop_body_bb, is_match, take_bb, step_bb);

        let slot_id_w = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(g_ids),
                cg.lvalue_as_rvalue(idx),
            )
        };
        let slot_tid_w = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(g_tids),
                cg.lvalue_as_rvalue(idx),
            )
        };
        cg.add_assign(take_bb, tid_local, cg.lvalue_as_rvalue(slot_tid_w));
        cg.add_assign(take_bb, slot_id_w, cg.const_i64(0));
        cg.add_assign(take_bb, slot_tid_w, zero_u64);
        cg.add_assign(take_bb, found, cg.const_i64(1));
        cg.end_with_jump(take_bb, unlock_bb);

        let next_idx = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(1),
        );
        cg.add_assign(step_bb, idx, next_idx);
        cg.end_with_jump(step_bb, loop_cond_bb);

        call_eval(cg, unlock_bb, mtx_unlock_fn, &[global_addr_void(cg, g_mtx)]);
        let was_found = cg.new_comparison(
            GccJitComparison::Ne,
            cg.lvalue_as_rvalue(found),
            cg.const_i64(0),
        );
        cg.end_with_conditional(unlock_bb, was_found, join_bb, ret_null_bb);

        let retval_slot = cg.new_local(func, ptr_ty, "retval");
        cg.add_assign(join_bb, retval_slot, null_ptr);
        let retval_addr = cg.lvalue_address(retval_slot);
        let retval_void_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), retval_addr, ptr_ty)
        };
        let tid_i64 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(tid_local),
                i64_ty,
            )
        };
        let rc_local = cg.new_local(func, i32_ty, "join_rc");
        cg.add_assign(
            join_bb,
            rc_local,
            call_rval(cg, join_fn, &[tid_i64, retval_void_ptr]),
        );
        let rc_ok = cg.new_comparison(
            GccJitComparison::Eq,
            cg.lvalue_as_rvalue(rc_local),
            zero_i32,
        );
        let ok_non_null2 = cg.new_comparison(GccJitComparison::Ne, out_ok_rval, null_ptr);
        let both_ok = cg.new_binary_op(GccJitBinaryOp::LogicalAnd, cg.bool_ty, rc_ok, ok_non_null2);
        cg.end_with_conditional(join_bb, both_ok, set_ok_bb, done_bb);

        let ok_typed_set = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                out_ok_rval,
                i64_ptr_ty,
            )
        };
        let ok_deref_set =
            unsafe { (cg.lib.gcc_jit_rvalue_dereference)(ok_typed_set, std::ptr::null_mut()) };
        cg.add_assign(set_ok_bb, ok_deref_set, cg.const_i64(1));
        cg.end_with_jump(set_ok_bb, done_bb);

        cg.end_with_return(done_bb, cg.lvalue_as_rvalue(retval_slot));
    }
}
