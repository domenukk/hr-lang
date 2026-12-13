//! Numeric, comparison, conversion, and linear-memory load/store operators.

use cranelift_codegen::ir::{
    condcodes::{FloatCC, IntCC},
    types, InstBuilder, MemFlagsData, Value,
};
use cranelift_frontend::FunctionBuilder;
use wasmparser::Operator;

use super::{
    ValueStack, ACTIVE_MEM_PAGES, TRAP_INTEGER_DIV_BY_ZERO, TRAP_INTEGER_OVERFLOW,
    TRAP_TABLE_OUT_OF_BOUNDS, WASM_PAGE_BYTES,
};

/// Lower scalar arithmetic, comparison, conversion, and load/store operators.
pub(super) fn lower_non_control_op(
    builder: &mut FunctionBuilder<'_>,
    value_stack: &mut ValueStack,
    op: Operator<'_>,
    memory_base: u64,
) -> Result<(), &'static str> {
    match op {
        // ── Constants ───────────────────────────────────────────────
        Operator::I32Const { value } => {
            value_stack.push(builder.ins().iconst(types::I32, value as i64));
        }
        Operator::I64Const { value } => {
            value_stack.push(builder.ins().iconst(types::I64, value));
        }
        Operator::F32Const { value } => {
            value_stack.push(builder.ins().f32const(f32::from_bits(value.bits())));
        }
        Operator::F64Const { value } => {
            value_stack.push(builder.ins().f64const(f64::from_bits(value.bits())));
        }

        // ── I32 arithmetic ──────────────────────────────────────────
        Operator::I32Add => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().iadd(a, b));
        }
        Operator::I32Sub => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().isub(a, b));
        }
        Operator::I32Mul => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().imul(a, b));
        }
        Operator::I32DivS => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            let is_min = builder.ins().icmp_imm_s(IntCC::Equal, a, i32::MIN as i64);
            let is_neg1 = builder.ins().icmp_imm_s(IntCC::Equal, b, -1i64);
            let is_overflow = builder.ins().band(is_min, is_neg1);
            builder.ins().trapnz(is_overflow, TRAP_INTEGER_OVERFLOW);
            value_stack.push(builder.ins().sdiv(a, b));
        }
        Operator::I32DivU => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            value_stack.push(builder.ins().udiv(a, b));
        }
        Operator::I32RemS => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            value_stack.push(builder.ins().srem(a, b));
        }
        Operator::I32RemU => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            value_stack.push(builder.ins().urem(a, b));
        }
        Operator::I32And => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().band(a, b));
        }
        Operator::I32Or => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bor(a, b));
        }
        Operator::I32Xor => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bxor(a, b));
        }
        Operator::I32Shl => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ishl(a, b));
        }
        Operator::I32ShrS => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().sshr(a, b));
        }
        Operator::I32ShrU => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ushr(a, b));
        }
        Operator::I32Rotl => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().rotl(a, b));
        }
        Operator::I32Rotr => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().rotr(a, b));
        }
        Operator::I32Clz => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().clz(a));
        }
        Operator::I32Ctz => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ctz(a));
        }
        Operator::I32Popcnt => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().popcnt(a));
        }

        // ── I32 comparisons ─────────────────────────────────────────
        Operator::I32Eqz => {
            let a = value_stack.pop()?;
            let cmp = builder.ins().icmp_imm_s(IntCC::Equal, a, 0);
            value_stack.push(builder.ins().uextend(types::I32, cmp));
        }
        Operator::I32Eq => push_icmp(builder, value_stack, IntCC::Equal)?,
        Operator::I32Ne => push_icmp(builder, value_stack, IntCC::NotEqual)?,
        Operator::I32LtS => push_icmp(builder, value_stack, IntCC::SignedLessThan)?,
        Operator::I32LtU => push_icmp(builder, value_stack, IntCC::UnsignedLessThan)?,
        Operator::I32GtS => push_icmp(builder, value_stack, IntCC::SignedGreaterThan)?,
        Operator::I32GtU => push_icmp(builder, value_stack, IntCC::UnsignedGreaterThan)?,
        Operator::I32LeS => push_icmp(builder, value_stack, IntCC::SignedLessThanOrEqual)?,
        Operator::I32LeU => push_icmp(builder, value_stack, IntCC::UnsignedLessThanOrEqual)?,
        Operator::I32GeS => push_icmp(builder, value_stack, IntCC::SignedGreaterThanOrEqual)?,
        Operator::I32GeU => push_icmp(builder, value_stack, IntCC::UnsignedGreaterThanOrEqual)?,

        // ── I64 arithmetic ──────────────────────────────────────────
        Operator::I64Add => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().iadd(a, b));
        }
        Operator::I64Sub => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().isub(a, b));
        }
        Operator::I64Mul => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().imul(a, b));
        }
        Operator::I64DivS => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            let is_min = builder.ins().icmp_imm_s(IntCC::Equal, a, i64::MIN);
            let is_neg1 = builder.ins().icmp_imm_s(IntCC::Equal, b, -1);
            let is_overflow = builder.ins().band(is_min, is_neg1);
            builder.ins().trapnz(is_overflow, TRAP_INTEGER_OVERFLOW);
            value_stack.push(builder.ins().sdiv(a, b));
        }
        Operator::I64DivU => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            value_stack.push(builder.ins().udiv(a, b));
        }
        Operator::I64RemS => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            value_stack.push(builder.ins().srem(a, b));
        }
        Operator::I64RemU => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            let is_zero = builder.ins().icmp_imm_s(IntCC::Equal, b, 0);
            builder.ins().trapnz(is_zero, TRAP_INTEGER_DIV_BY_ZERO);
            value_stack.push(builder.ins().urem(a, b));
        }
        Operator::I64And => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().band(a, b));
        }
        Operator::I64Or => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bor(a, b));
        }
        Operator::I64Xor => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bxor(a, b));
        }
        Operator::I64Shl => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ishl(a, b));
        }
        Operator::I64ShrS => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().sshr(a, b));
        }
        Operator::I64ShrU => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ushr(a, b));
        }
        Operator::I64Rotl => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().rotl(a, b));
        }
        Operator::I64Rotr => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().rotr(a, b));
        }
        Operator::I64Clz => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().clz(a));
        }
        Operator::I64Ctz => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ctz(a));
        }
        Operator::I64Popcnt => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().popcnt(a));
        }

        // ── I64 comparisons ─────────────────────────────────────────
        Operator::I64Eqz => {
            let a = value_stack.pop()?;
            let cmp = builder.ins().icmp_imm_s(IntCC::Equal, a, 0);
            value_stack.push(builder.ins().uextend(types::I32, cmp));
        }
        Operator::I64Eq => push_icmp(builder, value_stack, IntCC::Equal)?,
        Operator::I64Ne => push_icmp(builder, value_stack, IntCC::NotEqual)?,
        Operator::I64LtS => push_icmp(builder, value_stack, IntCC::SignedLessThan)?,
        Operator::I64LtU => push_icmp(builder, value_stack, IntCC::UnsignedLessThan)?,
        Operator::I64GtS => push_icmp(builder, value_stack, IntCC::SignedGreaterThan)?,
        Operator::I64GtU => push_icmp(builder, value_stack, IntCC::UnsignedGreaterThan)?,
        Operator::I64LeS => push_icmp(builder, value_stack, IntCC::SignedLessThanOrEqual)?,
        Operator::I64GeS => push_icmp(builder, value_stack, IntCC::SignedGreaterThanOrEqual)?,
        Operator::I64LeU => push_icmp(builder, value_stack, IntCC::UnsignedLessThanOrEqual)?,
        Operator::I64GeU => push_icmp(builder, value_stack, IntCC::UnsignedGreaterThanOrEqual)?,

        // ── Integer & sign-extension conversions ────────────────────
        Operator::I32WrapI64 => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ireduce(types::I32, a));
        }
        Operator::I64ExtendI32S => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().sextend(types::I64, a));
        }
        Operator::I64ExtendI32U => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().uextend(types::I64, a));
        }
        Operator::I32Extend8S => {
            let a = value_stack.pop()?;
            let narrow = builder.ins().ireduce(types::I8, a);
            value_stack.push(builder.ins().sextend(types::I32, narrow));
        }
        Operator::I32Extend16S => {
            let a = value_stack.pop()?;
            let narrow = builder.ins().ireduce(types::I16, a);
            value_stack.push(builder.ins().sextend(types::I32, narrow));
        }
        Operator::I64Extend8S => {
            let a = value_stack.pop()?;
            let narrow = builder.ins().ireduce(types::I8, a);
            value_stack.push(builder.ins().sextend(types::I64, narrow));
        }
        Operator::I64Extend16S => {
            let a = value_stack.pop()?;
            let narrow = builder.ins().ireduce(types::I16, a);
            value_stack.push(builder.ins().sextend(types::I64, narrow));
        }
        Operator::I64Extend32S => {
            let a = value_stack.pop()?;
            let narrow = builder.ins().ireduce(types::I32, a);
            value_stack.push(builder.ins().sextend(types::I64, narrow));
        }

        // ── F32 & F64 arithmetic, comparisons, conversions ──────────
        Operator::F32Add | Operator::F64Add => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fadd(a, b));
        }
        Operator::F32Sub | Operator::F64Sub => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fsub(a, b));
        }
        Operator::F32Mul | Operator::F64Mul => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fmul(a, b));
        }
        Operator::F32Div | Operator::F64Div => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fdiv(a, b));
        }
        Operator::F32Min | Operator::F64Min => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fmin(a, b));
        }
        Operator::F32Max | Operator::F64Max => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fmax(a, b));
        }
        Operator::F32Copysign | Operator::F64Copysign => {
            let b = value_stack.pop()?;
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcopysign(a, b));
        }
        Operator::F32Abs | Operator::F64Abs => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fabs(a));
        }
        Operator::F32Neg | Operator::F64Neg => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fneg(a));
        }
        Operator::F32Sqrt | Operator::F64Sqrt => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().sqrt(a));
        }
        Operator::F32Ceil | Operator::F64Ceil => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().ceil(a));
        }
        Operator::F32Floor | Operator::F64Floor => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().floor(a));
        }
        Operator::F32Trunc | Operator::F64Trunc => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().trunc(a));
        }
        Operator::F32Nearest | Operator::F64Nearest => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().nearest(a));
        }

        Operator::F32Eq | Operator::F64Eq => push_fcmp(builder, value_stack, FloatCC::Equal)?,
        Operator::F32Ne | Operator::F64Ne => push_fcmp(builder, value_stack, FloatCC::NotEqual)?,
        Operator::F32Lt | Operator::F64Lt => push_fcmp(builder, value_stack, FloatCC::LessThan)?,
        Operator::F32Gt | Operator::F64Gt => push_fcmp(builder, value_stack, FloatCC::GreaterThan)?,
        Operator::F32Le | Operator::F64Le => {
            push_fcmp(builder, value_stack, FloatCC::LessThanOrEqual)?;
        }
        Operator::F32Ge | Operator::F64Ge => {
            push_fcmp(builder, value_stack, FloatCC::GreaterThanOrEqual)?;
        }

        Operator::I32TruncF32S | Operator::I32TruncF64S => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_sint(types::I32, a));
        }
        Operator::I32TruncF32U | Operator::I32TruncF64U => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_uint(types::I32, a));
        }
        Operator::I64TruncF32S | Operator::I64TruncF64S => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_sint(types::I64, a));
        }
        Operator::I64TruncF32U | Operator::I64TruncF64U => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_uint(types::I64, a));
        }
        Operator::F32ConvertI32S | Operator::F32ConvertI64S => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_from_sint(types::F32, a));
        }
        Operator::F32ConvertI32U | Operator::F32ConvertI64U => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_from_uint(types::F32, a));
        }
        Operator::F64ConvertI32S | Operator::F64ConvertI64S => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_from_sint(types::F64, a));
        }
        Operator::F64ConvertI32U | Operator::F64ConvertI64U => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_from_uint(types::F64, a));
        }
        Operator::F32DemoteF64 => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fdemote(types::F32, a));
        }
        Operator::F64PromoteF32 => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fpromote(types::F64, a));
        }
        Operator::I32ReinterpretF32 => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bitcast(types::I32, MemFlagsData::new(), a));
        }
        Operator::I64ReinterpretF64 => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bitcast(types::I64, MemFlagsData::new(), a));
        }
        Operator::F32ReinterpretI32 => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bitcast(types::F32, MemFlagsData::new(), a));
        }
        Operator::F64ReinterpretI64 => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().bitcast(types::F64, MemFlagsData::new(), a));
        }
        Operator::I32TruncSatF32S | Operator::I32TruncSatF64S => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_sint_sat(types::I32, a));
        }
        Operator::I32TruncSatF32U | Operator::I32TruncSatF64U => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_uint_sat(types::I32, a));
        }
        Operator::I64TruncSatF32S | Operator::I64TruncSatF64S => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_sint_sat(types::I64, a));
        }
        Operator::I64TruncSatF32U | Operator::I64TruncSatF64U => {
            let a = value_stack.pop()?;
            value_stack.push(builder.ins().fcvt_to_uint_sat(types::I64, a));
        }

        // ── Memory load & store operations ──────────────────────────
        Operator::I32Load { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 4)?;
            value_stack.push(builder.ins().load(types::I32, MemFlagsData::new(), addr, 0));
        }
        Operator::I64Load { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 8)?;
            value_stack.push(builder.ins().load(types::I64, MemFlagsData::new(), addr, 0));
        }
        Operator::F32Load { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 4)?;
            value_stack.push(builder.ins().load(types::F32, MemFlagsData::new(), addr, 0));
        }
        Operator::F64Load { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 8)?;
            value_stack.push(builder.ins().load(types::F64, MemFlagsData::new(), addr, 0));
        }
        Operator::I32Load8S { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 1)?;
            let val = builder.ins().load(types::I8, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().sextend(types::I32, val));
        }
        Operator::I32Load8U { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 1)?;
            let val = builder.ins().load(types::I8, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().uextend(types::I32, val));
        }
        Operator::I32Load16S { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 2)?;
            let val = builder.ins().load(types::I16, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().sextend(types::I32, val));
        }
        Operator::I32Load16U { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 2)?;
            let val = builder.ins().load(types::I16, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().uextend(types::I32, val));
        }
        Operator::I64Load8S { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 1)?;
            let val = builder.ins().load(types::I8, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().sextend(types::I64, val));
        }
        Operator::I64Load8U { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 1)?;
            let val = builder.ins().load(types::I8, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().uextend(types::I64, val));
        }
        Operator::I64Load16S { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 2)?;
            let val = builder.ins().load(types::I16, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().sextend(types::I64, val));
        }
        Operator::I64Load16U { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 2)?;
            let val = builder.ins().load(types::I16, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().uextend(types::I64, val));
        }
        Operator::I64Load32S { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 4)?;
            let val = builder.ins().load(types::I32, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().sextend(types::I64, val));
        }
        Operator::I64Load32U { memarg } => {
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 4)?;
            let val = builder.ins().load(types::I32, MemFlagsData::new(), addr, 0);
            value_stack.push(builder.ins().uextend(types::I64, val));
        }
        Operator::I32Store { memarg }
        | Operator::I64Store { memarg }
        | Operator::F32Store { memarg }
        | Operator::F64Store { memarg } => {
            let width = match op {
                Operator::I64Store { .. } | Operator::F64Store { .. } => 8,
                _ => 4,
            };
            let val = value_stack.pop()?;
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, width)?;
            builder.ins().store(MemFlagsData::new(), val, addr, 0);
        }
        Operator::I32Store8 { memarg } | Operator::I64Store8 { memarg } => {
            let val = value_stack.pop()?;
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 1)?;
            let narrow = builder.ins().ireduce(types::I8, val);
            builder.ins().store(MemFlagsData::new(), narrow, addr, 0);
        }
        Operator::I32Store16 { memarg } | Operator::I64Store16 { memarg } => {
            let val = value_stack.pop()?;
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 2)?;
            let narrow = builder.ins().ireduce(types::I16, val);
            builder.ins().store(MemFlagsData::new(), narrow, addr, 0);
        }
        Operator::I64Store32 { memarg } => {
            let val = value_stack.pop()?;
            let offset = value_stack.pop()?;
            let addr = compute_mem_addr(builder, offset, memarg.offset, memory_base, 4)?;
            let narrow = builder.ins().ireduce(types::I32, val);
            builder.ins().store(MemFlagsData::new(), narrow, addr, 0);
        }

        unhandled => {
            let msg = alloc::format!("[WASM-CC] unhandled op: {:?}\n", unhandled);
            crate::platform::debug(msg.as_bytes());
            return Err("operator error");
        }
    }
    Ok(())
}

