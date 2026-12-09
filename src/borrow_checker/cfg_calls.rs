//! Call, method-call, and place extraction helpers for [`ControlFlowGraph`].

use alloc::{string::ToString, vec::Vec};

use super::cfg::{BasicBlockId, ControlFlowGraph, InstructionKind, Place, PointId};
use crate::{
    ast::{types::HrType, Expr},
    consent::sig_registry::{ResolvedMethod, SigLookupCtx},
    span::Span,
};

impl ControlFlowGraph {
    pub(super) fn build_call_expr(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
        mut current_block: BasicBlockId,
        assigned_var: Option<&str>,
    ) -> BasicBlockId {
        if let Expr::PathExpr { segments, .. } = callee {
            let module = segments.first().map_or("", String::as_str);
            let func = segments.last().map_or("", String::as_str);
            if module == "thread" && func == "spawn" {
                self.record_thread_spawn_captures(args, span);
            }
        }
        let loan_start = self.next_loan_id;
        current_block = self.build_callee_expr(callee, current_block);
        let enclosing_ret = self.enclosing_returns_ref();
        let (callee_may_ret_ref, callee_params, sink_pointees, arg_flows) = {
            let shared_ctx = &self.shared_ctx;
            let var_types = &self.var_types;
            let sig_ctx = SigLookupCtx {
                aliases: &shared_ctx.type_aliases,
                structs: &shared_ctx.struct_defs,
                enums: &shared_ctx.enum_defs,
                struct_type_params: &shared_ctx.struct_type_params,
                enum_type_params: &shared_ctx.enum_type_params,
                generic_type_params: &self.generic_type_params,
                module_scope: self.module_scope.as_deref(),
            };
            let resolved = shared_ctx
                .sigs
                .resolve_call(callee, sig_ctx, |n| var_types.get(n).cloned());
            let may_ret = resolved.may_return_ref(sig_ctx, enclosing_ret);
            let params = resolved.exact_params().map(<[HrType]>::to_vec);
            let sinks: Vec<Option<HrType>> = (0..args.len())
                .map(|i| resolved.param_sink_pointee(i, sig_ctx))
                .collect();
            let flows: Vec<bool> = (0..args.len())
                .map(|i| resolved.arg_flows_to_return(i, sig_ctx))
                .collect();
            (may_ret, params, sinks, flows)
        };
        let target_holds_ref = assigned_var.is_some_and(|av| {
            av != "<call>"
                && (callee_may_ret_ref
                    || self
                        .var_types
                        .get(av)
                        .is_some_and(|t| self.type_is_non_static_for_thread(t)))
        });
        let mut arg_ranges = Vec::with_capacity(args.len());
        for (i, arg) in args.iter().enumerate() {
            let a_start = self.next_loan_id;
            let param_ty = callee_params.as_ref().and_then(|ps| ps.get(i));
            let moves_by_val = match param_ty {
                Some(pt) => {
                    let resolved_pt = self.resolve_type(pt);
                    if matches!(resolved_pt, HrType::Ref(..) | HrType::RefMut(..)) {
                        false
                    } else {
                        let struct_move = match &resolved_pt {
                            HrType::Named(s) | HrType::Generic(s, _) => {
                                self.struct_moves_on_by_val_call(s, 0)
                            }
                            _ => false,
                        };
                        struct_move
                            || self.type_is_single_use_or_crashout(&resolved_pt)
                            || self.type_is_single_use_or_crashout(&self.infer_expr_type_basic(arg))
                    }
                }
                None => self.type_is_single_use_or_crashout(&self.infer_expr_type_basic(arg)),
            };
            let flows_to_ret = matches!(arg_flows.get(i), Some(true) | None);
            let arg_assigned = if moves_by_val {
                Some("<call>")
            } else if target_holds_ref && flows_to_ret && self.arg_may_carry_ref(arg) {
                assigned_var
            } else {
                None
            };
            if let Some(av) = arg_assigned.filter(|&av| av != "<call>") {
                self.record_expr_ref_aliases(av, arg);
            }
            current_block = self.build_arg_with_once_guard(arg, current_block, arg_assigned, span);
            let a_end = self.next_loan_id;
            if !flows_to_ret {
                for lid in a_start..a_end {
                    self.non_returning_call_loans.insert(lid);
                }
            }
            arg_ranges.push(a_start..a_end);
        }
        let call_pt = PointId(self.next_point_id.saturating_sub(1));
        self.record_call_sibling_out_params(
            call_pt,
            args,
            |i| sink_pointees.get(i).cloned().flatten(),
            &arg_ranges,
        );
        self.record_compound_loan_end_points(loan_start);
        current_block
    }

