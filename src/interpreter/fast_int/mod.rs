//! Slot-indexed checked-integer fast paths for simple functions, isolated struct methods,
//! and tight `doomscroll` / `grind` loops. Preserves 100% identical checked-overflow,
//! division/modulo-by-zero, shift-range, exponent, mutability, recursion-depth, and `step_count`.

mod bytecode;
mod lower;

pub(crate) use lower::{
    try_lower_int_fn, try_lower_self_int_method, try_run_tight_int_for, try_run_tight_int_while,
};

use super::{
    env::{runtime_err, Env},
    runtime_err_eval,
    value::{FunctionValue, FxHashMap, Value},
    EvalError, EvalResult, MAX_SHIFT_AMOUNT,
};
use crate::{
    ast::{BinOp, Expr, Stmt},
    span::Span,
};

pub(crate) const MAX_FAST_ARGS: usize = 8;
pub(super) const MAX_FAST_SLOTS: usize = 32;
pub(super) const MAX_SELF_FIELDS: usize = 8;
pub(super) const MAX_WHILE_SLOTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum IntOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

impl IntOp {
    pub(super) fn from_binop(op: BinOp) -> Option<Self> {
        match op {
            BinOp::Add => Some(Self::Add),
            BinOp::Sub => Some(Self::Sub),
            BinOp::Mul => Some(Self::Mul),
            BinOp::Div => Some(Self::Div),
            BinOp::Mod => Some(Self::Mod),
            BinOp::Pow => Some(Self::Pow),
            BinOp::BitAnd => Some(Self::BitAnd),
            BinOp::BitOr => Some(Self::BitOr),
            BinOp::BitXor => Some(Self::BitXor),
            BinOp::Shl => Some(Self::Shl),
            BinOp::Shr => Some(Self::Shr),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CmpOp {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

impl CmpOp {
    pub(super) fn from_binop(op: BinOp) -> Option<Self> {
        match op {
            BinOp::Eq => Some(Self::Eq),
            BinOp::Ne => Some(Self::Ne),
            BinOp::Lt => Some(Self::Lt),
            BinOp::Gt => Some(Self::Gt),
            BinOp::Le => Some(Self::Le),
            BinOp::Ge => Some(Self::Ge),
            _ => None,
        }
    }

    #[inline(always)]
    fn eval(self, a: i64, b: i64) -> bool {
        match self {
            Self::Eq => a == b,
            Self::Ne => a != b,
            Self::Lt => a < b,
            Self::Gt => a > b,
            Self::Le => a <= b,
            Self::Ge => a >= b,
        }
    }
}

#[cold]
#[inline(never)]
fn overflow_err(op_name: &str, span: Span) -> EvalError {
    EvalError::single_error(runtime_err(
        format!("💥 Integer overflow during {op_name}! HR is auditing your ambition. 📈"),
        span,
    ))
}

#[cold]
#[inline(never)]
fn eval_int_op_slow(op: IntOp, a: i64, b: i64, span: Span) -> Result<i64, EvalError> {
    match op {
        IntOp::Add => Err(overflow_err("addition", span)),
        IntOp::Sub => Err(overflow_err("subtraction", span)),
        IntOp::Mul => Err(overflow_err("multiplication", span)),
        IntOp::Div => {
            if b == 0 {
                Err(runtime_err_eval(
                    "💥 Division by zero. This relationship is divided by nothing — HR is filing for dissolution. Your assets will be split 0/0. 🚫",
                    span,
                ))
            } else {
                Err(overflow_err("division", span))
            }
        }
        IntOp::Mod => {
            if b == 0 {
                Err(runtime_err_eval("💥 Modulo by zero. 🚫", span))
            } else {
                Err(overflow_err("modulo", span))
            }
        }
        IntOp::Pow => {
            if b < 0 {
                Err(runtime_err_eval(
                    "💥 Negative integer exponent. HR policy prohibits going backwards. Use floats for time travel! ➖",
                    span,
                ))
            } else if b > u32::MAX as i64 {
                Err(runtime_err_eval(
                    "💥 Exponent too large. You've exceeded the maximum number of meetings within meetings. This is a recursion of bureaucracy! 📈",
                    span,
                ))
            } else {
                a.checked_pow(b as u32).ok_or_else(|| {
                    runtime_err_eval(
                        "💥 Exponentiation overflow! HR is auditing your ambition. 📈",
                        span,
                    )
                })
            }
        }
        IntOp::Shl | IntOp::Shr => Err(runtime_err_eval(
            "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢",
            span,
        )),
        IntOp::BitAnd => Ok(a & b),
        IntOp::BitOr => Ok(a | b),
        IntOp::BitXor => Ok(a ^ b),
    }
}

#[inline(always)]
pub(super) fn eval_checked_int_op(op: IntOp, a: i64, b: i64, span: Span) -> Result<i64, EvalError> {
    match op {
        IntOp::Add => match a.checked_add(b) {
            Some(v) => Ok(v),
            None => eval_int_op_slow(op, a, b, span),
        },
        IntOp::Sub => match a.checked_sub(b) {
            Some(v) => Ok(v),
            None => eval_int_op_slow(op, a, b, span),
        },
        IntOp::Mul => match a.checked_mul(b) {
            Some(v) => Ok(v),
            None => eval_int_op_slow(op, a, b, span),
        },
        IntOp::Div => {
            if b != 0 {
                Ok(a.wrapping_div(b))
            } else {
                eval_int_op_slow(op, a, b, span)
            }
        }
        IntOp::Mod => {
            if b != 0 {
                Ok(a.wrapping_rem(b))
            } else {
                eval_int_op_slow(op, a, b, span)
            }
        }
        IntOp::BitAnd => Ok(a & b),
        IntOp::BitOr => Ok(a | b),
        IntOp::BitXor => Ok(a ^ b),
        IntOp::Shl => {
            if (0..=MAX_SHIFT_AMOUNT).contains(&b) {
                Ok(a.wrapping_shl(b as u32))
            } else {
                eval_int_op_slow(op, a, b, span)
            }
        }
        IntOp::Shr => {
            if (0..=MAX_SHIFT_AMOUNT).contains(&b) {
                Ok(a >> b)
            } else {
                eval_int_op_slow(op, a, b, span)
            }
        }
        IntOp::Pow => eval_int_op_slow(op, a, b, span),
    }
}

#[cold]
#[inline(never)]
fn neg_overflow_err(span: Span) -> EvalError {
    runtime_err_eval(
        "💥 Negation overflow! i64::MIN cannot be negated. HR audit triggered! ➖",
        span,
    )
}

/// Inline leaf operand avoiding heap `Box` indirection on constants, locals, and `self` fields.
#[derive(Debug)]
pub(super) enum FastOp {
    Const(i64),
    Slot(u8),
    SelfField(u8),
    Expr(Box<FastIntExpr>),
}

#[derive(Debug)]
pub(super) enum FastIntExpr {
    Neg(FastOp, Span),
    BitNot(FastOp),
    BinOp {
        op: IntOp,
        left: FastOp,
        right: FastOp,
        span: Span,
    },
    SelfCall1 {
        arg: FastOp,
        span: Span,
    },
    SelfCall1SlotAdd {
        slot: u8,
        delta: i64,
        op_span: Span,
        call_span: Span,
    },
    SelfCall1SlotSub {
        slot: u8,
        delta: i64,
        op_span: Span,
        call_span: Span,
    },
    SelfCall {
        args: Box<[FastOp]>,
        span: Span,
    },
}

#[derive(Debug)]
pub(super) enum FastBoolExpr {
    Const(bool),
    Not(Box<FastBoolExpr>),
    And(Box<FastBoolExpr>, Box<FastBoolExpr>),
    Or(Box<FastBoolExpr>, Box<FastBoolExpr>),
    Cmp {
        op: CmpOp,
        left: FastOp,
        right: FastOp,
    },
}

#[derive(Debug)]
pub(super) enum FastStmt {
    SetSlot {
        slot: u8,
        expr: FastOp,
    },
    CompoundSlot {
        slot: u8,
        op: IntOp,
        rhs: FastOp,
        span: Span,
    },
    SetSelfField {
        field_idx: u8,
        expr: FastOp,
    },
    Return(FastOp),
    DiscardExpr(FastOp),
    If {
        cond: FastBoolExpr,
        then_body: Box<[FastStmt]>,
        else_ifs: Box<[(FastBoolExpr, Box<[FastStmt]>)]>,
        else_body: Box<[FastStmt]>,
    },
    While {
        cond: FastBoolExpr,
        body: Box<[FastStmt]>,
    },
    ForRange {
        slot: u8,
        start: FastOp,
        end: FastOp,
        inclusive: bool,
        body: Box<[FastStmt]>,
    },
    Loop {
        body: Box<[FastStmt]>,
    },
    Break,
    Continue,
}

#[derive(Clone, Copy)]
pub(super) enum Flow {
    Next,
    Return(i64),
    Break,
    Continue,
}

/// Pre-lowered slot-indexed IR and flat register bytecode for a pure integer function.
#[derive(Debug)]
pub struct IntFnIr {
    pub(crate) num_params: u8,
    pub(super) num_slots: u8,
    pub(super) body: Box<[FastStmt]>,
    bytecode: Option<Box<bytecode::RegProgram>>,
}

/// Pre-lowered register IR for an isolated struct method taking `me` + integer args and returning `i64`.
#[derive(Debug)]
pub struct SelfIntMethodIr {
    pub(crate) extra_params: u8,
    pub(super) num_slots: u8,
    pub(super) field_names: Box<[Box<str>]>,
    pub(super) written_mask: u8,
    pub(super) body: Box<[FastStmt]>,
}

#[inline(always)]
pub(super) fn eval_op(
    env: &mut Env,
    self_ir: Option<&IntFnIr>,
    regs: &[i64],
    self_regs: &[i64],
    op: &FastOp,
) -> Result<i64, EvalError> {
    match op {
        FastOp::Const(v) => Ok(*v),
        FastOp::Slot(s) => Ok(regs[usize::from(*s)]),
        FastOp::SelfField(f) => Ok(self_regs[usize::from(*f)]),
        FastOp::Expr(inner) => eval_fast_int(env, self_ir, regs, self_regs, inner),
    }
}

#[inline]
fn eval_fast_int(
    env: &mut Env,
    self_ir: Option<&IntFnIr>,
    regs: &[i64],
    self_regs: &[i64],
    expr: &FastIntExpr,
) -> Result<i64, EvalError> {
    match expr {
        FastIntExpr::Neg(inner, span) => {
            let v = eval_op(env, self_ir, regs, self_regs, inner)?;
            v.checked_neg().ok_or_else(|| neg_overflow_err(*span))
        }
        FastIntExpr::BitNot(inner) => Ok(!eval_op(env, self_ir, regs, self_regs, inner)?),
        FastIntExpr::BinOp {
            op,
            left,
            right,
            span,
        } => {
            let a = eval_op(env, self_ir, regs, self_regs, left)?;
            let b = eval_op(env, self_ir, regs, self_regs, right)?;
            eval_checked_int_op(*op, a, b, *span)
        }
        FastIntExpr::SelfCall1 { arg, span } => {
            let a0 = eval_op(env, self_ir, regs, self_regs, arg)?;
            let ir = self_ir.expect("SelfCall1 only lowered with active IntFnIr");
            exec_int_fn_1(env, ir, a0, *span)
        }
        FastIntExpr::SelfCall1SlotAdd {
            slot,
            delta,
            op_span,
            call_span,
        } => {
            let base = regs[usize::from(*slot)];
            let a0 = eval_checked_int_op(IntOp::Add, base, *delta, *op_span)?;
            let ir = self_ir.expect("SelfCall1SlotAdd only lowered with active IntFnIr");
            exec_int_fn_1(env, ir, a0, *call_span)
        }
        FastIntExpr::SelfCall1SlotSub {
            slot,
            delta,
            op_span,
            call_span,
        } => {
            let base = regs[usize::from(*slot)];
            let a0 = eval_checked_int_op(IntOp::Sub, base, *delta, *op_span)?;
            let ir = self_ir.expect("SelfCall1SlotSub only lowered with active IntFnIr");
            exec_int_fn_1(env, ir, a0, *call_span)
        }
        FastIntExpr::SelfCall { args, span } => {
            let mut arg_buf = [0i64; MAX_FAST_ARGS];
            for (dst, a_op) in arg_buf.iter_mut().zip(args.iter()) {
                *dst = eval_op(env, self_ir, regs, self_regs, a_op)?;
            }
            let ir = self_ir.expect("SelfCall only lowered with active IntFnIr");
            exec_int_fn(env, ir, &arg_buf[..args.len()], *span)
        }
    }
}

#[inline(always)]
pub(super) fn eval_fast_bool(
    env: &mut Env,
    self_ir: Option<&IntFnIr>,
    regs: &[i64],
    self_regs: &[i64],
    expr: &FastBoolExpr,
) -> Result<bool, EvalError> {
    match expr {
        FastBoolExpr::Cmp { op, left, right } => {
            let a = eval_op(env, self_ir, regs, self_regs, left)?;
            let b = eval_op(env, self_ir, regs, self_regs, right)?;
            Ok(op.eval(a, b))
        }
        FastBoolExpr::Const(b) => Ok(*b),
        FastBoolExpr::Not(inner) => Ok(!eval_fast_bool(env, self_ir, regs, self_regs, inner)?),
        FastBoolExpr::And(l, r) => {
            if !eval_fast_bool(env, self_ir, regs, self_regs, l)? {
                Ok(false)
            } else {
                eval_fast_bool(env, self_ir, regs, self_regs, r)
            }
        }
        FastBoolExpr::Or(l, r) => {
            if eval_fast_bool(env, self_ir, regs, self_regs, l)? {
                Ok(true)
            } else {
                eval_fast_bool(env, self_ir, regs, self_regs, r)
            }
        }
    }
}

#[inline(always)]
pub(super) fn body_is_straight_line(stmts: &[FastStmt]) -> bool {
    stmts.iter().all(|s| {
        matches!(
            s,
            FastStmt::SetSlot { .. }
                | FastStmt::CompoundSlot { .. }
                | FastStmt::SetSelfField { .. }
                | FastStmt::DiscardExpr(_)
        )
    })
}

#[inline(always)]
pub(super) fn exec_straight_line_stmts(
    env: &mut Env,
    self_ir: Option<&IntFnIr>,
    regs: &mut [i64],
    self_regs: &mut [i64],
    stmts: &[FastStmt],
) -> Result<(), EvalError> {
    for stmt in stmts {
        env.step_count = env.step_count.saturating_add(1);
        match stmt {
            FastStmt::SetSlot { slot, expr } => {
                regs[usize::from(*slot)] = eval_op(env, self_ir, regs, self_regs, expr)?;
            }
            FastStmt::CompoundSlot {
                slot,
                op,
                rhs,
                span,
            } => {
                let r = eval_op(env, self_ir, regs, self_regs, rhs)?;
                let idx = usize::from(*slot);
                regs[idx] = eval_checked_int_op(*op, regs[idx], r, *span)?;
            }
            FastStmt::SetSelfField { field_idx, expr } => {
                self_regs[usize::from(*field_idx)] = eval_op(env, self_ir, regs, self_regs, expr)?;
            }
            FastStmt::DiscardExpr(expr) => {
                eval_op(env, self_ir, regs, self_regs, expr)?;
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}

#[inline]
pub(super) fn exec_fast_stmts(
    env: &mut Env,
    self_ir: Option<&IntFnIr>,
    regs: &mut [i64],
    self_regs: &mut [i64],
    stmts: &[FastStmt],
) -> Result<Flow, EvalError> {
    for stmt in stmts {
        env.step_count = env.step_count.saturating_add(1);
        match stmt {
            FastStmt::SetSlot { slot, expr } => {
                regs[usize::from(*slot)] = eval_op(env, self_ir, regs, self_regs, expr)?;
            }
            FastStmt::CompoundSlot {
                slot,
                op,
                rhs,
                span,
            } => {
                let r = eval_op(env, self_ir, regs, self_regs, rhs)?;
                let idx = usize::from(*slot);
                regs[idx] = eval_checked_int_op(*op, regs[idx], r, *span)?;
            }
            FastStmt::SetSelfField { field_idx, expr } => {
                self_regs[usize::from(*field_idx)] = eval_op(env, self_ir, regs, self_regs, expr)?;
            }
            FastStmt::Return(expr) => {
                return Ok(Flow::Return(eval_op(env, self_ir, regs, self_regs, expr)?));
            }
            FastStmt::DiscardExpr(expr) => {
                eval_op(env, self_ir, regs, self_regs, expr)?;
            }
            FastStmt::If {
                cond,
                then_body,
                else_ifs,
                else_body,
            } => {
                let flow = if eval_fast_bool(env, self_ir, regs, self_regs, cond)? {
                    exec_fast_stmts(env, self_ir, regs, self_regs, then_body)?
                } else {
                    let mut matched = None;
                    for (ec, eb) in else_ifs.iter() {
                        if eval_fast_bool(env, self_ir, regs, self_regs, ec)? {
                            matched = Some(exec_fast_stmts(env, self_ir, regs, self_regs, eb)?);
                            break;
                        }
                    }
                    match matched {
                        Some(fl) => fl,
                        None if !else_body.is_empty() => {
                            exec_fast_stmts(env, self_ir, regs, self_regs, else_body)?
                        }
                        None => Flow::Next,
                    }
                };
                if !matches!(flow, Flow::Next) {
                    return Ok(flow);
                }
            }
            FastStmt::While { cond, body } => {
                if body_is_straight_line(body) {
                    while eval_fast_bool(env, self_ir, regs, self_regs, cond)? {
                        exec_straight_line_stmts(env, self_ir, regs, self_regs, body)?;
                    }
                } else {
                    while eval_fast_bool(env, self_ir, regs, self_regs, cond)? {
                        match exec_fast_stmts(env, self_ir, regs, self_regs, body)? {
                            Flow::Next | Flow::Continue => {}
                            Flow::Break => break,
                            ret @ Flow::Return(_) => return Ok(ret),
                        }
                    }
                }
            }
            FastStmt::ForRange {
                slot,
                start,
                end,
                inclusive,
                body,
            } => {
                let s = eval_op(env, self_ir, regs, self_regs, start)?;
                let e = eval_op(env, self_ir, regs, self_regs, end)?;
                let idx = usize::from(*slot);
                if body_is_straight_line(body) {
                    if *inclusive {
                        for i in s..=e {
                            regs[idx] = i;
                            exec_straight_line_stmts(env, self_ir, regs, self_regs, body)?;
                        }
                    } else {
                        for i in s..e {
                            regs[idx] = i;
                            exec_straight_line_stmts(env, self_ir, regs, self_regs, body)?;
                        }
                    }
                } else if *inclusive {
                    for i in s..=e {
                        regs[idx] = i;
                        match exec_fast_stmts(env, self_ir, regs, self_regs, body)? {
                            Flow::Next | Flow::Continue => {}
                            Flow::Break => break,
                            ret @ Flow::Return(_) => return Ok(ret),
                        }
                    }
                } else {
                    for i in s..e {
                        regs[idx] = i;
                        match exec_fast_stmts(env, self_ir, regs, self_regs, body)? {
                            Flow::Next | Flow::Continue => {}
                            Flow::Break => break,
                            ret @ Flow::Return(_) => return Ok(ret),
                        }
                    }
                }
            }
            FastStmt::Loop { body } => loop {
                match exec_fast_stmts(env, self_ir, regs, self_regs, body)? {
                    Flow::Next | Flow::Continue => {}
                    Flow::Break => break,
                    ret @ Flow::Return(_) => return Ok(ret),
                }
            },
            FastStmt::Break => return Ok(Flow::Break),
            FastStmt::Continue => return Ok(Flow::Continue),
        }
    }
    Ok(Flow::Next)
}

#[inline]
pub(crate) fn exec_int_fn_1(
    env: &mut Env,
    ir: &IntFnIr,
    a0: i64,
    span: Span,
) -> Result<i64, EvalError> {
    if let Some(bc) = ir.bytecode.as_deref() {
        return bytecode::exec_fn_1(env, bc, a0, span);
    }
    env.enter_call_depth(span)
        .map_err(EvalError::single_error)?;
    let mut empty_self: [i64; 0] = [];
    let res = if ir.num_slots <= 4 {
        let mut regs = [a0, 0, 0, 0];
        exec_fast_stmts(env, Some(ir), &mut regs, &mut empty_self, &ir.body)
    } else if ir.num_slots <= 8 {
        let mut regs = [0i64; 8];
        regs[0] = a0;
        exec_fast_stmts(env, Some(ir), &mut regs, &mut empty_self, &ir.body)
    } else {
        let mut regs = [0i64; MAX_FAST_SLOTS];
        regs[0] = a0;
        exec_fast_stmts(env, Some(ir), &mut regs, &mut empty_self, &ir.body)
    };
    env.leave_call_depth();
    match res? {
        Flow::Return(v) => Ok(v),
        _ => Ok(0),
    }
}

#[inline]
pub(crate) fn exec_int_fn(
    env: &mut Env,
    ir: &IntFnIr,
    args: &[i64],
    span: Span,
) -> Result<i64, EvalError> {
    if let Some(bc) = ir.bytecode.as_deref() {
        return bytecode::exec_fn(env, bc, args, span);
    }
    env.enter_call_depth(span)
        .map_err(EvalError::single_error)?;
    let mut empty_self: [i64; 0] = [];
    let res = if ir.num_slots <= 8 {
        let mut regs = [0i64; 8];
        regs[..args.len()].copy_from_slice(args);
        exec_fast_stmts(env, Some(ir), &mut regs, &mut empty_self, &ir.body)
    } else {
        let mut regs = [0i64; MAX_FAST_SLOTS];
        regs[..args.len()].copy_from_slice(args);
        exec_fast_stmts(env, Some(ir), &mut regs, &mut empty_self, &ir.body)
    };
    env.leave_call_depth();
    match res? {
        Flow::Return(v) => Ok(v),
        _ => Ok(0),
    }
}

/// Writes modified `self` field registers back to `fields`.
#[inline(always)]
fn flush_self_regs(
    ir: &SelfIntMethodIr,
    self_regs: &[i64; MAX_SELF_FIELDS],
    fields: &mut FxHashMap<String, Value>,
) {
    let mut mask = ir.written_mask;
    while mask != 0 {
        let idx = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        if let Some(slot) = fields.get_mut(ir.field_names[idx].as_ref()) {
            *slot = Value::Int(self_regs[idx]);
        }
    }
}

/// Executes a pre-lowered isolated struct method directly against `fields` with zero `Scope` ops.
#[inline]
pub(crate) fn try_exec_self_int_method(
    env: &mut Env,
    f: &FunctionValue,
    fields: &mut FxHashMap<String, Value>,
    args: &[i64],
    span: Span,
) -> Option<Result<i64, EvalError>> {
    let ir = f.self_int_ir()?;
    if usize::from(ir.extra_params) != args.len() {
        return None;
    }
    let mut self_regs = [0i64; MAX_SELF_FIELDS];
    for (idx, fname) in ir.field_names.iter().enumerate() {
        match fields.get(fname.as_ref()) {
            Some(Value::Int(v)) => self_regs[idx] = *v,
            _ => return None,
        }
    }
    if let Err(err) = env.enter_call_depth(span) {
        return Some(Err(EvalError::single_error(err)));
    }
    let res = if ir.num_slots <= 8 {
        let mut regs = [0i64; 8];
        regs[..args.len()].copy_from_slice(args);
        exec_fast_stmts(env, None, &mut regs, &mut self_regs, &ir.body)
    } else {
        let mut regs = [0i64; MAX_FAST_SLOTS];
        regs[..args.len()].copy_from_slice(args);
        exec_fast_stmts(env, None, &mut regs, &mut self_regs, &ir.body)
    };
    env.leave_call_depth();
    flush_self_regs(ir, &self_regs, fields);
    Some(res.map(|flow| match flow {
        Flow::Return(v) => v,
        _ => 0,
    }))
}

/// Specializes single-statement integer range loops (`grind r <-- s..e { acc ~> f(acc, r) }` and
/// `grind i <-- s..e { total ~> total + c's m(i) }`) across both warm-JIT and interpreter modes.
pub(crate) fn try_run_fast_range_for(
    env: &mut Env,
    loop_var: &str,
    s_int: i64,
    e_int: i64,
    inclusive: bool,
    body: &[Stmt],
) -> Option<EvalResult> {
    if body.len() != 1 || env.has_callable_vars_flag() || !env.can_push_call_fast() {
        return None;
    }
    if (!inclusive && s_int >= e_int) || (inclusive && s_int > e_int) {
        return Some(Ok(Value::Void));
    }
    let Stmt::Assignment { target, value, .. } = &body[0] else {
        return None;
    };
    let Expr::Ident { name: acc_name, .. } = target.as_ref() else {
        return None;
    };
    if acc_name == loop_var {
        return None;
    }
    let (acc_s, acc_e, true) = env.resolve_int_slot(acc_name)? else {
        return None;
    };
    let mut acc = env.read_int_at_slot(acc_s, acc_e)?;

    // Pattern A: `acc ~> fn_name(acc | loop_var | const, ...)` (warm JIT or fast IntFnIr)
    if let Expr::Call {
        callee,
        args,
        labels,
        span,
    } = value
    {
        if let Expr::Ident { name: fn_name, .. } = callee.as_ref() {
            if args.len() <= 4 && labels.iter().all(Option::is_none) {
                #[derive(Clone, Copy)]
                enum ArgSrc {
                    Acc,
                    Loop,
                    Const(i64),
                }
                let mut srcs = [ArgSrc::Const(0); 4];
                let mut ok = true;
                for (dst, a) in srcs.iter_mut().zip(args.iter()) {
                    *dst = match a {
                        Expr::IntLit { value: v, .. } => ArgSrc::Const(*v),
                        Expr::Ident { name, .. } if name == acc_name => ArgSrc::Acc,
                        Expr::Ident { name, .. } if name == loop_var => ArgSrc::Loop,
                        _ => {
                            ok = false;
                            break;
                        }
                    };
                }
                if ok {
                    #[cfg(any(feature = "codegen", feature = "cit-jit"))]
                    if env.jit_active && !env.has_slob_states() && env.current_module().is_none() {
                        if let Some(callable) =
                            super::lookup_warm_jit_int_callable(env, fn_name, args.len())
                        {
                            let mut buf = [0i64; 4];
                            let arity = args.len();
                            let mut step_one = |iv: i64| -> Result<(), EvalError> {
                                env.step_count = env.step_count.saturating_add(1);
                                for (k, src) in srcs[..arity].iter().enumerate() {
                                    buf[k] = match *src {
                                        ArgSrc::Acc => acc,
                                        ArgSrc::Loop => iv,
                                        ArgSrc::Const(c) => c,
                                    };
                                }
                                acc = callable
                                    .call_int_raw(&buf[..arity])
                                    .map_err(EvalError::from_errors)?;
                                Ok(())
                            };
                            if inclusive {
                                for iv in s_int..=e_int {
                                    if let Err(err) = step_one(iv) {
                                        return Some(Err(err));
                                    }
                                }
                            } else {
                                for iv in s_int..e_int {
                                    if let Err(err) = step_one(iv) {
                                        return Some(Err(err));
                                    }
                                }
                            }
                            env.write_int_at_slot(acc_s, acc_e, acc);
                            return Some(Ok(Value::Void));
                        }
                    }
                    if !env.jit_active {
                        if let Some(fn_arc) = env.get_global_fn_cached(fn_name) {
                            if let Some(ir) = fn_arc.fast_int_ir() {
                                if usize::from(ir.num_params) == args.len() {
                                    let mut buf = [0i64; 4];
                                    let mut err = None;
                                    let arity = args.len();
                                    let call_span = *span;
                                    let run_one =
                                        |env: &mut Env,
                                         acc: &mut i64,
                                         buf: &mut [i64; 4],
                                         iv: i64| {
                                            env.step_count = env.step_count.saturating_add(1);
                                            for (k, src) in srcs[..arity].iter().enumerate() {
                                                buf[k] = match *src {
                                                    ArgSrc::Acc => *acc,
                                                    ArgSrc::Loop => iv,
                                                    ArgSrc::Const(c) => c,
                                                };
                                            }
                                            exec_int_fn(env, ir, &buf[..arity], call_span)
                                                .map(|v| *acc = v)
                                        };
                                    if inclusive {
                                        for iv in s_int..=e_int {
                                            if let Err(e) = run_one(env, &mut acc, &mut buf, iv) {
                                                err = Some(e);
                                                break;
                                            }
                                        }
                                    } else {
                                        for iv in s_int..e_int {
                                            if let Err(e) = run_one(env, &mut acc, &mut buf, iv) {
                                                err = Some(e);
                                                break;
                                            }
                                        }
                                    }
                                    env.write_int_at_slot(acc_s, acc_e, acc);
                                    return Some(err.map_or(Ok(Value::Void), Err));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Pattern B: `acc ~> acc <op> recv's method(loop_var | const)` keeping `self` fields in registers!
    if let Expr::BinaryOp {
        left,
        op,
        right,
        span: op_span,
    } = value
    {
        let int_op = IntOp::from_binop(*op)?;
        if matches!(left.as_ref(), Expr::Ident { name, .. } if name == acc_name) {
            if let Expr::MethodCall {
                receiver,
                method,
                args,
                labels,
                span: call_span,
            } = right.as_ref()
            {
                let Expr::Ident { name: recv_var, .. } = receiver.as_ref() else {
                    return None;
                };
                if recv_var == acc_name
                    || recv_var == loop_var
                    || args.len() > 2
                    || !labels.iter().all(Option::is_none)
                {
                    return None;
                }
                #[derive(Clone, Copy)]
                enum MArg {
                    Loop,
                    Const(i64),
                }
                let mut margs = [MArg::Const(0); 2];
                for (dst, a) in margs.iter_mut().zip(args.iter()) {
                    *dst = match a {
                        Expr::IntLit { value: v, .. } => MArg::Const(*v),
                        Expr::Ident { name, .. } if name == loop_var => MArg::Loop,
                        _ => return None,
                    };
                }
                let (recv_s, recv_e, fn_arc) =
                    env.resolve_self_int_method(recv_var, method, args.len())?;
                let ir = fn_arc.self_int_ir()?;
                let mut self_regs = env.load_self_int_regs(recv_s, recv_e, &ir.field_names)?;
                let mut regs = [0i64; MAX_FAST_SLOTS];
                let mut err = None;
                let arity = args.len();
                let mut iter_step = |iv: i64| -> Result<(), EvalError> {
                    env.step_count = env.step_count.saturating_add(1);
                    env.enter_call_depth(*call_span)
                        .map_err(EvalError::single_error)?;
                    for (k, ma) in margs[..arity].iter().enumerate() {
                        regs[k] = match *ma {
                            MArg::Loop => iv,
                            MArg::Const(c) => c,
                        };
                    }
                    let mres = exec_fast_stmts(env, None, &mut regs, &mut self_regs, &ir.body);
                    env.leave_call_depth();
                    let rv = match mres? {
                        Flow::Return(v) => v,
                        _ => 0,
                    };
                    acc = eval_checked_int_op(int_op, acc, rv, *op_span)?;
                    Ok(())
                };
                if inclusive {
                    for iv in s_int..=e_int {
                        if let Err(e) = iter_step(iv) {
                            err = Some(e);
                            break;
                        }
                    }
                } else {
                    for iv in s_int..e_int {
                        if let Err(e) = iter_step(iv) {
                            err = Some(e);
                            break;
                        }
                    }
                }
                env.store_self_int_regs(
                    recv_s,
                    recv_e,
                    &ir.field_names,
                    ir.written_mask,
                    &self_regs,
                );
                env.write_int_at_slot(acc_s, acc_e, acc);
                return Some(err.map_or(Ok(Value::Void), Err));
            }
        }
    }
    None
}
