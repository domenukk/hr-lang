//! Statement, control-flow, and `vibe_check` pattern lowering into MIR basic blocks.

use alloc::{collections::BTreeSet, format, string::ToString, vec, vec::Vec};

use super::{
    coerce_const_to_ty,
    idents::{collect_mentioned_idents_in_expr, collect_mentioned_idents_in_stmts},
    FnLower, LocalDropState, LoopCtx,
};
use crate::{
    ast::{types::HrType, BinOp, Expr, MatchArm, Pattern, Stmt},
    mir::{
        LocalId, MirConst, MirOperand, MirPlace, MirProjection, MirRvalue, MirStmt, MirTerminator,
    },
};

impl<'a> FnLower<'a> {
    pub(super) fn lower_stmts(&mut self, stmts: &[Stmt]) -> (MirOperand, HrType) {
        let mut last = (MirOperand::Const(MirConst::Unit), HrType::Void);
        let total = stmts.len();
        for (idx, stmt) in stmts.iter().enumerate() {
            if self.terminated {
                break;
            }
            let (op, ty) = self.lower_stmt(stmt);
            if idx + 1 < total {
                if let Stmt::ExprStmt { expr, .. } = stmt {
                    self.drop_discarded_crashout_rvalue(expr, &op, &ty);
                }
            }
            last = (op, ty);
        }
        last
    }

    fn drop_discarded_crashout_rvalue(&mut self, expr: &Expr, op: &MirOperand, ty: &HrType) {
        let produces_temp = matches!(
            expr,
            Expr::Call { .. }
                | Expr::MethodCall { .. }
                | Expr::StructLit { .. }
                | Expr::TryPropagate { .. }
                | Expr::Loot { .. }
                | Expr::Rebound { .. }
                | Expr::IfExpr { .. }
                | Expr::MatchExpr { .. }
        );
        if !produces_temp {
            return;
        }
        let Some(drop_fn) = self.meta.drop_fn_for(ty) else {
            return;
        };
        if drop_fn == self.name.as_str() {
            return;
        }
        let local = match op {
            MirOperand::Copy(p) | MirOperand::Move(p) if p.projections.is_empty() => {
                // Only drop anonymous temporaries (never named variables owned by a scope).
                if self.locals.get(p.local.0).is_some_and(|l| l.name.is_none()) {
                    p.local
                } else {
                    return;
                }
            }
            _ => return,
        };
        self.emit(MirStmt::Drop { local, drop_fn });
    }

