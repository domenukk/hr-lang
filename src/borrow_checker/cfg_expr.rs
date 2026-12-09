//! Expression lowering, place extraction, and type inference for [`ControlFlowGraph`].

use alloc::{string::String, vec::Vec};

use super::cfg::{BasicBlockId, ControlFlowGraph, EdgeKind, InstructionKind, Place};
use crate::{
    ast::{types::HrType, Expr, Stmt},
    span::Span,
};

/// Synthetic place name representing a borrow of a temporary rvalue (e.g. `&(1 +_+ 2)`).
const TEMP_BORROW_PLACE_NAME: &str = "<temporary>";

impl ControlFlowGraph {
    pub(super) fn emit_place_subexprs(
        &mut self,
        expr: &Expr,
        mut current_block: BasicBlockId,
    ) -> BasicBlockId {
        match expr {
            Expr::FieldAccess { object, .. } => self.emit_place_subexprs(object, current_block),
            Expr::Deref { value, .. } | Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
                self.emit_place_subexprs(value, current_block)
            }
            Expr::Index { object, index, .. } => {
                current_block = self.emit_place_subexprs(object, current_block);
                if !matches!(index.as_ref(), Expr::IntLit { value, .. } if *value >= 0) {
                    current_block = self.build_expr(index, current_block, None);
                }
                current_block
            }
            _ => current_block,
        }
    }

    pub(super) fn build_expr_as_use(
        &mut self,
        expr: &Expr,
        mut current_block: BasicBlockId,
    ) -> BasicBlockId {
        if let Some(place) = self.extract_place(expr) {
            current_block = self.emit_place_subexprs(expr, current_block);
            self.emit_instruction(current_block, InstructionKind::Use(place), expr.span());
            return current_block;
        }
        match expr {
            Expr::FieldAccess { object, .. } => {
                if self.extract_place(expr).is_some() {
                    self.build_expr_as_use(expr, current_block)
                } else {
                    self.build_expr_as_use(object, current_block)
                }
            }
            Expr::Index { object, index, .. } => {
                if self.extract_place(expr).is_some() {
                    self.build_expr_as_use(expr, current_block)
                } else {
                    current_block = self.build_expr_as_use(object, current_block);
                    self.build_expr(index, current_block, None)
                }
            }
            _ => self.build_expr(expr, current_block, None),
        }
    }

    pub(crate) fn type_has_reference(&self, ty: &HrType) -> bool {
        crate::consent::type_resolution::type_has_reference_full(ty, self.sig_ctx())
    }

    pub(crate) fn is_linear_type_name(name: &str) -> bool {
        matches!(
            name,
            "LinearCap" | "LinearToken" | "MustUseCap" | "CapToken"
        )
    }

    pub(super) fn arg_may_carry_ref(&self, expr: &Expr) -> bool {
        match expr {
            Expr::IntLit { .. }
            | Expr::FloatLit { .. }
            | Expr::BoolLit { .. }
            | Expr::CharLit { .. }
            | Expr::StringLit { .. }
            | Expr::TemplateLit { .. }
            | Expr::StringInterpolation { .. }
            | Expr::None { .. }
            | Expr::UnaryOp { .. }
            | Expr::BinaryOp { .. }
            | Expr::Length { .. } => false,
            Expr::Ref { .. } | Expr::RefMut { .. } => true,
            Expr::Rebound { value, .. }
            | Expr::Some { value, .. }
            | Expr::Ok { value, .. }
            | Expr::Err { value, .. }
            | Expr::Cast { value, .. }
            | Expr::TryPropagate { value, .. } => self.arg_may_carry_ref(value),
            Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
                elements.iter().any(|e| self.arg_may_carry_ref(e))
            }
            Expr::StructLit { fields, .. } => fields.iter().any(|(_, v)| self.arg_may_carry_ref(v)),
            Expr::HashMapLit { entries, .. } => entries
                .iter()
                .any(|(k, v)| self.arg_may_carry_ref(k) || self.arg_may_carry_ref(v)),
            Expr::IfExpr {
                then_body,
                else_body,
                ..
            } => {
                crate::consent::tail_expr_of_stmts(then_body)
                    .is_some_and(|e| self.arg_may_carry_ref(e))
                    || crate::consent::tail_expr_of_stmts(else_body)
                        .is_some_and(|e| self.arg_may_carry_ref(e))
            }
            Expr::MatchExpr { arms, .. } => arms.iter().any(|a| {
                crate::consent::tail_expr_of_stmts(&a.body)
                    .is_some_and(|e| self.arg_may_carry_ref(e))
            }),
            Expr::Call { callee, args, .. } => {
                let sig_ctx = self.sig_ctx();
                let resolved = self.resolve_call(callee);
                let known_non_ref = resolved.is_known_non_ref(sig_ctx);
                !known_non_ref
                    && args.iter().enumerate().any(|(i, a)| {
                        resolved.arg_flows_to_return(i, sig_ctx) && self.arg_may_carry_ref(a)
                    })
            }
            Expr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => {
                let sig_ctx = self.sig_ctx();
                let resolved = self.resolve_method_call(receiver, method);
                resolved.may_return_ref(sig_ctx, false)
                    && (args.iter().enumerate().any(|(i, a)| {
                        resolved.arg_flows_to_return(i, sig_ctx) && self.arg_may_carry_ref(a)
                    }) || (!resolved.is_module_fn()
                        && resolved.self_flows_to_return(sig_ctx)
                        && (self.arg_may_carry_ref(receiver)
                            || self.extract_place(receiver).is_some())))
            }
            Expr::Closure { params, body, .. } => !self
                .collect_closure_outer_captures(params, Some(body), None)
                .is_empty(),
            Expr::Lambda { params, body, .. } => !self
                .collect_closure_outer_captures(params, None, Some(body))
                .is_empty(),
            _ => {
                let ty = self.infer_expr_type_basic(expr);
                self.type_can_hold_borrows(&ty)
            }
        }
    }

    pub(super) fn collect_returned_ref_exprs(
        &self,
        expr: &Expr,
        ret_vars: &mut Vec<String>,
        ret_borrows: &mut Vec<Place>,
    ) {
        match expr {
            Expr::Ref { value: inner, .. } | Expr::RefMut { value: inner, .. } => {
                if let Some(place) = self.extract_place(inner) {
                    if !ret_borrows.contains(&place) {
                        ret_borrows.push(place);
                    }
                } else {
                    let temp_place = Place::from_var(TEMP_BORROW_PLACE_NAME);
                    if !ret_borrows.contains(&temp_place) {
                        ret_borrows.push(temp_place);
                    }
                    self.collect_returned_ref_exprs(inner, ret_vars, ret_borrows);
                }
            }
            Expr::Ident { name, .. } => {
                let cfg_name = self.resolve_cfg_var(name);
                if !ret_vars.contains(&cfg_name) {
                    ret_vars.push(cfg_name);
                }
            }
            Expr::Closure { params, body, .. } => {
                for v in self.collect_closure_outer_captures(params, Some(body), None) {
                    let cfg_v = self.resolve_cfg_var(&v);
                    if self
                        .var_types
                        .get(&cfg_v)
                        .is_some_and(|t| self.type_can_hold_borrows(t))
                        && !ret_vars.contains(&cfg_v)
                    {
                        ret_vars.push(cfg_v);
                    }
                }
            }
            Expr::Lambda { params, body, .. } => {
                for v in self.collect_closure_outer_captures(params, None, Some(body)) {
                    let cfg_v = self.resolve_cfg_var(&v);
                    if self
                        .var_types
                        .get(&cfg_v)
                        .is_some_and(|t| self.type_can_hold_borrows(t))
                        && !ret_vars.contains(&cfg_v)
                    {
                        ret_vars.push(cfg_v);
                    }
                }
            }
            Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => {
                let proj_ty = self.infer_expr_type_basic(expr);
                if self.type_can_hold_borrows(&proj_ty) {
                    if let Some(place) = self.extract_place(expr) {
                        let root = place.root_name().to_string();
                        if !root.is_empty() && !ret_vars.contains(&root) {
                            ret_vars.push(root);
                        }
                    }
                }
            }
            Expr::Call { callee, args, .. } => {
                let sig_ctx = self.sig_ctx();
                let resolved = self.resolve_call(callee);
                if resolved.may_return_ref(sig_ctx, self.enclosing_returns_ref()) {
                    for (i, arg) in args.iter().enumerate() {
                        if resolved.arg_flows_to_return(i, sig_ctx) && self.arg_may_carry_ref(arg) {
                            self.collect_returned_ref_exprs(arg, ret_vars, ret_borrows);
                        }
                    }
                }
            }
            Expr::MethodCall {
                receiver,
                method,
                args,
                ..
            } => {
                let resolved = self.resolve_method_call(receiver, method);
                let sig_ctx = self.sig_ctx();
                let enclosing_ret = self.enclosing_returns_ref();
                if resolved.may_return_ref(sig_ctx, enclosing_ret) {
                    if !resolved.is_module_fn() && resolved.self_flows_to_return(sig_ctx) {
                        let recv_ty = self.infer_expr_type_basic(receiver);
                        if self.type_can_hold_borrows(&recv_ty) {
                            self.collect_returned_ref_exprs(receiver, ret_vars, ret_borrows);
                        }
                        if !self.type_has_reference(&recv_ty)
                            && resolved.may_return_syntactic_ref(sig_ctx, enclosing_ret)
                            && resolved.borrows_self(sig_ctx)
                        {
                            if let Some(place) = self.extract_place(receiver) {
                                if !ret_borrows.contains(&place) {
                                    ret_borrows.push(place);
                                }
                            }
                        }
                    }
                    for (i, arg) in args.iter().enumerate() {
                        if resolved.arg_flows_to_return(i, sig_ctx) && self.arg_may_carry_ref(arg) {
                            self.collect_returned_ref_exprs(arg, ret_vars, ret_borrows);
                        }
                    }
                }
            }
            Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
                for el in elements {
                    self.collect_returned_ref_exprs(el, ret_vars, ret_borrows);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, val) in fields {
                    self.collect_returned_ref_exprs(val, ret_vars, ret_borrows);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.collect_returned_ref_exprs(k, ret_vars, ret_borrows);
                    self.collect_returned_ref_exprs(v, ret_vars, ret_borrows);
                }
            }
            Expr::Some { value: inner, .. }
            | Expr::Ok { value: inner, .. }
            | Expr::Err { value: inner, .. }
            | Expr::Rebound { value: inner, .. }
            | Expr::Cast { value: inner, .. } => {
                self.collect_returned_ref_exprs(inner, ret_vars, ret_borrows);
            }
            Expr::IfExpr {
                then_body,
                else_body,
                ..
            } => {
                if let Some(tail) = crate::consent::tail_expr_of_stmts(then_body) {
                    self.collect_returned_ref_exprs(tail, ret_vars, ret_borrows);
                }
                if let Some(tail) = crate::consent::tail_expr_of_stmts(else_body) {
                    self.collect_returned_ref_exprs(tail, ret_vars, ret_borrows);
                }
            }
            Expr::MatchExpr { arms, .. } => {
                for arm in arms {
                    if let Some(tail) = crate::consent::tail_expr_of_stmts(&arm.body) {
                        self.collect_returned_ref_exprs(tail, ret_vars, ret_borrows);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn record_compound_loan_end_points(&mut self, loan_start: usize) {
        if self.next_loan_id > loan_start && self.next_point_id > 0 {
            let end_pt = super::cfg::PointId(self.next_point_id - 1);
            for lid in loan_start..self.next_loan_id {
                self.loan_expr_end_points
                    .entry(lid)
                    .and_modify(|prev| {
                        if end_pt.0 > prev.0 {
                            *prev = end_pt;
                        }
                    })
                    .or_insert(end_pt);
            }
        }
    }

    pub(super) fn is_copy_type(&self, ty: &HrType) -> bool {
        crate::consent::type_resolution::type_has_plot_armor_full(
            ty,
            &self.shared_ctx.type_aliases,
            &self.shared_ctx.plot_armor_types,
        )
    }

    pub(crate) fn type_is_single_use_or_crashout(&self, ty: &HrType) -> bool {
        crate::consent::type_resolution::type_is_single_use_or_crashout_full(
            ty,
            self.sig_ctx(),
            &self.shared_ctx.plot_armor_types,
            &self.shared_ctx.crashout_types,
        )
    }

    pub(crate) fn match_arms_extract_single_use(
        &self,
        scrut_ty: &HrType,
        arms: &[crate::ast::MatchArm],
    ) -> bool {
        crate::consent::type_resolution::match_arms_extract_single_use_payload(
            scrut_ty,
            arms,
            self.sig_ctx(),
            &self.shared_ctx.plot_armor_types,
            &self.shared_ctx.crashout_types,
        )
    }

    pub(super) fn struct_moves_on_by_val_call(&self, sname: &str, depth: usize) -> bool {
        if self.shared_ctx.plot_armor_types.contains(sname) || depth > 8 {
            return false;
        }
        if Self::is_linear_type_name(sname) || self.shared_ctx.crashout_types.contains(sname) {
            return true;
        }
        let Some(fields) = self.shared_ctx.struct_defs.get(sname) else {
            return false;
        };
        fields
            .iter()
            .any(|(_, fty)| self.field_requires_call_move(fty, depth + 1))
    }

    pub(super) fn field_requires_call_move(&self, ty: &HrType, depth: usize) -> bool {
        let resolved = self.resolve_type(ty);
        if self.is_copy_type(&resolved) {
            return false;
        }
        match &resolved {
            HrType::Named(sname) | HrType::Generic(sname, _) => {
                if self.shared_ctx.plot_armor_types.contains(sname) {
                    false
                } else if self.shared_ctx.struct_defs.contains_key(sname) {
                    self.struct_moves_on_by_val_call(sname, depth)
                } else {
                    true
                }
            }
            HrType::Tuple(elems) => elems
                .iter()
                .any(|e| self.field_requires_call_move(e, depth)),
            _ => true,
        }
    }

    pub(super) fn build_expr(
        &mut self,
        expr: &Expr,
        mut current_block: BasicBlockId,
        assigned_var: Option<&str>,
    ) -> BasicBlockId {
        match expr {
            Expr::Ident { name, span } => {
                let cfg_name = self.resolve_cfg_var(name);
                let is_once_cl = self.is_active_once_closure_var(&cfg_name);
                let is_copy = !is_once_cl
                    && self
                        .var_types
                        .get(&cfg_name)
                        .or_else(|| self.var_types.get(name))
                        .is_none_or(|t| self.is_copy_type(t));

                if is_copy {
                    self.emit_instruction(
                        current_block,
                        InstructionKind::Use(Place::from_var(cfg_name)),
                        *span,
                    );
                } else if assigned_var.is_some() {
                    self.emit_instruction(current_block, InstructionKind::Move(cfg_name), *span);
                } else {
                    self.emit_instruction(
                        current_block,
                        InstructionKind::Use(Place::from_var(cfg_name)),
                        *span,
                    );
                }
                current_block
            }
            Expr::Ref { value, span } => {
                let target = if let Some(place) = self.extract_place(value) {
                    current_block = self.emit_place_subexprs(value, current_block);
                    place
                } else {
                    current_block = self.build_expr(value, current_block, None);
                    Place::from_var("")
                };
                let loan_id = self.next_loan_id;
                self.next_loan_id += 1;
                self.record_loan_metadata(loan_id, &target, assigned_var);
                self.emit_instruction(
                    current_block,
                    InstructionKind::Borrow {
                        loan_id,
                        target,
                        is_mutable: false,
                    },
                    *span,
                );
                current_block
            }
            Expr::RefMut { value, span } => {
                let target = if let Some(place) = self.extract_place(value) {
                    current_block = self.emit_place_subexprs(value, current_block);
                    place
                } else {
                    current_block = self.build_expr(value, current_block, None);
                    Place::from_var("")
                };
                let loan_id = self.next_loan_id;
                self.next_loan_id += 1;
                self.record_loan_metadata(loan_id, &target, assigned_var);
                self.emit_instruction(
                    current_block,
                    InstructionKind::Borrow {
                        loan_id,
                        target,
                        is_mutable: true,
                    },
                    *span,
                );
                current_block
            }
            Expr::Deref { span, .. } => {
                self.build_projected_expr(expr, current_block, assigned_var, *span)
            }
            Expr::BinaryOp { .. } | Expr::UnaryOp { .. } => {
                let mut worklist = alloc::vec![expr];
                while let Some(node) = worklist.pop() {
                    match node {
                        Expr::BinaryOp { left, right, .. } => {
                            worklist.push(right);
                            worklist.push(left);
                        }
                        Expr::UnaryOp { operand, .. } => worklist.push(operand),
                        leaf => current_block = self.build_expr(leaf, current_block, None),
                    }
                }
                current_block
            }
            Expr::Call {
                callee, args, span, ..
            } => self.build_call_expr(callee, args, *span, current_block, assigned_var),
            Expr::MethodCall {
                receiver,
                method,
                args,
                span,
                ..
            } => self.build_method_call_expr(
                receiver,
                method,
                args,
                *span,
                current_block,
                assigned_var,
            ),
            Expr::FieldAccess { span, .. } | Expr::Index { span, .. } => {
                self.build_projected_expr(expr, current_block, assigned_var, *span)
            }
            Expr::ArrayLit { elements, span } | Expr::TupleLit { elements, span } => {
                let loan_start = self.next_loan_id;
                for el in elements {
                    current_block = self.build_escaped_value_expr(
                        el,
                        current_block,
                        assigned_var,
                        "<wrap>",
                        *span,
                    );
                }
                self.record_compound_loan_end_points(loan_start);
                current_block
            }
            Expr::StructLit { fields, span, .. } => {
                let loan_start = self.next_loan_id;
                for (_, val) in fields {
                    current_block = self.build_escaped_value_expr(
                        val,
                        current_block,
                        assigned_var,
                        "<struct>",
                        *span,
                    );
                }
                self.record_compound_loan_end_points(loan_start);
                current_block
            }
            Expr::HashMapLit { entries, span } => {
                let loan_start = self.next_loan_id;
                for (k, v) in entries {
                    current_block = self.build_escaped_value_expr(
                        k,
                        current_block,
                        assigned_var,
                        "<wrap>",
                        *span,
                    );
                    current_block = self.build_escaped_value_expr(
                        v,
                        current_block,
                        assigned_var,
                        "<wrap>",
                        *span,
                    );
                }
                self.record_compound_loan_end_points(loan_start);
                current_block
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                span: _,
            } => {
                let is_block_expr =
                    crate::consent::is_unconditional_block_if_expr(condition, else_body);
                current_block = self.build_expr(condition, current_block, None);
                let join_block = self.new_block();

                let then_block = self.new_block();
                self.add_edge(current_block, then_block, EdgeKind::Branch);
                let then_end = if is_block_expr {
                    self.build_scoped_expr_stmts(then_body, then_block, assigned_var)
                } else {
                    self.build_scoped_branch_stmts_no_once(then_body, then_block, assigned_var)
                };
                if !self.block_is_terminated(then_end) {
                    self.add_edge(then_end, join_block, EdgeKind::Fallthrough);
                }

                if !is_block_expr {
                    let else_block = self.new_block();
                    self.add_edge(current_block, else_block, EdgeKind::Branch);
                    let else_end =
                        self.build_scoped_branch_stmts_no_once(else_body, else_block, assigned_var);
                    if !self.block_is_terminated(else_end) {
                        self.add_edge(else_end, join_block, EdgeKind::Fallthrough);
                    }
                }

                join_block
            }
            Expr::MatchExpr {
                scrutinee,
                arms,
                span,
            } => {
                let scrut_ty = self.infer_expr_type_basic(scrutinee);
                let scrut_roots = self.collect_scrutinee_ref_roots(scrutinee, &scrut_ty);
                current_block = self.build_match_scrutinee_expr(
                    scrutinee,
                    &scrut_ty,
                    arms,
                    current_block,
                    *span,
                );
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
                    let arm_end = self.build_expr_body_in_current_scope_inner(
                        &arm.body,
                        arm_block,
                        assigned_var,
                        true,
                    );
                    self.pop_lexical_scope(arm_end);
                    if !self.block_is_terminated(arm_end) {
                        self.add_edge(arm_end, join_block, EdgeKind::Fallthrough);
                    }
                }

                join_block
            }
            Expr::Rebound { value, span } => {
                self.build_rebound_expr(value, current_block, assigned_var, *span)
            }
            Expr::Length { value, .. } => self.build_expr_as_use(value, current_block),
            Expr::Some { value, span }
            | Expr::Ok { value, span }
            | Expr::Err { value, span }
            | Expr::TryPropagate { value, span } => {
                self.build_escaped_value_expr(value, current_block, assigned_var, "<wrap>", *span)
            }
            Expr::Cast {
                value, target_type, ..
            } => {
                let resolved = self.resolve_type(target_type);
                if self.is_copy_type(&resolved) && !self.type_can_hold_borrows(&resolved) {
                    self.build_expr_as_use(value, current_block)
                } else {
                    self.build_expr(value, current_block, assigned_var)
                }
            }
            Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
                current_block = self.build_expr(start, current_block, None);
                self.build_expr(end, current_block, None)
            }
            Expr::Yeet {
                collection,
                value,
                span,
            } => {
                current_block = self.build_expr_as_use(collection, current_block);
                let col_place = self.extract_place(collection);
                let col_ty = self.infer_expr_type_basic(collection);
                let val_ty = self.infer_expr_type_basic(value);
                let is_deref_col = matches!(col_ty, HrType::Ref(..) | HrType::RefMut(..))
                    || col_place
                        .as_ref()
                        .is_some_and(|p| p.projections.contains(&super::place::Projection::Deref));
                let col_holds_ref = self.type_can_hold_borrows(&col_ty)
                    || (crate::consent::type_has_unknown_slot(&col_ty)
                        && (self.type_can_hold_borrows(&val_ty) || self.arg_may_carry_ref(value)));
                let direct_root = if col_holds_ref && !is_deref_col {
                    col_place.as_ref().map(|p| p.root.clone())
                } else {
                    None
                };
                if let Some(ref root) = direct_root {
                    self.upgrade_empty_container_var(root, &val_ty, false);
                    self.record_expr_ref_aliases(root, value);
                }
                let loan_start = self.next_loan_id;
                let prev_place = self.current_assign_place.take();
                current_block = self.build_escaped_value_expr(
                    value,
                    current_block,
                    direct_root.as_deref(),
                    "<yeet>",
                    *span,
                );
                self.current_assign_place = prev_place;
                let loan_end = self.next_loan_id;
                let mut yeet_pt = super::cfg::PointId(self.next_point_id.saturating_sub(1));
                if let Some(mut target) = col_place {
                    if matches!(col_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                        target = target.project_deref();
                    }
                    yeet_pt = self.emit_instruction(
                        current_block,
                        InstructionKind::MutateInPlace { target },
                        *span,
                    );
                }
                if col_holds_ref && is_deref_col {
                    let sinks = self.extract_receiver_sink_places(collection, &col_ty);
                    if !sinks.is_empty() {
                        self.record_value_into_sinks(yeet_pt, &sinks, value, loan_start..loan_end);
                    }
                }
                current_block
            }
            Expr::Withdraw { collection, span } => {
                current_block = self.build_expr_as_use(collection, current_block);
                if let Some(mut target) = self.extract_place(collection) {
                    let col_ty = self.infer_expr_type_basic(collection);
                    if matches!(col_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                        target = target.project_deref();
                    }
                    self.emit_instruction(
                        current_block,
                        InstructionKind::MutateInPlace { target },
                        *span,
                    );
                }
                current_block
            }
            Expr::SideQuest { body, span } => {
                let outer_vars = self.var_types.clone();
                let mut captured = Vec::new();
                let mut local_bound = Vec::new();
                for s in body {
                    Self::collect_side_quest_captures_stmt(
                        s,
                        &outer_vars,
                        &mut local_bound,
                        &mut captured,
                    );
                }

                let cfg_captured: Vec<String> =
                    captured.iter().map(|c| self.resolve_cfg_var(c)).collect();

                let sq_body_block = self.new_block();
                self.add_edge(current_block, sq_body_block, EdgeKind::Branch);
                self.push_lexical_scope();
                let sq_depth = self.lexical_scopes.len();
                self.side_quest_scope_depths.push(sq_depth);
                let mut b = sq_body_block;
                let mut sq_loops = Vec::new();
                for s in body {
                    b = self.build_stmt(s, b, &mut sq_loops);
                }
                self.check_side_quest_tail_stmts(body, *span);
                self.side_quest_scope_depths.pop();
                self.pop_lexical_scope(b);
                if !self.block_is_terminated(b) {
                    let exit_id = self.exit;
                    self.add_edge(b, exit_id, EdgeKind::Return);
                }
                self.var_types = outer_vars;

                let after_sq_block = self.new_block();
                self.add_edge(current_block, after_sq_block, EdgeKind::Fallthrough);
                for cap_var in self.collect_transitive_closure_captures(&cfg_captured) {
                    if self
                        .var_types
                        .get(&cap_var)
                        .is_some_and(|t| self.type_is_non_static_for_thread(t))
                    {
                        self.side_quest_ref_captures.push((cap_var, *span));
                    }
                }
                for cfg_cap in cfg_captured {
                    let is_copy = self
                        .var_types
                        .get(&cfg_cap)
                        .is_none_or(|t| self.is_copy_type(t));
                    if !is_copy {
                        self.emit_instruction(
                            after_sq_block,
                            InstructionKind::Move(cfg_cap),
                            *span,
                        );
                    }
                }
                after_sq_block
            }
            Expr::Loot { handle, .. } => self.build_expr(handle, current_block, Some("<loot>")),
            Expr::Closure { params, body, span } => self.build_closure_like(
                params,
                Some(body),
                None,
                *span,
                current_block,
                assigned_var,
            ),
            Expr::Lambda { params, body, span } => self.build_closure_like(
                params,
                None,
                Some(body),
                *span,
                current_block,
                assigned_var,
            ),
            Expr::StringInterpolation { parts, .. } => {
                let loan_start = self.next_loan_id;
                for part in parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        current_block = self.build_expr(e, current_block, None);
                    }
                }
                self.record_compound_loan_end_points(loan_start);
                current_block
            }
            Expr::TemplateLit { source, span } => {
                if let Some(parts) =
                    crate::middle::parse_template_interpolation_parts_with_span(source, *span)
                {
                    let loan_start = self.next_loan_id;
                    for part in &parts {
                        if let crate::ast::StringPart::Expr(e) = part {
                            current_block = self.build_expr(e, current_block, None);
                        }
                    }
                    self.record_compound_loan_end_points(loan_start);
                }
                current_block
            }
            _ => current_block,
        }
    }

    pub(super) fn is_innermost_return_side_quest(&self) -> bool {
        let Some(&sq_depth) = self.side_quest_scope_depths.last() else {
            return false;
        };
        self.closure_return_targets
            .last()
            .is_none_or(|(_, _, cl_depth)| sq_depth >= *cl_depth)
    }

    pub(super) fn check_side_quest_return_expr(&mut self, expr: &Expr, span: Span) {
        let mut rv = Vec::new();
        let mut rb = Vec::new();
        self.collect_returned_ref_exprs(expr, &mut rv, &mut rb);
        let mut captured_locals = Vec::new();
        self.collect_expr_closure_local_captures(expr, &mut captured_locals);
        let ret_ty = self.infer_expr_type_basic(expr);
        let var_carries_borrow = rv.iter().any(|v| {
            self.closure_captured_locals.contains_key(v)
                || self
                    .var_types
                    .get(v)
                    .is_some_and(|t| self.type_is_non_static_for_thread(t))
        });
        if !rb.is_empty()
            || !captured_locals.is_empty()
            || self.arg_may_carry_ref(expr)
            || self.type_is_non_static_for_thread(&ret_ty)
            || var_carries_borrow
        {
            self.illegal_move_errors.push((
                String::from(
                    "🚫 Dangling Reference: Cannot return a reference or borrowed value from `side_quest` — thread-local values are dropped when the side_quest completes",
                ),
                span,
            ));
        }
    }

    fn check_side_quest_tail_stmts(&mut self, stmts: &[Stmt], _fallback_span: Span) {
        match stmts.last() {
            Some(Stmt::ExprStmt { expr, span }) => {
                self.check_side_quest_return_expr(expr, *span);
            }
            Some(Stmt::Block { stmts: inner, .. }) => {
                self.check_side_quest_tail_stmts(inner, _fallback_span);
            }
            Some(Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            }) => {
                self.check_side_quest_tail_stmts(then_body, _fallback_span);
                for (_, body) in else_if_clauses {
                    self.check_side_quest_tail_stmts(body, _fallback_span);
                }
                if let Some(eb) = else_body {
                    self.check_side_quest_tail_stmts(eb, _fallback_span);
                }
            }
            Some(Stmt::Match { arms, .. }) => {
                for arm in arms {
                    self.check_side_quest_tail_stmts(&arm.body, arm.span);
                }
            }
            _ => {}
        }
    }
}
