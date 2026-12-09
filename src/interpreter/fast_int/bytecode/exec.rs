//! Const-generic flat register-bytecode execution engine with batched `step_count` and
//! L1-resident iterative register-window recursion.

use std::cell::RefCell;

use super::{LoopExit, OpCode, RegProgram, MAX_BC_REGS, SMALL_FRAME_STRIDE};
use crate::{
    interpreter::{
        env::Env,
        fast_int::{eval_int_op_slow, neg_overflow_err, IntOp},
        EvalError, MAX_SHIFT_AMOUNT,
    },
    span::Span,
};

#[derive(Clone, Copy, Default)]
struct VmFrame {
    ret_pc: usize,
    base: usize,
    dst: u8,
}

struct VmRecScratch {
    regs: Vec<i64>,
    frames: Vec<VmFrame>,
}

impl VmRecScratch {
    fn new() -> Self {
        Self {
            regs: vec![0i64; Env::MAX_INTERP_CALL_DEPTH * MAX_BC_REGS],
            frames: vec![VmFrame::default(); Env::MAX_INTERP_CALL_DEPTH],
        }
    }
}

thread_local! {
    static REC_SCRATCH: RefCell<VmRecScratch> = RefCell::new(VmRecScratch::new());
}

#[cold]
#[inline(never)]
fn trap_bin_err(
    env: &mut Env,
    steps: u64,
    prog: &RegProgram,
    pc: usize,
    op: IntOp,
    a: i64,
    b: i64,
) -> EvalError {
    let m = prog.meta[pc];
    env.step_count = env
        .step_count
        .saturating_add(steps.saturating_add(u64::from(m.trap_steps)));
    match eval_int_op_slow(op, a, b, m.span) {
        Err(err) => err,
        Ok(_) => unreachable!("trap_bin_err only called on erroring int ops"),
    }
}

#[cold]
#[inline(never)]
fn trap_bin_pow(
    env: &mut Env,
    steps: u64,
    prog: &RegProgram,
    pc: usize,
    a: i64,
    b: i64,
) -> Result<i64, EvalError> {
    let m = prog.meta[pc];
    match eval_int_op_slow(IntOp::Pow, a, b, m.span) {
        Ok(v) => Ok(v),
        Err(err) => {
            env.step_count = env
                .step_count
                .saturating_add(steps.saturating_add(u64::from(m.trap_steps)));
            Err(err)
        }
    }
}

#[cold]
#[inline(never)]
fn trap_neg(env: &mut Env, steps: u64, prog: &RegProgram, pc: usize) -> EvalError {
    let m = prog.meta[pc];
    env.step_count = env
        .step_count
        .saturating_add(steps.saturating_add(u64::from(m.trap_steps)));
    neg_overflow_err(m.span)
}

#[cold]
#[inline(never)]
fn trap_recursion(env: &mut Env, steps: u64, prog: &RegProgram, pc: usize) -> EvalError {
    let m = prog.meta[pc];
    env.step_count = env
        .step_count
        .saturating_add(steps.saturating_add(u64::from(m.trap_steps)));
    EvalError::single_error(Env::recursion_limit_err(m.aux_span))
}