    pub(super) fn lower_stmt(&mut self, stmt: &Stmt) -> (MirOperand, HrType) {
        self.maybe_emit_slob();
        match stmt {
            Stmt::VarDecl {
                name,
                ty,
                value,
                is_mutable,
                ..
            } => {
                let expected_ty = ty.as_ref().map(|t| self.meta.resolve_alias(t.clone()));
                let (val_op, val_ty) = self.lower_expr_with_expected(value, expected_ty.as_ref());
                self.mark_moved_operand(&val_op);
                let target_ty = match expected_ty {
                    Some(t) => t,
                    None => val_ty.clone(),
                };
                let coerced = self.coerce_operand_to_ty(val_op, &val_ty, &target_ty);
                let loc = self.alloc_named(name, target_ty.clone(), *is_mutable);
                if matches!(target_ty, HrType::SizedInt(_)) && target_ty != val_ty {
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(loc),
                        rvalue: MirRvalue::Cast {
                            operand: coerced,
                            from_ty: val_ty,
                            to_ty: target_ty,
                        },
                    });
                } else {
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(loc),
                        rvalue: MirRvalue::Use(coerced),
                    });
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::ConstDecl {
                name, ty, value, ..
            } => {
                let resolved = self.meta.resolve_alias(ty.clone());
                let (val_op, val_ty) = self.lower_expr_with_expected(value, Some(&resolved));
                let coerced = self.coerce_operand_to_ty(val_op, &val_ty, &resolved);
                let loc = self.alloc_named(name, resolved, false);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(loc),
                    rvalue: MirRvalue::Use(coerced),
                });
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::Destructure {
                pattern,
                ty,
                value,
                is_mutable,
                span,
            } => {
                let desugared =
                    crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span);
                self.lower_stmts(&desugared)
            }
            Stmt::Assignment { target, value, .. } => {
                let expected_ty = match target.as_ref() {
                    Expr::Ident { name, .. } => self
                        .lookup_var(name)
                        .map(|loc| self.locals[loc.0].ty.clone()),
                    _ => None,
                };
                let (val_op, val_ty) = self.lower_expr_with_expected(value, expected_ty.as_ref());
                if let Some((place, place_ty)) = self.lower_place(target) {
                    let is_self_assign = place.projections.is_empty()
                        && matches!(
                            &val_op,
                            MirOperand::Copy(src) | MirOperand::Move(src)
                                if src.projections.is_empty() && src.local == place.local
                        );
                    if is_self_assign {
                        return (MirOperand::Const(MirConst::Unit), HrType::Void);
                    }
                    let coerced = self.coerce_operand_to_ty(val_op, &val_ty, &place_ty);
                    let needs_displaced_drop = place.projections.is_empty()
                        && self
                            .locals
                            .get(place.local.0)
                            .and_then(|l| l.drop_fn.as_deref())
                            .is_some_and(|dfn| dfn != self.name.as_str());
                    if needs_displaced_drop {
                        self.mark_moved_operand(&coerced);
                        let rhs_tmp = self.alloc_temp(place_ty);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(rhs_tmp),
                            rvalue: MirRvalue::Use(coerced),
                        });
                        self.emit_drop_if_live(place.local);
                        let target_local = place.local;
                        self.emit(MirStmt::Assign {
                            place,
                            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(rhs_tmp))),
                        });
                        self.clear_moved_local(target_local);
                    } else {
                        self.mark_moved_operand(&coerced);
                        if place.projections.is_empty() {
                            self.clear_moved_local(place.local);
                        }
                        if matches!(place_ty, HrType::SizedInt(_)) && place_ty != val_ty {
                            self.emit(MirStmt::Assign {
                                place,
                                rvalue: MirRvalue::Cast {
                                    operand: coerced,
                                    from_ty: val_ty,
                                    to_ty: place_ty,
                                },
                            });
                        } else {
                            self.emit(MirStmt::Assign {
                                place,
                                rvalue: MirRvalue::Use(coerced),
                            });
                        }
                    }
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::ExprStmt { expr, .. } => self.lower_expr(expr),
            Stmt::Print { expr, .. } => {
                let (op, ty) = self.lower_expr(expr);
                self.emit(MirStmt::Print {
                    operand: op,
                    ty,
                    stderr: false,
                });
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::PrintErr { expr, .. } => {
                let (op, ty) = self.lower_expr(expr);
                self.emit(MirStmt::Print {
                    operand: op,
                    ty,
                    stderr: true,
                });
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::Return { value, .. } => {
                if let Some(expr) = value {
                    let expected_ret = self.ret_ty.clone();
                    let (op, ty) = self.lower_expr_with_expected(expr, Some(&expected_ret));
                    self.mark_moved_operand(&op);
                    let coerced = self.coerce_operand_to_ty(op, &ty, &expected_ret);
                    if matches!(expected_ret, HrType::SizedInt(_)) && expected_ret != ty {
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(LocalId(0)),
                            rvalue: MirRvalue::Cast {
                                operand: coerced,
                                from_ty: ty,
                                to_ty: expected_ret,
                            },
                        });
                    } else {
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(LocalId(0)),
                            rvalue: MirRvalue::Use(coerced),
                        });
                    }
                }
                self.emit_drops_down_to(0);
                self.terminate(MirTerminator::Return);
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                self.lower_if_chain(
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body.as_deref(),
                    None,
                    None,
                );
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::While {
                condition, body, ..
            } => {
                let pre_loop_len = self.drop_states.len();
                if self.has_any_drop_flag() {
                    let mut mentioned = BTreeSet::new();
                    collect_mentioned_idents_in_expr(condition, &mut mentioned);
                    collect_mentioned_idents_in_stmts(body, &mut mentioned);
                    self.promote_loop_crashout_locals(pre_loop_len, &mentioned);
                }
                let cond_bb = self.new_block();
                let body_bb = self.new_block();
                let exit_bb = self.new_block();
                self.terminate(MirTerminator::Goto(cond_bb));
                self.switch_to(cond_bb);
                let (cond_op, _) = self.lower_expr(condition);
                let header_states = self.drop_states[..pre_loop_len].to_vec();
                self.terminate(MirTerminator::SwitchInt {
                    discr: cond_op,
                    targets: vec![(0, exit_bb)],
                    otherwise: body_bb,
                });
                self.switch_to(body_bb);
                let scope_depth = self.scopes.len();
                self.loops.push(LoopCtx {
                    break_bb: exit_bb,
                    continue_bb: cond_bb,
                    scope_depth,
                    break_dest: None,
                    pre_loop_len,
                    break_states: None,
                });
                self.push_scope();
                self.lower_stmts(body);
                self.pop_scope();
                let popped = self.loops.pop();
                self.terminate(MirTerminator::Goto(cond_bb));
                self.switch_to(exit_bb);
                let mut exit_states = Some(header_states);
                if let Some(bs) = popped.and_then(|lctx| lctx.break_states) {
                    Self::join_drop_states_into(&mut exit_states, &bs, pre_loop_len);
                }
                if let Some(st) = exit_states {
                    self.drop_states[..pre_loop_len].copy_from_slice(&st);
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::Loop { body, .. } => {
                let pre_loop_len = self.drop_states.len();
                if self.has_any_drop_flag() {
                    let mut mentioned = BTreeSet::new();
                    collect_mentioned_idents_in_stmts(body, &mut mentioned);
                    self.promote_loop_crashout_locals(pre_loop_len, &mentioned);
                }
                let header_states = self.drop_states[..pre_loop_len].to_vec();
                let body_bb = self.new_block();
                let exit_bb = self.new_block();
                self.terminate(MirTerminator::Goto(body_bb));
                self.switch_to(body_bb);
                let scope_depth = self.scopes.len();
                self.loops.push(LoopCtx {
                    break_bb: exit_bb,
                    continue_bb: body_bb,
                    scope_depth,
                    break_dest: None,
                    pre_loop_len,
                    break_states: None,
                });
                self.push_scope();
                self.lower_stmts(body);
                self.pop_scope();
                let popped = self.loops.pop();
                self.terminate(MirTerminator::Goto(body_bb));
                self.switch_to(exit_bb);
                if let Some(bs) = popped.and_then(|lctx| lctx.break_states) {
                    self.drop_states[..pre_loop_len].copy_from_slice(&bs);
                } else {
                    self.drop_states[..pre_loop_len].copy_from_slice(&header_states);
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                let range_parts = match iterable {
                    Expr::Range { start, end, .. } => Some((start, end, false)),
                    Expr::RangeInclusive { start, end, .. } => Some((start, end, true)),
                    _ => None,
                };
                if let Some((start, end, inclusive)) = range_parts {
                    let (start_op, raw_start_ty) = self.lower_expr(start);
                    let (end_op, raw_end_ty) = self.lower_expr(end);
                    let iter_ty = if matches!(raw_start_ty, HrType::SizedInt(_)) {
                        raw_start_ty
                    } else if matches!(raw_end_ty, HrType::SizedInt(_)) {
                        raw_end_ty
                    } else {
                        raw_start_ty
                    };
                    let start_coerced = coerce_const_to_ty(start_op, &iter_ty);
                    let end_coerced = coerce_const_to_ty(end_op, &iter_ty);
                    self.push_scope();
                    let iter_loc = self.alloc_named(variable, iter_ty.clone(), true);
                    let end_loc = self.alloc_temp(iter_ty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(iter_loc),
                        rvalue: MirRvalue::Use(start_coerced),
                    });
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(end_loc),
                        rvalue: MirRvalue::Use(end_coerced),
                    });
                    let body_bb = self.new_block();
                    let step_bb = self.new_block();
                    let exit_bb = self.new_block();
                    let pre_loop_len = self.drop_states.len();
                    if self.has_any_drop_flag() {
                        let mut mentioned = BTreeSet::new();
                        collect_mentioned_idents_in_stmts(body, &mut mentioned);
                        self.promote_loop_crashout_locals(pre_loop_len, &mentioned);
                    }
                    let header_states = self.drop_states[..pre_loop_len].to_vec();
                    let popped_loop;
                    if inclusive {
                        // Pre-check `start <= end` once; latch tests `iter == end` before increment
                        // so full-range inclusive loops (e.g. `0u8..=255u8`, `0i8..=127i8`) never wrap.
                        let enter_cmp = self.alloc_temp(HrType::Bool);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(enter_cmp),
                            rvalue: MirRvalue::BinaryOp {
                                op: BinOp::Le,
                                lhs: MirOperand::Copy(MirPlace::local(iter_loc)),
                                rhs: MirOperand::Copy(MirPlace::local(end_loc)),
                                ty: iter_ty.clone(),
                            },
                        });
                        self.terminate(MirTerminator::SwitchInt {
                            discr: MirOperand::Copy(MirPlace::local(enter_cmp)),
                            targets: vec![(0, exit_bb)],
                            otherwise: body_bb,
                        });
                        self.switch_to(body_bb);
                        let scope_depth = self.scopes.len();
                        self.loops.push(LoopCtx {
                            break_bb: exit_bb,
                            continue_bb: step_bb,
                            scope_depth,
                            break_dest: None,
                            pre_loop_len,
                            break_states: None,
                        });
                        self.push_scope();
                        self.lower_stmts(body);
                        self.pop_scope();
                        popped_loop = self.loops.pop();
                        self.terminate(MirTerminator::Goto(step_bb));
                        self.switch_to(step_bb);
                        let inc_bb = self.new_block();
                        let done_cmp = self.alloc_temp(HrType::Bool);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(done_cmp),
                            rvalue: MirRvalue::BinaryOp {
                                op: BinOp::Eq,
                                lhs: MirOperand::Copy(MirPlace::local(iter_loc)),
                                rhs: MirOperand::Copy(MirPlace::local(end_loc)),
                                ty: iter_ty.clone(),
                            },
                        });
                        self.terminate(MirTerminator::SwitchInt {
                            discr: MirOperand::Copy(MirPlace::local(done_cmp)),
                            targets: vec![(0, inc_bb)],
                            otherwise: exit_bb,
                        });
                        self.switch_to(inc_bb);
                        let one = coerce_const_to_ty(MirOperand::Const(MirConst::Int(1)), &iter_ty);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(iter_loc),
                            rvalue: MirRvalue::BinaryOp {
                                op: BinOp::Add,
                                lhs: MirOperand::Copy(MirPlace::local(iter_loc)),
                                rhs: one,
                                ty: iter_ty,
                            },
                        });
                        self.terminate(MirTerminator::Goto(body_bb));
                    } else {
                        let cond_bb = self.new_block();
                        self.terminate(MirTerminator::Goto(cond_bb));
                        self.switch_to(cond_bb);
                        let cmp_tmp = self.alloc_temp(HrType::Bool);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(cmp_tmp),
                            rvalue: MirRvalue::BinaryOp {
                                op: BinOp::Lt,
                                lhs: MirOperand::Copy(MirPlace::local(iter_loc)),
                                rhs: MirOperand::Copy(MirPlace::local(end_loc)),
                                ty: iter_ty.clone(),
                            },
                        });
                        self.terminate(MirTerminator::SwitchInt {
                            discr: MirOperand::Copy(MirPlace::local(cmp_tmp)),
                            targets: vec![(0, exit_bb)],
                            otherwise: body_bb,
                        });
                        self.switch_to(body_bb);
                        let scope_depth = self.scopes.len();
                        self.loops.push(LoopCtx {
                            break_bb: exit_bb,
                            continue_bb: step_bb,
                            scope_depth,
                            break_dest: None,
                            pre_loop_len,
                            break_states: None,
                        });
                        self.push_scope();
                        self.lower_stmts(body);
                        self.pop_scope();
                        popped_loop = self.loops.pop();
                        self.terminate(MirTerminator::Goto(step_bb));
                        self.switch_to(step_bb);
                        let one = coerce_const_to_ty(MirOperand::Const(MirConst::Int(1)), &iter_ty);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(iter_loc),
                            rvalue: MirRvalue::BinaryOp {
                                op: BinOp::Add,
                                lhs: MirOperand::Copy(MirPlace::local(iter_loc)),
                                rhs: one,
                                ty: iter_ty,
                            },
                        });
                        self.terminate(MirTerminator::Goto(cond_bb));
                    }
                    self.switch_to(exit_bb);
                    let mut exit_states = Some(header_states);
                    if let Some(bs) = popped_loop.and_then(|lctx| lctx.break_states) {
                        Self::join_drop_states_into(&mut exit_states, &bs, pre_loop_len);
                    }
                    if let Some(st) = exit_states {
                        self.drop_states[..pre_loop_len].copy_from_slice(&st);
                    }
                    self.pop_scope();
                } else {
                    let (raw_iter_op, raw_iter_ty) = self.lower_expr(iterable);
                    if let HrType::Array(inner) = raw_iter_ty.clone() {
                        let coll_op = raw_iter_op;
                        let coll_ty = raw_iter_ty;
                        let elem_ty = *inner;
                        self.push_scope();
                        let coll_loc = self.alloc_temp(coll_ty);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(coll_loc),
                            rvalue: MirRvalue::Use(coll_op),
                        });
                        let len_loc = self.alloc_temp(HrType::Int);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(len_loc),
                            rvalue: MirRvalue::Len(MirOperand::Copy(MirPlace::local(coll_loc))),
                        });
                        let idx_loc = self.alloc_temp(HrType::Int);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(idx_loc),
                            rvalue: MirRvalue::Use(MirOperand::Const(MirConst::Int(0))),
                        });
                        let cond_bb = self.new_block();
                        let body_bb = self.new_block();
                        let step_bb = self.new_block();
                        let exit_bb = self.new_block();
                        let pre_loop_len = self.drop_states.len();
                        if self.has_any_drop_flag() {
                            let mut mentioned = BTreeSet::new();
                            collect_mentioned_idents_in_stmts(body, &mut mentioned);
                            self.promote_loop_crashout_locals(pre_loop_len, &mentioned);
                        }
                        let header_states = self.drop_states[..pre_loop_len].to_vec();
                        self.terminate(MirTerminator::Goto(cond_bb));
                        self.switch_to(cond_bb);
                        let cmp_tmp = self.alloc_temp(HrType::Bool);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(cmp_tmp),
                            rvalue: MirRvalue::BinaryOp {
                                op: BinOp::Lt,
                                lhs: MirOperand::Copy(MirPlace::local(idx_loc)),
                                rhs: MirOperand::Copy(MirPlace::local(len_loc)),
                                ty: HrType::Int,
                            },
                        });
                        self.terminate(MirTerminator::SwitchInt {
                            discr: MirOperand::Copy(MirPlace::local(cmp_tmp)),
                            targets: vec![(0, exit_bb)],
                            otherwise: body_bb,
                        });
                        self.switch_to(body_bb);
                        let scope_depth = self.scopes.len();
                        self.loops.push(LoopCtx {
                            break_bb: exit_bb,
                            continue_bb: step_bb,
                            scope_depth,
                            break_dest: None,
                            pre_loop_len,
                            break_states: None,
                        });
                        self.push_scope();
                        let elem_loc = self.alloc_named(variable, elem_ty, false);
                        let elem_place = MirPlace {
                            local: coll_loc,
                            projections: vec![MirProjection::Index(idx_loc)],
                        };
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(elem_loc),
                            rvalue: MirRvalue::Use(MirOperand::Copy(elem_place)),
                        });
                        self.lower_stmts(body);
                        self.pop_scope();
                        let popped_loop = self.loops.pop();
                        self.terminate(MirTerminator::Goto(step_bb));
                        self.switch_to(step_bb);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(idx_loc),
                            rvalue: MirRvalue::BinaryOp {
                                op: BinOp::Add,
                                lhs: MirOperand::Copy(MirPlace::local(idx_loc)),
                                rhs: MirOperand::Const(MirConst::Int(1)),
                                ty: HrType::Int,
                            },
                        });
                        self.terminate(MirTerminator::Goto(cond_bb));
                        self.switch_to(exit_bb);
                        let mut exit_states = Some(header_states);
                        if let Some(bs) = popped_loop.and_then(|lctx| lctx.break_states) {
                            Self::join_drop_states_into(&mut exit_states, &bs, pre_loop_len);
                        }
                        if let Some(st) = exit_states {
                            self.drop_states[..pre_loop_len].copy_from_slice(&st);
                        }
                        self.pop_scope();
                    }
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::Break { value, .. } => {
                let break_val = value.as_ref().map(|e| self.lower_expr(e).0);
                if let Some(lctx) = self.loops.last() {
                    let target = lctx.break_bb;
                    let depth = lctx.scope_depth;
                    let dest = lctx.break_dest;
                    let pre_loop_len = lctx.pre_loop_len;
                    if let (Some(d), Some(v)) = (dest, break_val) {
                        self.mark_moved_operand(&v);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(d),
                            rvalue: MirRvalue::Use(v),
                        });
                    }
                    self.emit_drops_down_to(depth);
                    if let Some(cur_loop) = self.loops.last_mut() {
                        Self::join_drop_states_into(
                            &mut cur_loop.break_states,
                            &self.drop_states,
                            pre_loop_len,
                        );
                    }
                    self.terminate(MirTerminator::Goto(target));
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::Continue { .. } => {
                if let Some(lctx) = self.loops.last() {
                    let target = lctx.continue_bb;
                    let depth = lctx.scope_depth;
                    self.emit_drops_down_to(depth);
                    self.terminate(MirTerminator::Goto(target));
                }
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::Block { stmts, .. } => {
                self.push_scope();
                let res = self.lower_stmts(stmts);
                self.pop_scope();
                res
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                self.lower_match(scrutinee, arms, None, None);
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
            Stmt::ReadIn { .. } | Stmt::Ghosted { .. } => {
                (MirOperand::Const(MirConst::Unit), HrType::Void)
            }
        }
    }

    pub(super) fn lower_if_chain(
        &mut self,
        cond: &Expr,
        then_body: &[Stmt],
        else_ifs: &[(Expr, Vec<Stmt>)],
        else_body: Option<&[Stmt]>,
        dest: Option<LocalId>,
        expected_ty: Option<&HrType>,
    ) -> HrType {
        let merge_bb = self.new_block();
        let then_bb = self.new_block();
        let mut next_bb = self.new_block();
        let (c_op, _) = self.lower_expr(cond);
        self.terminate(MirTerminator::SwitchInt {
            discr: c_op,
            targets: vec![(0, next_bb)],
            otherwise: then_bb,
        });

        let mut running_else_states = self.drop_states.clone();
        let pre_len = running_else_states.len();
        let mut merged_states: Option<Vec<LocalDropState>> = None;

        self.switch_to(then_bb);
        self.push_scope();
        let (t_op, mut out_ty) = self.lower_stmts(then_body);
        if let Some(d) = dest {
            if !self.terminated {
                self.mark_moved_operand(&t_op);
                let coerced = match expected_ty {
                    Some(exp) => self.coerce_operand_to_ty(t_op, &out_ty, exp),
                    None => t_op,
                };
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(d),
                    rvalue: MirRvalue::Use(coerced),
                });
            }
        }
        self.pop_scope();
        if !self.terminated {
            Self::join_drop_states_into(&mut merged_states, &self.drop_states, pre_len);
        }
        self.terminate(MirTerminator::Goto(merge_bb));
        self.drop_states[..pre_len].copy_from_slice(&running_else_states);

        for (ei_cond, ei_body) in else_ifs {
            self.switch_to(next_bb);
            let ei_then = self.new_block();
            next_bb = self.new_block();
            let (eic_op, _) = self.lower_expr(ei_cond);
            running_else_states.copy_from_slice(&self.drop_states[..pre_len]);
            self.terminate(MirTerminator::SwitchInt {
                discr: eic_op,
                targets: vec![(0, next_bb)],
                otherwise: ei_then,
            });
            self.switch_to(ei_then);
            self.push_scope();
            let (ei_op, ei_ty) = self.lower_stmts(ei_body);
            if out_ty == HrType::Void {
                out_ty = ei_ty.clone();
            }
            if let Some(d) = dest {
                if !self.terminated {
                    self.mark_moved_operand(&ei_op);
                    let coerced = match expected_ty {
                        Some(exp) => self.coerce_operand_to_ty(ei_op, &ei_ty, exp),
                        None => ei_op,
                    };
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(d),
                        rvalue: MirRvalue::Use(coerced),
                    });
                }
            }
            self.pop_scope();
            if !self.terminated {
                Self::join_drop_states_into(&mut merged_states, &self.drop_states, pre_len);
            }
            self.terminate(MirTerminator::Goto(merge_bb));
            self.drop_states[..pre_len].copy_from_slice(&running_else_states);
        }

        self.switch_to(next_bb);
        if let Some(eb) = else_body {
            self.push_scope();
            let (e_op, e_ty) = self.lower_stmts(eb);
            if out_ty == HrType::Void {
                out_ty = e_ty.clone();
            }
            if let Some(d) = dest {
                if !self.terminated {
                    self.mark_moved_operand(&e_op);
                    let coerced = match expected_ty {
                        Some(exp) => self.coerce_operand_to_ty(e_op, &e_ty, exp),
                        None => e_op,
                    };
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(d),
                        rvalue: MirRvalue::Use(coerced),
                    });
                }
            }
            self.pop_scope();
        }
        if !self.terminated {
            Self::join_drop_states_into(&mut merged_states, &self.drop_states, pre_len);
        }
        self.terminate(MirTerminator::Goto(merge_bb));
        self.switch_to(merge_bb);
        if let Some(acc) = merged_states {
            self.drop_states[..pre_len].copy_from_slice(&acc);
        } else {
            self.drop_states[..pre_len].copy_from_slice(&running_else_states);
        }
        match expected_ty {
            Some(exp) => exp.clone(),
            None => out_ty,
        }
    }

    pub(super) fn lower_match(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
        dest: Option<LocalId>,
        expected_ty: Option<&HrType>,
    ) -> HrType {
        let (s_op, s_ty) = self.lower_expr(scrutinee);
        let scrut_origin = match &s_op {
            MirOperand::Copy(p) | MirOperand::Move(p) if p.projections.is_empty() => Some(p.local),
            _ => None,
        };
        let scrut_loc = self.alloc_temp(s_ty.clone());
        self.emit(MirStmt::Assign {
            place: MirPlace::local(scrut_loc),
            rvalue: MirRvalue::Use(s_op),
        });
        let merge_bb = self.new_block();
        let mut out_ty = HrType::Void;
        let pre_states = self.drop_states.clone();
        let pre_len = pre_states.len();
        let mut merged_states: Option<Vec<LocalDropState>> = None;
        let mut has_irrefutable_arm = false;

        for arm in arms {
            let arm_bb = self.new_block();
            let fail_bb = self.new_block();
            match &arm.pattern {
                Pattern::Wildcard => {
                    has_irrefutable_arm = true;
                    self.terminate(MirTerminator::Goto(arm_bb));
                }
                Pattern::Ident(name) => {
                    if let Some((_, _, tag, 0)) =
                        self.meta.find_variant(core::slice::from_ref(name))
                    {
                        let discr_tmp = self.alloc_temp(HrType::Int);
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(discr_tmp),
                            rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                                scrut_loc,
                            ))),
                        });
                        self.terminate(MirTerminator::SwitchInt {
                            discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                            targets: vec![(i64::from(tag), arm_bb)],
                            otherwise: fail_bb,
                        });
                    } else {
                        has_irrefutable_arm = true;
                        self.terminate(MirTerminator::Goto(arm_bb));
                    }
                }
                Pattern::Literal(lit_expr) => {
                    let (lit_op, _) = self.lower_expr(lit_expr);
                    let cmp_tmp = self.alloc_temp(HrType::Bool);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(cmp_tmp),
                        rvalue: MirRvalue::BinaryOp {
                            op: BinOp::Eq,
                            lhs: MirOperand::Copy(MirPlace::local(scrut_loc)),
                            rhs: coerce_const_to_ty(lit_op, &s_ty),
                            ty: s_ty.clone(),
                        },
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(cmp_tmp)),
                        targets: vec![(0, fail_bb)],
                        otherwise: arm_bb,
                    });
                }
                Pattern::None | Pattern::Some(..) | Pattern::Ok(..) | Pattern::Err(..) => {
                    let expected_tag = match &arm.pattern {
                        Pattern::None => 0i64,
                        Pattern::Some(..) => 1i64,
                        Pattern::Ok(..) => 1i64,
                        Pattern::Err(..) => 0i64,
                        _ => 0i64,
                    };
                    let discr_tmp = self.alloc_temp(HrType::Int);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(discr_tmp),
                        rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                            scrut_loc,
                        ))),
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                        targets: vec![(expected_tag, arm_bb)],
                        otherwise: fail_bb,
                    });
                }
                Pattern::Variant { path, .. } => {
                    let expected_tag = match self.meta.find_variant(path) {
                        Some((_, _, tag, _)) => i64::from(tag),
                        None => 0,
                    };
                    let discr_tmp = self.alloc_temp(HrType::Int);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(discr_tmp),
                        rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                            scrut_loc,
                        ))),
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                        targets: vec![(expected_tag, arm_bb)],
                        otherwise: fail_bb,
                    });
                }
                Pattern::Tuple(elems) => {
                    let elem_tys: Vec<HrType> = match &s_ty {
                        HrType::Tuple(ts) => ts.clone(),
                        _ => Vec::new(),
                    };
                    let mut all_irref = true;
                    for (i, sub_pat) in elems.iter().enumerate() {
                        if matches!(sub_pat, Pattern::Wildcard) {
                            continue;
                        }
                        if matches!(sub_pat, Pattern::Ident(n) if self.meta.find_variant(core::slice::from_ref(n)).is_none())
                        {
                            continue;
                        }
                        all_irref = false;
                        let ety = match elem_tys.get(i) {
                            Some(t) => t.clone(),
                            None => HrType::Int,
                        };
                        let field_tmp = self.alloc_temp(ety.clone());
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(field_tmp),
                            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                                local: scrut_loc,
                                projections: vec![MirProjection::Field(i, format!("{i}"))],
                            })),
                        });
                        let next_bb = self.new_block();
                        self.lower_refutable_subpattern_test(
                            sub_pat, field_tmp, &ety, next_bb, fail_bb,
                        );
                        self.switch_to(next_bb);
                    }
                    if all_irref {
                        has_irrefutable_arm = true;
                    }
                    self.terminate(MirTerminator::Goto(arm_bb));
                }
                Pattern::Struct { path, fields, .. } => {
                    let sname = path.join("::");
                    let schema = self.meta.structs.get(&sname).cloned();
                    let mut all_irref = true;
                    for (fname, sub_pat) in fields {
                        if matches!(sub_pat, Pattern::Wildcard) {
                            continue;
                        }
                        if matches!(sub_pat, Pattern::Ident(n) if self.meta.find_variant(core::slice::from_ref(n)).is_none())
                        {
                            continue;
                        }
                        all_irref = false;
                        let (fidx, fty) = match schema
                            .as_ref()
                            .and_then(|fs| fs.iter().enumerate().find(|(_, (n, _))| n == fname))
                        {
                            Some((idx, (_, ty))) => (idx, ty.clone()),
                            None => (0, HrType::Int),
                        };
                        let field_tmp = self.alloc_temp(fty.clone());
                        self.emit(MirStmt::Assign {
                            place: MirPlace::local(field_tmp),
                            rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                                local: scrut_loc,
                                projections: vec![MirProjection::Field(fidx, fname.clone())],
                            })),
                        });
                        let next_bb = self.new_block();
                        self.lower_refutable_subpattern_test(
                            sub_pat, field_tmp, &fty, next_bb, fail_bb,
                        );
                        self.switch_to(next_bb);
                    }
                    if all_irref {
                        has_irrefutable_arm = true;
                    }
                    self.terminate(MirTerminator::Goto(arm_bb));
                }
            }

            self.switch_to(arm_bb);
            self.push_scope();
            self.bind_pattern(&arm.pattern, scrut_loc, &s_ty, scrut_origin);
            let (a_op, a_ty) = self.lower_stmts(&arm.body);
            if out_ty == HrType::Void {
                out_ty = a_ty.clone();
            }
            if let Some(d) = dest {
                if !self.terminated {
                    self.mark_moved_operand(&a_op);
                    let coerced = match expected_ty {
                        Some(exp) => self.coerce_operand_to_ty(a_op, &a_ty, exp),
                        None => a_op,
                    };
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(d),
                        rvalue: MirRvalue::Use(coerced),
                    });
                }
            }
            self.pop_scope();
            if !self.terminated {
                Self::join_drop_states_into(&mut merged_states, &self.drop_states, pre_len);
            }
            self.terminate(MirTerminator::Goto(merge_bb));
            self.drop_states[..pre_len].copy_from_slice(&pre_states);
            self.switch_to(fail_bb);
        }
        if !has_irrefutable_arm {
            Self::join_drop_states_into(&mut merged_states, &pre_states, pre_len);
        }
        self.terminate(MirTerminator::Goto(merge_bb));
        self.switch_to(merge_bb);
        if let Some(acc) = merged_states {
            self.drop_states[..pre_len].copy_from_slice(&acc);
        } else {
            self.drop_states[..pre_len].copy_from_slice(&pre_states);
        }
        match expected_ty {
            Some(exp) => exp.clone(),
            None => out_ty,
        }
    }

    pub(super) fn bind_pattern(
        &mut self,
        pat: &Pattern,
        scrut_loc: LocalId,
        scrut_ty: &HrType,
        scrut_origin: Option<LocalId>,
    ) {
        match pat {
            Pattern::Ident(name) => {
                if self
                    .meta
                    .find_variant(core::slice::from_ref(name))
                    .is_none()
                {
                    if let Some(origin) = scrut_origin {
                        self.mark_moved_local(origin);
                    }
                    let loc = self.alloc_named(name, scrut_ty.clone(), false);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(loc),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace::local(scrut_loc))),
                    });
                }
            }
            Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
                let payload_ty = match scrut_ty {
                    HrType::Option(t) => (**t).clone(),
                    HrType::Result(ok, _) if matches!(pat, Pattern::Ok(..)) => (**ok).clone(),
                    HrType::Result(_, err) if matches!(pat, Pattern::Err(..)) => (**err).clone(),
                    _ => HrType::Int,
                };
                let tmp = self.alloc_temp(payload_ty.clone());
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(tmp),
                    rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                        local: scrut_loc,
                        projections: vec![MirProjection::Field(1, "payload".to_string())],
                    })),
                });
                self.bind_pattern(inner, tmp, &payload_ty, None);
            }
            Pattern::Variant { path, bindings } => {
                let field_tys = self.meta.find_variant_fields(path);
                for (i, b) in bindings.iter().enumerate() {
                    let fty = match field_tys.as_ref().and_then(|fs| fs.get(i)) {
                        Some(t) => self.meta.resolve_alias(t.clone()),
                        None => HrType::Int,
                    };
                    let tmp = self.alloc_temp(fty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                            local: scrut_loc,
                            projections: vec![MirProjection::Field(i + 1, format!("f{i}"))],
                        })),
                    });
                    self.bind_pattern(b, tmp, &fty, None);
                }
            }
            Pattern::Tuple(elems) => {
                for (i, b) in elems.iter().enumerate() {
                    let ety = match scrut_ty {
                        HrType::Tuple(ts) => match ts.get(i) {
                            Some(t) => t.clone(),
                            None => HrType::Int,
                        },
                        _ => HrType::Int,
                    };
                    let tmp = self.alloc_temp(ety.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                            local: scrut_loc,
                            projections: vec![MirProjection::Field(i, format!("{i}"))],
                        })),
                    });
                    self.bind_pattern(b, tmp, &ety, None);
                }
            }
            Pattern::Struct { path, fields, .. } => {
                let sname = path.join("::");
                let schema = self.meta.structs.get(&sname).cloned();
                for (fname, fpat) in fields {
                    let (fidx, fty) = match schema
                        .as_ref()
                        .and_then(|fs| fs.iter().enumerate().find(|(_, (n, _))| n == fname))
                    {
                        Some((idx, (_, ty))) => (idx, ty.clone()),
                        None => (0, HrType::Int),
                    };
                    let tmp = self.alloc_temp(fty.clone());
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(tmp),
                        rvalue: MirRvalue::Use(MirOperand::Copy(MirPlace {
                            local: scrut_loc,
                            projections: vec![MirProjection::Field(fidx, fname.clone())],
                        })),
                    });
                    self.bind_pattern(fpat, tmp, &fty, None);
                }
            }
            Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
        }
    }

    fn lower_refutable_subpattern_test(
        &mut self,
        pat: &Pattern,
        field_loc: LocalId,
        field_ty: &HrType,
        next_bb: crate::mir::BlockId,
        fail_bb: crate::mir::BlockId,
    ) {
        match pat {
            Pattern::Literal(lit_expr) => {
                let (lit_op, _) = self.lower_expr(lit_expr);
                let cmp_tmp = self.alloc_temp(HrType::Bool);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(cmp_tmp),
                    rvalue: MirRvalue::BinaryOp {
                        op: BinOp::Eq,
                        lhs: MirOperand::Copy(MirPlace::local(field_loc)),
                        rhs: coerce_const_to_ty(lit_op, field_ty),
                        ty: field_ty.clone(),
                    },
                });
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(cmp_tmp)),
                    targets: vec![(0, fail_bb)],
                    otherwise: next_bb,
                });
            }
            Pattern::Ident(name) => {
                if let Some((_, _, tag, 0)) = self.meta.find_variant(core::slice::from_ref(name)) {
                    let discr_tmp = self.alloc_temp(HrType::Int);
                    self.emit(MirStmt::Assign {
                        place: MirPlace::local(discr_tmp),
                        rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(
                            field_loc,
                        ))),
                    });
                    self.terminate(MirTerminator::SwitchInt {
                        discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                        targets: vec![(i64::from(tag), next_bb)],
                        otherwise: fail_bb,
                    });
                } else {
                    self.terminate(MirTerminator::Goto(next_bb));
                }
            }
            Pattern::None | Pattern::Some(..) | Pattern::Ok(..) | Pattern::Err(..) => {
                let expected_tag = match pat {
                    Pattern::None | Pattern::Err(..) => 0i64,
                    _ => 1i64,
                };
                let discr_tmp = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(discr_tmp),
                    rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(field_loc))),
                });
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                    targets: vec![(expected_tag, next_bb)],
                    otherwise: fail_bb,
                });
            }
            Pattern::Variant { path, .. } => {
                let expected_tag = match self.meta.find_variant(path) {
                    Some((_, _, tag, _)) => i64::from(tag),
                    None => 0,
                };
                let discr_tmp = self.alloc_temp(HrType::Int);
                self.emit(MirStmt::Assign {
                    place: MirPlace::local(discr_tmp),
                    rvalue: MirRvalue::Discriminant(MirOperand::Copy(MirPlace::local(field_loc))),
                });
                self.terminate(MirTerminator::SwitchInt {
                    discr: MirOperand::Copy(MirPlace::local(discr_tmp)),
                    targets: vec![(expected_tag, next_bb)],
                    otherwise: fail_bb,
                });
            }
            Pattern::Wildcard | Pattern::Tuple(_) | Pattern::Struct { .. } => {
                self.terminate(MirTerminator::Goto(next_bb));
            }
        }
    }
}
