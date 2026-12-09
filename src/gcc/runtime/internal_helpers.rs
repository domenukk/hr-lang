//! Internal GCC math/MMIO helper emitters, ownership classification, and global const lowering.

use crate::{
    ast::{types::HrType, Expr},
    gcc::{
        ffi::{GccJitBinaryOp, GccJitComparison, GccJitFunctionKind, GccJitGlobalKind},
        GccCodegen, GccValKind,
    },
    middle::OwnershipState,
};

/// Routes `< 0x1000_0000` host memory intrinsics (`67`/`1337`/`hr_memory_*`/`hr_io_*`) through
/// `hr_runtime`'s `sim_mem()` C-ABI forwarders rather than dereferencing raw low addresses.
pub(super) fn bind_host_sim_mem_runtime_helpers(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;

    let mut import_read = |c_sym: &str, aliases: &[&str]| {
        cg.declare_imported_fn(c_sym, i64_ty, &[("addr", i64_ty)], HrType::Int);
        if let Some(&fn_ptr) = cg.functions.get(c_sym) {
            for &alias in aliases {
                cg.void_return_functions.remove(alias);
                cg.functions.insert(alias.to_string(), fn_ptr);
                cg.function_return_types
                    .insert(alias.to_string(), HrType::Int);
                cg.function_param_types
                    .insert(alias.to_string(), vec![(i64_ty, GccValKind::Int)]);
            }
        }
    };
    import_read(
        "hr_rt_memory_read_u8",
        &["hr_memory_read_u8", "peep_byte", "hr_io_read_u8"],
    );
    import_read(
        "hr_rt_memory_read_u16",
        &["hr_memory_read_u16", "peep_word"],
    );
    import_read("hr_rt_memory_read_u32", &["hr_memory_read_u32"]);
    import_read("hr_rt_memory_read_u64", &["hr_memory_read_u64"]);

    let mut import_write = |c_sym: &str, aliases: &[&str]| {
        cg.declare_imported_fn(
            c_sym,
            void_ty,
            &[("addr", i64_ty), ("val", i64_ty)],
            HrType::Void,
        );
        if let Some(&fn_ptr) = cg.functions.get(c_sym) {
            for &alias in aliases {
                cg.void_return_functions.insert(alias.to_string());
                cg.functions.insert(alias.to_string(), fn_ptr);
                cg.function_return_types
                    .insert(alias.to_string(), HrType::Void);
                cg.function_param_types.insert(
                    alias.to_string(),
                    vec![(i64_ty, GccValKind::Int), (i64_ty, GccValKind::Int)],
                );
            }
        }
    };
    import_write(
        "hr_rt_memory_write_u8",
        &["hr_memory_write_u8", "poke_byte", "hr_io_write_u8"],
    );
    import_write(
        "hr_rt_memory_write_u16",
        &["hr_memory_write_u16", "poke_word"],
    );
    import_write("hr_rt_memory_write_u32", &["hr_memory_write_u32"]);
    import_write("hr_rt_memory_write_u64", &["hr_memory_write_u64"]);
}

