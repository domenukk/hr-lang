//! Self-contained internal runtime helpers (`GccJitFunctionKind::Internal`) for
//! both bare-metal M68000 and standalone native (`--jit` / `--link-bin`) compilation.

mod clone;
mod threads;

use crate::{
    ast::types::HrType,
    gcc::{
        ffi::{
            GccJitBinaryOp, GccJitBlock, GccJitComparison, GccJitFunction, GccJitFunctionKind,
            GccJitRValue, GccJitType,
        },
        m68k_runtime::register_internal_fn,
        GccCodegen,
    },
};

fn call_rval(
    cg: &GccCodegen,
    func: *mut GccJitFunction,
    args: &[*mut GccJitRValue],
) -> *mut GccJitRValue {
    let mut a = args.to_vec();
    unsafe {
        (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            func,
            a.len() as i32,
            a.as_mut_ptr(),
        )
    }
}

fn call_eval(
    cg: &GccCodegen,
    bb: *mut GccJitBlock,
    func: *mut GccJitFunction,
    args: &[*mut GccJitRValue],
) {
    let c = call_rval(cg, func, args);
    unsafe {
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c);
    }
}

pub(crate) fn emit_common_standalone_helpers(cg: &mut GccCodegen, u8_ty: *mut GccJitType) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let str_ty = cg.const_char_ptr_ty;
    let spill_fn = *cg.functions.get("spill").unwrap();
    let spill_line_fn = *cg.functions.get("spill_line").unwrap();
    let spill_num_fn = *cg.functions.get("spill_num").unwrap();
    let spill_char_fn = *cg.functions.get("spill_char").unwrap();

    {
        let func = register_internal_fn(cg, "hr_runtime_cleanup", void_ty, &[], HrType::Void);
        let bb = cg.new_block(func, "entry");
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    {
        let func = register_internal_fn(cg, "hr_print_newline", void_ty, &[], HrType::Void);
        let bb = cg.new_block(func, "entry");
        call_eval(cg, bb, spill_char_fn, &[cg.const_i64(10)]);
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    {
        let func = register_internal_fn(cg, "hr_put_str", void_ty, &[("s", str_ty)], HrType::Void);
        let bb = cg.new_block(func, "entry");
        let p_s = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let s_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_s) };
        call_eval(cg, bb, spill_fn, &[s_rval]);
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    {
        let func = register_internal_fn(cg, "hr_put_int", void_ty, &[("v", i64_ty)], HrType::Void);
        let bb = cg.new_block(func, "entry");
        let p_v = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let v_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_v) };
        call_eval(cg, bb, spill_num_fn, &[v_rval]);
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    for name in ["hr_print_bool", "hr_eprint_bool"] {
        let func = register_internal_fn(cg, name, void_ty, &[("val", i64_ty)], HrType::Void);
        let entry_bb = cg.new_block(func, "entry");
        let true_bb = cg.new_block(func, "is_true");
        let false_bb = cg.new_block(func, "is_false");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        let cond = cg.new_comparison(GccJitComparison::Ne, val_rval, cg.const_i64(0));
        cg.end_with_conditional(entry_bb, cond, true_bb, false_bb);
        call_eval(
            cg,
            true_bb,
            spill_line_fn,
            &[cg.const_str(crate::lexer::token::KW_LOVE)],
        );
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(true_bb, std::ptr::null_mut());
        }
        call_eval(
            cg,
            false_bb,
            spill_line_fn,
            &[cg.const_str(crate::lexer::token::KW_NAH)],
        );
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(false_bb, std::ptr::null_mut());
        }
    }

    {
        let func =
            register_internal_fn(cg, "hr_put_bool", void_ty, &[("val", i64_ty)], HrType::Void);
        let entry_bb = cg.new_block(func, "entry");
        let true_bb = cg.new_block(func, "is_true");
        let false_bb = cg.new_block(func, "is_false");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_i64 = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        let cond = cg.new_comparison(GccJitComparison::Ne, val_i64, cg.const_i64(0));
        cg.end_with_conditional(entry_bb, cond, true_bb, false_bb);
        call_eval(
            cg,
            true_bb,
            spill_fn,
            &[cg.const_str(crate::lexer::token::KW_LOVE)],
        );
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(true_bb, std::ptr::null_mut());
        }
        call_eval(
            cg,
            false_bb,
            spill_fn,
            &[cg.const_str(crate::lexer::token::KW_NAH)],
        );
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(false_bb, std::ptr::null_mut());
        }
    }

    // Pure IR hr_str_len
    {
        let func = register_internal_fn(cg, "hr_str_len", i64_ty, &[("s", str_ty)], HrType::Int);
        let entry_bb = cg.new_block(func, "entry");
        let cond_bb = cg.new_block(func, "cond");
        let body_bb = cg.new_block(func, "body");
        let exit_bb = cg.new_block(func, "exit");
        let p_s = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let s_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_s) };
        let null_str = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, str_ty) };
        let is_null = cg.new_comparison(GccJitComparison::Eq, s_rval, null_str);
        let idx = cg.new_local(func, i64_ty, "idx");
        cg.add_assign(entry_bb, idx, cg.const_i64(0));
        cg.end_with_conditional(entry_bb, is_null, exit_bb, cond_bb);

        let cur_idx = cg.lvalue_as_rvalue(idx);
        let ch_lval = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                s_rval,
                cur_idx,
            )
        };
        let ch_u8 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(ch_lval),
                u8_ty,
            )
        };
        let ch_i64 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), ch_u8, i64_ty)
        };
        let is_zero = cg.new_comparison(GccJitComparison::Eq, ch_i64, cg.const_i64(0));
        cg.end_with_conditional(cond_bb, is_zero, exit_bb, body_bb);

        let next_idx = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(1),
        );
        cg.add_assign(body_bb, idx, next_idx);
        cg.end_with_jump(body_bb, cond_bb);
        cg.end_with_return(exit_bb, cg.lvalue_as_rvalue(idx));
    }

    // Pure IR hr_str_eq (NULL-safe: NULL == NULL -> 1, NULL vs non-NULL -> 0)
    {
        let func = register_internal_fn(
            cg,
            "hr_str_eq",
            i64_ty,
            &[("a", str_ty), ("b", str_ty)],
            HrType::Int,
        );
        let entry_bb = cg.new_block(func, "entry");
        let check_a_bb = cg.new_block(func, "check_a_null");
        let check_b_bb = cg.new_block(func, "check_b_null");
        let cond_bb = cg.new_block(func, "cond");
        let check_end_bb = cg.new_block(func, "check_end");
        let step_bb = cg.new_block(func, "step");
        let eq_bb = cg.new_block(func, "eq");
        let ne_bb = cg.new_block(func, "ne");
        let p_a = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_b = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
        let a_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_a) };
        let b_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_b) };
        let null_str = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, str_ty) };
        let idx = cg.new_local(func, i64_ty, "idx");
        cg.add_assign(entry_bb, idx, cg.const_i64(0));
        let same_ptr = cg.new_comparison(GccJitComparison::Eq, a_rval, b_rval);
        cg.end_with_conditional(entry_bb, same_ptr, eq_bb, check_a_bb);

        let a_null = cg.new_comparison(GccJitComparison::Eq, a_rval, null_str);
        cg.end_with_conditional(check_a_bb, a_null, ne_bb, check_b_bb);

        let b_null = cg.new_comparison(GccJitComparison::Eq, b_rval, null_str);
        cg.end_with_conditional(check_b_bb, b_null, ne_bb, cond_bb);

        let cur_idx = cg.lvalue_as_rvalue(idx);
        let ca_lval = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                a_rval,
                cur_idx,
            )
        };
        let cb_lval = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                b_rval,
                cur_idx,
            )
        };
        let ca_u8 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(ca_lval),
                u8_ty,
            )
        };
        let cb_u8 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(cb_lval),
                u8_ty,
            )
        };
        let ca_i64 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), ca_u8, i64_ty)
        };
        let cb_i64 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), cb_u8, i64_ty)
        };
        let chars_ne = cg.new_comparison(GccJitComparison::Ne, ca_i64, cb_i64);
        cg.end_with_conditional(cond_bb, chars_ne, ne_bb, check_end_bb);

        let is_zero = cg.new_comparison(GccJitComparison::Eq, ca_i64, cg.const_i64(0));
        cg.end_with_conditional(check_end_bb, is_zero, eq_bb, step_bb);

        let next_idx = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(idx),
            cg.const_i64(1),
        );
        cg.add_assign(step_bb, idx, next_idx);
        cg.end_with_jump(step_bb, cond_bb);

        cg.end_with_return(eq_bb, cg.const_i64(1));
        cg.end_with_return(ne_bb, cg.const_i64(0));
    }

    // Pure IR integer math intrinsics (unsigned negation/mul for UB-free wrapping at i64::MIN)
    let u64_ty = cg.u64_ty;
    let zero_u64 = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, u64_ty, 0) };
    let one_u64 = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, u64_ty, 1) };
    {
        let func =
            register_internal_fn(cg, "hr_math_abs_int", i64_ty, &[("x", i64_ty)], HrType::Int);
        let entry_bb = cg.new_block(func, "entry");
        let neg_bb = cg.new_block(func, "neg");
        let pos_bb = cg.new_block(func, "pos");
        let p_x = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let x_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_x) };
        let is_neg = cg.new_comparison(GccJitComparison::Lt, x_rval, cg.const_i64(0));
        cg.end_with_conditional(entry_bb, is_neg, neg_bb, pos_bb);
        let x_u64 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), x_rval, u64_ty)
        };
        let neg_u64 = cg.new_binary_op(GccJitBinaryOp::Minus, u64_ty, zero_u64, x_u64);
        let neg_x = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), neg_u64, i64_ty)
        };
        cg.end_with_return(neg_bb, neg_x);
        cg.end_with_return(pos_bb, x_rval);
    }
    for (name, cmp) in [
        ("hr_math_min_int", GccJitComparison::Lt),
        ("hr_math_max_int", GccJitComparison::Gt),
    ] {
        let func = register_internal_fn(
            cg,
            name,
            i64_ty,
            &[("a", i64_ty), ("b", i64_ty)],
            HrType::Int,
        );
        let entry_bb = cg.new_block(func, "entry");
        let take_a = cg.new_block(func, "take_a");
        let take_b = cg.new_block(func, "take_b");
        let p_a = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_b = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
        let a_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_a) };
        let b_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_b) };
        let cond = cg.new_comparison(cmp, a_rval, b_rval);
        cg.end_with_conditional(entry_bb, cond, take_a, take_b);
        cg.end_with_return(take_a, a_rval);
        cg.end_with_return(take_b, b_rval);
    }
    {
        let func = register_internal_fn(
            cg,
            "hr_math_pow_int",
            i64_ty,
            &[("base", i64_ty), ("exp", i64_ty)],
            HrType::Int,
        );
        let entry_bb = cg.new_block(func, "entry");
        let neg_exp_bb = cg.new_block(func, "neg_exp");
        let init_bb = cg.new_block(func, "init");
        let cond_bb = cg.new_block(func, "cond");
        let odd_check_bb = cg.new_block(func, "odd_check");
        let odd_mul_bb = cg.new_block(func, "odd_mul");
        let step_bb = cg.new_block(func, "step");
        let exit_bb = cg.new_block(func, "exit");
        let p_base = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_exp = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
        let base_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_base) };
        let exp_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_exp) };
        let is_neg = cg.new_comparison(GccJitComparison::Lt, exp_rval, cg.const_i64(0));
        cg.end_with_conditional(entry_bb, is_neg, neg_exp_bb, init_bb);
        cg.end_with_return(neg_exp_bb, cg.const_i64(0));

        let acc = cg.new_local(func, u64_ty, "acc");
        let cur_b = cg.new_local(func, u64_ty, "cur_b");
        let cur_e = cg.new_local(func, u64_ty, "cur_e");
        let b_init = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), base_rval, u64_ty)
        };
        let e_init = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), exp_rval, u64_ty)
        };
        cg.add_assign(init_bb, acc, one_u64);
        cg.add_assign(init_bb, cur_b, b_init);
        cg.add_assign(init_bb, cur_e, e_init);
        cg.end_with_jump(init_bb, cond_bb);

        let keep = cg.new_comparison(GccJitComparison::Ne, cg.lvalue_as_rvalue(cur_e), zero_u64);
        cg.end_with_conditional(cond_bb, keep, odd_check_bb, exit_bb);

        let low_bit = cg.new_binary_op(
            GccJitBinaryOp::BitwiseAnd,
            u64_ty,
            cg.lvalue_as_rvalue(cur_e),
            one_u64,
        );
        let is_odd = cg.new_comparison(GccJitComparison::Ne, low_bit, zero_u64);
        cg.end_with_conditional(odd_check_bb, is_odd, odd_mul_bb, step_bb);

        let next_acc = cg.new_binary_op(
            GccJitBinaryOp::Mult,
            u64_ty,
            cg.lvalue_as_rvalue(acc),
            cg.lvalue_as_rvalue(cur_b),
        );
        cg.add_assign(odd_mul_bb, acc, next_acc);
        cg.end_with_jump(odd_mul_bb, step_bb);

        let sq_b = cg.new_binary_op(
            GccJitBinaryOp::Mult,
            u64_ty,
            cg.lvalue_as_rvalue(cur_b),
            cg.lvalue_as_rvalue(cur_b),
        );
        let half_e = cg.new_binary_op(
            GccJitBinaryOp::RShift,
            u64_ty,
            cg.lvalue_as_rvalue(cur_e),
            one_u64,
        );
        cg.add_assign(step_bb, cur_b, sq_b);
        cg.add_assign(step_bb, cur_e, half_e);
        cg.end_with_jump(step_bb, cond_bb);

        let acc_i64 = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(acc),
                i64_ty,
            )
        };
        cg.end_with_return(exit_bb, acc_i64);
    }
}

