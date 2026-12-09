//! AST-to-slot-IR lowering for `IntFnIr`, `SelfIntMethodIr`, and tight `doomscroll` loops.

use super::{
    body_is_straight_line, bytecode, eval_fast_bool, exec_fast_stmts, exec_straight_line_stmts,
    CmpOp, Env, EvalError, EvalResult, FastBoolExpr, FastIntExpr, FastOp, FastStmt, Flow, IntFnIr,
    IntOp, SelfIntMethodIr, Value, MAX_FAST_ARGS, MAX_FAST_SLOTS, MAX_SELF_FIELDS, MAX_WHILE_SLOTS,
};
use crate::ast::{types::HrType, BinOp, Expr, Param, Stmt, UnaryOp};

struct LowerSlot {
    name: String,
    slot: u8,
    mutable: bool,
}

struct LowerCtx<'a> {
    self_fn_name: Option<&'a str>,
    self_arity: usize,
    allow_self_fields: bool,
    slots: Vec<LowerSlot>,
    next_slot: u8,
    field_names: Vec<Box<str>>,
    written_mask: u8,
}

impl<'a> LowerCtx<'a> {
    fn lookup_slot(&self, name: &str) -> Option<(u8, bool)> {
        self.slots
            .iter()
            .rev()
            .find(|s| s.name == name)
            .map(|s| (s.slot, s.mutable))
    }

    fn alloc_slot(&mut self, name: &str, mutable: bool) -> Option<u8> {
        if usize::from(self.next_slot) >= MAX_FAST_SLOTS {
            return None;
        }
        let slot = self.next_slot;
        self.next_slot += 1;
        self.slots.push(LowerSlot {
            name: name.to_string(),
            slot,
            mutable,
        });
        Some(slot)
    }

    fn intern_self_field(&mut self, field: &str, written: bool) -> Option<u8> {
        if !self.allow_self_fields {
            return None;
        }
        let idx = if let Some(pos) = self.field_names.iter().position(|f| f.as_ref() == field) {
            pos as u8
        } else {
            if self.field_names.len() >= MAX_SELF_FIELDS {
                return None;
            }
            let pos = self.field_names.len() as u8;
            self.field_names.push(Box::from(field));
            pos
        };
        if written {
            self.written_mask |= 1u8 << idx;
        }
        Some(idx)
    }

    fn lower_op(&mut self, expr: &Expr) -> Option<FastOp> {
        match expr {
            Expr::IntLit { value, .. } => Some(FastOp::Const(*value)),
            Expr::Ident { name, .. } => {
                let (slot, _) = self.lookup_slot(name)?;
                Some(FastOp::Slot(slot))
            }
            Expr::FieldAccess { object, field, .. } => {
                if matches!(object.as_ref(), Expr::SelfRef { .. }) {
                    Some(FastOp::SelfField(self.intern_self_field(field, false)?))
                } else {
                    None
                }
            }
            Expr::UnaryOp { op, operand, span } => match op {
                UnaryOp::Neg => Some(FastOp::Expr(Box::new(FastIntExpr::Neg(
                    self.lower_op(operand)?,
                    *span,
                )))),
                UnaryOp::BitNot => Some(FastOp::Expr(Box::new(FastIntExpr::BitNot(
                    self.lower_op(operand)?,
                )))),
                UnaryOp::Not => None,
            },
            Expr::BinaryOp {
                left,
                op,
                right,
                span,
            } => {
                let int_op = IntOp::from_binop(*op)?;
                let l = self.lower_op(left)?;
                let r = self.lower_op(right)?;
                Some(FastOp::Expr(Box::new(FastIntExpr::BinOp {
                    op: int_op,
                    left: l,
                    right: r,
                    span: *span,
                })))
            }
            Expr::Call {
                callee,
                args,
                labels,
                span,
            } => {
                let self_name = self.self_fn_name?;
                let Expr::Ident { name, .. } = callee.as_ref() else {
                    return None;
                };
                if name != self_name
                    || args.len() != self.self_arity
                    || !labels.iter().all(Option::is_none)
                {
                    return None;
                }
                if args.len() == 1 {
                    if let Expr::BinaryOp {
                        left,
                        op: op @ (BinOp::Add | BinOp::Sub),
                        right,
                        span: op_span,
                    } = &args[0]
                    {
                        if let (Expr::Ident { name: ln, .. }, Expr::IntLit { value: c, .. }) =
                            (left.as_ref(), right.as_ref())
                        {
                            let (slot, _) = self.lookup_slot(ln)?;
                            let node = if *op == BinOp::Add {
                                FastIntExpr::SelfCall1SlotAdd {
                                    slot,
                                    delta: *c,
                                    op_span: *op_span,
                                    call_span: *span,
                                }
                            } else {
                                FastIntExpr::SelfCall1SlotSub {
                                    slot,
                                    delta: *c,
                                    op_span: *op_span,
                                    call_span: *span,
                                }
                            };
                            return Some(FastOp::Expr(Box::new(node)));
                        }
                    }
                    return Some(FastOp::Expr(Box::new(FastIntExpr::SelfCall1 {
                        arg: self.lower_op(&args[0])?,
                        span: *span,
                    })));
                }
                let mut lowered = Vec::with_capacity(args.len());
                for a in args {
                    lowered.push(self.lower_op(a)?);
                }
                Some(FastOp::Expr(Box::new(FastIntExpr::SelfCall {
                    args: lowered.into_boxed_slice(),
                    span: *span,
                })))
            }
            _ => None,
        }
    }