#[inline(always)]
fn run_vm_core<const RECURSIVE: bool, const STRIDE: usize>(
    env: &mut Env,
    prog: &RegProgram,
    regs: &mut [i64],
    frames: &mut [VmFrame],
    max_local_depth: usize,
) -> Result<LoopExit, EvalError> {
    let mask = STRIDE - 1;
    let ops = &prog.ops;
    let consts = &prog.consts;
    let mut base: usize = 0;
    let mut depth: usize = 0;
    let mut pc: usize = 0;
    let mut steps: u64 = 0;

    loop {
        let ins = ops[pc];
        pc += 1;
        match ins.op {
            OpCode::LoadImm => {
                regs[base + (usize::from(ins.a) & mask)] = i64::from(ins.imm);
            }
            OpCode::LoadConst => {
                regs[base + (usize::from(ins.a) & mask)] = consts[ins.imm as u32 as usize];
            }
            OpCode::Move => {
                regs[base + (usize::from(ins.a) & mask)] = regs[base + (usize::from(ins.b) & mask)];
            }
            OpCode::AddRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                let Some(v) = l.checked_add(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Add, l, r));
                };
                regs[base + (usize::from(ins.a) & mask)] = v;
            }
            OpCode::SubRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                let Some(v) = l.checked_sub(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Sub, l, r));
                };
                regs[base + (usize::from(ins.a) & mask)] = v;
            }
            OpCode::MulRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                let Some(v) = l.checked_mul(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Mul, l, r));
                };
                regs[base + (usize::from(ins.a) & mask)] = v;
            }
            OpCode::DivRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                if r != 0 {
                    regs[base + (usize::from(ins.a) & mask)] = l.wrapping_div(r);
                } else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Div, l, r));
                }
            }
            OpCode::ModRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                if r != 0 {
                    regs[base + (usize::from(ins.a) & mask)] = l.wrapping_rem(r);
                } else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Mod, l, r));
                }
            }
            OpCode::PowRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                regs[base + (usize::from(ins.a) & mask)] =
                    trap_bin_pow(env, steps, prog, pc - 1, l, r)?;
            }
            OpCode::BitAndRR => {
                regs[base + (usize::from(ins.a) & mask)] = regs[base + (usize::from(ins.b) & mask)]
                    & regs[base + (usize::from(ins.c) & mask)];
            }
            OpCode::BitOrRR => {
                regs[base + (usize::from(ins.a) & mask)] = regs[base + (usize::from(ins.b) & mask)]
                    | regs[base + (usize::from(ins.c) & mask)];
            }
            OpCode::BitXorRR => {
                regs[base + (usize::from(ins.a) & mask)] = regs[base + (usize::from(ins.b) & mask)]
                    ^ regs[base + (usize::from(ins.c) & mask)];
            }
            OpCode::ShlRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                if (r as u64) <= (MAX_SHIFT_AMOUNT as u64) {
                    regs[base + (usize::from(ins.a) & mask)] = l.wrapping_shl(r as u32);
                } else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Shl, l, r));
                }
            }
            OpCode::ShrRR => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = regs[base + (usize::from(ins.c) & mask)];
                if (r as u64) <= (MAX_SHIFT_AMOUNT as u64) {
                    regs[base + (usize::from(ins.a) & mask)] = l >> r;
                } else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Shr, l, r));
                }
            }
            OpCode::AddRI => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                let Some(v) = l.checked_add(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Add, l, r));
                };
                regs[base + (usize::from(ins.a) & mask)] = v;
            }
            OpCode::SubRI => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                let Some(v) = l.checked_sub(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Sub, l, r));
                };
                regs[base + (usize::from(ins.a) & mask)] = v;
            }
            OpCode::MulRI => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                let Some(v) = l.checked_mul(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Mul, l, r));
                };
                regs[base + (usize::from(ins.a) & mask)] = v;
            }
            OpCode::DivRI => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                if r != 0 {
                    regs[base + (usize::from(ins.a) & mask)] = l.wrapping_div(r);
                } else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Div, l, r));
                }
            }
            OpCode::ModRI => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                if r != 0 {
                    regs[base + (usize::from(ins.a) & mask)] = l.wrapping_rem(r);
                } else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Mod, l, r));
                }
            }
            OpCode::PowRI => {
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                regs[base + (usize::from(ins.a) & mask)] =
                    trap_bin_pow(env, steps, prog, pc - 1, l, r)?;
            }
            OpCode::BitAndRI => {
                regs[base + (usize::from(ins.a) & mask)] =
                    regs[base + (usize::from(ins.b) & mask)] & i64::from(ins.imm);
            }
            OpCode::BitOrRI => {
                regs[base + (usize::from(ins.a) & mask)] =
                    regs[base + (usize::from(ins.b) & mask)] | i64::from(ins.imm);
            }
            OpCode::BitXorRI => {
                regs[base + (usize::from(ins.a) & mask)] =
                    regs[base + (usize::from(ins.b) & mask)] ^ i64::from(ins.imm);
            }
            OpCode::ShlRI => {
                regs[base + (usize::from(ins.a) & mask)] =
                    regs[base + (usize::from(ins.b) & mask)].wrapping_shl(u32::from(ins.c));
            }
            OpCode::ShrRI => {
                regs[base + (usize::from(ins.a) & mask)] =
                    regs[base + (usize::from(ins.b) & mask)] >> u32::from(ins.c);
            }
            OpCode::ShiftBadRI => {
                return Err(trap_bin_err(
                    env,
                    steps,
                    prog,
                    pc - 1,
                    IntOp::Shl,
                    regs[base + (usize::from(ins.b) & mask)],
                    i64::from(ins.imm),
                ));
            }
            OpCode::UnaryNeg => {
                let v = regs[base + (usize::from(ins.b) & mask)];
                let Some(neg) = v.checked_neg() else {
                    return Err(trap_neg(env, steps, prog, pc - 1));
                };
                regs[base + (usize::from(ins.a) & mask)] = neg;
            }
            OpCode::UnaryBitNot => {
                regs[base + (usize::from(ins.a) & mask)] =
                    !regs[base + (usize::from(ins.b) & mask)];
            }
            OpCode::CmpEqRRJmp => {
                if regs[base + (usize::from(ins.a) & mask)]
                    == regs[base + (usize::from(ins.b) & mask)]
                {
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::CmpNeRRJmp => {
                if regs[base + (usize::from(ins.a) & mask)]
                    != regs[base + (usize::from(ins.b) & mask)]
                {
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::CmpLtRRJmp => {
                if regs[base + (usize::from(ins.a) & mask)]
                    < regs[base + (usize::from(ins.b) & mask)]
                {
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::CmpGtRRJmp => {
                if regs[base + (usize::from(ins.a) & mask)]
                    > regs[base + (usize::from(ins.b) & mask)]
                {
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::CmpLeRRJmp => {
                if regs[base + (usize::from(ins.a) & mask)]
                    <= regs[base + (usize::from(ins.b) & mask)]
                {
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::CmpGeRRJmp => {
                if regs[base + (usize::from(ins.a) & mask)]
                    >= regs[base + (usize::from(ins.b) & mask)]
                {
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::CmpEqRIJmp => {
                if regs[base + (usize::from(ins.a) & mask)] == i64::from(ins.imm) {
                    pc = usize::from(u16::from_le_bytes([ins.b, ins.c]));
                }
            }
            OpCode::CmpNeRIJmp => {
                if regs[base + (usize::from(ins.a) & mask)] != i64::from(ins.imm) {
                    pc = usize::from(u16::from_le_bytes([ins.b, ins.c]));
                }
            }
            OpCode::CmpLtRIJmp => {
                if regs[base + (usize::from(ins.a) & mask)] < i64::from(ins.imm) {
                    pc = usize::from(u16::from_le_bytes([ins.b, ins.c]));
                }
            }
            OpCode::CmpGtRIJmp => {
                if regs[base + (usize::from(ins.a) & mask)] > i64::from(ins.imm) {
                    pc = usize::from(u16::from_le_bytes([ins.b, ins.c]));
                }
            }
            OpCode::CmpLeRIJmp => {
                if regs[base + (usize::from(ins.a) & mask)] <= i64::from(ins.imm) {
                    pc = usize::from(u16::from_le_bytes([ins.b, ins.c]));
                }
            }
            OpCode::CmpGeRIJmp => {
                if regs[base + (usize::from(ins.a) & mask)] >= i64::from(ins.imm) {
                    pc = usize::from(u16::from_le_bytes([ins.b, ins.c]));
                }
            }
            OpCode::Jmp => {
                steps = steps.saturating_add(u64::from(ins.c));
                pc = ins.imm as u32 as usize;
            }
            OpCode::AddSteps => {
                steps = steps.saturating_add(u64::from(ins.imm as u32));
            }
            OpCode::ForRangeStepExcl => {
                steps = steps.saturating_add(u64::from(ins.c));
                let idx = base + (usize::from(ins.a) & mask);
                let next = regs[idx] + 1;
                regs[idx] = next;
                if next < regs[base + (usize::from(ins.b) & mask)] {
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::ForRangeStepIncl => {
                steps = steps.saturating_add(u64::from(ins.c));
                let idx = base + (usize::from(ins.a) & mask);
                if regs[idx] < regs[base + (usize::from(ins.b) & mask)] {
                    regs[idx] += 1;
                    pc = ins.imm as u32 as usize;
                }
            }
            OpCode::SelfCall1 => {
                if !RECURSIVE {
                    unreachable!("SelfCall1 only executes in recursive mode");
                }
                if depth >= max_local_depth {
                    return Err(trap_recursion(env, steps, prog, pc - 1));
                }
                let arg = regs[base + (usize::from(ins.b) & mask)];
                steps = steps.saturating_add(u64::from(ins.c));
                frames[depth] = VmFrame {
                    ret_pc: pc,
                    base,
                    dst: ins.a,
                };
                depth += 1;
                base += STRIDE;
                regs[base] = arg;
                pc = 0;
            }
            OpCode::SelfCall1SubImm => {
                if !RECURSIVE {
                    unreachable!("SelfCall1SubImm only executes in recursive mode");
                }
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                let Some(arg) = l.checked_sub(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Sub, l, r));
                };
                if depth >= max_local_depth {
                    return Err(trap_recursion(env, steps, prog, pc - 1));
                }
                steps = steps.saturating_add(u64::from(ins.c));
                frames[depth] = VmFrame {
                    ret_pc: pc,
                    base,
                    dst: ins.a,
                };
                depth += 1;
                base += STRIDE;
                regs[base] = arg;
                pc = 0;
            }
            OpCode::SelfCall1AddImm => {
                if !RECURSIVE {
                    unreachable!("SelfCall1AddImm only executes in recursive mode");
                }
                let l = regs[base + (usize::from(ins.b) & mask)];
                let r = i64::from(ins.imm);
                let Some(arg) = l.checked_add(r) else {
                    return Err(trap_bin_err(env, steps, prog, pc - 1, IntOp::Add, l, r));
                };
                if depth >= max_local_depth {
                    return Err(trap_recursion(env, steps, prog, pc - 1));
                }
                steps = steps.saturating_add(u64::from(ins.c));
                frames[depth] = VmFrame {
                    ret_pc: pc,
                    base,
                    dst: ins.a,
                };
                depth += 1;
                base += STRIDE;
                regs[base] = arg;
                pc = 0;
            }
            OpCode::SelfCallN => {
                if !RECURSIVE {
                    unreachable!("SelfCallN only executes in recursive mode");
                }
                if depth >= max_local_depth {
                    return Err(trap_recursion(env, steps, prog, pc - 1));
                }
                steps = steps.saturating_add(u64::from(ins.imm as u32));
                let next_base = base + STRIDE;
                let arg_base = usize::from(ins.b);
                let arity = usize::from(ins.c);
                for k in 0..arity {
                    regs[next_base + k] = regs[base + ((arg_base + k) & mask)];
                }
                frames[depth] = VmFrame {
                    ret_pc: pc,
                    base,
                    dst: ins.a,
                };
                depth += 1;
                base = next_base;
                pc = 0;
            }
            OpCode::Ret => {
                let val = regs[base + (usize::from(ins.a) & mask)];
                steps = steps.saturating_add(u64::from(ins.imm as u32));
                if !RECURSIVE || depth == 0 {
                    env.step_count = env.step_count.saturating_add(steps);
                    return Ok(LoopExit::Return(val));
                }
                depth -= 1;
                let frame = frames[depth];
                base = frame.base;
                regs[base + (usize::from(frame.dst) & mask)] = val;
                pc = frame.ret_pc;
            }
            OpCode::EndBlock => {
                steps = steps.saturating_add(u64::from(ins.imm as u32));
                if !RECURSIVE || depth == 0 {
                    env.step_count = env.step_count.saturating_add(steps);
                    return Ok(LoopExit::Done);
                }
                depth -= 1;
                let frame = frames[depth];
                base = frame.base;
                regs[base + (usize::from(frame.dst) & mask)] = 0;
                pc = frame.ret_pc;
            }
        }
    }
}

/// Executes a non-recursive loop [`RegProgram`] directly in a fixed 64-register stack array.
#[inline]
pub(in super::super) fn exec_loop(
    env: &mut Env,
    prog: &RegProgram,
    regs: &mut [i64; MAX_BC_REGS],
) -> Result<LoopExit, EvalError> {
    let mut empty_frames: [VmFrame; 0] = [];
    run_vm_core::<false, MAX_BC_REGS>(env, prog, regs, &mut empty_frames, 0)
}

fn exec_recursive(
    env: &mut Env,
    prog: &RegProgram,
    args: &[i64],
    max_local_depth: usize,
) -> Result<i64, EvalError> {
    let mut run = |scratch: &mut VmRecScratch| -> Result<i64, EvalError> {
        scratch.regs[..args.len()].copy_from_slice(args);
        let exit = if usize::from(prog.num_regs) <= SMALL_FRAME_STRIDE {
            run_vm_core::<true, SMALL_FRAME_STRIDE>(
                env,
                prog,
                &mut scratch.regs,
                &mut scratch.frames,
                max_local_depth,
            )?
        } else {
            run_vm_core::<true, MAX_BC_REGS>(
                env,
                prog,
                &mut scratch.regs,
                &mut scratch.frames,
                max_local_depth,
            )?
        };
        match exit {
            LoopExit::Return(v) => Ok(v),
            LoopExit::Done => Ok(0),
        }
    };
    REC_SCRATCH.with(|cell| match cell.try_borrow_mut() {
        Ok(mut scratch) => run(&mut scratch),
        Err(_busy) => {
            let mut local = VmRecScratch::new();
            run(&mut local)
        }
    })
}

/// Executes a 1-argument compiled [`RegProgram`] function.
#[inline]
pub(in super::super) fn exec_fn_1(
    env: &mut Env,
    prog: &RegProgram,
    a0: i64,
    span: Span,
) -> Result<i64, EvalError> {
    if env.call_depth() >= Env::MAX_INTERP_CALL_DEPTH {
        return Err(EvalError::single_error(Env::recursion_limit_err(span)));
    }
    if !prog.has_self_call {
        let mut regs = [0i64; MAX_BC_REGS];
        regs[0] = a0;
        return match exec_loop(env, prog, &mut regs)? {
            LoopExit::Return(v) => Ok(v),
            LoopExit::Done => Ok(0),
        };
    }
    let max_local_depth = Env::MAX_INTERP_CALL_DEPTH - env.call_depth() - 1;
    exec_recursive(env, prog, &[a0], max_local_depth)
}

/// Executes an N-argument compiled [`RegProgram`] function.
#[inline]
pub(in super::super) fn exec_fn(
    env: &mut Env,
    prog: &RegProgram,
    args: &[i64],
    span: Span,
) -> Result<i64, EvalError> {
    if env.call_depth() >= Env::MAX_INTERP_CALL_DEPTH {
        return Err(EvalError::single_error(Env::recursion_limit_err(span)));
    }
    if !prog.has_self_call {
        let mut regs = [0i64; MAX_BC_REGS];
        regs[..args.len()].copy_from_slice(args);
        return match exec_loop(env, prog, &mut regs)? {
            LoopExit::Return(v) => Ok(v),
            LoopExit::Done => Ok(0),
        };
    }
    let max_local_depth = Env::MAX_INTERP_CALL_DEPTH - env.call_depth() - 1;
    exec_recursive(env, prog, args, max_local_depth)
}
