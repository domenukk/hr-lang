//! Self-contained M68000 hardware MMIO intrinsics (`GccJitFunctionKind::Internal`)
//! for the HR-Lang GCC (`libgccjit`) Mega Drive backend.
//!
//! Emits `hr_memory_read_u16` (`67`), `hr_memory_write_u16` (`1337`),
//! `hr_memory_read_u8`, `hr_memory_write_u8`, `poke_*`, `peep_*`,
//! `vdp_yell`, `vdp_feed`, `vdp_tweak`, `slay_color`, `spill_char`,
//! `spill`, `spill_line`, `spill_num`, and `hr_print_*` as internal (`static`)
//! functions so that:
//! 1. GCC `-O2` inlines 16-bit and 8-bit MMIO reads/writes and VDP commands
//!    directly into single M68000 `move.w` / `move.b` instructions.
//! 2. Compiled M68000 `.o` objects (`game_addon.o`) link cleanly into any
//!    Mega Drive ROM with zero external `hr_bridge` or `serial_puts` symbol
//!    dependencies and zero duplicate-symbol collisions.

use crate::{
    ast::types::HrType,
    gcc::{
        ffi::{GccJitBinaryOp, GccJitComparison, GccJitFunctionKind, GccJitType, GccJitTypes},
        GccCodegen, GccValKind,
    },
};

const M68K_SERIAL_TX_ADDR: i64 = 0x00A1_001A;
const M68K_VDP_DATA_ADDR: i64 = 0x00C0_0000;
const M68K_VDP_CTRL_ADDR: i64 = 0x00C0_0004;

/// Emits self-contained M68000 hardware MMIO and serial/VDP functions into `cg`.
pub(crate) fn emit_m68k_mmio_runtime(cg: &mut GccCodegen) {
    let (u8_ty, _u16_ty) = emit_mmio_intrinsics(cg);
    emit_vdp_yell(cg);
    emit_vdp_feed(cg);
    emit_vdp_tweak(cg);
    emit_slay_color(cg);
    emit_spill_char(cg);
    emit_spill(cg, u8_ty);
    emit_spill_line(cg);
    emit_spill_num(cg);
    emit_m68k_print_wrappers(cg);
    crate::gcc::standalone_runtime::emit_common_standalone_helpers(cg, u8_ty);
    crate::gcc::standalone_runtime::emit_m68k_bool_and_free_helpers(cg);
}

/// Emits M68000 MMIO simulation and `spill*` helpers for native host execution
/// when linked against `hr-runtime` (`libhr_runtime.a` or in-process `--jit`).
pub(crate) fn emit_host_mmio_and_spill_runtime(cg: &mut GccCodegen) {
    let (u8_ty, _u16_ty) = emit_mmio_intrinsics(cg);
    emit_host_spill_char(cg);
    emit_spill(cg, u8_ty);
    emit_spill_line(cg);
    emit_spill_num(cg);
}

/// Emits self-contained `libc`-backed internal runtime helpers for native JIT
/// and standalone `--target native --link-bin` builds when `libhr_runtime.a` is absent.
pub(crate) fn emit_host_standalone_runtime(cg: &mut GccCodegen) {
    let (u8_ty, _u16_ty) = emit_mmio_intrinsics(cg);
    emit_host_spill_char(cg);
    emit_spill(cg, u8_ty);
    emit_spill_line(cg);
    emit_spill_num(cg);
    emit_m68k_print_wrappers(cg);
    crate::gcc::standalone_runtime::emit_common_standalone_helpers(cg, u8_ty);
    crate::gcc::standalone_runtime::emit_host_libc_string_and_format_helpers(cg);
}