    fn lower_bool(&mut self, expr: &Expr) -> Option<FastBoolExpr> {
        match expr {
            Expr::BoolLit { value, .. } => Some(FastBoolExpr::Const(*value)),
            Expr::UnaryOp {
                op: UnaryOp::Not,
                operand,
                ..
            } => Some(FastBoolExpr::Not(Box::new(self.lower_bool(operand)?))),
            Expr::BinaryOp {
                left, op, right, ..
            } => match op {
                BinOp::And => Some(FastBoolExpr::And(
                    Box::new(self.lower_bool(left)?),
                    Box::new(self.lower_bool(right)?),
                )),
                BinOp::Or => Some(FastBoolExpr::Or(
                    Box::new(self.lower_bool(left)?),
                    Box::new(self.lower_bool(right)?),
                )),
                _ => {
                    let cmp = CmpOp::from_binop(*op)?;
                    let l = self.lower_op(left)?;
                    let r = self.lower_op(right)?;
                    Some(FastBoolExpr::Cmp {
                        op: cmp,
                        left: l,
                        right: r,
                    })
                }
            },
            _ => None,
        }
    }

    fn lower_block(&mut self, stmts: &[Stmt], allow_tail_expr: bool) -> Option<Box<[FastStmt]>> {
        let saved = self.slots.len();
        let mut out = Vec::with_capacity(stmts.len());
        let last_idx = stmts.len().saturating_sub(1);
        for (idx, stmt) in stmts.iter().enumerate() {
            out.push(self.lower_stmt(stmt, allow_tail_expr && idx == last_idx)?);
        }
        self.slots.truncate(saved);
        Some(out.into_boxed_slice())
    }

