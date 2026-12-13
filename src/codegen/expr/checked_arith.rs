//! Checked 64-bit signed integer arithmetic emission for adaptive LLVM JIT (`run --jit`).
//!
//! When `Codegen::checked_overflow` is enabled, signed `+_+`, `-_-`, `*_*`, `<<>`, and `<>>`
//! trap via `hr_jit_overflow_trap(code)` (caught in `crate::jit` as `HrError::Runtime`) so
//! hot-function promotion never flips interpreter overflow errors into silent wraparound.

use inkwell::{
    values::{BasicValueEnum, IntValue},
    IntPredicate,
};

use super::expr_err;
use crate::{ast::BinOp, codegen::Codegen, error::HrError};

/// Trap code passed to `hr_jit_overflow_trap` by checked LLVM JIT codegen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub(crate) enum LlvmTrapCode {
    AddOverflow = 1,
    SubOverflow = 2,
    MulOverflow = 3,
    ShiftRange = 4,
}

impl LlvmTrapCode {
    pub(crate) const fn message(self) -> &'static str {
        match self {
            Self::AddOverflow => {
                "💥 Integer overflow during addition! HR is auditing your ambition. 📈"
            }
            Self::SubOverflow => {
                "💥 Integer overflow during subtraction! HR is auditing your ambition. 📈"
            }
            Self::MulOverflow => {
                "💥 Integer overflow during multiplication! HR is auditing your ambition. 📈"
            }
            Self::ShiftRange => {
                "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢"
            }
        }
    }

    pub(crate) const fn from_i64(raw: i64) -> Self {
        match raw {
            1 => Self::AddOverflow,
            2 => Self::SubOverflow,
            3 => Self::MulOverflow,
            _ => Self::ShiftRange,
        }
    }
}

/// Sentinel panic payload unwound from `hr_jit_overflow_trap` and caught by `JitCallable`.
pub(crate) struct JitOverflowPanic(pub(crate) LlvmTrapCode);

/// Host unwind hook registered with LLVM MCJIT when compiling checked adaptive functions.
pub(crate) extern "C-unwind" fn hr_jit_overflow_trap(code: i64) -> ! {
    std::panic::panic_any(JitOverflowPanic(LlvmTrapCode::from_i64(code)));
}

fn emit_trap_branch<'ctx>(
    cg: &Codegen<'ctx>,
    cond: IntValue<'ctx>,
    code: LlvmTrapCode,
    label: &str,
) -> Result<(), Vec<HrError>> {
    let parent_fn = cg
        .builder
        .get_insert_block()
        .and_then(inkwell::basic_block::BasicBlock::get_parent)
        .ok_or_else(|| expr_err(format!("no parent fn for checked {label}")))?;
    let trap_bb = cg
        .context
        .append_basic_block(parent_fn, &format!("{label}_trap"));
    let ok_bb = cg
        .context
        .append_basic_block(parent_fn, &format!("{label}_ok"));
    cg.builder
        .build_conditional_branch(cond, trap_bb, ok_bb)
        .map_err(|e| expr_err(format!("checked {label} br failed: {e}")))?;

    cg.builder.position_at_end(trap_bb);
    let i64_ty = cg.i64_type();
    let trap_fn = match cg.module.get_function("hr_jit_overflow_trap") {
        Some(f) => f,
        None => cg.module.add_function(
            "hr_jit_overflow_trap",
            cg.context.void_type().fn_type(&[i64_ty.into()], false),
            None,
        ),
    };
    let code_v = i64_ty.const_int(code as u64, false);
    cg.builder
        .build_call(trap_fn, &[code_v.into()], "")
        .map_err(|e| expr_err(format!("checked {label} trap call failed: {e}")))?;
    cg.builder
        .build_unreachable()
        .map_err(|e| expr_err(format!("checked {label} unreachable failed: {e}")))?;

    cg.builder.position_at_end(ok_bb);
    Ok(())
}

/// Attempts checked 64-bit signed `Add`/`Sub`/`Mul`/`Shl`/`Shr` emission when enabled.
pub(crate) fn try_emit_checked_i64_binop<'ctx>(
    cg: &Codegen<'ctx>,
    op: BinOp,
    l: IntValue<'ctx>,
    r: IntValue<'ctx>,
) -> Result<Option<BasicValueEnum<'ctx>>, Vec<HrError>> {
    if !cg.checked_overflow || l.get_type().get_bit_width() != 64 {
        return Ok(None);
    }
    let (intr_name, code, label) = match op {
        BinOp::Add => (
            "llvm.sadd.with.overflow.i64",
            LlvmTrapCode::AddOverflow,
            "add",
        ),
        BinOp::Sub => (
            "llvm.ssub.with.overflow.i64",
            LlvmTrapCode::SubOverflow,
            "sub",
        ),
        BinOp::Mul => (
            "llvm.smul.with.overflow.i64",
            LlvmTrapCode::MulOverflow,
            "mul",
        ),
        BinOp::Shl | BinOp::Shr => {
            let max_shift = cg.i64_type().const_int(63, false);
            let bad = cg
                .builder
                .build_int_compare(IntPredicate::UGT, r, max_shift, "shift_oob")
                .map_err(|e| expr_err(format!("shift range cmp failed: {e}")))?;
            emit_trap_branch(cg, bad, LlvmTrapCode::ShiftRange, "shift")?;
            let res = if op == BinOp::Shl {
                cg.builder.build_left_shift(l, r, "shl")
            } else {
                cg.builder.build_right_shift(l, r, true, "ashr")
            }
            .map_err(|e| expr_err(format!("checked shift failed: {e}")))?;
            return Ok(Some(res.into()));
        }
        _ => return Ok(None),
    };

    let i64_ty = cg.i64_type();
    let ret_ty = cg
        .context
        .struct_type(&[i64_ty.into(), cg.context.bool_type().into()], false);
    let intr = match cg.module.get_function(intr_name) {
        Some(f) => f,
        None => cg.module.add_function(
            intr_name,
            ret_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
            None,
        ),
    };
    let pair = cg
        .builder
        .build_call(intr, &[l.into(), r.into()], &format!("chk_{label}"))
        .map_err(|e| expr_err(format!("checked {label} call failed: {e}")))?
        .try_as_basic_value()
        .basic()
        .ok_or_else(|| expr_err(format!("checked {label} returned void")))?
        .into_struct_value();
    let val = cg
        .builder
        .build_extract_value(pair, 0, &format!("{label}_val"))
        .map_err(|e| expr_err(format!("extract {label} val failed: {e}")))?;
    let ovf = cg
        .builder
        .build_extract_value(pair, 1, &format!("{label}_ovf"))
        .map_err(|e| expr_err(format!("extract {label} ovf failed: {e}")))?
        .into_int_value();
    emit_trap_branch(cg, ovf, code, label)?;
    Ok(Some(val))
}