pub(crate) fn emit_m68k_bool_and_free_helpers(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let str_ty = cg.const_char_ptr_ty;

    {
        let func = register_internal_fn(
            cg,
            "hr_bool_to_str",
            str_ty,
            &[("val", i64_ty)],
            HrType::Str,
        );
        let entry_bb = cg.new_block(func, "entry");
        let true_bb = cg.new_block(func, "is_true");
        let false_bb = cg.new_block(func, "is_false");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        let cond = cg.new_comparison(GccJitComparison::Ne, val_rval, cg.const_i64(0));
        cg.end_with_conditional(entry_bb, cond, true_bb, false_bb);
        cg.end_with_return(true_bb, cg.const_str(crate::lexer::token::KW_LOVE));
        cg.end_with_return(false_bb, cg.const_str(crate::lexer::token::KW_NAH));
    }

    {
        let func = register_internal_fn(cg, "hr_clone", i64_ty, &[("val", i64_ty)], HrType::Int);
        let bb = cg.new_block(func, "entry");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        cg.end_with_return(bb, val_rval);
    }

    {
        let func = register_internal_fn(cg, "hr_str_free", void_ty, &[("s", str_ty)], HrType::Void);
        let bb = cg.new_block(func, "entry");
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    {
        let func = register_internal_fn(cg, "hr_runtime_init", void_ty, &[], HrType::Void);
        let bb = cg.new_block(func, "entry");
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    {
        let func = register_internal_fn(cg, "hr_io_read_line", str_ty, &[], HrType::Str);
        let bb = cg.new_block(func, "entry");
        cg.end_with_return(bb, cg.const_str(""));
    }
}

pub(crate) use crate::gcc::runtime_discovery::{
    allocate_private_m68k_stage_path, trusted_mega_cached_hr_gcc_bin, user_private_cache_subdir,
};
pub use crate::gcc::runtime_discovery::{
    discover_or_build_runtime_archive, is_trusted_runtime_file, is_trusted_runtime_manifest,
    user_private_runtime_cache_dir,
};

fn emit_checked_host_alloc(
    cg: &mut GccCodegen,
    malloc_fn: *mut GccJitFunction,
    abort_fn: *mut GccJitFunction,
) -> *mut GccJitFunction {
    let i64_ty = cg.i64_ty;
    let ptr_ty = cg.ptr_ty;
    let func = register_internal_fn(
        cg,
        "__hr_standalone_xmalloc",
        ptr_ty,
        &[("size", i64_ty)],
        HrType::Int,
    );
    let entry_bb = cg.new_block(func, "entry");
    let neg_bb = cg.new_block(func, "neg_size");
    let alloc_bb = cg.new_block(func, "alloc");
    let oom_bb = cg.new_block(func, "oom");
    let ok_bb = cg.new_block(func, "ok");

    let p_sz = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let sz_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_sz) };
    let is_neg = cg.new_comparison(GccJitComparison::Lt, sz_rval, cg.const_i64(0));
    cg.end_with_conditional(entry_bb, is_neg, neg_bb, alloc_bb);

    call_eval(cg, neg_bb, abort_fn, &[]);
    let null_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, ptr_ty) };
    cg.end_with_return(neg_bb, null_ptr);

    let raw = call_rval(cg, malloc_fn, &[sz_rval]);
    let buf = cg.new_local(func, ptr_ty, "buf");
    cg.add_assign(alloc_bb, buf, raw);
    let is_null = cg.new_comparison(GccJitComparison::Eq, cg.lvalue_as_rvalue(buf), null_ptr);
    cg.end_with_conditional(alloc_bb, is_null, oom_bb, ok_bb);

    call_eval(cg, oom_bb, abort_fn, &[]);
    cg.end_with_return(oom_bb, null_ptr);
    cg.end_with_return(ok_bb, cg.lvalue_as_rvalue(buf));
    func
}