fn emit_mmio_intrinsics(cg: &mut GccCodegen) -> (*mut GccJitType, *mut GccJitType) {
    let u8_ty = unsafe { (cg.lib.gcc_jit_context_get_type)(cg.ctxt, GccJitTypes::UnsignedChar) };
    let u16_ty = unsafe { (cg.lib.gcc_jit_context_get_type)(cg.ctxt, GccJitTypes::UnsignedShort) };
    let vol_u8_ptr_ty = unsafe {
        let vol = (cg.lib.gcc_jit_type_get_volatile)(u8_ty);
        (cg.lib.gcc_jit_type_get_pointer)(vol)
    };
    let vol_u16_ptr_ty = unsafe {
        let vol = (cg.lib.gcc_jit_type_get_volatile)(u16_ty);
        (cg.lib.gcc_jit_type_get_pointer)(vol)
    };

    for name in ["hr_memory_read_u8", "peep_byte", "hr_io_read_u8"] {
        emit_mmio_read(cg, name, u8_ty, vol_u8_ptr_ty);
    }
    for name in ["hr_memory_write_u8", "poke_byte", "hr_io_write_u8"] {
        emit_mmio_write(cg, name, u8_ty, vol_u8_ptr_ty);
    }
    for name in ["hr_memory_read_u16", "peep_word"] {
        emit_mmio_read(cg, name, u16_ty, vol_u16_ptr_ty);
    }
    for name in ["hr_memory_write_u16", "poke_word"] {
        emit_mmio_write(cg, name, u16_ty, vol_u16_ptr_ty);
    }
    (u8_ty, u16_ty)
}

pub(super) fn register_internal_fn(
    cg: &mut GccCodegen,
    name: &str,
    ret_ty: *mut GccJitType,
    params: &[(&str, *mut GccJitType)],
    ret_hr: HrType,
) -> *mut crate::gcc::ffi::GccJitFunction {
    let mut param_ptrs = Vec::with_capacity(params.len());
    let mut param_meta = Vec::with_capacity(params.len());
    for &(pname, pty) in params {
        param_ptrs.push(cg.new_param(pty, pname));
        let pkind = if pty == cg.const_char_ptr_ty {
            GccValKind::Str
        } else if pty == cg.f64_ty {
            GccValKind::Float
        } else if pty == cg.bool_ty {
            GccValKind::Bool
        } else {
            GccValKind::Int
        };
        param_meta.push((pty, pkind));
    }

    let func = unsafe {
        let c_name = cg.c_str(name);
        (cg.lib.gcc_jit_context_new_function)(
            cg.ctxt,
            std::ptr::null_mut(),
            GccJitFunctionKind::Internal,
            ret_ty,
            c_name.as_ptr(),
            param_ptrs.len() as i32,
            param_ptrs.as_mut_ptr(),
            0,
        )
    };
    if ret_ty == cg.void_ty {
        cg.void_return_functions.insert(name.to_string());
    } else {
        cg.void_return_functions.remove(name);
    }
    cg.functions.insert(name.to_string(), func);
    cg.function_return_types.insert(name.to_string(), ret_hr);
    cg.function_param_types.insert(name.to_string(), param_meta);
    func
}

fn emit_mmio_read(
    cg: &mut GccCodegen,
    name: &str,
    _elem_ty: *mut GccJitType,
    vol_ptr_ty: *mut GccJitType,
) {
    let i64_ty = cg.i64_ty;
    let func = register_internal_fn(cg, name, i64_ty, &[("addr", i64_ty)], HrType::Int);
    let bb = cg.new_block(func, "entry");
    let p_addr = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let addr_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_addr) };

    let addr_usize = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), addr_rval, cg.size_t_ty)
    };
    let ptr_rval = unsafe {
        (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), addr_usize, vol_ptr_ty)
    };
    let deref_lval = unsafe { (cg.lib.gcc_jit_rvalue_dereference)(ptr_rval, std::ptr::null_mut()) };
    let loaded = cg.lvalue_as_rvalue(deref_lval);
    let ext_i64 =
        unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), loaded, i64_ty) };
    cg.end_with_return(bb, ext_i64);
}