    fn lower_stmt(&mut self, stmt: &Stmt, is_tail: bool) -> Option<FastStmt> {
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable,
                ..
            } => {
                if let Some(t) = ty {
                    if *t != HrType::Int {
                        return None;
                    }
                }
                let expr = self.lower_op(value)?;
                let slot = self.alloc_slot(name, *is_mutable)?;
                Some(FastStmt::SetSlot { slot, expr })
            }
            Stmt::ConstDecl {
                name, ty, value, ..
            } => {
                if *ty != HrType::Int {
                    return None;
                }
                let expr = self.lower_op(value)?;
                let slot = self.alloc_slot(name, false)?;
                Some(FastStmt::SetSlot { slot, expr })
            }
            Stmt::Assignment { target, value, .. } => match target.as_ref() {
                Expr::Ident { name, .. } => {
                    let (slot, mutable) = self.lookup_slot(name)?;
                    if !mutable {
                        return None;
                    }
                    if let Expr::BinaryOp {
                        left,
                        op,
                        right,
                        span: op_span,
                    } = value
                    {
                        if matches!(left.as_ref(), Expr::Ident { name: ln, .. } if ln == name) {
                            if let Some(int_op) = IntOp::from_binop(*op) {
                                let rhs = self.lower_op(right)?;
                                return Some(FastStmt::CompoundSlot {
                                    slot,
                                    op: int_op,
                                    rhs,
                                    span: *op_span,
                                });
                            }
                        }
                    }
                    Some(FastStmt::SetSlot {
                        slot,
                        expr: self.lower_op(value)?,
                    })
                }
                Expr::FieldAccess { object, field, .. }
                    if matches!(object.as_ref(), Expr::SelfRef { .. }) =>
                {
                    let expr = self.lower_op(value)?;
                    let field_idx = self.intern_self_field(field, true)?;
                    Some(FastStmt::SetSelfField { field_idx, expr })
                }
                _ => None,
            },
            Stmt::Return {
                value: Some(expr), ..
            } => Some(FastStmt::Return(self.lower_op(expr)?)),
            Stmt::ExprStmt { expr, .. } => {
                let lowered = self.lower_op(expr)?;
                if is_tail {
                    Some(FastStmt::Return(lowered))
                } else {
                    Some(FastStmt::DiscardExpr(lowered))
                }
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                let cond = self.lower_bool(condition)?;
                let tb = self.lower_block(then_body, is_tail)?;
                let mut eifs = Vec::with_capacity(else_if_clauses.len());
                for (c, b) in else_if_clauses {
                    eifs.push((self.lower_bool(c)?, self.lower_block(b, is_tail)?));
                }
                let eb = match else_body {
                    Some(b) => self.lower_block(b, is_tail)?,
                    None => Box::new([]),
                };
                Some(FastStmt::If {
                    cond,
                    then_body: tb,
                    else_ifs: eifs.into_boxed_slice(),
                    else_body: eb,
                })
            }
            Stmt::While {
                condition, body, ..
            } => Some(FastStmt::While {
                cond: self.lower_bool(condition)?,
                body: self.lower_block(body, false)?,
            }),
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                let (start, end, inclusive) = match iterable {
                    Expr::Range { start, end, .. } => (start, end, false),
                    Expr::RangeInclusive { start, end, .. } => (start, end, true),
                    _ => return None,
                };
                let s = self.lower_op(start)?;
                let e = self.lower_op(end)?;
                let saved = self.slots.len();
                let slot = self.alloc_slot(variable, false)?;
                let b = self.lower_block(body, false)?;
                self.slots.truncate(saved);
                Some(FastStmt::ForRange {
                    slot,
                    start: s,
                    end: e,
                    inclusive,
                    body: b,
                })
            }
            Stmt::Loop { body, .. } => Some(FastStmt::Loop {
                body: self.lower_block(body, false)?,
            }),
            Stmt::Break { value: None, .. } => Some(FastStmt::Break),
            Stmt::Continue { .. } => Some(FastStmt::Continue),
            Stmt::Block { stmts, .. } => Some(FastStmt::If {
                cond: FastBoolExpr::Const(true),
                then_body: self.lower_block(stmts, is_tail)?,
                else_ifs: Box::new([]),
                else_body: Box::new([]),
            }),
            _ => None,
        }
    }
}

fn block_guarantees_int_return(stmts: &[FastStmt]) -> bool {
    let Some(last) = stmts.last() else {
        return false;
    };
    match last {
        FastStmt::Return(_) => true,
        FastStmt::If {
            then_body,
            else_ifs,
            else_body,
            ..
        } => {
            !else_body.is_empty()
                && block_guarantees_int_return(then_body)
                && else_ifs.iter().all(|(_, b)| block_guarantees_int_return(b))
                && block_guarantees_int_return(else_body)
        }
        _ => false,
    }
}