fn push_icmp(
    builder: &mut FunctionBuilder<'_>,
    value_stack: &mut ValueStack,
    cc: IntCC,
) -> Result<(), &'static str> {
    let b = value_stack.pop()?;
    let a = value_stack.pop()?;
    let cmp = builder.ins().icmp(cc, a, b);
    value_stack.push(builder.ins().uextend(types::I32, cmp));
    Ok(())
}

fn push_fcmp(
    builder: &mut FunctionBuilder<'_>,
    value_stack: &mut ValueStack,
    cc: FloatCC,
) -> Result<(), &'static str> {
    let b = value_stack.pop()?;
    let a = value_stack.pop()?;
    let cmp = builder.ins().fcmp(cc, a, b);
    value_stack.push(builder.ins().uextend(types::I32, cmp));
    Ok(())
}

pub(super) fn compute_active_mem_bytes(builder: &mut FunctionBuilder<'_>) -> Value {
    let pages_ptr = builder.ins().iconst(
        types::I64,
        core::ptr::addr_of!(ACTIVE_MEM_PAGES) as u64 as i64,
    );
    let pages_32 = builder
        .ins()
        .load(types::I32, MemFlagsData::new(), pages_ptr, 0);
    let pages_64 = builder.ins().uextend(types::I64, pages_32);
    builder.ins().imul_imm_s(pages_64, WASM_PAGE_BYTES as i64)
}