fn emit_mmio_write(
    cg: &mut GccCodegen,
    name: &str,
    elem_ty: *mut GccJitType,
    vol_ptr_ty: *mut GccJitType,
) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let func = register_internal_fn(
        cg,
        name,
        void_ty,
        &[("addr", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    let bb = cg.new_block(func, "entry");
    let p_addr = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
    let addr_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_addr) };
    let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };

    let addr_usize = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), addr_rval, cg.size_t_ty)
    };
    let ptr_rval = unsafe {
        (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), addr_usize, vol_ptr_ty)
    };
    let deref_lval = unsafe { (cg.lib.gcc_jit_rvalue_dereference)(ptr_rval, std::ptr::null_mut()) };
    let trunc_val = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), val_rval, elem_ty)
    };
    cg.add_assign(bb, deref_lval, trunc_val);
    unsafe {
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_vdp_yell(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let func = register_internal_fn(cg, "vdp_yell", void_ty, &[("cmd", i64_ty)], HrType::Void);
    let bb = cg.new_block(func, "entry");
    let p_cmd = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let cmd_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_cmd) };
    let write_fn = *cg.functions.get("hr_memory_write_u16").unwrap();
    let mut args = [cg.const_i64(M68K_VDP_CTRL_ADDR), cmd_rval];
    unsafe {
        let call = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            write_fn,
            2,
            args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), call);
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_vdp_feed(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let func = register_internal_fn(cg, "vdp_feed", void_ty, &[("data", i64_ty)], HrType::Void);
    let bb = cg.new_block(func, "entry");
    let p_data = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let data_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_data) };
    let write_fn = *cg.functions.get("hr_memory_write_u16").unwrap();
    let mut args = [cg.const_i64(M68K_VDP_DATA_ADDR), data_rval];
    unsafe {
        let call = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            write_fn,
            2,
            args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), call);
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_vdp_tweak(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let func = register_internal_fn(
        cg,
        "vdp_tweak",
        void_ty,
        &[("reg", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    let bb = cg.new_block(func, "entry");
    let p_reg = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
    let reg_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_reg) };
    let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };

    let reg_masked = cg.new_binary_op(
        GccJitBinaryOp::BitwiseAnd,
        i64_ty,
        reg_rval,
        cg.const_i64(0x1F),
    );
    let reg_shifted = cg.new_binary_op(GccJitBinaryOp::LShift, i64_ty, reg_masked, cg.const_i64(8));
    let val_masked = cg.new_binary_op(
        GccJitBinaryOp::BitwiseAnd,
        i64_ty,
        val_rval,
        cg.const_i64(0xFF),
    );
    let or1 = cg.new_binary_op(
        GccJitBinaryOp::BitwiseOr,
        i64_ty,
        cg.const_i64(0x8000),
        reg_shifted,
    );
    let cmd = cg.new_binary_op(GccJitBinaryOp::BitwiseOr, i64_ty, or1, val_masked);

    let yell_fn = *cg.functions.get("vdp_yell").unwrap();
    let mut args = [cmd];
    unsafe {
        let call = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            yell_fn,
            1,
            args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), call);
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_slay_color(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let func = register_internal_fn(
        cg,
        "slay_color",
        void_ty,
        &[("slot", i64_ty), ("color", i64_ty)],
        HrType::Void,
    );
    let bb = cg.new_block(func, "entry");
    let p_slot = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let p_color = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
    let slot_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_slot) };
    let color_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_color) };

    let slot_masked = cg.new_binary_op(
        GccJitBinaryOp::BitwiseAnd,
        i64_ty,
        slot_rval,
        cg.const_i64(63),
    );
    let byte_addr = cg.new_binary_op(GccJitBinaryOp::LShift, i64_ty, slot_masked, cg.const_i64(1));
    let w1 = cg.new_binary_op(
        GccJitBinaryOp::BitwiseOr,
        i64_ty,
        byte_addr,
        cg.const_i64(0xC000),
    );

    let yell_fn = *cg.functions.get("vdp_yell").unwrap();
    let feed_fn = *cg.functions.get("vdp_feed").unwrap();
    let mut args1 = [w1];
    let mut args2 = [cg.const_i64(0)];
    let mut args3 = [color_rval];
    unsafe {
        let c1 = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            yell_fn,
            1,
            args1.as_mut_ptr(),
        );
        let c2 = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            yell_fn,
            1,
            args2.as_mut_ptr(),
        );
        let c3 = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            feed_fn,
            1,
            args3.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c1);
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c2);
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c3);
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_spill_char(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let func = register_internal_fn(cg, "spill_char", void_ty, &[("ch", i64_ty)], HrType::Void);
    let bb = cg.new_block(func, "entry");
    let p_ch = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let ch_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_ch) };
    let write_fn = *cg.functions.get("hr_memory_write_u8").unwrap();
    let mut args = [cg.const_i64(M68K_SERIAL_TX_ADDR), ch_rval];
    unsafe {
        let call = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            write_fn,
            2,
            args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), call);
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_spill(cg: &mut GccCodegen, u8_ty: *mut GccJitType) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let str_ty = cg.const_char_ptr_ty;
    let func = register_internal_fn(cg, "spill", void_ty, &[("msg", str_ty)], HrType::Void);

    let entry_bb = cg.new_block(func, "entry");
    let cond_bb = cg.new_block(func, "loop_cond");
    let body_bb = cg.new_block(func, "loop_body");
    let exit_bb = cg.new_block(func, "exit");

    let p_msg = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let msg_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_msg) };
    let null_str = unsafe { (cg.lib.gcc_jit_context_null)(cg.ctxt, str_ty) };
    let is_null = cg.new_comparison(GccJitComparison::Eq, msg_rval, null_str);

    let idx_local = cg.new_local(func, i64_ty, "idx");
    cg.add_assign(entry_bb, idx_local, cg.const_i64(0));
    cg.end_with_conditional(entry_bb, is_null, exit_bb, cond_bb);

    let cur_idx = cg.lvalue_as_rvalue(idx_local);
    let char_lval = unsafe {
        (cg.lib.gcc_jit_context_new_array_access)(cg.ctxt, std::ptr::null_mut(), msg_rval, cur_idx)
    };
    let ch_rval = cg.lvalue_as_rvalue(char_lval);
    let ch_u8 =
        unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), ch_rval, u8_ty) };
    let ch_i64 =
        unsafe { (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), ch_u8, i64_ty) };
    let is_zero = cg.new_comparison(GccJitComparison::Eq, ch_i64, cg.const_i64(0));
    cg.end_with_conditional(cond_bb, is_zero, exit_bb, body_bb);

    let spill_char_fn = *cg.functions.get("spill_char").unwrap();
    let mut args = [ch_i64];
    unsafe {
        let call = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_char_fn,
            1,
            args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(body_bb, std::ptr::null_mut(), call);
    }
    let next_idx = cg.new_binary_op(
        GccJitBinaryOp::Plus,
        i64_ty,
        cg.lvalue_as_rvalue(idx_local),
        cg.const_i64(1),
    );
    cg.add_assign(body_bb, idx_local, next_idx);
    cg.end_with_jump(body_bb, cond_bb);

    unsafe {
        (cg.lib.gcc_jit_block_end_with_void_return)(exit_bb, std::ptr::null_mut());
    }
}