pub(crate) fn try_lower_int_fn(name: &str, params: &[Param], body: &[Stmt]) -> Option<IntFnIr> {
    if params.len() > MAX_FAST_ARGS
        || params
            .iter()
            .any(|p| p.default_value.is_some() || p.ty != HrType::Int)
    {
        return None;
    }
    let mut ctx = LowerCtx {
        self_fn_name: Some(name),
        self_arity: params.len(),
        allow_self_fields: false,
        slots: Vec::with_capacity(params.len() + 8),
        next_slot: 0,
        field_names: Vec::new(),
        written_mask: 0,
    };
    for p in params {
        ctx.alloc_slot(&p.name, p.is_mutable)?;
    }
    let lowered = ctx.lower_block(body, true)?;
    if !block_guarantees_int_return(&lowered) {
        return None;
    }
    let bytecode = bytecode::compile_int_fn(ctx.next_slot, &lowered).map(Box::new);
    Some(IntFnIr {
        num_params: params.len() as u8,
        num_slots: ctx.next_slot,
        body: lowered,
        bytecode,
    })
}

pub(crate) fn try_lower_self_int_method(
    params: &[Param],
    body: &[Stmt],
) -> Option<SelfIntMethodIr> {
    if params.is_empty() || params[0].name != "self" || params.len() > 1 + MAX_FAST_ARGS {
        return None;
    }
    let extra = &params[1..];
    if extra
        .iter()
        .any(|p| p.default_value.is_some() || p.ty != HrType::Int)
    {
        return None;
    }
    let mut ctx = LowerCtx {
        self_fn_name: None,
        self_arity: 0,
        allow_self_fields: true,
        slots: Vec::with_capacity(extra.len() + 4),
        next_slot: 0,
        field_names: Vec::new(),
        written_mask: 0,
    };
    for p in extra {
        ctx.alloc_slot(&p.name, p.is_mutable)?;
    }
    let lowered = ctx.lower_block(body, true)?;
    if (ctx.written_mask != 0 && !params[0].is_mutable) || !block_guarantees_int_return(&lowered) {
        return None;
    }
    Some(SelfIntMethodIr {
        extra_params: extra.len() as u8,
        num_slots: ctx.next_slot,
        field_names: ctx.field_names.into_boxed_slice(),
        written_mask: ctx.written_mask,
        body: lowered,
    })
}