/// Emits `__hr_math_pow_int(base: i64, exp: i64) -> i64` as a self-contained internal function.
pub(super) fn emit_internal_math_pow_int(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let p_base = cg.new_param(i64_ty, "base");
    let p_exp = cg.new_param(i64_ty, "exp");
    let mut params = [p_base, p_exp];
    let func = unsafe {
        let c_name = cg.c_str("__hr_math_pow_int");
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitFunctionKind::Internal,
            i64_ty,
            c_name.as_ptr(),
            2,
            params.as_mut_ptr(),
            0,
        )
    };
    cg.functions.insert("__hr_math_pow_int".to_string(), func);
    cg.function_return_types
        .insert("__hr_math_pow_int".to_string(), HrType::Int);
    cg.function_param_types.insert(
        "__hr_math_pow_int".to_string(),
        vec![(i64_ty, GccValKind::Int), (i64_ty, GccValKind::Int)],
    );

    let entry_bb = cg.new_block(func, "entry");
    let loop_cond_bb = cg.new_block(func, "loop_cond");
    let loop_body_bb = cg.new_block(func, "loop_body");
    let exit_bb = cg.new_block(func, "exit");

    let acc_local = cg.new_local(func, i64_ty, "acc");
    let cur_exp = cg.new_local(func, i64_ty, "cur_exp");

    let zero = cg.const_i64(0);
    let one = cg.const_i64(1);
    let base_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_base) };
    let exp_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_exp) };

    cg.add_assign(entry_bb, acc_local, one);
    cg.add_assign(entry_bb, cur_exp, exp_rval);
    cg.end_with_jump(entry_bb, loop_cond_bb);

    let cur_exp_rval = cg.lvalue_as_rvalue(cur_exp);
    let gt_zero = cg.new_comparison(GccJitComparison::Gt, cur_exp_rval, zero);
    cg.end_with_conditional(loop_cond_bb, gt_zero, loop_body_bb, exit_bb);

    let acc_rval = cg.lvalue_as_rvalue(acc_local);
    let mul_val = cg.new_binary_op(GccJitBinaryOp::Mult, i64_ty, acc_rval, base_rval);
    cg.add_assign(loop_body_bb, acc_local, mul_val);
    let cur_exp_rval2 = cg.lvalue_as_rvalue(cur_exp);
    let next_exp = cg.new_binary_op(GccJitBinaryOp::Minus, i64_ty, cur_exp_rval2, one);
    cg.add_assign(loop_body_bb, cur_exp, next_exp);
    cg.end_with_jump(loop_body_bb, loop_cond_bb);

    let final_acc = cg.lvalue_as_rvalue(acc_local);
    cg.end_with_return(exit_bb, final_acc);
}

/// Emits `__hr_math_abs_int(x: i64) -> i64` as a self-contained internal function.
pub(super) fn emit_internal_math_abs_int(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let p_x = cg.new_param(i64_ty, "x");
    let mut params = [p_x];
    let func = unsafe {
        let c_name = cg.c_str("__hr_math_abs_int");
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitFunctionKind::Internal,
            i64_ty,
            c_name.as_ptr(),
            1,
            params.as_mut_ptr(),
            0,
        )
    };
    cg.functions.insert("__hr_math_abs_int".to_string(), func);
    cg.function_return_types
        .insert("__hr_math_abs_int".to_string(), HrType::Int);
    cg.function_param_types.insert(
        "__hr_math_abs_int".to_string(),
        vec![(i64_ty, GccValKind::Int)],
    );

    let entry_bb = cg.new_block(func, "entry");
    let neg_bb = cg.new_block(func, "neg");
    let pos_bb = cg.new_block(func, "pos");
    let x_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_x) };
    let is_neg = cg.new_comparison(GccJitComparison::Lt, x_rval, cg.const_i64(0));
    cg.end_with_conditional(entry_bb, is_neg, neg_bb, pos_bb);

    let u64_ty = cg.u64_ty;
    let zero_u64 = unsafe { (cg.lib.gcc_jit_context_new_rvalue_from_int)(cg.ctxt, u64_ty, 0) };
    let x_u64 =
        unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), x_rval, u64_ty) };
    let neg_u64 = cg.new_binary_op(GccJitBinaryOp::Minus, u64_ty, zero_u64, x_u64);
    let negated = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), neg_u64, i64_ty)
    };
    cg.end_with_return(neg_bb, negated);
    cg.end_with_return(pos_bb, x_rval);
}

/// Emits `__hr_math_min_int` or `__hr_math_max_int` as a self-contained internal function.
pub(super) fn emit_internal_math_min_max_int(
    cg: &mut GccCodegen,
    name: &str,
    cmp: GccJitComparison,
) {
    let i64_ty = cg.i64_ty;
    let p_a = cg.new_param(i64_ty, "a");
    let p_b = cg.new_param(i64_ty, "b");
    let mut params = [p_a, p_b];
    let func = unsafe {
        let c_name = cg.c_str(name);
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitFunctionKind::Internal,
            i64_ty,
            c_name.as_ptr(),
            2,
            params.as_mut_ptr(),
            0,
        )
    };
    cg.functions.insert(name.to_string(), func);
    cg.function_return_types
        .insert(name.to_string(), HrType::Int);
    cg.function_param_types.insert(
        name.to_string(),
        vec![(i64_ty, GccValKind::Int), (i64_ty, GccValKind::Int)],
    );

    let entry_bb = cg.new_block(func, "entry");
    let take_a_bb = cg.new_block(func, "take_a");
    let take_b_bb = cg.new_block(func, "take_b");
    let a_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_a) };
    let b_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_b) };
    let cond = cg.new_comparison(cmp, a_rval, b_rval);
    cg.end_with_conditional(entry_bb, cond, take_a_bb, take_b_bb);
    cg.end_with_return(take_a_bb, a_rval);
    cg.end_with_return(take_b_bb, b_rval);
}