fn emit_spill_line(cg: &mut GccCodegen) {
    let void_ty = cg.void_ty;
    let str_ty = cg.const_char_ptr_ty;
    let func = register_internal_fn(cg, "spill_line", void_ty, &[("msg", str_ty)], HrType::Void);
    let bb = cg.new_block(func, "entry");
    let p_msg = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let msg_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_msg) };
    let spill_fn = *cg.functions.get("spill").unwrap();
    let spill_char_fn = *cg.functions.get("spill_char").unwrap();
    let mut args1 = [msg_rval];
    let mut args2 = [cg.const_i64(10)];
    unsafe {
        let c1 = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_fn,
            1,
            args1.as_mut_ptr(),
        );
        let c2 = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_char_fn,
            1,
            args2.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c1);
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c2);
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_spill_num(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let u64_ty =
        unsafe { (cg.lib.gcc_jit_context_get_type)(cg.ctxt, GccJitTypes::UnsignedLongLong) };
    let void_ty = cg.void_ty;
    let func = register_internal_fn(cg, "spill_num", void_ty, &[("val", i64_ty)], HrType::Void);

    let const_u64_small = |v: i64| unsafe {
        let i_rv = cg.const_i64(v);
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), i_rv, u64_ty)
    };

    let entry_bb = cg.new_block(func, "entry");
    let neg_bb = cg.new_block(func, "is_neg");
    let check_zero_bb = cg.new_block(func, "check_zero");
    let zero_bb = cg.new_block(func, "is_zero");
    let loop_init_bb = cg.new_block(func, "loop_init");
    let init_hi_bb = cg.new_block(func, "init_hi_div");
    let init_lo_bb = cg.new_block(func, "init_lo_div");
    let div_cond_bb = cg.new_block(func, "div_cond");
    let sub_cond_bb = cg.new_block(func, "sub_cond");
    let sub_body_bb = cg.new_block(func, "sub_body");
    let check_emit_bb = cg.new_block(func, "check_emit");
    let emit_digit_bb = cg.new_block(func, "emit_digit");
    let next_div_bb = cg.new_block(func, "next_div");
    let exit_bb = cg.new_block(func, "exit");

    let p_val = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let val_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_val) };
    let val_u64 = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), val_rval, u64_ty)
    };
    let spill_char_fn = *cg.functions.get("spill_char").unwrap();

    let uval_local = cg.new_local(func, u64_ty, "uval");
    let div_local = cg.new_local(func, u64_ty, "div");
    let digit_local = cg.new_local(func, i64_ty, "digit");
    let started_local = cg.new_local(func, i64_ty, "started");

    cg.add_assign(entry_bb, uval_local, val_u64);
    let is_lt_zero = cg.new_comparison(GccJitComparison::Lt, val_rval, cg.const_i64(0));
    cg.end_with_conditional(entry_bb, is_lt_zero, neg_bb, check_zero_bb);

    let mut minus_args = [cg.const_i64(45)];
    unsafe {
        let c = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_char_fn,
            1,
            minus_args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(neg_bb, std::ptr::null_mut(), c);
    }
    let zero_u64 = const_u64_small(0);
    let neg_uval = cg.new_binary_op(GccJitBinaryOp::Minus, u64_ty, zero_u64, val_u64);
    cg.add_assign(neg_bb, uval_local, neg_uval);
    cg.end_with_jump(neg_bb, check_zero_bb);

    let cur_uval = cg.lvalue_as_rvalue(uval_local);
    let is_eq_zero = cg.new_comparison(GccJitComparison::Eq, cur_uval, const_u64_small(0));
    cg.end_with_conditional(check_zero_bb, is_eq_zero, zero_bb, loop_init_bb);

    let mut zero_args = [cg.const_i64(48)];
    unsafe {
        let c = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_char_fn,
            1,
            zero_args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(zero_bb, std::ptr::null_mut(), c);
    }
    cg.end_with_jump(zero_bb, exit_bb);

    cg.add_assign(loop_init_bb, started_local, cg.const_i64(0));
    let u32_max = const_u64_small(0xFFFF_FFFF);
    let is_gt_u32 = cg.new_comparison(
        GccJitComparison::Gt,
        cg.lvalue_as_rvalue(uval_local),
        u32_max,
    );
    cg.end_with_conditional(loop_init_bb, is_gt_u32, init_hi_bb, init_lo_bb);

    // 10^19 = 10^18 * 10 in unsigned 64-bit (covers full u64 including |i64::MIN| = 9.22e18)
    let ten_e9_a = const_u64_small(1_000_000_000);
    let ten_e18 = cg.new_binary_op(GccJitBinaryOp::Mult, u64_ty, ten_e9_a, ten_e9_a);
    let ten_e19 = cg.new_binary_op(GccJitBinaryOp::Mult, u64_ty, ten_e18, const_u64_small(10));
    cg.add_assign(init_hi_bb, div_local, ten_e19);
    cg.end_with_jump(init_hi_bb, div_cond_bb);

    cg.add_assign(init_lo_bb, div_local, const_u64_small(1_000_000_000));
    cg.end_with_jump(init_lo_bb, div_cond_bb);

    let div_gt_zero = cg.new_comparison(
        GccJitComparison::Gt,
        cg.lvalue_as_rvalue(div_local),
        const_u64_small(0),
    );
    cg.add_assign(div_cond_bb, digit_local, cg.const_i64(0));
    cg.end_with_conditional(div_cond_bb, div_gt_zero, sub_cond_bb, exit_bb);

    let ge_div = cg.new_comparison(
        GccJitComparison::Ge,
        cg.lvalue_as_rvalue(uval_local),
        cg.lvalue_as_rvalue(div_local),
    );
    cg.end_with_conditional(sub_cond_bb, ge_div, sub_body_bb, check_emit_bb);

    let rem_uval = cg.new_binary_op(
        GccJitBinaryOp::Minus,
        u64_ty,
        cg.lvalue_as_rvalue(uval_local),
        cg.lvalue_as_rvalue(div_local),
    );
    cg.add_assign(sub_body_bb, uval_local, rem_uval);
    let inc_digit = cg.new_binary_op(
        GccJitBinaryOp::Plus,
        i64_ty,
        cg.lvalue_as_rvalue(digit_local),
        cg.const_i64(1),
    );
    cg.add_assign(sub_body_bb, digit_local, inc_digit);
    cg.end_with_jump(sub_body_bb, sub_cond_bb);

    let has_digit = cg.new_comparison(
        GccJitComparison::Gt,
        cg.lvalue_as_rvalue(digit_local),
        cg.const_i64(0),
    );
    let has_started = cg.new_comparison(
        GccJitComparison::Ne,
        cg.lvalue_as_rvalue(started_local),
        cg.const_i64(0),
    );
    let should_emit = cg.new_binary_op(
        GccJitBinaryOp::LogicalOr,
        cg.bool_ty,
        has_digit,
        has_started,
    );
    cg.end_with_conditional(check_emit_bb, should_emit, emit_digit_bb, next_div_bb);

    let ch_val = cg.new_binary_op(
        GccJitBinaryOp::Plus,
        i64_ty,
        cg.lvalue_as_rvalue(digit_local),
        cg.const_i64(48),
    );
    let mut d_args = [ch_val];
    unsafe {
        let c = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_char_fn,
            1,
            d_args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(emit_digit_bb, std::ptr::null_mut(), c);
    }
    cg.add_assign(emit_digit_bb, started_local, cg.const_i64(1));
    cg.end_with_jump(emit_digit_bb, next_div_bb);

    let next_div = cg.new_binary_op(
        GccJitBinaryOp::Divide,
        u64_ty,
        cg.lvalue_as_rvalue(div_local),
        const_u64_small(10),
    );
    cg.add_assign(next_div_bb, div_local, next_div);
    cg.end_with_jump(next_div_bb, div_cond_bb);

    unsafe {
        (cg.lib.gcc_jit_block_end_with_void_return)(exit_bb, std::ptr::null_mut());
    }
}