/// Executes a `doomscroll` loop over `Value::Int` bindings (including block-local integer
/// `fr`/`jk` declarations) entirely in stack registers with zero per-iteration scope churn.
pub(crate) fn try_run_tight_int_while(
    env: &mut Env,
    condition: &Expr,
    body: &[Stmt],
) -> Option<EvalResult> {
    if body.is_empty() || body.len() > 16 {
        return None;
    }
    let mut var_locs: Vec<(String, usize, usize, bool)> = Vec::new();
    let mut local_decls: Vec<(String, bool)> = Vec::new();
    let mut num_decl_slots = 0usize;
    collect_while_vars_bool(env, condition, &local_decls, &mut var_locs)?;
    collect_while_vars_block(
        env,
        body,
        &mut local_decls,
        &mut num_decl_slots,
        &mut var_locs,
    )?;
    let total_slots = var_locs.len() + num_decl_slots;
    if var_locs.is_empty() || total_slots > MAX_WHILE_SLOTS {
        return None;
    }
    let mut ctx = LowerCtx {
        self_fn_name: None,
        self_arity: 0,
        allow_self_fields: false,
        slots: Vec::with_capacity(total_slots),
        next_slot: 0,
        field_names: Vec::new(),
        written_mask: 0,
    };
    let mut regs = [0i64; MAX_WHILE_SLOTS];
    for (name, scope_idx, entry_idx, written) in &var_locs {
        let val = env.read_int_at_slot(*scope_idx, *entry_idx)?;
        let slot = ctx.alloc_slot(name, *written)?;
        regs[usize::from(slot)] = val;
    }
    let cond_ir = ctx.lower_bool(condition)?;
    let body_ir = ctx.lower_block(body, false)?;
    let mut loop_err: Option<EvalError> = None;
    if let Some(prog) = bytecode::compile_while_loop(ctx.next_slot, &cond_ir, &body_ir) {
        let mut bc_regs = [0i64; bytecode::MAX_BC_REGS];
        bc_regs[..var_locs.len()].copy_from_slice(&regs[..var_locs.len()]);
        match bytecode::exec_loop(env, &prog, &mut bc_regs) {
            Ok(bytecode::LoopExit::Done) => {}
            Ok(bytecode::LoopExit::Return(v)) => {
                loop_err = Some(EvalError::Signal(super::super::Signal::Return(Value::Int(
                    v,
                ))));
            }
            Err(e) => {
                loop_err = Some(e);
            }
        }
        regs[..var_locs.len()].copy_from_slice(&bc_regs[..var_locs.len()]);
    } else if body_is_straight_line(&body_ir) {
        let mut empty_self: [i64; 0] = [];
        loop {
            match eval_fast_bool(env, None, &regs, &empty_self, &cond_ir) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    loop_err = Some(e);
                    break;
                }
            }
            if let Err(e) =
                exec_straight_line_stmts(env, None, &mut regs, &mut empty_self, &body_ir)
            {
                loop_err = Some(e);
                break;
            }
        }
    } else {
        let mut empty_self: [i64; 0] = [];
        loop {
            match eval_fast_bool(env, None, &regs, &empty_self, &cond_ir) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => {
                    loop_err = Some(e);
                    break;
                }
            }
            match exec_fast_stmts(env, None, &mut regs, &mut empty_self, &body_ir) {
                Ok(Flow::Next | Flow::Continue) => {}
                Ok(Flow::Break) => break,
                Ok(Flow::Return(v)) => {
                    loop_err = Some(EvalError::Signal(super::super::Signal::Return(Value::Int(
                        v,
                    ))));
                    break;
                }
                Err(e) => {
                    loop_err = Some(e);
                    break;
                }
            }
        }
    }
    for (idx, (_, scope_idx, entry_idx, written)) in var_locs.iter().enumerate() {
        if *written {
            env.write_int_at_slot(*scope_idx, *entry_idx, regs[idx]);
        }
    }
    Some(loop_err.map_or(Ok(Value::Void), Err))
}

