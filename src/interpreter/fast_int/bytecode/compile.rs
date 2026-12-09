//! Bytecode compiler lowering [`FastStmt`] trees into flat 8-byte [`RegOp`] programs.

use super::{
    OpCode, OpMeta, RegOp, RegProgram, DUMMY_SPAN, MAX_BC_OPS, MAX_BC_REGS, MAX_PENDING_STEPS_U8,
};
use crate::{
    interpreter::{
        fast_int::{CmpOp, FastBoolExpr, FastIntExpr, FastOp, FastStmt, IntOp, MAX_FAST_ARGS},
        MAX_SHIFT_AMOUNT,
    },
    span::Span,
};

#[derive(Clone, Copy)]
enum PatchKind {
    ImmTarget,
    BcTarget,
}

struct LabelState {
    bound_pc: Option<usize>,
    patches: Vec<(usize, PatchKind)>,
}

struct LoopTargets {
    break_label: usize,
    continue_label: usize,
}

struct BcBuilder {
    ops: Vec<RegOp>,
    meta: Vec<OpMeta>,
    consts: Vec<i64>,
    labels: Vec<LabelState>,
    loops: Vec<LoopTargets>,
    scoped_top: u8,
    temp_top: u8,
    max_regs: u8,
    pending_steps: u16,
    has_self_call: bool,
}

#[inline]
const fn fits_i32(value: i64) -> Option<i32> {
    if value >= (i32::MIN as i64) && value <= (i32::MAX as i64) {
        Some(value as i32)
    } else {
        None
    }
}

impl BcBuilder {
    fn new(base_slots: u8) -> Option<Self> {
        if usize::from(base_slots) > MAX_BC_REGS {
            return None;
        }
        Some(Self {
            ops: Vec::with_capacity(32),
            meta: Vec::with_capacity(32),
            consts: Vec::new(),
            labels: Vec::new(),
            loops: Vec::new(),
            scoped_top: base_slots,
            temp_top: base_slots,
            max_regs: base_slots,
            pending_steps: 0,
            has_self_call: false,
        })
    }

    fn alloc_temp(&mut self) -> Option<u8> {
        if usize::from(self.temp_top) >= MAX_BC_REGS {
            return None;
        }
        let r = self.temp_top;
        self.temp_top += 1;
        if self.temp_top > self.max_regs {
            self.max_regs = self.temp_top;
        }
        Some(r)
    }

    fn alloc_scoped(&mut self) -> Option<u8> {
        if usize::from(self.scoped_top) >= MAX_BC_REGS {
            return None;
        }
        let r = self.scoped_top;
        self.scoped_top += 1;
        self.temp_top = self.scoped_top;
        if self.scoped_top > self.max_regs {
            self.max_regs = self.scoped_top;
        }
        Some(r)
    }

    fn new_label(&mut self) -> usize {
        let id = self.labels.len();
        self.labels.push(LabelState {
            bound_pc: None,
            patches: Vec::new(),
        });
        id
    }

    fn bind_label(&mut self, label: usize) -> Option<()> {
        let pc = self.ops.len();
        if pc > MAX_BC_OPS {
            return None;
        }
        self.labels[label].bound_pc = Some(pc);
        let target_u16 = pc as u16;
        let target_bytes = target_u16.to_le_bytes();
        let patches = core::mem::take(&mut self.labels[label].patches);
        for (op_idx, kind) in patches {
            match kind {
                PatchKind::ImmTarget => self.ops[op_idx].imm = i32::from(target_u16),
                PatchKind::BcTarget => {
                    self.ops[op_idx].b = target_bytes[0];
                    self.ops[op_idx].c = target_bytes[1];
                }
            }
        }
        Some(())
    }

    fn emit_raw(
        &mut self,
        op: OpCode,
        a: u8,
        b: u8,
        c: u8,
        imm: i32,
        meta: OpMeta,
    ) -> Option<usize> {
        let pc = self.ops.len();
        if pc >= MAX_BC_OPS {
            return None;
        }
        self.ops.push(RegOp { op, a, b, c, imm });
        self.meta.push(meta);
        Some(pc)
    }

