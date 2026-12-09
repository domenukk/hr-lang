//! Execution engine (memory, `i32`/`i64`/`f64` ALU, control flow, and calls)
//! for the step-bounded pure-Rust WebAssembly reference VM.

use super::*;

fn pop_u64(stack: &mut Vec<u64>) -> Result<u64, WasmEvalError> {
    stack.pop().ok_or(WasmEvalError::Trap("stack underflow"))
}

fn pop_i32(stack: &mut Vec<u64>) -> Result<i32, WasmEvalError> {
    Ok(pop_u64(stack)? as i32)
}

fn pop_i64(stack: &mut Vec<u64>) -> Result<i64, WasmEvalError> {
    Ok(pop_u64(stack)? as i64)
}

fn pop_f64(stack: &mut Vec<u64>) -> Result<f64, WasmEvalError> {
    Ok(f64::from_bits(pop_u64(stack)?))
}

fn push_i32(stack: &mut Vec<u64>, v: i32) {
    stack.push(u64::from(v as u32));
}

fn mem_addr(base: i32, off: u32) -> Result<usize, WasmEvalError> {
    (base as u32 as usize)
        .checked_add(off as usize)
        .ok_or(WasmEvalError::Trap("memory address overflow"))
}

fn unwind_with_arity(
    stack: &mut Vec<u64>,
    target_height: usize,
    arity: usize,
) -> Result<(), WasmEvalError> {
    let preserved = if arity == 1 {
        Some(pop_u64(stack)?)
    } else {
        None
    };
    stack.truncate(target_height);
    if let Some(val) = preserved {
        stack.push(val);
    }
    Ok(())
}