/// Executes a `grind v <-- start..end` / `start..=end` integer range loop entirely in stack
/// registers with zero per-iteration AST dispatch or scope allocation.
pub(crate) fn try_run_tight_int_for(
    env: &mut Env,
    loop_var: &str,
    s_int: i64,
    e_int: i64,
    inclusive: bool,
    body: &[Stmt],
) -> Option<EvalResult> {
    if body.is_empty() || body.len() > 16 {
        return None;
    }
    if (!inclusive && s_int >= e_int) || (inclusive && s_int > e_int) {
        return Some(Ok(Value::Void));
    }
    let mut var_locs: Vec<(String, usize, usize, bool)> = Vec::new();
    let mut local_decls: Vec<(String, bool)> = vec![(loop_var.to_string(), false)];
    let mut num_decl_slots = 1usize;
    collect_while_vars_block(
        env,
        body,
        &mut local_decls,
        &mut num_decl_slots,
        &mut var_locs,
    )?;
    let total_slots = var_locs.len() + num_decl_slots;
    if total_slots > MAX_WHILE_SLOTS {
        return None;
    }
    let mut ctx = LowerCtx {
        self_fn_name: None,
        self_arity: 0,
        allow_self_fields: false,
        slots: Vec::with_capacity(total_slots),
        next_slot: 0,
        field_names: Vec::new(),
        written_mask: 0,
    };
    let mut regs = [0i64; MAX_WHILE_SLOTS];
    let loop_slot = ctx.alloc_slot(loop_var, false)?;
    for (name, scope_idx, entry_idx, written) in &var_locs {
        let val = env.read_int_at_slot(*scope_idx, *entry_idx)?;
        let slot = ctx.alloc_slot(name, *written)?;
        regs[usize::from(slot)] = val;
    }
    let body_ir = ctx.lower_block(body, false)?;
    let mut loop_err: Option<EvalError> = None;
    let loop_idx = usize::from(loop_slot);

    if let Some((prog, end_reg)) =
        bytecode::compile_for_loop(ctx.next_slot, loop_slot, inclusive, &body_ir)
    {
        let mut bc_regs = [0i64; bytecode::MAX_BC_REGS];
        bc_regs[loop_idx] = s_int;
        bc_regs[usize::from(end_reg)] = e_int;
        bc_regs[1..1 + var_locs.len()].copy_from_slice(&regs[1..1 + var_locs.len()]);
        match bytecode::exec_loop(env, &prog, &mut bc_regs) {
            Ok(bytecode::LoopExit::Done) => {}
            Ok(bytecode::LoopExit::Return(v)) => {
                loop_err = Some(EvalError::Signal(super::super::Signal::Return(Value::Int(
                    v,
                ))));
            }
            Err(e) => {
                loop_err = Some(e);
            }
        }
        regs[1..1 + var_locs.len()].copy_from_slice(&bc_regs[1..1 + var_locs.len()]);
    } else if body_is_straight_line(&body_ir) {
        let mut empty_self: [i64; 0] = [];
        if inclusive {
            for iv in s_int..=e_int {
                regs[loop_idx] = iv;
                if let Err(e) =
                    exec_straight_line_stmts(env, None, &mut regs, &mut empty_self, &body_ir)
                {
                    loop_err = Some(e);
                    break;
                }
            }
        } else {
            for iv in s_int..e_int {
                regs[loop_idx] = iv;
                if let Err(e) =
                    exec_straight_line_stmts(env, None, &mut regs, &mut empty_self, &body_ir)
                {
                    loop_err = Some(e);
                    break;
                }
            }
        }
    } else {
        let mut empty_self: [i64; 0] = [];
        let mut run_iter = |iv: i64| -> bool {
            regs[loop_idx] = iv;
            match exec_fast_stmts(env, None, &mut regs, &mut empty_self, &body_ir) {
                Ok(Flow::Next | Flow::Continue) => true,
                Ok(Flow::Break) => false,
                Ok(Flow::Return(v)) => {
                    loop_err = Some(EvalError::Signal(super::super::Signal::Return(Value::Int(
                        v,
                    ))));
                    false
                }
                Err(e) => {
                    loop_err = Some(e);
                    false
                }
            }
        };
        if inclusive {
            for iv in s_int..=e_int {
                if !run_iter(iv) {
                    break;
                }
            }
        } else {
            for iv in s_int..e_int {
                if !run_iter(iv) {
                    break;
                }
            }
        }
    }

    for (idx, (_, scope_idx, entry_idx, written)) in var_locs.iter().enumerate() {
        if *written {
            env.write_int_at_slot(*scope_idx, *entry_idx, regs[idx + 1]);
        }
    }
    Some(loop_err.map_or(Ok(Value::Void), Err))
}

fn record_while_var(
    env: &Env,
    name: &str,
    write: bool,
    locals: &[(String, bool)],
    out: &mut Vec<(String, usize, usize, bool)>,
) -> Option<()> {
    if let Some((_, is_mut)) = locals.iter().rev().find(|(n, _)| n == name) {
        if write && !*is_mut {
            return None;
        }
        return Some(());
    }
    if let Some(entry) = out.iter_mut().find(|(n, _, _, _)| n == name) {
        if write && !entry.3 {
            if !env.is_slot_mutable_int(entry.1, entry.2) {
                return None;
            }
            entry.3 = true;
        }
        return Some(());
    }
    if out.len() >= MAX_WHILE_SLOTS {
        return None;
    }
    let (scope_idx, entry_idx, is_mut) = env.resolve_int_slot(name)?;
    if write && !is_mut {
        return None;
    }
    out.push((name.to_string(), scope_idx, entry_idx, write));
    Some(())
}

fn collect_while_vars_block(
    env: &Env,
    stmts: &[Stmt],
    locals: &mut Vec<(String, bool)>,
    decl_slots: &mut usize,
    out: &mut Vec<(String, usize, usize, bool)>,
) -> Option<()> {
    let saved_len = locals.len();
    for s in stmts {
        collect_while_vars_stmt(env, s, locals, decl_slots, out)?;
    }
    locals.truncate(saved_len);
    Some(())
}

