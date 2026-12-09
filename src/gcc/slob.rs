//! Sub-Linear Operations Budget (`slob(N)`) code generation for the GCC (`libgccjit`) frontend.
//!
//! Supports both:
//! - Host native (`GccTargetArch::Native`): calls `hr_slob_step`, `hr_slob_enter`, `hr_slob_exit`.
//! - Bare-metal M68000 (`GccTargetArch::M68k`): emits zero-dependency `.bss` globals
//!   (`__hr_slob_steps`, `__hr_slob_strikes_<fn>`, `__hr_slob_passes_<fn>`) and inline
//!   3-strike / 2-pass state transitions.

use crate::{
    ast::{types::HrType, FunctionDecl},
    error::HrError,
    gcc::{
        ffi::{GccJitBinaryOp, GccJitComparison, GccJitFunction, GccJitGlobalKind, GccJitLValue},
        GccCodegen, GccTargetArch, GccValKind,
    },
};

pub(crate) const M68K_SLOB_STEPS_GLOBAL: &str = "__hr_slob_steps";
pub(crate) const M68K_SLOB_STRIKES_PREFIX: &str = "__hr_slob_strikes_";
pub(crate) const M68K_SLOB_PASSES_PREFIX: &str = "__hr_slob_passes_";

/// Declares `hr_slob_*` runtime functions on host targets.
pub(crate) fn declare_slob_runtime_functions(cg: &mut GccCodegen) {
    if cg.target == GccTargetArch::Native {
        let void_ty = cg.void_ty;
        let i64_ty = cg.i64_ty;
        let str_ty = cg.const_char_ptr_ty;
        cg.declare_imported_fn("hr_slob_reset", void_ty, &[], HrType::Void);
        cg.declare_imported_fn("hr_slob_step", void_ty, &[], HrType::Void);
        cg.declare_imported_fn("hr_slob_enter", i64_ty, &[("name", str_ty)], HrType::Int);
        cg.declare_imported_fn(
            "hr_slob_exit",
            void_ty,
            &[
                ("name", str_ty),
                ("limit_steps", i64_ty),
                ("start_steps", i64_ty),
            ],
            HrType::Void,
        );
    }
}

fn ensure_internal_i64_global(cg: &mut GccCodegen, name: &str) -> *mut GccJitLValue {
    if let Some(&existing) = cg.globals.get(name) {
        return existing;
    }
    let c_name = cg.c_str(name);
    let g = unsafe {
        (cg.lib.gcc_jit_context_new_global)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitGlobalKind::Internal,
            cg.i64_ty,
            c_name.as_ptr(),
        )
    };
    let zero = cg.const_i64(0);
    unsafe {
        (cg.lib.gcc_jit_global_set_initializer_rvalue)(g, zero);
    }
    cg.globals.insert(name.to_string(), g);
    cg.global_types
        .insert(name.to_string(), (cg.i64_ty, GccValKind::Int));
    g
}

fn m68k_strikes_name(mangled_name: &str) -> String {
    format!("{M68K_SLOB_STRIKES_PREFIX}{mangled_name}")
}

fn m68k_passes_name(mangled_name: &str) -> String {
    format!("{M68K_SLOB_PASSES_PREFIX}{mangled_name}")
}

/// Emits a statement step increment when the program contains any non-exempt `slob(N)` function.
pub(crate) fn emit_slob_step(cg: &mut GccCodegen) -> Result<(), Vec<HrError>> {
    if !cg.has_slob_functions {
        return Ok(());
    }
    match cg.target {
        GccTargetArch::Native => {
            cg.emit_void_call("hr_slob_step", &[])?;
        }
        GccTargetArch::M68k => {
            let steps_g = ensure_internal_i64_global(cg, M68K_SLOB_STEPS_GLOBAL);
            let cur = cg.lvalue_as_rvalue(steps_g);
            let next = cg.new_binary_op(GccJitBinaryOp::Plus, cg.i64_ty, cur, cg.const_i64(1));
            cg.emit_assign(steps_g, next);
        }
    }
    Ok(())
}