fn exec_mem_load_store(
    op: VmOp,
    stack: &mut Vec<u64>,
    state: &mut VmExecState,
) -> Result<bool, WasmEvalError> {
    match op {
        VmOp::I32Load(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let sl = state
                .memory
                .get(addr..addr + 4)
                .ok_or(WasmEvalError::Trap("oob i32.load"))?;
            push_i32(stack, i32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]));
        }
        VmOp::I32Load8U(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let b = *state
                .memory
                .get(addr)
                .ok_or(WasmEvalError::Trap("oob i32.load8_u"))?;
            push_i32(stack, i32::from(b));
        }
        VmOp::I32Load16U(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let sl = state
                .memory
                .get(addr..addr + 2)
                .ok_or(WasmEvalError::Trap("oob i32.load16_u"))?;
            push_i32(stack, i32::from(u16::from_le_bytes([sl[0], sl[1]])));
        }
        VmOp::I32Store(off) => {
            let val = pop_i32(stack)?;
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let dst = state
                .memory
                .get_mut(addr..addr + 4)
                .ok_or(WasmEvalError::Trap("oob i32.store"))?;
            dst.copy_from_slice(&val.to_le_bytes());
        }
        VmOp::I32Store8(off) => {
            let val = pop_i32(stack)?;
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let dst = state
                .memory
                .get_mut(addr)
                .ok_or(WasmEvalError::Trap("oob i32.store8"))?;
            *dst = val as u8;
        }
        VmOp::I32Store16(off) => {
            let val = pop_i32(stack)?;
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let dst = state
                .memory
                .get_mut(addr..addr + 2)
                .ok_or(WasmEvalError::Trap("oob i32.store16"))?;
            dst.copy_from_slice(&(val as u16).to_le_bytes());
        }
        VmOp::I64Load(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let sl = state
                .memory
                .get(addr..addr + 8)
                .ok_or(WasmEvalError::Trap("oob i64.load"))?;
            stack.push(u64::from_le_bytes([
                sl[0], sl[1], sl[2], sl[3], sl[4], sl[5], sl[6], sl[7],
            ]));
        }
        VmOp::I64Load8S(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let b = *state
                .memory
                .get(addr)
                .ok_or(WasmEvalError::Trap("oob i64.load8_s"))?;
            stack.push(i64::from(b as i8) as u64);
        }
        VmOp::I64Load8U(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let b = *state
                .memory
                .get(addr)
                .ok_or(WasmEvalError::Trap("oob i64.load8_u"))?;
            stack.push(u64::from(b));
        }
        VmOp::I64Load16S(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let sl = state
                .memory
                .get(addr..addr + 2)
                .ok_or(WasmEvalError::Trap("oob i64.load16_s"))?;
            stack.push(i64::from(i16::from_le_bytes([sl[0], sl[1]])) as u64);
        }
        VmOp::I64Load16U(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let sl = state
                .memory
                .get(addr..addr + 2)
                .ok_or(WasmEvalError::Trap("oob i64.load16_u"))?;
            stack.push(u64::from(u16::from_le_bytes([sl[0], sl[1]])));
        }
        VmOp::I64Load32S(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let sl = state
                .memory
                .get(addr..addr + 4)
                .ok_or(WasmEvalError::Trap("oob i64.load32_s"))?;
            stack.push(i64::from(i32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]])) as u64);
        }
        VmOp::I64Load32U(off) => {
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let sl = state
                .memory
                .get(addr..addr + 4)
                .ok_or(WasmEvalError::Trap("oob i64.load32_u"))?;
            stack.push(u64::from(u32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]])));
        }
        VmOp::I64Store(off) => {
            let val = pop_u64(stack)?;
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let dst = state
                .memory
                .get_mut(addr..addr + 8)
                .ok_or(WasmEvalError::Trap("oob i64.store"))?;
            dst.copy_from_slice(&val.to_le_bytes());
        }
        VmOp::I64Store8(off) => {
            let val = pop_u64(stack)?;
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let dst = state
                .memory
                .get_mut(addr)
                .ok_or(WasmEvalError::Trap("oob i64.store8"))?;
            *dst = val as u8;
        }
        VmOp::I64Store16(off) => {
            let val = pop_u64(stack)?;
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let dst = state
                .memory
                .get_mut(addr..addr + 2)
                .ok_or(WasmEvalError::Trap("oob i64.store16"))?;
            dst.copy_from_slice(&(val as u16).to_le_bytes());
        }
        VmOp::I64Store32(off) => {
            let val = pop_u64(stack)?;
            let addr = mem_addr(pop_i32(stack)?, off)?;
            let dst = state
                .memory
                .get_mut(addr..addr + 4)
                .ok_or(WasmEvalError::Trap("oob i64.store32"))?;
            dst.copy_from_slice(&(val as u32).to_le_bytes());
        }
        VmOp::MemoryCopy => {
            let len = pop_i32(stack)? as u32 as usize;
            let src = pop_i32(stack)? as u32 as usize;
            let dst = pop_i32(stack)? as u32 as usize;
            if src.saturating_add(len) > state.memory.len()
                || dst.saturating_add(len) > state.memory.len()
            {
                return Err(WasmEvalError::Trap("oob memory.copy"));
            }
            state.memory.copy_within(src..src + len, dst);
        }
        VmOp::MemoryFill => {
            let len = pop_i32(stack)? as u32 as usize;
            let val = pop_i32(stack)? as u8;
            let dst = pop_i32(stack)? as u32 as usize;
            let slice = state
                .memory
                .get_mut(dst..dst.saturating_add(len))
                .ok_or(WasmEvalError::Trap("oob memory.fill"))?;
            slice.fill(val);
        }
        VmOp::MemorySize => push_i32(stack, (state.memory.len() / 65_536) as i32),
        VmOp::MemoryGrow => {
            let delta = pop_i32(stack)? as u32 as usize;
            let cur_pages = state.memory.len() / 65_536;
            match cur_pages.checked_add(delta) {
                Some(new_pages) if new_pages <= WASM_VM_MAX_PAGES => {
                    state.memory.resize(new_pages * 65_536, 0);
                    push_i32(stack, cur_pages as i32);
                }
                _ => push_i32(stack, -1),
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn exec_i32_alu(
    op: VmOp,
    stack: &mut Vec<u64>,
    state: &mut VmExecState,
) -> Result<bool, WasmEvalError> {
    if matches!(op, VmOp::I32Eqz) {
        let a = pop_i32(stack)?;
        push_i32(stack, i32::from(a == 0));
        return Ok(true);
    }
    let is_i32_bin = matches!(
        op,
        VmOp::I32Eq
            | VmOp::I32Ne
            | VmOp::I32LtS
            | VmOp::I32LtU
            | VmOp::I32GtS
            | VmOp::I32GtU
            | VmOp::I32LeS
            | VmOp::I32LeU
            | VmOp::I32GeS
            | VmOp::I32GeU
            | VmOp::I32Add
            | VmOp::I32Sub
            | VmOp::I32Mul
            | VmOp::I32DivS
            | VmOp::I32DivU
            | VmOp::I32RemS
            | VmOp::I32RemU
            | VmOp::I32And
            | VmOp::I32Or
            | VmOp::I32Xor
            | VmOp::I32Shl
            | VmOp::I32ShrS
            | VmOp::I32ShrU
    );
    if !is_i32_bin {
        return Ok(false);
    }
    let rhs = pop_i32(stack)?;
    let lhs = pop_i32(stack)?;
    let res = match op {
        VmOp::I32Eq => i32::from(lhs == rhs),
        VmOp::I32Ne => i32::from(lhs != rhs),
        VmOp::I32LtS => i32::from(lhs < rhs),
        VmOp::I32LtU => i32::from((lhs as u32) < (rhs as u32)),
        VmOp::I32GtS => i32::from(lhs > rhs),
        VmOp::I32GtU => i32::from((lhs as u32) > (rhs as u32)),
        VmOp::I32LeS => i32::from(lhs <= rhs),
        VmOp::I32LeU => i32::from((lhs as u32) <= (rhs as u32)),
        VmOp::I32GeS => i32::from(lhs >= rhs),
        VmOp::I32GeU => i32::from((lhs as u32) >= (rhs as u32)),
        VmOp::I32Add => {
            if lhs.checked_add(rhs).is_none() {
                state.i32_overflowed = true;
            }
            lhs.wrapping_add(rhs)
        }
        VmOp::I32Sub => {
            if lhs.checked_sub(rhs).is_none() {
                state.i32_overflowed = true;
            }
            lhs.wrapping_sub(rhs)
        }
        VmOp::I32Mul => {
            if lhs.checked_mul(rhs).is_none() {
                state.i32_overflowed = true;
            }
            lhs.wrapping_mul(rhs)
        }
        VmOp::I32DivS => {
            if rhs == 0 || (lhs == i32::MIN && rhs == -1) {
                return Err(WasmEvalError::Trap("i32.div_s trap"));
            }
            lhs / rhs
        }
        VmOp::I32DivU => {
            if rhs == 0 {
                return Err(WasmEvalError::Trap("i32.div_u zero"));
            }
            ((lhs as u32) / (rhs as u32)) as i32
        }
        VmOp::I32RemS => {
            if rhs == 0 {
                return Err(WasmEvalError::Trap("i32.rem_s zero"));
            }
            lhs.wrapping_rem(rhs)
        }
        VmOp::I32RemU => {
            if rhs == 0 {
                return Err(WasmEvalError::Trap("i32.rem_u zero"));
            }
            ((lhs as u32) % (rhs as u32)) as i32
        }
        VmOp::I32And => lhs & rhs,
        VmOp::I32Or => lhs | rhs,
        VmOp::I32Xor => lhs ^ rhs,
        VmOp::I32Shl => {
            if !(0..31).contains(&rhs) {
                state.i32_overflowed = true;
            }
            let shifted = lhs.wrapping_shl(rhs as u32);
            if (0..31).contains(&rhs) && ((shifted >> rhs) != lhs) {
                state.i32_overflowed = true;
            }
            shifted
        }
        VmOp::I32ShrS => {
            if !(0..31).contains(&rhs) {
                state.i32_overflowed = true;
            }
            lhs.wrapping_shr(rhs as u32)
        }
        VmOp::I32ShrU => ((lhs as u32).wrapping_shr(rhs as u32)) as i32,
        _ => unreachable!(),
    };
    push_i32(stack, res);
    Ok(true)
}

fn exec_i64_f64_alu(
    op: VmOp,
    stack: &mut Vec<u64>,
    state: &mut VmExecState,
) -> Result<(), WasmEvalError> {
    match op {
        VmOp::I64Eqz => {
            let a = pop_i64(stack)?;
            push_i32(stack, i32::from(a == 0));
        }
        VmOp::I64Eq => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            push_i32(stack, i32::from(l == r));
        }
        VmOp::I64Ne => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            push_i32(stack, i32::from(l != r));
        }
        VmOp::I64LtS => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            push_i32(stack, i32::from(l < r));
        }
        VmOp::I64LtU => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            push_i32(stack, i32::from(l < r));
        }
        VmOp::I64GtS => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            push_i32(stack, i32::from(l > r));
        }
        VmOp::I64GtU => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            push_i32(stack, i32::from(l > r));
        }
        VmOp::I64LeS => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            push_i32(stack, i32::from(l <= r));
        }
        VmOp::I64LeU => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            push_i32(stack, i32::from(l <= r));
        }
        VmOp::I64GeS => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            push_i32(stack, i32::from(l >= r));
        }
        VmOp::I64GeU => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            push_i32(stack, i32::from(l >= r));
        }
        VmOp::I64Add => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            stack.push(l.wrapping_add(r) as u64);
        }
        VmOp::I64Sub => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            stack.push(l.wrapping_sub(r) as u64);
        }
        VmOp::I64Mul => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            stack.push(l.wrapping_mul(r) as u64);
        }
        VmOp::I64DivS => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            if r == 0 || (l == i64::MIN && r == -1) {
                return Err(WasmEvalError::Trap("i64.div_s trap"));
            }
            stack.push((l / r) as u64);
        }
        VmOp::I64DivU => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            if r == 0 {
                return Err(WasmEvalError::Trap("i64.div_u zero"));
            }
            stack.push(l / r);
        }
        VmOp::I64RemS => {
            let (r, l) = (pop_i64(stack)?, pop_i64(stack)?);
            if r == 0 {
                return Err(WasmEvalError::Trap("i64.rem_s zero"));
            }
            stack.push(l.wrapping_rem(r) as u64);
        }
        VmOp::I64RemU => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            if r == 0 {
                return Err(WasmEvalError::Trap("i64.rem_u zero"));
            }
            stack.push(l % r);
        }
        VmOp::I64And => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            stack.push(l & r);
        }
        VmOp::I64Or => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            stack.push(l | r);
        }
        VmOp::I64Xor => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            stack.push(l ^ r);
        }
        VmOp::I64Shl => {
            let (r, l) = (pop_u64(stack)?, pop_i64(stack)?);
            stack.push(l.wrapping_shl(r as u32) as u64);
        }
        VmOp::I64ShrS => {
            let (r, l) = (pop_u64(stack)?, pop_i64(stack)?);
            stack.push(l.wrapping_shr(r as u32) as u64);
        }
        VmOp::I64ShrU => {
            let (r, l) = (pop_u64(stack)?, pop_u64(stack)?);
            stack.push(l.wrapping_shr(r as u32));
        }
        VmOp::F64Neg => {
            let a = pop_f64(stack)?;
            stack.push((-a).to_bits());
        }
        VmOp::F64Abs => {
            let a = pop_f64(stack)?;
            stack.push(a.abs().to_bits());
        }
        VmOp::F64Sqrt => {
            let a = pop_f64(stack)?;
            stack.push(a.sqrt().to_bits());
        }
        VmOp::F64Add => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            stack.push((l + r).to_bits());
        }
        VmOp::F64Sub => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            stack.push((l - r).to_bits());
        }
        VmOp::F64Mul => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            stack.push((l * r).to_bits());
        }
        VmOp::F64Div => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            stack.push((l / r).to_bits());
        }
        VmOp::F64Eq => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            push_i32(stack, i32::from(l == r));
        }
        VmOp::F64Ne => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            push_i32(stack, i32::from(l != r));
        }
        VmOp::F64Lt => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            push_i32(stack, i32::from(l < r));
        }
        VmOp::F64Gt => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            push_i32(stack, i32::from(l > r));
        }
        VmOp::F64Le => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            push_i32(stack, i32::from(l <= r));
        }
        VmOp::F64Ge => {
            let (r, l) = (pop_f64(stack)?, pop_f64(stack)?);
            push_i32(stack, i32::from(l >= r));
        }
        VmOp::I32WrapI64 => {
            let v = pop_i64(stack)?;
            if v < i64::from(i32::MIN) || v > i64::from(i32::MAX) {
                state.i32_overflowed = true;
            }
            push_i32(stack, v as i32);
        }
        VmOp::I64ExtendI32S => {
            let v = pop_i32(stack)?;
            stack.push(i64::from(v) as u64);
        }
        VmOp::I64ExtendI32U => {
            let v = pop_i32(stack)? as u32;
            stack.push(u64::from(v));
        }
        VmOp::F64ConvertI64S => {
            let v = pop_i64(stack)?;
            stack.push((v as f64).to_bits());
        }
        VmOp::F64ConvertI64U => {
            let v = pop_u64(stack)?;
            stack.push((v as f64).to_bits());
        }
        VmOp::I64TruncF64S => {
            let v = pop_f64(stack)?;
            if v.is_nan()
                || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&v)
            {
                return Err(WasmEvalError::Trap("i64.trunc_f64_s trap"));
            }
            stack.push((v as i64) as u64);
        }
        VmOp::I64TruncF64U => {
            let v = pop_f64(stack)?;
            if v.is_nan() || !(0.0..18_446_744_073_709_551_616.0).contains(&v) {
                return Err(WasmEvalError::Trap("i64.trunc_f64_u trap"));
            }
            stack.push(v as u64);
        }
        VmOp::F64ReinterpretI64 | VmOp::I64ReinterpretF64 => {}
        _ => return Err(WasmEvalError::Trap("unexpected control op in ALU")),
    }
    Ok(())
}