fn emit_host_spill_char(cg: &mut GccCodegen) {
    let i32_ty = cg.i32_ty;
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    cg.declare_imported_fn("putchar", i32_ty, &[("c", i32_ty)], HrType::Int);
    let putchar_fn = *cg.functions.get("putchar").unwrap();

    let func = register_internal_fn(cg, "spill_char", void_ty, &[("ch", i64_ty)], HrType::Void);
    let bb = cg.new_block(func, "entry");
    let p_ch = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let ch_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_ch) };
    let ch_i32 = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), ch_rval, i32_ty)
    };
    let mut args = [ch_i32];
    unsafe {
        let call = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            putchar_fn,
            1,
            args.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), call);
        (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
    }
}

fn emit_m68k_print_wrappers(cg: &mut GccCodegen) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let str_ty = cg.const_char_ptr_ty;
    let spill_fn = *cg.functions.get("spill").unwrap();
    let spill_line_fn = *cg.functions.get("spill_line").unwrap();
    let spill_num_fn = *cg.functions.get("spill_num").unwrap();
    let spill_char_fn = *cg.functions.get("spill_char").unwrap();

    for (name, ref_prefix) in [
        ("hr_print_str", None),
        ("hr_eprint_str", None),
        ("hr_print_ref_str", Some("&")),
        ("hr_print_ref_mut_str", Some("&jk ")),
    ] {
        let func = register_internal_fn(cg, name, void_ty, &[("s", str_ty)], HrType::Void);
        let bb = cg.new_block(func, "entry");
        let p_s = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let s_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_s) };
        let mut args = [s_rval];
        unsafe {
            if let Some(pref) = ref_prefix {
                let mut pref_args = [cg.const_str(pref)];
                let cp = (cg.lib.gcc_jit_context_new_call)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    spill_fn,
                    1,
                    pref_args.as_mut_ptr(),
                );
                (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), cp);
            }
            let c = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_line_fn,
                1,
                args.as_mut_ptr(),
            );
            (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c);
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    for (name, ref_prefix) in [
        ("hr_print_int", None),
        ("hr_print_i64_smart", None),
        ("hr_eprint_int", None),
        ("hr_print_ref_int", Some("&")),
        ("hr_print_ref_mut_int", Some("&jk ")),
    ] {
        let func = register_internal_fn(cg, name, void_ty, &[("v", i64_ty)], HrType::Void);
        let bb = cg.new_block(func, "entry");
        let p_v = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
        let v_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_v) };
        let mut args1 = [v_rval];
        let mut args2 = [cg.const_i64(10)];
        unsafe {
            if let Some(pref) = ref_prefix {
                let mut pref_args = [cg.const_str(pref)];
                let cp = (cg.lib.gcc_jit_context_new_call)(
                    cg.ctxt,
                    std::ptr::null_mut(),
                    spill_fn,
                    1,
                    pref_args.as_mut_ptr(),
                );
                (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), cp);
            }
            let c1 = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_num_fn,
                1,
                args1.as_mut_ptr(),
            );
            let c2 = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_char_fn,
                1,
                args2.as_mut_ptr(),
            );
            (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c1);
            (cg.lib.gcc_jit_block_add_eval)(bb, std::ptr::null_mut(), c2);
            (cg.lib.gcc_jit_block_end_with_void_return)(bb, std::ptr::null_mut());
        }
    }

    emit_m68k_tagged_print_fn(cg, "hr_print_option", "bet(", "nope", false);
    emit_m68k_tagged_print_fn(cg, "hr_print_result", "nice(", "dang(", true);
}