    fn emit(&mut self, op: OpCode, a: u8, b: u8, c: u8, imm: i32, span: Span) -> Option<usize> {
        let trap_steps = self.pending_steps;
        self.emit_raw(
            op,
            a,
            b,
            c,
            imm,
            OpMeta {
                span,
                aux_span: span,
                trap_steps,
            },
        )
    }

    fn emit_jmp_to(&mut self, label: usize, steps_delta: u8) -> Option<()> {
        let bound = self.labels[label].bound_pc;
        let imm = match bound {
            Some(pc) if pc <= MAX_BC_OPS => pc as i32,
            Some(_) => return None,
            None => 0,
        };
        let pc = self.emit(OpCode::Jmp, 0, 0, steps_delta, imm, DUMMY_SPAN)?;
        if bound.is_none() {
            self.labels[label].patches.push((pc, PatchKind::ImmTarget));
        }
        Some(())
    }

    fn emit_flush_steps(&mut self) -> Option<()> {
        if self.pending_steps > 0 {
            let delta = i32::from(self.pending_steps);
            self.pending_steps = 0;
            self.emit(OpCode::AddSteps, 0, 0, 0, delta, DUMMY_SPAN)?;
        }
        Some(())
    }

    fn bump_step(&mut self) -> Option<()> {
        if self.pending_steps >= MAX_PENDING_STEPS_U8 {
            self.emit_flush_steps()?;
        }
        self.pending_steps += 1;
        Some(())
    }

    fn take_pending_u8(&mut self) -> Option<u8> {
        if self.pending_steps > u16::from(u8::MAX) {
            self.emit_flush_steps()?;
        }
        let d = self.pending_steps as u8;
        self.pending_steps = 0;
        Some(d)
    }

    fn take_pending_i32(&mut self) -> i32 {
        let d = i32::from(self.pending_steps);
        self.pending_steps = 0;
        d
    }

    fn intern_const(&mut self, value: i64) -> Option<i32> {
        if let Some(pos) = self.consts.iter().position(|&v| v == value) {
            return Some(pos as i32);
        }
        let idx = self.consts.len();
        if idx >= u16::MAX as usize {
            return None;
        }
        self.consts.push(value);
        Some(idx as i32)
    }

    fn emit_load_const(&mut self, dst: u8, value: i64) -> Option<()> {
        if let Some(imm32) = fits_i32(value) {
            self.emit(OpCode::LoadImm, dst, 0, 0, imm32, DUMMY_SPAN)?;
        } else {
            let idx = self.intern_const(value)?;
            self.emit(OpCode::LoadConst, dst, 0, 0, idx, DUMMY_SPAN)?;
        }
        Some(())
    }

    fn eval_to_reg(&mut self, expr: &FastOp) -> Option<u8> {
        if let FastOp::Slot(s) = expr {
            return Some(*s);
        }
        let dst = self.alloc_temp()?;
        self.eval_into(expr, dst)?;
        Some(dst)
    }

