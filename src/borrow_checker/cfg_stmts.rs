//! Statement lowering helpers for `Return`, `Match`, and `ConstDecl` in [`ControlFlowGraph`].

use alloc::vec::Vec;

use super::cfg::{BasicBlockId, ControlFlowGraph, EdgeKind, InstructionKind, LoopScope, Place};
use crate::{
    ast::{types::HrType, Expr, MatchArm},
    span::Span,
};

impl ControlFlowGraph {
    pub(super) fn build_return_stmt(
        &mut self,
        value: &Option<Expr>,
        span: Span,
        mut current_block: BasicBlockId,
    ) -> BasicBlockId {
        if self.is_innermost_return_side_quest() {
            if let Some(val) = value {
                self.check_side_quest_return_expr(val, span);
                current_block = self.build_escaped_value_expr(
                    val,
                    current_block,
                    None,
                    "<side_quest_ret>",
                    span,
                );
            }
            let exit_id = self.exit;
            self.emit_instruction(current_block, InstructionKind::Return(None), span);
            self.add_edge(current_block, exit_id, EdgeKind::Return);
            return self.new_block();
        }
        if let Some((cl_ret_var, cl_exit_bb, cl_depth)) =
            self.closure_return_targets.last().cloned()
        {
            if let Some(val) = value {
                if self.arg_may_carry_ref(val) {
                    self.record_expr_ref_aliases(&cl_ret_var, val);
                }
                current_block = self.build_escaped_value_expr(
                    val,
                    current_block,
                    Some(&cl_ret_var),
                    "<closure_ret>",
                    span,
                );
                self.emit_instruction(
                    current_block,
                    InstructionKind::Assign {
                        target: Place::from_var(cl_ret_var),
                        is_decl: false,
                    },
                    span,
                );
            }
            self.emit_unwind_scopes_from(current_block, cl_depth);
            self.add_edge(current_block, cl_exit_bb, EdgeKind::Branch);
            let dead_block = self.new_block();
            self.emit_instruction(current_block, InstructionKind::Nop, span);
            return dead_block;
        }

        let mut ret_vars = Vec::new();
        let mut ret_borrows = Vec::new();
        if let Some(val) = value {
            self.collect_returned_ref_exprs(val, &mut ret_vars, &mut ret_borrows);
            let mut captured_locals = Vec::new();
            self.collect_expr_closure_local_captures(val, &mut captured_locals);
            for cap in captured_locals {
                let place = Place::from_var(self.resolve_cfg_var(&cap));
                if !ret_borrows.contains(&place) {
                    ret_borrows.push(place);
                }
            }
            current_block =
                self.build_escaped_value_expr(val, current_block, None, "<return>", span);
        }

        if !self.ref_out_params.is_empty() {
            self.emit_unwind_scopes_from(current_block, 0);
        }

        let exit_id = self.exit;
        for target in ret_borrows {
            self.emit_instruction(
                current_block,
                InstructionKind::ReturnBorrow { target },
                span,
            );
        }
        if ret_vars.is_empty() {
            self.emit_instruction(current_block, InstructionKind::Return(None), span);
        } else {
            for rv in ret_vars {
                self.emit_instruction(current_block, InstructionKind::Return(Some(rv)), span);
            }
        }
        self.add_edge(current_block, exit_id, EdgeKind::Return);

        self.new_block()
    }

    pub(super) fn build_match_stmt(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
        span: Span,
        mut current_block: BasicBlockId,
        loop_stack: &mut Vec<LoopScope>,
    ) -> BasicBlockId {
        let scrut_ty = self.infer_expr_type_basic(scrutinee);
        let scrut_roots = self.collect_scrutinee_ref_roots(scrutinee, &scrut_ty);
        current_block =
            self.build_match_scrutinee_expr(scrutinee, &scrut_ty, arms, current_block, span);
        let join_block = self.new_block();

        for arm in arms {
            let arm_block = self.new_block();
            self.add_edge(current_block, arm_block, EdgeKind::Branch);
            self.push_lexical_scope();
            self.bind_pattern_typed(
                &arm.pattern,
                Some(&scrut_ty),
                &scrut_roots,
                arm_block,
                arm.span,
            );

            let mut arm_end = arm_block;
            for s in &arm.body {
                arm_end = self.build_stmt(s, arm_end, loop_stack);
            }
            self.pop_lexical_scope(arm_end);
            if !self.block_is_terminated(arm_end) {
                self.add_edge(arm_end, join_block, EdgeKind::Fallthrough);
            }
        }

        join_block
    }

    pub(super) fn build_const_decl_stmt(
        &mut self,
        name: &str,
        ty: &HrType,
        value: &Expr,
        span: Span,
        mut current_block: BasicBlockId,
    ) -> BasicBlockId {
        let resolved_ty = self.resolve_type(ty);
        let cfg_name = self.alloc_cfg_var_name(name, &resolved_ty);
        let rhs_was_once_var = self.is_once_closure_ident(value);
        self.last_closure_was_single_use = false;
        let prev_place = self.current_assign_place.take();
        current_block = self.build_expr(value, current_block, Some(cfg_name.as_str()));
        self.current_assign_place = prev_place;
        let is_once_rhs = rhs_was_once_var
            || (crate::consent::expr_can_yield_once_closure(value)
                && self.last_closure_was_single_use);
        let shadowed = self.record_var_type(name.to_string(), resolved_ty);
        let decl_pt = self.emit_instruction(
            current_block,
            InstructionKind::VarDecl {
                var: cfg_name.clone(),
                is_mutable: false,
            },
            span,
        );
        self.emit_instruction(
            current_block,
            InstructionKind::Assign {
                target: Place::from_var(cfg_name.clone()),
                is_decl: true,
            },
            span,
        );
        self.record_scoped_local(name.to_string(), cfg_name, decl_pt, shadowed, span);
        if is_once_rhs {
            self.mark_active_once_closure_var(name);
        }
        current_block
    }
}