/// Compute an effective wasm32 memory address `memory_base + (wasm_offset as u64) + static_offset`
/// with strict `static_offset <= u32::MAX` rejection, dynamic bounds checking, and Spectre-v1
/// speculative clamping.
pub(super) fn compute_mem_addr(
    builder: &mut FunctionBuilder<'_>,
    wasm_offset: Value,
    static_offset: u64,
    memory_base: u64,
    access_width: u64,
) -> Result<Value, &'static str> {
    if static_offset > u32::MAX as u64 {
        return Err("wasm32 memarg static offset exceeds u32::MAX");
    }
    let span = static_offset
        .checked_add(access_width)
        .ok_or("wasm32 memarg offset + access width overflow")?;
    let offset_64 = builder.ins().uextend(types::I64, wasm_offset);
    let mem_size = compute_active_mem_bytes(builder);
    let total_end = builder.ins().iadd_imm_s(offset_64, span as i64);
    let is_oob = builder
        .ins()
        .icmp(IntCC::UnsignedGreaterThan, total_end, mem_size);
    builder.ins().trapnz(is_oob, TRAP_TABLE_OUT_OF_BOUNDS);

    let zero = builder.ins().iconst(types::I64, 0);
    let safe_offset = builder.ins().select(is_oob, zero, offset_64);

    let base = builder.ins().iconst(types::I64, memory_base as i64);
    let addr = builder.ins().iadd(base, safe_offset);
    let effective = if static_offset != 0 {
        let static_val = builder.ins().iconst(types::I64, static_offset as i64);
        let safe_static = builder.ins().select(is_oob, zero, static_val);
        builder.ins().iadd(addr, safe_static)
    } else {
        addr
    };
    Ok(effective)
}