fn collect_while_vars_int(
    env: &Env,
    expr: &Expr,
    locals: &[(String, bool)],
    out: &mut Vec<(String, usize, usize, bool)>,
) -> Option<()> {
    match expr {
        Expr::IntLit { .. } => Some(()),
        Expr::Ident { name, .. } => record_while_var(env, name, false, locals, out),
        Expr::UnaryOp {
            op: UnaryOp::Neg | UnaryOp::BitNot,
            operand,
            ..
        } => collect_while_vars_int(env, operand, locals, out),
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            IntOp::from_binop(*op)?;
            collect_while_vars_int(env, left, locals, out)?;
            collect_while_vars_int(env, right, locals, out)
        }
        _ => None,
    }
}

fn collect_while_vars_bool(
    env: &Env,
    expr: &Expr,
    locals: &[(String, bool)],
    out: &mut Vec<(String, usize, usize, bool)>,
) -> Option<()> {
    match expr {
        Expr::BoolLit { .. } => Some(()),
        Expr::UnaryOp {
            op: UnaryOp::Not,
            operand,
            ..
        } => collect_while_vars_bool(env, operand, locals, out),
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            BinOp::And | BinOp::Or => {
                collect_while_vars_bool(env, left, locals, out)?;
                collect_while_vars_bool(env, right, locals, out)
            }
            _ => {
                CmpOp::from_binop(*op)?;
                collect_while_vars_int(env, left, locals, out)?;
                collect_while_vars_int(env, right, locals, out)
            }
        },
        _ => None,
    }
}

fn collect_while_vars_stmt(
    env: &Env,
    stmt: &Stmt,
    locals: &mut Vec<(String, bool)>,
    decl_slots: &mut usize,
    out: &mut Vec<(String, usize, usize, bool)>,
) -> Option<()> {
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            is_mutable,
            ..
        } => {
            if !matches!(ty, None | Some(HrType::Int)) {
                return None;
            }
            if out.iter().any(|(n, _, _, _)| n == name) {
                return None;
            }
            collect_while_vars_int(env, value, locals, out)?;
            *decl_slots = decl_slots.checked_add(1)?;
            if out.len() + *decl_slots > MAX_WHILE_SLOTS {
                return None;
            }
            locals.push((name.clone(), *is_mutable));
            Some(())
        }
        Stmt::Assignment { target, value, .. } => {
            let Expr::Ident { name, .. } = target.as_ref() else {
                return None;
            };
            collect_while_vars_int(env, value, locals, out)?;
            record_while_var(env, name, true, locals, out)
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            collect_while_vars_bool(env, condition, locals, out)?;
            collect_while_vars_block(env, then_body, locals, decl_slots, out)?;
            for (c, b) in else_if_clauses {
                collect_while_vars_bool(env, c, locals, out)?;
                collect_while_vars_block(env, b, locals, decl_slots, out)?;
            }
            if let Some(eb) = else_body {
                collect_while_vars_block(env, eb, locals, decl_slots, out)?;
            }
            Some(())
        }
        Stmt::While {
            condition, body, ..
        } => {
            collect_while_vars_bool(env, condition, locals, out)?;
            collect_while_vars_block(env, body, locals, decl_slots, out)
        }
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            let (start, end) = match iterable {
                Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
                    (start, end)
                }
                _ => return None,
            };
            if out.iter().any(|(n, _, _, _)| n == variable) {
                return None;
            }
            collect_while_vars_int(env, start, locals, out)?;
            collect_while_vars_int(env, end, locals, out)?;
            *decl_slots = decl_slots.checked_add(1)?;
            if out.len() + *decl_slots > MAX_WHILE_SLOTS {
                return None;
            }
            let saved_len = locals.len();
            locals.push((variable.clone(), false));
            let res = collect_while_vars_block(env, body, locals, decl_slots, out);
            locals.truncate(saved_len);
            res
        }
        Stmt::Break { value: None, .. } | Stmt::Continue { .. } => Some(()),
        _ => None,
    }
}