    fn emit_bin_ri(&mut self, op: IntOp, dst: u8, lhs: u8, imm32: i32, span: Span) -> Option<()> {
        match op {
            IntOp::Add => {
                self.emit(OpCode::AddRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::Sub => {
                self.emit(OpCode::SubRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::Mul => {
                self.emit(OpCode::MulRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::Div => {
                self.emit(OpCode::DivRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::Mod => {
                self.emit(OpCode::ModRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::Pow => {
                self.emit(OpCode::PowRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::BitAnd => {
                self.emit(OpCode::BitAndRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::BitOr => {
                self.emit(OpCode::BitOrRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::BitXor => {
                self.emit(OpCode::BitXorRI, dst, lhs, 0, imm32, span)?;
            }
            IntOp::Shl => {
                if (0..=MAX_SHIFT_AMOUNT).contains(&i64::from(imm32)) {
                    self.emit(OpCode::ShlRI, dst, lhs, imm32 as u8, 0, span)?;
                } else {
                    self.emit(OpCode::ShiftBadRI, dst, lhs, 0, imm32, span)?;
                }
            }
            IntOp::Shr => {
                if (0..=MAX_SHIFT_AMOUNT).contains(&i64::from(imm32)) {
                    self.emit(OpCode::ShrRI, dst, lhs, imm32 as u8, 0, span)?;
                } else {
                    self.emit(OpCode::ShiftBadRI, dst, lhs, 0, imm32, span)?;
                }
            }
        }
        Some(())
    }

    fn emit_bin_rr(&mut self, op: IntOp, dst: u8, lhs: u8, rhs: u8, span: Span) -> Option<()> {
        let opcode = match op {
            IntOp::Add => OpCode::AddRR,
            IntOp::Sub => OpCode::SubRR,
            IntOp::Mul => OpCode::MulRR,
            IntOp::Div => OpCode::DivRR,
            IntOp::Mod => OpCode::ModRR,
            IntOp::Pow => OpCode::PowRR,
            IntOp::BitAnd => OpCode::BitAndRR,
            IntOp::BitOr => OpCode::BitOrRR,
            IntOp::BitXor => OpCode::BitXorRR,
            IntOp::Shl => OpCode::ShlRR,
            IntOp::Shr => OpCode::ShrRR,
        };
        self.emit(opcode, dst, lhs, rhs, 0, span)?;
        Some(())
    }

    fn eval_into(&mut self, expr: &FastOp, dst: u8) -> Option<()> {
        match expr {
            FastOp::Const(v) => self.emit_load_const(dst, *v),
            FastOp::Slot(s) => {
                if *s != dst {
                    self.emit(OpCode::Move, dst, *s, 0, 0, DUMMY_SPAN)?;
                }
                Some(())
            }
            FastOp::SelfField(_) => None,
            FastOp::Expr(inner) => match inner.as_ref() {
                FastIntExpr::Neg(op, span) => {
                    let saved = self.temp_top;
                    let src = self.eval_to_reg(op)?;
                    self.emit(OpCode::UnaryNeg, dst, src, 0, 0, *span)?;
                    self.temp_top = saved;
                    Some(())
                }
                FastIntExpr::BitNot(op) => {
                    let saved = self.temp_top;
                    let src = self.eval_to_reg(op)?;
                    self.emit(OpCode::UnaryBitNot, dst, src, 0, 0, DUMMY_SPAN)?;
                    self.temp_top = saved;
                    Some(())
                }
                FastIntExpr::BinOp {
                    op,
                    left,
                    right,
                    span,
                } => {
                    let saved = self.temp_top;
                    if let FastOp::Const(imm) = right {
                        if let Some(imm32) = fits_i32(*imm) {
                            let lreg = self.eval_to_reg(left)?;
                            self.emit_bin_ri(*op, dst, lreg, imm32, *span)?;
                            self.temp_top = saved;
                            return Some(());
                        }
                    }
                    let lreg = self.eval_to_reg(left)?;
                    let rreg = self.eval_to_reg(right)?;
                    self.emit_bin_rr(*op, dst, lreg, rreg, *span)?;
                    self.temp_top = saved;
                    Some(())
                }
                FastIntExpr::SelfCall1 { arg, span } => {
                    let saved = self.temp_top;
                    let areg = self.eval_to_reg(arg)?;
                    let steps = self.take_pending_u8()?;
                    self.emit_raw(
                        OpCode::SelfCall1,
                        dst,
                        areg,
                        steps,
                        0,
                        OpMeta {
                            span: *span,
                            aux_span: *span,
                            trap_steps: u16::from(steps),
                        },
                    )?;
                    self.has_self_call = true;
                    self.temp_top = saved;
                    Some(())
                }
                FastIntExpr::SelfCall1SlotSub {
                    slot,
                    delta,
                    op_span,
                    call_span,
                } => {
                    if let Some(d32) = fits_i32(*delta) {
                        let steps = self.take_pending_u8()?;
                        self.emit_raw(
                            OpCode::SelfCall1SubImm,
                            dst,
                            *slot,
                            steps,
                            d32,
                            OpMeta {
                                span: *op_span,
                                aux_span: *call_span,
                                trap_steps: u16::from(steps),
                            },
                        )?;
                        self.has_self_call = true;
                        return Some(());
                    }
                    let saved = self.temp_top;
                    let tmp = self.alloc_temp()?;
                    self.emit_load_const(tmp, *delta)?;
                    self.emit(OpCode::SubRR, tmp, *slot, tmp, 0, *op_span)?;
                    let steps = self.take_pending_u8()?;
                    self.emit_raw(
                        OpCode::SelfCall1,
                        dst,
                        tmp,
                        steps,
                        0,
                        OpMeta {
                            span: *call_span,
                            aux_span: *call_span,
                            trap_steps: u16::from(steps),
                        },
                    )?;
                    self.has_self_call = true;
                    self.temp_top = saved;
                    Some(())
                }
                FastIntExpr::SelfCall1SlotAdd {
                    slot,
                    delta,
                    op_span,
                    call_span,
                } => {
                    if let Some(d32) = fits_i32(*delta) {
                        let steps = self.take_pending_u8()?;
                        self.emit_raw(
                            OpCode::SelfCall1AddImm,
                            dst,
                            *slot,
                            steps,
                            d32,
                            OpMeta {
                                span: *op_span,
                                aux_span: *call_span,
                                trap_steps: u16::from(steps),
                            },
                        )?;
                        self.has_self_call = true;
                        return Some(());
                    }
                    let saved = self.temp_top;
                    let tmp = self.alloc_temp()?;
                    self.emit_load_const(tmp, *delta)?;
                    self.emit(OpCode::AddRR, tmp, *slot, tmp, 0, *op_span)?;
                    let steps = self.take_pending_u8()?;
                    self.emit_raw(
                        OpCode::SelfCall1,
                        dst,
                        tmp,
                        steps,
                        0,
                        OpMeta {
                            span: *call_span,
                            aux_span: *call_span,
                            trap_steps: u16::from(steps),
                        },
                    )?;
                    self.has_self_call = true;
                    self.temp_top = saved;
                    Some(())
                }
                FastIntExpr::SelfCall { args, span } => {
                    if args.len() > MAX_FAST_ARGS {
                        return None;
                    }
                    let saved = self.temp_top;
                    let arg_base = self.temp_top;
                    let arity_u8 = args.len() as u8;
                    if usize::from(arg_base) + args.len() > MAX_BC_REGS {
                        return None;
                    }
                    self.temp_top = arg_base + arity_u8;
                    if self.temp_top > self.max_regs {
                        self.max_regs = self.temp_top;
                    }
                    for (k, arg) in args.iter().enumerate() {
                        self.eval_into(arg, arg_base + (k as u8))?;
                    }
                    let steps = self.take_pending_i32();
                    self.emit_raw(
                        OpCode::SelfCallN,
                        dst,
                        arg_base,
                        arity_u8,
                        steps,
                        OpMeta {
                            span: *span,
                            aux_span: *span,
                            trap_steps: steps as u16,
                        },
                    )?;
                    self.has_self_call = true;
                    self.temp_top = saved;
                    Some(())
                }
            },
        }
    }

    fn emit_cmp_rr_jmp(&mut self, op: CmpOp, lhs: u8, rhs: u8, label: usize) -> Option<()> {
        let opcode = match op {
            CmpOp::Eq => OpCode::CmpEqRRJmp,
            CmpOp::Ne => OpCode::CmpNeRRJmp,
            CmpOp::Lt => OpCode::CmpLtRRJmp,
            CmpOp::Gt => OpCode::CmpGtRRJmp,
            CmpOp::Le => OpCode::CmpLeRRJmp,
            CmpOp::Ge => OpCode::CmpGeRRJmp,
        };
        let bound = self.labels[label].bound_pc;
        let imm = match bound {
            Some(pc) if pc <= MAX_BC_OPS => pc as i32,
            Some(_) => return None,
            None => 0,
        };
        let pc = self.emit(opcode, lhs, rhs, 0, imm, DUMMY_SPAN)?;
        if bound.is_none() {
            self.labels[label].patches.push((pc, PatchKind::ImmTarget));
        }
        Some(())
    }

    fn emit_cmp_ri_jmp(&mut self, op: CmpOp, lhs: u8, imm32: i32, label: usize) -> Option<()> {
        let opcode = match op {
            CmpOp::Eq => OpCode::CmpEqRIJmp,
            CmpOp::Ne => OpCode::CmpNeRIJmp,
            CmpOp::Lt => OpCode::CmpLtRIJmp,
            CmpOp::Gt => OpCode::CmpGtRIJmp,
            CmpOp::Le => OpCode::CmpLeRIJmp,
            CmpOp::Ge => OpCode::CmpGeRIJmp,
        };
        let bound = self.labels[label].bound_pc;
        let [b, c] = match bound {
            Some(pc) if pc <= MAX_BC_OPS => (pc as u16).to_le_bytes(),
            Some(_) => return None,
            None => [0, 0],
        };
        let pc = self.emit(opcode, lhs, b, c, imm32, DUMMY_SPAN)?;
        if bound.is_none() {
            self.labels[label].patches.push((pc, PatchKind::BcTarget));
        }
        Some(())
    }

    fn lower_bool_jump(
        &mut self,
        expr: &FastBoolExpr,
        jump_if_true: bool,
        target: usize,
    ) -> Option<()> {
        match expr {
            FastBoolExpr::Const(b) => {
                if *b == jump_if_true {
                    self.emit_jmp_to(target, 0)?;
                }
                Some(())
            }
            FastBoolExpr::Not(inner) => self.lower_bool_jump(inner, !jump_if_true, target),
            FastBoolExpr::And(l, r) => {
                if !jump_if_true {
                    self.lower_bool_jump(l, false, target)?;
                    self.lower_bool_jump(r, false, target)
                } else {
                    let skip = self.new_label();
                    self.lower_bool_jump(l, false, skip)?;
                    self.lower_bool_jump(r, true, target)?;
                    self.bind_label(skip)
                }
            }
            FastBoolExpr::Or(l, r) => {
                if jump_if_true {
                    self.lower_bool_jump(l, true, target)?;
                    self.lower_bool_jump(r, true, target)
                } else {
                    let skip = self.new_label();
                    self.lower_bool_jump(l, true, skip)?;
                    self.lower_bool_jump(r, false, target)?;
                    self.bind_label(skip)
                }
            }
            FastBoolExpr::Cmp { op, left, right } => {
                let eff_op = if jump_if_true { *op } else { invert_cmp(*op) };
                let saved = self.temp_top;
                if let FastOp::Const(imm) = right {
                    if let Some(imm32) = fits_i32(*imm) {
                        let lreg = self.eval_to_reg(left)?;
                        self.emit_cmp_ri_jmp(eff_op, lreg, imm32, target)?;
                        self.temp_top = saved;
                        return Some(());
                    }
                }
                if let FastOp::Const(imm) = left {
                    if let Some(imm32) = fits_i32(*imm) {
                        let rreg = self.eval_to_reg(right)?;
                        self.emit_cmp_ri_jmp(swap_cmp(eff_op), rreg, imm32, target)?;
                        self.temp_top = saved;
                        return Some(());
                    }
                }
                let lreg = self.eval_to_reg(left)?;
                let rreg = self.eval_to_reg(right)?;
                self.emit_cmp_rr_jmp(eff_op, lreg, rreg, target)?;
                self.temp_top = saved;
                Some(())
            }
        }
    }

    fn lower_stmts(&mut self, stmts: &[FastStmt]) -> Option<()> {
        for stmt in stmts {
            self.temp_top = self.scoped_top;
            self.bump_step()?;
            match stmt {
                FastStmt::SetSlot { slot, expr } => {
                    self.eval_into(expr, *slot)?;
                }
                FastStmt::CompoundSlot {
                    slot,
                    op,
                    rhs,
                    span,
                } => {
                    if let FastOp::Const(imm) = rhs {
                        if let Some(imm32) = fits_i32(*imm) {
                            self.emit_bin_ri(*op, *slot, *slot, imm32, *span)?;
                            continue;
                        }
                    }
                    let rreg = self.eval_to_reg(rhs)?;
                    self.emit_bin_rr(*op, *slot, *slot, rreg, *span)?;
                }
                FastStmt::SetSelfField { .. } => return None,
                FastStmt::Return(expr) => {
                    let src = self.eval_to_reg(expr)?;
                    let steps = self.take_pending_i32();
                    self.emit(OpCode::Ret, src, 0, 0, steps, DUMMY_SPAN)?;
                }
                FastStmt::DiscardExpr(expr) => {
                    let _reg = self.eval_to_reg(expr)?;
                }
                FastStmt::If {
                    cond,
                    then_body,
                    else_ifs,
                    else_body,
                } => {
                    if else_ifs.is_empty()
                        && else_body.is_empty()
                        && !bool_has_self_call(cond)
                        && stmts_always_terminate(then_body)
                    {
                        let saved_steps = self.pending_steps;
                        let after_then = self.new_label();
                        self.lower_bool_jump(cond, false, after_then)?;
                        self.lower_stmts(then_body)?;
                        self.bind_label(after_then)?;
                        self.pending_steps = saved_steps;
                        continue;
                    }
                    self.emit_flush_steps()?;
                    let end_label = self.new_label();
                    let mut next_label = self.new_label();
                    self.lower_bool_jump(cond, false, next_label)?;
                    self.lower_stmts(then_body)?;
                    if !stmts_always_terminate(then_body) {
                        let d = self.take_pending_u8()?;
                        self.emit_jmp_to(end_label, d)?;
                    } else {
                        self.pending_steps = 0;
                    }
                    self.bind_label(next_label)?;
                    for (ec, eb) in else_ifs.iter() {
                        next_label = self.new_label();
                        self.lower_bool_jump(ec, false, next_label)?;
                        self.lower_stmts(eb)?;
                        if !stmts_always_terminate(eb) {
                            let d = self.take_pending_u8()?;
                            self.emit_jmp_to(end_label, d)?;
                        } else {
                            self.pending_steps = 0;
                        }
                        self.bind_label(next_label)?;
                    }
                    if !else_body.is_empty() {
                        self.lower_stmts(else_body)?;
                        self.emit_flush_steps()?;
                    }
                    self.bind_label(end_label)?;
                }
                FastStmt::While { cond, body } => {
                    self.emit_flush_steps()?;
                    let head_label = self.new_label();
                    let exit_label = self.new_label();
                    self.bind_label(head_label)?;
                    self.lower_bool_jump(cond, false, exit_label)?;
                    self.loops.push(LoopTargets {
                        break_label: exit_label,
                        continue_label: head_label,
                    });
                    self.lower_stmts(body)?;
                    self.loops.pop();
                    if !stmts_always_terminate(body) {
                        let d = self.take_pending_u8()?;
                        self.emit_jmp_to(head_label, d)?;
                    } else {
                        self.pending_steps = 0;
                    }
                    self.bind_label(exit_label)?;
                }
                FastStmt::ForRange {
                    slot,
                    start,
                    end,
                    inclusive,
                    body,
                } => {
                    let end_reg = self.alloc_scoped()?;
                    self.eval_into(start, *slot)?;
                    self.eval_into(end, end_reg)?;
                    self.emit_flush_steps()?;
                    self.emit_for_loop_core(*slot, end_reg, *inclusive, body)?;
                    self.scoped_top -= 1;
                    self.temp_top = self.scoped_top;
                }
                FastStmt::Loop { body } => {
                    self.emit_flush_steps()?;
                    let head_label = self.new_label();
                    let exit_label = self.new_label();
                    self.bind_label(head_label)?;
                    self.loops.push(LoopTargets {
                        break_label: exit_label,
                        continue_label: head_label,
                    });
                    self.lower_stmts(body)?;
                    self.loops.pop();
                    if !stmts_always_terminate(body) {
                        let d = self.take_pending_u8()?;
                        self.emit_jmp_to(head_label, d)?;
                    } else {
                        self.pending_steps = 0;
                    }
                    self.bind_label(exit_label)?;
                }
                FastStmt::Break => {
                    let target = self.loops.last()?.break_label;
                    let d = self.take_pending_u8()?;
                    self.emit_jmp_to(target, d)?;
                }
                FastStmt::Continue => {
                    let target = self.loops.last()?.continue_label;
                    let d = self.take_pending_u8()?;
                    self.emit_jmp_to(target, d)?;
                }
            }
        }
        Some(())
    }

    fn emit_for_loop_core(
        &mut self,
        iter_slot: u8,
        end_reg: u8,
        inclusive: bool,
        body: &[FastStmt],
    ) -> Option<()> {
        let body_label = self.new_label();
        let latch_label = self.new_label();
        let exit_label = self.new_label();
        let skip_cmp = if inclusive { CmpOp::Gt } else { CmpOp::Ge };
        self.emit_cmp_rr_jmp(skip_cmp, iter_slot, end_reg, exit_label)?;
        self.bind_label(body_label)?;

        let has_continue = stmts_have_continue_for_current_loop(body);
        self.loops.push(LoopTargets {
            break_label: exit_label,
            continue_label: latch_label,
        });
        self.lower_stmts(body)?;
        self.loops.pop();

        let latch_steps = if has_continue {
            self.emit_flush_steps()?;
            0u8
        } else {
            self.take_pending_u8()?
        };
        self.bind_label(latch_label)?;
        let body_pc = self.labels[body_label].bound_pc?;
        if body_pc > MAX_BC_OPS {
            return None;
        }
        let target_i32 = body_pc as i32;
        let step_op = if inclusive {
            OpCode::ForRangeStepIncl
        } else {
            OpCode::ForRangeStepExcl
        };
        self.emit(
            step_op,
            iter_slot,
            end_reg,
            latch_steps,
            target_i32,
            DUMMY_SPAN,
        )?;
        self.bind_label(exit_label)?;
        Some(())
    }

    fn finish(self) -> Option<RegProgram> {
        if self.labels.iter().any(|l| l.bound_pc.is_none()) {
            return None;
        }
        Some(RegProgram {
            ops: self.ops.into_boxed_slice(),
            meta: self.meta.into_boxed_slice(),
            consts: self.consts.into_boxed_slice(),
            num_regs: self.max_regs,
            has_self_call: self.has_self_call,
        })
    }
}

const fn invert_cmp(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Eq => CmpOp::Ne,
        CmpOp::Ne => CmpOp::Eq,
        CmpOp::Lt => CmpOp::Ge,
        CmpOp::Gt => CmpOp::Le,
        CmpOp::Le => CmpOp::Gt,
        CmpOp::Ge => CmpOp::Lt,
    }
}

const fn swap_cmp(op: CmpOp) -> CmpOp {
    match op {
        CmpOp::Eq => CmpOp::Eq,
        CmpOp::Ne => CmpOp::Ne,
        CmpOp::Lt => CmpOp::Gt,
        CmpOp::Gt => CmpOp::Lt,
        CmpOp::Le => CmpOp::Ge,
        CmpOp::Ge => CmpOp::Le,
    }
}

fn op_has_self_call(op: &FastOp) -> bool {
    match op {
        FastOp::Const(_) | FastOp::Slot(_) | FastOp::SelfField(_) => false,
        FastOp::Expr(inner) => match inner.as_ref() {
            FastIntExpr::SelfCall1 { .. }
            | FastIntExpr::SelfCall1SlotAdd { .. }
            | FastIntExpr::SelfCall1SlotSub { .. }
            | FastIntExpr::SelfCall { .. } => true,
            FastIntExpr::Neg(a, _) | FastIntExpr::BitNot(a) => op_has_self_call(a),
            FastIntExpr::BinOp { left, right, .. } => {
                op_has_self_call(left) || op_has_self_call(right)
            }
        },
    }
}

fn bool_has_self_call(expr: &FastBoolExpr) -> bool {
    match expr {
        FastBoolExpr::Const(_) => false,
        FastBoolExpr::Not(inner) => bool_has_self_call(inner),
        FastBoolExpr::And(l, r) | FastBoolExpr::Or(l, r) => {
            bool_has_self_call(l) || bool_has_self_call(r)
        }
        FastBoolExpr::Cmp { left, right, .. } => op_has_self_call(left) || op_has_self_call(right),
    }
}

fn stmts_always_terminate(stmts: &[FastStmt]) -> bool {
    let Some(last) = stmts.last() else {
        return false;
    };
    match last {
        FastStmt::Return(_) | FastStmt::Break | FastStmt::Continue => true,
        FastStmt::If {
            then_body,
            else_ifs,
            else_body,
            ..
        } => {
            !else_body.is_empty()
                && stmts_always_terminate(then_body)
                && else_ifs.iter().all(|(_, b)| stmts_always_terminate(b))
                && stmts_always_terminate(else_body)
        }
        _ => false,
    }
}

fn stmts_have_continue_for_current_loop(stmts: &[FastStmt]) -> bool {
    for s in stmts {
        match s {
            FastStmt::Continue => return true,
            FastStmt::If {
                then_body,
                else_ifs,
                else_body,
                ..
            } => {
                if stmts_have_continue_for_current_loop(then_body)
                    || else_ifs
                        .iter()
                        .any(|(_, b)| stmts_have_continue_for_current_loop(b))
                    || stmts_have_continue_for_current_loop(else_body)
                {
                    return true;
                }
            }
            FastStmt::While { .. }
            | FastStmt::ForRange { .. }
            | FastStmt::Loop { .. }
            | FastStmt::SetSlot { .. }
            | FastStmt::CompoundSlot { .. }
            | FastStmt::SetSelfField { .. }
            | FastStmt::Return(_)
            | FastStmt::DiscardExpr(_)
            | FastStmt::Break => {}
        }
    }
    false
}

/// Compiles a pure-integer function body into a flat [`RegProgram`].
pub(in super::super) fn compile_int_fn(num_slots: u8, body: &[FastStmt]) -> Option<RegProgram> {
    let mut b = BcBuilder::new(num_slots)?;
    b.lower_stmts(body)?;
    let d = b.take_pending_i32();
    b.emit(OpCode::EndBlock, 0, 0, 0, d, DUMMY_SPAN)?;
    b.finish()
}

/// Compiles an outer `doomscroll` loop (`cond` + `body`) into a flat [`RegProgram`].
pub(in super::super) fn compile_while_loop(
    num_slots: u8,
    cond: &FastBoolExpr,
    body: &[FastStmt],
) -> Option<RegProgram> {
    let mut b = BcBuilder::new(num_slots)?;
    let head_label = b.new_label();
    let exit_label = b.new_label();
    b.bind_label(head_label)?;
    b.lower_bool_jump(cond, false, exit_label)?;
    b.loops.push(LoopTargets {
        break_label: exit_label,
        continue_label: head_label,
    });
    b.lower_stmts(body)?;
    b.loops.pop();
    if !stmts_always_terminate(body) {
        let d = b.take_pending_u8()?;
        b.emit_jmp_to(head_label, d)?;
    } else {
        b.pending_steps = 0;
    }
    b.bind_label(exit_label)?;
    let d = b.take_pending_i32();
    b.emit(OpCode::EndBlock, 0, 0, 0, d, DUMMY_SPAN)?;
    b.finish()
}

/// Compiles an outer `grind` range loop (`iter_slot` in `s..e` / `s..=e`) into a flat [`RegProgram`].
pub(in super::super) fn compile_for_loop(
    num_slots: u8,
    iter_slot: u8,
    inclusive: bool,
    body: &[FastStmt],
) -> Option<(RegProgram, u8)> {
    let mut b = BcBuilder::new(num_slots)?;
    let end_reg = b.alloc_scoped()?;
    b.emit_for_loop_core(iter_slot, end_reg, inclusive, body)?;
    let d = b.take_pending_i32();
    b.emit(OpCode::EndBlock, 0, 0, 0, d, DUMMY_SPAN)?;
    let prog = b.finish()?;
    Some((prog, end_reg))
}