pub(crate) fn emit_host_libc_string_and_format_helpers(cg: &mut GccCodegen) {
    let i32_ty = cg.i32_ty;
    let i64_ty = cg.i64_ty;
    let size_t_ty = cg.size_t_ty;
    let f64_ty = cg.f64_ty;
    let void_ty = cg.void_ty;
    let ptr_ty = cg.ptr_ty;
    let str_ty = cg.const_char_ptr_ty;

    cg.declare_imported_fn("malloc", ptr_ty, &[("size", i64_ty)], HrType::Int);
    cg.declare_imported_fn(
        "calloc",
        ptr_ty,
        &[("nmemb", size_t_ty), ("size", size_t_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "realloc",
        ptr_ty,
        &[("ptr", ptr_ty), ("size", size_t_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn("free", void_ty, &[("ptr", ptr_ty)], HrType::Void);
    cg.declare_imported_fn("abort", void_ty, &[], HrType::Void);
    cg.declare_imported_fn(
        "memcpy",
        ptr_ty,
        &[("dst", ptr_ty), ("src", ptr_ty), ("n", size_t_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn("exit", void_ty, &[("status", i32_ty)], HrType::Void);

    let malloc_fn = *cg.functions.get("malloc").unwrap();
    let calloc_fn = *cg.functions.get("calloc").unwrap();
    let realloc_fn = *cg.functions.get("realloc").unwrap();
    let free_fn = *cg.functions.get("free").unwrap();
    let abort_fn = *cg.functions.get("abort").unwrap();
    let memcpy_fn = *cg.functions.get("memcpy").unwrap();
    let exit_fn = *cg.functions.get("exit").unwrap();
    let str_len_fn = *cg.functions.get("hr_str_len").unwrap();
    let spill_line_fn = *cg.functions.get("spill_line").unwrap();

    let xmalloc_fn = emit_checked_host_alloc(cg, malloc_fn, abort_fn);
    emit_checked_calloc_and_realloc(cg, calloc_fn, realloc_fn, abort_fn);
    crate::gcc::ownership::emit_internal_checked_malloc(cg);
    threads::emit_host_thread_registry_and_init(cg, exit_fn);
    let str_tracker = clone::emit_standalone_string_tracker(cg, free_fn);
    let str_track_fn = str_tracker.track_fn;
    let str_free_fn = str_tracker.free_fn;

    let snprintf_fn = unsafe {
        let mut p = [
            cg.new_param(ptr_ty, "buf"),
            cg.new_param(i64_ty, "size"),
            cg.new_param(str_ty, "fmt"),
        ];
        let c_name = cg.c_str("snprintf");
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitFunctionKind::Imported,
            i32_ty,
            c_name.as_ptr(),
            3,
            p.as_mut_ptr(),
            1,
        )
    };

    // NULL-safe & OOM-checked hr_str_dup(s): NULL -> owned ""
    let str_dup_fn = {
        let func = register_internal_fn(cg, "hr_str_dup", str_ty, &[("s", str_ty)], HrType::Str);
        let entry_bb = cg.new_block(func, "entry");
        let copy_bb = cg.new_block(func, "copy");
        let done_bb = cg.new_block(func, "done");
        let p_s = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let s_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_s) };
        let len_local = cg.new_local(func, i64_ty, "len");
        cg.add_assign(entry_bb, len_local, call_rval(cg, str_len_fn, &[s_rval]));
        let total = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(len_local),
            cg.const_i64(1),
        );
        let buf_local = cg.new_local(func, ptr_ty, "buf");
        cg.add_assign(entry_bb, buf_local, call_rval(cg, xmalloc_fn, &[total]));
        call_eval(
            cg,
            entry_bb,
            str_track_fn,
            &[cg.lvalue_as_rvalue(buf_local)],
        );
        let has_bytes = cg.new_comparison(
            GccJitComparison::Gt,
            cg.lvalue_as_rvalue(len_local),
            cg.const_i64(0),
        );
        cg.end_with_conditional(entry_bb, has_bytes, copy_bb, done_bb);

        let src_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), s_rval, ptr_ty)
        };
        let len_sz = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(len_local),
                size_t_ty,
            )
        };
        call_eval(
            cg,
            copy_bb,
            memcpy_fn,
            &[cg.lvalue_as_rvalue(buf_local), src_ptr, len_sz],
        );
        cg.end_with_jump(copy_bb, done_bb);

        emit_write_nul_byte(
            cg,
            done_bb,
            cg.lvalue_as_rvalue(buf_local),
            cg.lvalue_as_rvalue(len_local),
        );
        let res_str = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(buf_local),
                str_ty,
            )
        };
        cg.end_with_return(done_bb, res_str);
        func
    };

    clone::emit_standalone_host_clone(cg, &str_tracker, str_dup_fn);

    {
        let func = register_internal_fn(
            cg,
            "hr_bool_to_str",
            str_ty,
            &[("val", i64_ty)],
            HrType::Str,
        );
        let entry_bb = cg.new_block(func, "entry");
        let true_bb = cg.new_block(func, "is_true");
        let false_bb = cg.new_block(func, "is_false");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        let cond = cg.new_comparison(GccJitComparison::Ne, val_rval, cg.const_i64(0));
        cg.end_with_conditional(entry_bb, cond, true_bb, false_bb);
        let love_dup = call_rval(
            cg,
            str_dup_fn,
            &[cg.const_str(crate::lexer::token::KW_LOVE)],
        );
        let nah_dup = call_rval(cg, str_dup_fn, &[cg.const_str(crate::lexer::token::KW_NAH)]);
        cg.end_with_return(true_bb, love_dup);
        cg.end_with_return(false_bb, nah_dup);
    }

    // NULL-safe & OOM-checked hr_str_concat(a, b)
    {
        let func = register_internal_fn(
            cg,
            "hr_str_concat",
            str_ty,
            &[("a", str_ty), ("b", str_ty)],
            HrType::Str,
        );
        let entry_bb = cg.new_block(func, "entry");
        let ovf_bb = cg.new_block(func, "len_ovf");
        let alloc_bb = cg.new_block(func, "alloc");
        let copy_a_bb = cg.new_block(func, "copy_a");
        let check_b_bb = cg.new_block(func, "check_b");
        let copy_b_bb = cg.new_block(func, "copy_b");
        let done_bb = cg.new_block(func, "done");
        let p_a = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_b = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
        let a_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_a) };
        let b_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_b) };
        let la_loc = cg.new_local(func, i64_ty, "la");
        let lb_loc = cg.new_local(func, i64_ty, "lb");
        cg.add_assign(entry_bb, la_loc, call_rval(cg, str_len_fn, &[a_rval]));
        cg.add_assign(entry_bb, lb_loc, call_rval(cg, str_len_fn, &[b_rval]));
        let max_room = cg.new_binary_op(
            GccJitBinaryOp::Minus,
            i64_ty,
            cg.const_i64(i64::MAX - 1),
            cg.lvalue_as_rvalue(la_loc),
        );
        let overflows =
            cg.new_comparison(GccJitComparison::Gt, cg.lvalue_as_rvalue(lb_loc), max_room);
        cg.end_with_conditional(entry_bb, overflows, ovf_bb, alloc_bb);

        call_eval(cg, ovf_bb, abort_fn, &[]);
        let null_str = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, str_ty) };
        cg.end_with_return(ovf_bb, null_str);

        let sum_loc = cg.new_local(func, i64_ty, "sum");
        cg.add_assign(
            alloc_bb,
            sum_loc,
            cg.new_binary_op(
                GccJitBinaryOp::Plus,
                i64_ty,
                cg.lvalue_as_rvalue(la_loc),
                cg.lvalue_as_rvalue(lb_loc),
            ),
        );
        let total = cg.new_binary_op(
            GccJitBinaryOp::Plus,
            i64_ty,
            cg.lvalue_as_rvalue(sum_loc),
            cg.const_i64(1),
        );
        let buf_loc = cg.new_local(func, ptr_ty, "buf");
        cg.add_assign(alloc_bb, buf_loc, call_rval(cg, xmalloc_fn, &[total]));
        call_eval(cg, alloc_bb, str_track_fn, &[cg.lvalue_as_rvalue(buf_loc)]);
        let has_a = cg.new_comparison(
            GccJitComparison::Gt,
            cg.lvalue_as_rvalue(la_loc),
            cg.const_i64(0),
        );
        cg.end_with_conditional(alloc_bb, has_a, copy_a_bb, check_b_bb);

        let a_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), a_rval, ptr_ty)
        };
        let la_sz = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(la_loc),
                size_t_ty,
            )
        };
        call_eval(
            cg,
            copy_a_bb,
            memcpy_fn,
            &[cg.lvalue_as_rvalue(buf_loc), a_ptr, la_sz],
        );
        cg.end_with_jump(copy_a_bb, check_b_bb);

        let has_b = cg.new_comparison(
            GccJitComparison::Gt,
            cg.lvalue_as_rvalue(lb_loc),
            cg.const_i64(0),
        );
        cg.end_with_conditional(check_b_bb, has_b, copy_b_bb, done_bb);

        let char_ty = unsafe {
            (cg.lib.gcc_jit_context_get_type)(cg.ctxt, crate::gcc::ffi::GccJitTypes::Char)
        };
        let char_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(char_ty) };
        let buf_char_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(buf_loc),
                char_ptr_ty,
            )
        };
        let b_dst_lval = unsafe {
            (cg.lib.gcc_jit_context_new_array_access)(
                cg.ctxt,
                std::ptr::null_mut(),
                buf_char_ptr,
                cg.lvalue_as_rvalue(la_loc),
            )
        };
        let b_dst_char_ptr =
            unsafe { (cg.lib.gcc_jit_lvalue_get_address)(b_dst_lval, std::ptr::null_mut()) };
        let b_dst_void = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), b_dst_char_ptr, ptr_ty)
        };
        let b_ptr = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), b_rval, ptr_ty)
        };
        let lb_sz = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(lb_loc),
                size_t_ty,
            )
        };
        call_eval(cg, copy_b_bb, memcpy_fn, &[b_dst_void, b_ptr, lb_sz]);
        cg.end_with_jump(copy_b_bb, done_bb);

        emit_write_nul_byte(
            cg,
            done_bb,
            cg.lvalue_as_rvalue(buf_loc),
            cg.lvalue_as_rvalue(sum_loc),
        );
        let res_str = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(
                cg.ctxt,
                std::ptr::null_mut(),
                cg.lvalue_as_rvalue(buf_loc),
                str_ty,
            )
        };
        cg.end_with_return(done_bb, res_str);
    }

    {
        let func =
            register_internal_fn(cg, "hr_int_to_str", str_ty, &[("val", i64_ty)], HrType::Str);
        let bb = cg.new_block(func, "entry");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        let raw_buf = call_rval(cg, xmalloc_fn, &[cg.const_i64(32)]);
        let buf_local = cg.new_local(func, ptr_ty, "buf");
        cg.add_assign(bb, buf_local, raw_buf);
        let buf_rval = cg.lvalue_as_rvalue(buf_local);
        call_eval(cg, bb, str_track_fn, &[buf_rval]);
        call_eval(
            cg,
            bb,
            snprintf_fn,
            &[buf_rval, cg.const_i64(32), cg.const_str("%lld"), val_rval],
        );
        let res_str = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), buf_rval, str_ty)
        };
        cg.end_with_return(bb, res_str);
    }

    // Full IEEE-754 17-digit round-trip precision + canonical NaN/inf/-inf/-0 + OOM-checked alloc
    let float_to_str_fn = {
        let func = register_internal_fn(
            cg,
            "hr_float_to_str",
            str_ty,
            &[("val", f64_ty)],
            HrType::Str,
        );
        let entry_bb = cg.new_block(func, "entry");
        let nan_bb = cg.new_block(func, "is_nan");
        let check_zero_bb = cg.new_block(func, "check_zero");
        let zero_bb = cg.new_block(func, "is_zero");
        let neg_zero_bb = cg.new_block(func, "neg_zero");
        let pos_zero_bb = cg.new_block(func, "pos_zero");
        let finite_bb = cg.new_block(func, "fmt_g17");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        let is_nan = cg.new_comparison(GccJitComparison::Ne, val_rval, val_rval);
        cg.end_with_conditional(entry_bb, is_nan, nan_bb, check_zero_bb);

        cg.end_with_return(nan_bb, call_rval(cg, str_dup_fn, &[cg.const_str("NaN")]));

        let is_zero = cg.new_comparison(GccJitComparison::Eq, val_rval, cg.const_f64(0.0));
        cg.end_with_conditional(check_zero_bb, is_zero, zero_bb, finite_bb);

        let bits_i64 = unsafe {
            (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), val_rval, i64_ty)
        };
        let is_neg_zero = cg.new_comparison(GccJitComparison::Lt, bits_i64, cg.const_i64(0));
        cg.end_with_conditional(zero_bb, is_neg_zero, neg_zero_bb, pos_zero_bb);
        cg.end_with_return(
            neg_zero_bb,
            call_rval(cg, str_dup_fn, &[cg.const_str("-0")]),
        );
        cg.end_with_return(pos_zero_bb, call_rval(cg, str_dup_fn, &[cg.const_str("0")]));

        let raw_buf = call_rval(cg, xmalloc_fn, &[cg.const_i64(64)]);
        let buf_local = cg.new_local(func, ptr_ty, "buf");
        cg.add_assign(finite_bb, buf_local, raw_buf);
        let buf_rval = cg.lvalue_as_rvalue(buf_local);
        call_eval(cg, finite_bb, str_track_fn, &[buf_rval]);
        call_eval(
            cg,
            finite_bb,
            snprintf_fn,
            &[buf_rval, cg.const_i64(64), cg.const_str("%.17g"), val_rval],
        );
        let res_str = unsafe {
            (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), buf_rval, str_ty)
        };
        cg.end_with_return(finite_bb, res_str);
        func
    };

    // Free temporary buffer after printing so zero bytes leak per call
    for name in ["hr_print_float", "hr_eprint_float"] {
        let func = register_internal_fn(cg, name, void_ty, &[("val", f64_ty)], HrType::Void);
        let bb = cg.new_block(func, "entry");
        let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
        let tmp_s = cg.new_local(func, str_ty, "tmp_s");
        cg.add_assign(bb, tmp_s, call_rval(cg, float_to_str_fn, &[val_rval]));
        call_eval(cg, bb, spill_line_fn, &[cg.lvalue_as_rvalue(tmp_s)]);
        call_eval(cg, bb, str_free_fn, &[cg.lvalue_as_rvalue(tmp_s)]);
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    let one_i32 = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, i32_ty, 1) };
    {
        let func = register_internal_fn(cg, "hr_zero_div_panic", void_ty, &[], HrType::Void);
        let bb = cg.new_block(func, "entry");
        call_eval(cg, bb, exit_fn, &[one_i32]);
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }
    {
        let func = register_internal_fn(
            cg,
            "hr_oob_panic",
            void_ty,
            &[("idx", i64_ty), ("len", i64_ty)],
            HrType::Void,
        );
        let bb = cg.new_block(func, "entry");
        call_eval(cg, bb, exit_fn, &[one_i32]);
        unsafe {
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }
}