fn emit_m68k_tagged_print_fn(
    cg: &mut GccCodegen,
    name: &str,
    ok_prefix: &str,
    err_prefix: &str,
    err_has_str_payload: bool,
) {
    let i64_ty = cg.i64_ty;
    let void_ty = cg.void_ty;
    let str_ty = cg.const_char_ptr_ty;
    let spill_fn = *cg.functions.get("spill").unwrap();
    let spill_line_fn = *cg.functions.get("spill_line").unwrap();
    let spill_num_fn = *cg.functions.get("spill_num").unwrap();

    let func = register_internal_fn(
        cg,
        name,
        void_ty,
        &[("tag", i64_ty), ("payload", i64_ty)],
        HrType::Void,
    );
    let entry_bb = cg.new_block(func, "entry");
    let ok_bb = cg.new_block(func, "is_ok");
    let ok_str_bb = cg.new_block(func, "ok_str");
    let ok_int_bb = cg.new_block(func, "ok_int");
    let ok_done_bb = cg.new_block(func, "ok_done");
    let err_bb = cg.new_block(func, "is_err");

    let p_tag = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 0) };
    let p_pay = unsafe { (cg.lib.gcc_jit_function_get_param)(func, 1) };
    let tag_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_tag) };
    let pay_rval = unsafe { (cg.lib.gcc_jit_param_as_rvalue)(p_pay) };
    let pay_usize = unsafe {
        (cg.lib.gcc_jit_context_new_cast)(cg.ctxt, std::ptr::null_mut(), pay_rval, cg.size_t_ty)
    };
    let pay_cstr = unsafe {
        (cg.lib.gcc_jit_context_new_bitcast)(cg.ctxt, std::ptr::null_mut(), pay_usize, str_ty)
    };

    let is_ok = cg.new_comparison(GccJitComparison::Ne, tag_rval, cg.const_i64(0));
    cg.end_with_conditional(entry_bb, is_ok, ok_bb, err_bb);

    let is_str_tag = cg.new_comparison(GccJitComparison::Eq, tag_rval, cg.const_i64(2));
    let mut ok_str = [cg.const_str(ok_prefix)];
    let mut pay_num_arg = [pay_rval];
    let mut pay_str_arg = [pay_cstr];
    let mut close_str = [cg.const_str(")")];
    unsafe {
        let c1 = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_fn,
            1,
            ok_str.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(ok_bb, std::ptr::null_mut(), c1);
        cg.end_with_conditional(ok_bb, is_str_tag, ok_str_bb, ok_int_bb);

        let cs = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_fn,
            1,
            pay_str_arg.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(ok_str_bb, std::ptr::null_mut(), cs);
        cg.end_with_jump(ok_str_bb, ok_done_bb);

        let cn = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_num_fn,
            1,
            pay_num_arg.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(ok_int_bb, std::ptr::null_mut(), cn);
        cg.end_with_jump(ok_int_bb, ok_done_bb);

        let c3 = (cg.lib.gcc_jit_context_new_call)(
            cg.ctxt,
            std::ptr::null_mut(),
            spill_line_fn,
            1,
            close_str.as_mut_ptr(),
        );
        (cg.lib.gcc_jit_block_add_eval)(ok_done_bb, std::ptr::null_mut(), c3);
        (cg.lib.gcc_jit_block_end_with_void_return)(ok_done_bb, std::ptr::null_mut());
    }

    let mut err_str = [cg.const_str(err_prefix)];
    unsafe {
        if err_has_str_payload {
            let err_null_bb = cg.new_block(func, "err_null");
            let err_cstr_bb = cg.new_block(func, "err_cstr");
            let err_done_bb = cg.new_block(func, "err_done");
            let c1 = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_fn,
                1,
                err_str.as_mut_ptr(),
            );
            (cg.lib.gcc_jit_block_add_eval)(err_bb, std::ptr::null_mut(), c1);
            let is_zero_pay = cg.new_comparison(GccJitComparison::Eq, pay_rval, cg.const_i64(0));
            cg.end_with_conditional(err_bb, is_zero_pay, err_null_bb, err_cstr_bb);

            let mut null_lit = [cg.const_str("(null)")];
            let cn = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_fn,
                1,
                null_lit.as_mut_ptr(),
            );
            (cg.lib.gcc_jit_block_add_eval)(err_null_bb, std::ptr::null_mut(), cn);
            cg.end_with_jump(err_null_bb, err_done_bb);

            let cs = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_fn,
                1,
                pay_str_arg.as_mut_ptr(),
            );
            (cg.lib.gcc_jit_block_add_eval)(err_cstr_bb, std::ptr::null_mut(), cs);
            cg.end_with_jump(err_cstr_bb, err_done_bb);

            let c3 = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_line_fn,
                1,
                close_str.as_mut_ptr(),
            );
            (cg.lib.gcc_jit_block_add_eval)(err_done_bb, std::ptr::null_mut(), c3);
            (cg.lib.gcc_jit_block_end_with_void_return)(err_done_bb, std::ptr::null_mut());
        } else {
            let c1 = (cg.lib.gcc_jit_context_new_call)(
                cg.ctxt,
                std::ptr::null_mut(),
                spill_line_fn,
                1,
                err_str.as_mut_ptr(),
            );
            (cg.lib.gcc_jit_block_add_eval)(err_bb, std::ptr::null_mut(), c1);
            (cg.lib.gcc_jit_block_end_with_void_return)(err_bb, std::ptr::null_mut());
        }
    }
}