/// Infers ownership state of a string initializer expression.
pub(crate) fn infer_ownership(expr: &Expr) -> OwnershipState {
    match expr {
        Expr::StringLit { .. } | Expr::TemplateLit { .. } => OwnershipState::Ghosted,
        Expr::BinaryOp {
            op: crate::ast::BinOp::Concat,
            ..
        }
        | Expr::StringInterpolation { .. }
        | Expr::Rebound { .. }
        | Expr::Loot { .. }
        | Expr::MatchExpr { .. }
        | Expr::IfExpr { .. }
        | Expr::Cast {
            target_type: HrType::Str,
            ..
        } => OwnershipState::Owned,
        Expr::MethodCall { method, .. }
            if matches!(
                method.as_str(),
                "trim"
                    | "to_upper"
                    | "to_lower"
                    | "replace"
                    | "slice"
                    | "repeat"
                    | "reverse"
                    | "pad_start"
                    | "pad_end"
                    | "join"
                    | "flex"
                    | "render"
                    | "makeover"
                    | "full_makeover"
            ) =>
        {
            OwnershipState::Owned
        }
        Expr::Call { callee, .. } => {
            if let Expr::PathExpr { segments, .. } = callee.as_ref() {
                let name = segments.join("::");
                if matches!(
                    name.as_str(),
                    "http::status_text" | "io::mime_type" | "fax::mime_type"
                ) {
                    return OwnershipState::Ghosted;
                }
            }
            OwnershipState::Owned
        }
        _ => OwnershipState::Ghosted,
    }
}

pub(crate) use crate::middle::infer_runtime_return_type;

pub(crate) fn register_global_const_expr(
    cg: &mut GccCodegen,
    mangled: String,
    value: &crate::ast::Expr,
) {
    match value {
        Expr::StringLit { value: s, .. } => {
            cg.global_const_strs.insert(mangled, s.clone());
        }
        Expr::BoolLit { value: b, .. } => {
            let c_name = cg.c_str(&mangled);
            let g = unsafe {
                (cg.lib.gcc_jit_context_new_global)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    GccJitGlobalKind::Internal,
                    cg.bool_ty,
                    c_name.as_ptr(),
                )
            };
            let init = cg.const_bool(*b);
            unsafe {
                (cg.lib.gcc_jit_global_set_initializer_rvalue)(g, init);
            }
            cg.globals.insert(mangled.clone(), g);
            cg.global_types
                .insert(mangled, (cg.bool_ty, GccValKind::Bool));
        }
        other => {
            if let Some(n) = crate::middle::eval_const_int(other) {
                cg.global_const_ints.insert(mangled.clone(), n);
                let c_name = cg.c_str(&mangled);
                let g = unsafe {
                    (cg.lib.gcc_jit_context_new_global)(
                        cg.ctxt,
                        std::ptr::null_mut(),
                        GccJitGlobalKind::Internal,
                        cg.i64_ty,
                        c_name.as_ptr(),
                    )
                };
                let init = cg.const_i64(n);
                unsafe {
                    (cg.lib.gcc_jit_global_set_initializer_rvalue)(g, init);
                }
                cg.globals.insert(mangled.clone(), g);
                cg.global_types
                    .insert(mangled, (cg.i64_ty, GccValKind::Int));
            } else if let Some(f) = crate::middle::eval_const_float(other) {
                let c_name = cg.c_str(&mangled);
                let g = unsafe {
                    (cg.lib.gcc_jit_context_new_global)(
                        cg.ctxt,
                        std::ptr::null_mut(),
                        GccJitGlobalKind::Internal,
                        cg.f64_ty,
                        c_name.as_ptr(),
                    )
                };
                let init = cg.const_f64(f);
                unsafe {
                    (cg.lib.gcc_jit_global_set_initializer_rvalue)(g, init);
                }
                cg.globals.insert(mangled.clone(), g);
                cg.global_types
                    .insert(mangled, (cg.f64_ty, GccValKind::Float));
            }
        }
    }
}