    pub(super) fn build_method_call_expr(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
        mut current_block: BasicBlockId,
        assigned_var: Option<&str>,
    ) -> BasicBlockId {
        let loan_start = self.next_loan_id;
        let recv_ty = self.infer_expr_type_basic(receiver);
        let enclosing_ret = self.enclosing_returns_ref();
        let (
            is_mod_fn,
            method_may_ret_ref,
            may_ret_syn_ref_borrowing_self,
            exact_arg_params,
            self_is_fr,
            self_is_mut,
            self_flows,
            is_builtin_or_unknown,
            arg_sink_pointees,
            arg_flows,
        ) = {
            let shared_ctx = &self.shared_ctx;
            let var_types = &self.var_types;
            let sig_ctx = SigLookupCtx {
                aliases: &shared_ctx.type_aliases,
                structs: &shared_ctx.struct_defs,
                enums: &shared_ctx.enum_defs,
                struct_type_params: &shared_ctx.struct_type_params,
                enum_type_params: &shared_ctx.enum_type_params,
                generic_type_params: &self.generic_type_params,
                module_scope: self.module_scope.as_deref(),
            };
            let resolved =
                shared_ctx
                    .sigs
                    .resolve_method_call(receiver, method, &recv_ty, sig_ctx, |n| {
                        var_types.contains_key(n)
                    });
            let is_mod = resolved.is_module_fn();
            let may_ret = resolved.may_return_ref(sig_ctx, enclosing_ret);
            let syn_self = resolved.may_return_syntactic_ref(sig_ctx, enclosing_ret)
                && resolved.borrows_self(sig_ctx);
            let exact = resolved.exact_arg_params().map(<[HrType]>::to_vec);
            let fr_self = resolved.self_is_shared_ref();
            let mut_self = resolved.self_is_mut_ref();
            let s_flows = resolved.self_flows_to_return(sig_ctx);
            let builtin_or_unk = matches!(
                resolved,
                ResolvedMethod::Builtin(_) | ResolvedMethod::Unknown
            );
            let sinks: Vec<Option<HrType>> = (0..args.len())
                .map(|i| resolved.arg_param_sink_pointee(i, sig_ctx))
                .collect();
            let flows: Vec<bool> = (0..args.len())
                .map(|i| resolved.arg_flows_to_return(i, sig_ctx))
                .collect();
            (
                is_mod,
                may_ret,
                syn_self,
                exact,
                fr_self,
                mut_self,
                s_flows,
                builtin_or_unk,
                sinks,
                flows,
            )
        };
        let target_holds_ref = assigned_var.is_some_and(|av| {
            av != "<call>"
                && (method_may_ret_ref
                    || self
                        .var_types
                        .get(av)
                        .is_some_and(|t| self.type_is_non_static_for_thread(t)))
        });
        if !is_mod_fn {
            if let Some(av) = assigned_var.filter(|_| target_holds_ref && self_flows) {
                if self.type_can_hold_borrows(&recv_ty) {
                    if let Some(place) = self.extract_place(receiver) {
                        self.call_ref_aliases
                            .entry(av.to_string())
                            .or_default()
                            .push(place.root_name().to_string());
                    }
                }
                if !self.type_has_reference(&recv_ty) && may_ret_syn_ref_borrowing_self {
                    if let Some(place) = self.extract_place(receiver) {
                        current_block = self.emit_place_subexprs(receiver, current_block);
                        let loan_id = self.next_loan_id;
                        self.next_loan_id += 1;
                        self.record_loan_metadata(loan_id, &place, Some(av));
                        self.emit_instruction(
                            current_block,
                            InstructionKind::Borrow {
                                loan_id,
                                target: place,
                                is_mutable: self_is_mut,
                            },
                            span,
                        );
                    } else {
                        current_block = self.build_expr_as_use(receiver, current_block);
                    }
                } else {
                    current_block = self.build_expr_as_use(receiver, current_block);
                }
            } else {
                current_block = self.build_expr_as_use(receiver, current_block);
            }
        }
        let mut arg_ranges = Vec::with_capacity(args.len());
        for (i, arg) in args.iter().enumerate() {
            let a_start = self.next_loan_id;
            let moves_by_val = match exact_arg_params.as_ref().and_then(|ps| ps.get(i)) {
                Some(pt) => {
                    let resolved_pt = self.resolve_type(pt);
                    if matches!(resolved_pt, HrType::Ref(..) | HrType::RefMut(..)) {
                        false
                    } else {
                        let struct_move = is_mod_fn
                            && match &resolved_pt {
                                HrType::Named(s) | HrType::Generic(s, _) => {
                                    self.struct_moves_on_by_val_call(s, 0)
                                }
                                _ => false,
                            };
                        struct_move
                            || self.type_is_single_use_or_crashout(&resolved_pt)
                            || self.type_is_single_use_or_crashout(&self.infer_expr_type_basic(arg))
                    }
                }
                None => {
                    !crate::consent::is_readonly_or_remove_builtin_method(method)
                        && self.type_is_single_use_or_crashout(&self.infer_expr_type_basic(arg))
                }
            };
            let flows_to_ret = matches!(arg_flows.get(i), Some(true) | None);
            let arg_assigned = if moves_by_val {
                Some("<call>")
            } else if target_holds_ref && flows_to_ret && self.arg_may_carry_ref(arg) {
                if let Some(av) = assigned_var {
                    self.record_expr_ref_aliases(av, arg);
                }
                assigned_var
            } else {
                None
            };
            current_block = self.build_arg_with_once_guard(arg, current_block, arg_assigned, span);
            let a_end = self.next_loan_id;
            if !flows_to_ret {
                for lid in a_start..a_end {
                    self.non_returning_call_loans.insert(lid);
                }
            }
            arg_ranges.push(a_start..a_end);
        }

        let resolved_recv = self.resolve_type(&recv_ty);
        let mut inner_recv_deref = resolved_recv.clone();
        while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = inner_recv_deref {
            inner_recv_deref = self.resolve_type(&inner);
        }
        let mutates_receiver = !is_mod_fn
            && (self_is_mut
                || (is_builtin_or_unknown
                    && crate::consent::is_mutating_builtin_method_for_type(
                        &inner_recv_deref,
                        method,
                    )));
        if mutates_receiver {
            if let Some(mut target) = self.extract_place(receiver) {
                if matches!(resolved_recv, HrType::Ref(..) | HrType::RefMut(..)) {
                    target = target.project_deref();
                }
                self.emit_instruction(
                    current_block,
                    InstructionKind::MutateInPlace { target },
                    span,
                );
            }
        }

        let call_pt = PointId(self.next_point_id.saturating_sub(1));
        if !is_mod_fn
            && !args.is_empty()
            && !crate::consent::is_readonly_or_remove_builtin_method(method)
            && !self_is_fr
            && !matches!(resolved_recv, HrType::Ref(..))
        {
            let mut inner_recv = resolved_recv.clone();
            while let HrType::RefMut(inner, _) = inner_recv {
                inner_recv = self.resolve_type(&inner);
            }
            if self.type_can_hold_borrows(&inner_recv)
                || crate::consent::type_has_unknown_slot(&inner_recv)
            {
                let recv_sinks = self.extract_receiver_sink_places(receiver, &resolved_recv);
                if !recv_sinks.is_empty() {
                    let is_map =
                        matches!(inner_recv, HrType::HashMap(..)) || matches!(method, "insert");
                    for (j, arg) in args.iter().enumerate() {
                        self.record_arg_into_typed_sinks(
                            call_pt,
                            &recv_sinks,
                            &inner_recv,
                            arg,
                            arg_ranges[j].clone(),
                        );
                        let aty = self.infer_expr_type_basic(arg);
                        for sp in &recv_sinks {
                            if sp.is_root() {
                                self.upgrade_empty_container_var(&sp.root, &aty, is_map);
                            }
                        }
                    }
                }
            }
        }
        self.record_call_sibling_out_params(
            call_pt,
            args,
            |i| arg_sink_pointees.get(i).cloned().flatten(),
            &arg_ranges,
        );
        self.record_compound_loan_end_points(loan_start);
        current_block
    }