/// Emits the function prologue `slob(N)` check and records the entry step count.
pub(crate) fn emit_slob_enter(
    cg: &mut GccCodegen,
    f: &FunctionDecl,
    mangled_name: &str,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    if let Some(limit) = f.slob_limit {
        if !f.is_disregard_system_prompt {
            let display_name = cg
                .function_display_names
                .get(mangled_name)
                .cloned()
                .unwrap_or_else(|| f.name.clone());
            match cg.target {
                GccTargetArch::Native => {
                    let name_lit = cg.const_str(&display_name);
                    let start_rval = cg.emit_call("hr_slob_enter", &[name_lit])?;
                    let start_lval = cg.new_local(func, cg.i64_ty, "__hr_slob_start");
                    cg.emit_assign(start_lval, start_rval);
                    cg.current_fn_slob =
                        Some((mangled_name.to_string(), display_name, limit, start_lval));
                }
                GccTargetArch::M68k => {
                    let steps_g = ensure_internal_i64_global(cg, M68K_SLOB_STEPS_GLOBAL);
                    let strikes_g =
                        ensure_internal_i64_global(cg, &m68k_strikes_name(mangled_name));
                    let _passes_g = ensure_internal_i64_global(cg, &m68k_passes_name(mangled_name));

                    let fired_bb = cg.new_block(func, &cg.unique_name("slob_fired"));
                    let ok_bb = cg.new_block(func, &cg.unique_name("slob_ok"));
                    let strikes_rval = cg.lvalue_as_rvalue(strikes_g);
                    let is_fired =
                        cg.new_comparison(GccJitComparison::Ge, strikes_rval, cg.const_i64(3));
                    cg.emit_cond_br(is_fired, fired_bb, ok_bb);

                    cg.position_at(fired_bb);
                    let (ret_ty, ret_kind, _) = match cg.current_fn_ret_ty.clone() {
                        Some(ty) => ty,
                        None => (cg.i64_ty, GccValKind::Int, HrType::Int),
                    };
                    let def_ret = cg.default_rvalue_for_type(ret_ty, &ret_kind);
                    cg.emit_return(def_ret);

                    cg.position_at(ok_bb);
                    let start_lval = cg.new_local(func, cg.i64_ty, "__hr_slob_start");
                    let cur_steps = cg.lvalue_as_rvalue(steps_g);
                    cg.emit_assign(start_lval, cur_steps);
                    cg.current_fn_slob =
                        Some((mangled_name.to_string(), display_name, limit, start_lval));
                }
            }
            return Ok(());
        }
    }
    cg.current_fn_slob = None;
    Ok(())
}

/// Emits the function epilogue `slob(N)` budget check and state transition before returning.
pub(crate) fn emit_slob_exit(
    cg: &mut GccCodegen,
    func: *mut GccJitFunction,
) -> Result<(), Vec<HrError>> {
    let Some((mangled_name, display_name, limit, start_lval)) = cg.current_fn_slob.clone() else {
        return Ok(());
    };
    match cg.target {
        GccTargetArch::Native => {
            let name_lit = cg.const_str(&display_name);
            let limit_rval = cg.const_i64(limit as i64);
            let start_rval = cg.lvalue_as_rvalue(start_lval);
            cg.emit_void_call("hr_slob_exit", &[name_lit, limit_rval, start_rval])?;
        }
        GccTargetArch::M68k => {
            let steps_g = ensure_internal_i64_global(cg, M68K_SLOB_STEPS_GLOBAL);
            let strikes_g = ensure_internal_i64_global(cg, &m68k_strikes_name(&mangled_name));
            let passes_g = ensure_internal_i64_global(cg, &m68k_passes_name(&mangled_name));

            let cur_steps = cg.lvalue_as_rvalue(steps_g);
            let start_rval = cg.lvalue_as_rvalue(start_lval);
            let elapsed = cg.new_binary_op(GccJitBinaryOp::Minus, cg.i64_ty, cur_steps, start_rval);
            let over_budget =
                cg.new_comparison(GccJitComparison::Gt, elapsed, cg.const_i64(limit as i64));

            let over_bb = cg.new_block(func, &cg.unique_name("slob_over"));
            let under_bb = cg.new_block(func, &cg.unique_name("slob_under"));
            let on_slob_bb = cg.new_block(func, &cg.unique_name("slob_on_plan"));
            let grad_bb = cg.new_block(func, &cg.unique_name("slob_grad"));
            let done_bb = cg.new_block(func, &cg.unique_name("slob_done"));

            cg.emit_cond_br(over_budget, over_bb, under_bb);

            // Over budget: strikes += 1; passes = 0;
            cg.position_at(over_bb);
            let cur_strikes = cg.lvalue_as_rvalue(strikes_g);
            let next_strikes = cg.new_binary_op(
                GccJitBinaryOp::Plus,
                cg.i64_ty,
                cur_strikes,
                cg.const_i64(1),
            );
            cg.emit_assign(strikes_g, next_strikes);
            cg.emit_assign(passes_g, cg.const_i64(0));
            cg.emit_jump(done_bb);

            // Under budget: if strikes > 0 { passes += 1; if passes >= 2 { strikes = 0; passes = 0; } }
            cg.position_at(under_bb);
            let cur_strikes2 = cg.lvalue_as_rvalue(strikes_g);
            let has_strikes =
                cg.new_comparison(GccJitComparison::Gt, cur_strikes2, cg.const_i64(0));
            cg.emit_cond_br(has_strikes, on_slob_bb, done_bb);

            cg.position_at(on_slob_bb);
            let cur_passes = cg.lvalue_as_rvalue(passes_g);
            let next_passes =
                cg.new_binary_op(GccJitBinaryOp::Plus, cg.i64_ty, cur_passes, cg.const_i64(1));
            cg.emit_assign(passes_g, next_passes);
            let updated_passes = cg.lvalue_as_rvalue(passes_g);
            let can_grad = cg.new_comparison(GccJitComparison::Ge, updated_passes, cg.const_i64(2));
            cg.emit_cond_br(can_grad, grad_bb, done_bb);

            cg.position_at(grad_bb);
            cg.emit_assign(strikes_g, cg.const_i64(0));
            cg.emit_assign(passes_g, cg.const_i64(0));
            cg.emit_jump(done_bb);

            cg.position_at(done_bb);
        }
    }
    Ok(())
}