fn emit_checked_calloc_and_realloc(
    cg: &mut GccCodegen,
    calloc_fn: *mut GccJitFunction,
    realloc_fn: *mut GccJitFunction,
    abort_fn: *mut GccJitFunction,
) {
    let size_t_ty = cg.size_t_ty;
    let ptr_ty = cg.ptr_ty;
    let zero_sz = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, size_t_ty, 0) };
    let one_sz = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, size_t_ty, 1) };
    let null_ptr = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, ptr_ty) };

    {
        let func = register_internal_fn(
            cg,
            "__hr_checked_calloc",
            ptr_ty,
            &[("nmemb", size_t_ty), ("size", size_t_ty)],
            HrType::Int,
        );
        let entry_bb = cg.new_block(func, "entry");
        let oom_bb = cg.new_block(func, "oom");
        let ok_bb = cg.new_block(func, "ok");
        let p_n = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_s = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
        let raw = call_rval(
            cg,
            calloc_fn,
            &[unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_n) }, unsafe {
                (cg.lib.gcc_jit_param_as_rvalue)(p_s)
            }],
        );
        let out = cg.new_local(func, ptr_ty, "out");
        cg.add_assign(entry_bb, out, raw);
        let is_null = cg.new_comparison(GccJitComparison::Eq, cg.lvalue_as_rvalue(out), null_ptr);
        cg.end_with_conditional(entry_bb, is_null, oom_bb, ok_bb);
        call_eval(cg, oom_bb, abort_fn, &[]);
        cg.end_with_return(oom_bb, null_ptr);
        cg.end_with_return(ok_bb, cg.lvalue_as_rvalue(out));
    }

    {
        let func = register_internal_fn(
            cg,
            "__hr_checked_realloc",
            ptr_ty,
            &[("ptr", ptr_ty), ("size", size_t_ty)],
            HrType::Int,
        );
        let entry_bb = cg.new_block(func, "entry");
        let clamp_bb = cg.new_block(func, "clamp");
        let call_bb = cg.new_block(func, "call");
        let oom_bb = cg.new_block(func, "oom");
        let ok_bb = cg.new_block(func, "ok");
        let p_ptr = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let p_sz = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
        let eff_sz = cg.new_local(func, size_t_ty, "eff_sz");
        cg.add_assign(entry_bb, eff_sz, unsafe {
            (cg.lib.gcc_jit_param_as_rvalue)(p_sz)
        });
        let is_zero = cg.new_comparison(GccJitComparison::Eq, cg.lvalue_as_rvalue(eff_sz), zero_sz);
        cg.end_with_conditional(entry_bb, is_zero, clamp_bb, call_bb);
        cg.add_assign(clamp_bb, eff_sz, one_sz);
        cg.end_with_jump(clamp_bb, call_bb);

        let raw = call_rval(
            cg,
            realloc_fn,
            &[
                unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_ptr) },
                cg.lvalue_as_rvalue(eff_sz),
            ],
        );
        let out = cg.new_local(func, ptr_ty, "out");
        cg.add_assign(call_bb, out, raw);
        let is_null = cg.new_comparison(GccJitComparison::Eq, cg.lvalue_as_rvalue(out), null_ptr);
        cg.end_with_conditional(call_bb, is_null, oom_bb, ok_bb);
        call_eval(cg, oom_bb, abort_fn, &[]);
        cg.end_with_return(oom_bb, null_ptr);
        cg.end_with_return(ok_bb, cg.lvalue_as_rvalue(out));
    }
}

fn emit_write_nul_byte(
    cg: &GccCodegen,
    bb: *mut GccJitBlock,
    buf_void_ptr: *mut GccJitRValue,
    idx_rval: *mut GccJitRValue,
) {
    let char_ty =
        unsafe { (cg.lib.gcc_jit_context_get_type)(cg.ctxt, crate::gcc::ffi::GccJitTypes::Char) };
    let char_ptr_ty = unsafe { (cg.lib.gcc_jit_type_get_pointer)(char_ty) };
    let as_chars = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), buf_void_ptr, char_ptr_ty)
    };
    let slot = unsafe {
        (cg.lib.gcc_jit_context_new_array_access)(cg.ctxt, std::ptr::null_mut(), as_chars, idx_rval)
    };
    let zero_ch = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, char_ty, 0) };
    cg.add_assign(bb, slot, zero_ch);
}