    pub fn extract_place(&self, expr: &Expr) -> Option<Place> {
        match expr {
            Expr::Ident { name, .. } => Some(Place::from_var(self.resolve_cfg_var(name))),
            Expr::SelfRef { .. } => Some(Place::from_var(crate::middle::PARAM_SELF)),
            Expr::FieldAccess { object, field, .. } => {
                let mut base_place = self.extract_place(object)?;
                let mut obj_ty = self.resolve_type(&self.infer_expr_type_basic(object));
                while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = obj_ty {
                    base_place = base_place.project_deref();
                    obj_ty = self.resolve_type(&inner);
                }
                Some(base_place.project_field(field.clone()))
            }
            Expr::Deref { value, .. } => {
                let base_place = self.extract_place(value)?;
                Some(base_place.project_deref())
            }
            Expr::Index { object, index, .. } => {
                let mut base_place = self.extract_place(object)?;
                let mut obj_ty = self.resolve_type(&self.infer_expr_type_basic(object));
                while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = obj_ty {
                    base_place = base_place.project_deref();
                    obj_ty = self.resolve_type(&inner);
                }
                if matches!(obj_ty, HrType::HashMap(_, _)) {
                    return Some(base_place.project_map_entry());
                }
                if let Expr::IntLit { value, .. } = index.as_ref() {
                    if *value >= 0 {
                        return Some(base_place.project_index(*value));
                    }
                }
                Some(base_place)
            }
            Expr::Ref { value, .. } | Expr::RefMut { value, .. } => self.extract_place(value),
            _ => None,
        }
    }
}