fn exec_numeric_mem_op(
    op: VmOp,
    stack: &mut Vec<u64>,
    locals: &mut [u64],
    state: &mut VmExecState,
) -> Result<(), WasmEvalError> {
    match op {
        VmOp::Nop => {}
        VmOp::Unreachable => return Err(WasmEvalError::Trap("wasm unreachable")),
        VmOp::Drop => {
            pop_u64(stack)?;
        }
        VmOp::Select => {
            let cond = pop_i32(stack)?;
            let v2 = pop_u64(stack)?;
            let v1 = pop_u64(stack)?;
            stack.push(if cond != 0 { v1 } else { v2 });
        }
        VmOp::LocalGet(idx) => {
            let val = *locals
                .get(idx as usize)
                .ok_or(WasmEvalError::Trap("oob local.get"))?;
            stack.push(val);
        }
        VmOp::LocalSet(idx) => {
            let v = pop_u64(stack)?;
            if let Some(slot) = locals.get_mut(idx as usize) {
                *slot = v;
            }
        }
        VmOp::LocalTee(idx) => {
            let v = *stack.last().ok_or(WasmEvalError::Trap("stack underflow"))?;
            if let Some(slot) = locals.get_mut(idx as usize) {
                *slot = v;
            }
        }
        VmOp::GlobalGet(idx) => {
            let val = *state
                .globals
                .get(idx as usize)
                .ok_or(WasmEvalError::Trap("oob global.get"))?;
            stack.push(val);
        }
        VmOp::GlobalSet(idx) => {
            let v = pop_u64(stack)?;
            if let Some(slot) = state.globals.get_mut(idx as usize) {
                *slot = v;
            }
        }
        VmOp::I32Const(v) => push_i32(stack, v),
        VmOp::I64Const(v) => stack.push(v as u64),
        VmOp::F64Const(bits) => stack.push(bits),
        other => {
            if exec_mem_load_store(other, stack, state)? {
                return Ok(());
            }
            if exec_i32_alu(other, stack, state)? {
                return Ok(());
            }
            exec_i64_f64_alu(other, stack, state)?;
        }
    }
    Ok(())
}

pub(super) fn exec_vm_call(
    module: &VmModule,
    func_idx: u32,
    args: &[u64],
    depth: usize,
    state: &mut VmExecState,
) -> Result<u64, WasmEvalError> {
    if depth > WASM_VM_MAX_CALL_DEPTH {
        return Err(WasmEvalError::CallDepthExceeded);
    }
    let import_cnt = module.import_sigs.len();
    if (func_idx as usize) < import_cnt {
        return Ok(0);
    }
    let def_idx = (func_idx as usize) - import_cnt;
    let func = module
        .functions
        .get(def_idx)
        .ok_or(WasmEvalError::Trap("call function index out of bounds"))?;
    let mut locals = vec![0u64; func.local_count];
    for (i, &v) in args.iter().take(func.param_count).enumerate() {
        locals[i] = v;
    }
    let mut stack: Vec<u64> = Vec::with_capacity(32);
    let mut ctrl: Vec<VmCtrlFrame> = Vec::with_capacity(16);
    let mut pc = 0usize;

    while pc < func.ops.len() {
        state.steps += 1;
        if state.steps > state.max_steps {
            return Err(WasmEvalError::StepBudgetExceeded);
        }
        match func.ops[pc] {
            VmOp::Block(arity) => {
                let (_, end_pc) = func.ctrl_spans[pc];
                ctrl.push(VmCtrlFrame {
                    br_arity: arity,
                    end_arity: arity,
                    stack_height: stack.len(),
                    br_target_pc: end_pc + 1,
                    end_pc,
                });
                pc += 1;
            }
            VmOp::Loop => {
                let (_, end_pc) = func.ctrl_spans[pc];
                ctrl.push(VmCtrlFrame {
                    br_arity: 0,
                    end_arity: 0,
                    stack_height: stack.len(),
                    br_target_pc: pc,
                    end_pc,
                });
                pc += 1;
            }
            VmOp::If(arity) => {
                let cond = pop_i32(&mut stack)?;
                let (else_pc, end_pc) = func.ctrl_spans[pc];
                if cond != 0 {
                    ctrl.push(VmCtrlFrame {
                        br_arity: arity,
                        end_arity: arity,
                        stack_height: stack.len(),
                        br_target_pc: end_pc + 1,
                        end_pc,
                    });
                    pc += 1;
                } else if let Some(epc) = else_pc {
                    ctrl.push(VmCtrlFrame {
                        br_arity: arity,
                        end_arity: arity,
                        stack_height: stack.len(),
                        br_target_pc: end_pc + 1,
                        end_pc,
                    });
                    pc = epc + 1;
                } else {
                    pc = end_pc + 1;
                }
            }
            VmOp::Else => {
                let frame = ctrl.pop().ok_or(WasmEvalError::Trap("unmatched else"))?;
                unwind_with_arity(&mut stack, frame.stack_height, frame.end_arity)?;
                pc = frame.end_pc + 1;
            }
            VmOp::End => {
                if let Some(frame) = ctrl.pop() {
                    unwind_with_arity(&mut stack, frame.stack_height, frame.end_arity)?;
                    pc += 1;
                } else {
                    break;
                }
            }
            VmOp::Br(rel) => {
                pc = perform_branch(&mut ctrl, &mut stack, rel)?;
            }
            VmOp::BrIf(rel) => {
                let cond = pop_i32(&mut stack)?;
                if cond != 0 {
                    pc = perform_branch(&mut ctrl, &mut stack, rel)?;
                } else {
                    pc += 1;
                }
            }
            VmOp::BrTable(tbl_idx) => {
                let selector = pop_i32(&mut stack)? as u32 as usize;
                let (targets, default_rel) = func
                    .br_tables
                    .get(tbl_idx as usize)
                    .ok_or(WasmEvalError::Trap("oob br_table"))?;
                let rel = match targets.get(selector) {
                    Some(&r) => r,
                    None => *default_rel,
                };
                pc = perform_branch(&mut ctrl, &mut stack, rel)?;
            }
            VmOp::Return => {
                return Ok(if func.return_arity > 0 {
                    pop_u64(&mut stack)?
                } else {
                    0
                });
            }
            VmOp::Call(callee_idx) => {
                let arity = callee_param_arity(module, callee_idx as usize);
                if stack.len() < arity {
                    return Err(WasmEvalError::Trap("call arg stack underflow"));
                }
                let call_args: Vec<u64> = stack.split_off(stack.len() - arity);
                let ret = exec_vm_call(module, callee_idx, &call_args, depth + 1, state)?;
                if callee_has_result(module, callee_idx as usize) {
                    stack.push(ret);
                }
                pc += 1;
            }
            VmOp::CallIndirect => {
                let slot = pop_i32(&mut stack)? as u32 as usize;
                let callee_idx =
                    module
                        .table
                        .get(slot)
                        .copied()
                        .flatten()
                        .ok_or(WasmEvalError::Trap(
                            "call_indirect uninitialized table slot",
                        ))?;
                let arity = callee_param_arity(module, callee_idx as usize);
                if stack.len() < arity {
                    return Err(WasmEvalError::Trap("call_indirect arg stack underflow"));
                }
                let call_args: Vec<u64> = stack.split_off(stack.len() - arity);
                let ret = exec_vm_call(module, callee_idx, &call_args, depth + 1, state)?;
                if callee_has_result(module, callee_idx as usize) {
                    stack.push(ret);
                }
                pc += 1;
            }
            other => {
                exec_numeric_mem_op(other, &mut stack, &mut locals, state)?;
                pc += 1;
            }
        }
    }
    Ok(if func.return_arity > 0 {
        pop_u64(&mut stack)?
    } else {
        0
    })
}

fn callee_param_arity(module: &VmModule, idx: usize) -> usize {
    if idx < module.import_sigs.len() {
        module.import_sigs[idx].0
    } else {
        module
            .functions
            .get(idx - module.import_sigs.len())
            .map_or(0, |f| f.param_count)
    }
}

fn callee_has_result(module: &VmModule, idx: usize) -> bool {
    if idx < module.import_sigs.len() {
        module.import_sigs[idx].1 > 0
    } else {
        module
            .functions
            .get(idx - module.import_sigs.len())
            .is_some_and(|f| f.return_arity > 0)
    }
}

fn perform_branch(
    ctrl: &mut Vec<VmCtrlFrame>,
    stack: &mut Vec<u64>,
    rel: u32,
) -> Result<usize, WasmEvalError> {
    let pop_cnt = (rel as usize) + 1;
    if ctrl.len() < pop_cnt {
        return Err(WasmEvalError::Trap("branch depth out of bounds"));
    }
    let target_idx = ctrl.len() - pop_cnt;
    let target = ctrl[target_idx];
    ctrl.truncate(target_idx);
    unwind_with_arity(stack, target.stack_height, target.br_arity)?;
    Ok(target.br_target_pc)
}
