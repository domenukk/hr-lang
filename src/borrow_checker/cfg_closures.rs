//! Scoped closure/lambda CFG lowering, closure-local return escape checks, and outer capture
//! loan propagation (`#![no_std]` `core` + `alloc`).

use alloc::{boxed::Box, format, string::String, vec::Vec};

use super::cfg::{
    BasicBlockId, ControlFlowGraph, EdgeKind, InstructionKind, Place, SharedBorrowCtx, SinkSource,
};
use crate::{
    ast::{types::HrType, Expr, Item, Param, Pattern, Stmt},
    consent::sig_registry::{
        collect_program_decl_tables, ResolvedCall, ResolvedMethod, SigLookupCtx,
    },
    span::Span,
};

pub(super) fn build_shared_borrow_ctx(items: &[Item]) -> SharedBorrowCtx {
    collect_program_decl_tables(items)
}

impl ControlFlowGraph {
    #[inline]
    pub(super) fn sig_ctx(&self) -> SigLookupCtx<'_> {
        let ctx = &self.shared_ctx;
        SigLookupCtx {
            aliases: &ctx.type_aliases,
            structs: &ctx.struct_defs,
            enums: &ctx.enum_defs,
            struct_type_params: &ctx.struct_type_params,
            enum_type_params: &ctx.enum_type_params,
            generic_type_params: &self.generic_type_params,
            module_scope: self.module_scope.as_deref(),
        }
    }

    #[inline]
    pub(super) fn enclosing_returns_ref(&self) -> bool {
        self.return_type
            .as_ref()
            .is_some_and(|rt| self.type_is_non_static_for_thread(rt))
    }

    pub(super) fn resolve_call(&self, callee: &Expr) -> ResolvedCall<'_> {
        self.shared_ctx
            .sigs
            .resolve_call(callee, self.sig_ctx(), |n| self.var_types.get(n).cloned())
    }

    pub(super) fn resolve_method_call(&self, receiver: &Expr, method: &str) -> ResolvedMethod<'_> {
        let recv_ty = self.infer_expr_type_basic(receiver);
        self.shared_ctx
            .sigs
            .resolve_method_call(receiver, method, &recv_ty, self.sig_ctx(), |n| {
                self.var_types.contains_key(n)
            })
    }

    pub(super) fn lookup_scoped_depth(&self, name: &str) -> Option<usize> {
        self.lexical_scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(idx, sc)| {
                sc.iter()
                    .any(|loc| loc.name == name || loc.cfg_name == name)
                    .then_some(idx)
            })
    }

    pub(super) fn collect_closure_outer_captures(
        &self,
        params: &[Param],
        body_expr: Option<&Expr>,
        body_stmts: Option<&[Stmt]>,
    ) -> Vec<String> {
        let mut local_bound: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut captured = Vec::new();
        if let Some(expr) = body_expr {
            Self::collect_side_quest_captures_expr(
                expr,
                &self.var_types,
                &mut local_bound,
                &mut captured,
            );
        } else if let Some(stmts) = body_stmts {
            for s in stmts {
                Self::collect_side_quest_captures_stmt(
                    s,
                    &self.var_types,
                    &mut local_bound,
                    &mut captured,
                );
            }
        }
        captured
    }

    pub(super) fn collect_expr_closure_local_captures(&self, expr: &Expr, out: &mut Vec<String>) {
        match expr {
            Expr::Closure { params, body, .. } => {
                for v in self.collect_closure_outer_captures(params, Some(body), None) {
                    let cfg_v = self.resolve_cfg_var(&v);
                    if !out.contains(&cfg_v) {
                        out.push(cfg_v);
                    }
                }
            }
            Expr::Lambda { params, body, .. } => {
                for v in self.collect_closure_outer_captures(params, None, Some(body)) {
                    let cfg_v = self.resolve_cfg_var(&v);
                    if !out.contains(&cfg_v) {
                        out.push(cfg_v);
                    }
                }
            }
            Expr::Ident { name, .. } => {
                let cfg_name = self.resolve_cfg_var(name);
                if let Some(caps) = self.closure_captured_locals.get(&cfg_name) {
                    for v in caps {
                        if !out.contains(v) {
                            out.push(v.clone());
                        }
                    }
                }
            }
            Expr::Rebound { value, .. }
            | Expr::Cast { value, .. }
            | Expr::Some { value, .. }
            | Expr::Ok { value, .. }
            | Expr::Err { value, .. }
            | Expr::TryPropagate { value, .. } => {
                self.collect_expr_closure_local_captures(value, out);
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.collect_expr_closure_local_captures(v, out);
                }
            }
            Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
                for el in elements {
                    self.collect_expr_closure_local_captures(el, out);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.collect_expr_closure_local_captures(k, out);
                    self.collect_expr_closure_local_captures(v, out);
                }
            }
            Expr::IfExpr {
                then_body,
                else_body,
                ..
            } => {
                for body in [then_body.as_slice(), else_body.as_slice()] {
                    if let Some(tail) = crate::consent::tail_expr_of_stmts(body) {
                        self.collect_expr_closure_local_captures(tail, out);
                    }
                }
            }
            Expr::MatchExpr { arms, .. } => {
                for arm in arms {
                    if let Some(tail) = crate::consent::tail_expr_of_stmts(&arm.body) {
                        self.collect_expr_closure_local_captures(tail, out);
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn record_closure_local_captures_for_var(&mut self, dst_var: &str, expr: &Expr) {
        let mut caps = Vec::new();
        self.collect_expr_closure_local_captures(expr, &mut caps);
        if !caps.is_empty() {
            let entry = self
                .closure_captured_locals
                .entry(dst_var.to_string())
                .or_default();
            for c in caps {
                if c != dst_var && !entry.contains(&c) {
                    entry.push(c);
                }
            }
        }
    }

    pub(super) fn build_closure_like(
        &mut self,
        params: &[Param],
        body_expr: Option<&Expr>,
        body_stmts: Option<&[Stmt]>,
        span: Span,
        current_block: BasicBlockId,
        assigned_var: Option<&str>,
    ) -> BasicBlockId {
        let outer_captures: Vec<String> = self
            .collect_closure_outer_captures(params, body_expr, body_stmts)
            .into_iter()
            .map(|c| self.resolve_cfg_var(&c))
            .collect();
        let cl_ret_var = format!("__closure_ret_{}", self.next_point_id);
        let cl_exit_bb = self.new_block();

        self.emit_instruction(
            current_block,
            InstructionKind::VarDecl {
                var: cl_ret_var.clone(),
                is_mutable: false,
            },
            span,
        );
        self.emit_instruction(
            current_block,
            InstructionKind::Assign {
                target: Place::from_var(cl_ret_var.clone()),
                is_decl: true,
            },
            span,
        );

        let cl_scope_depth = self.lexical_scopes.len();
        self.push_lexical_scope();
        self.closure_return_targets
            .push((cl_ret_var.clone(), cl_exit_bb, cl_scope_depth));

        for param in params {
            let rty = self.resolve_type(&param.ty);
            let cfg_pname = self.alloc_cfg_var_name(&param.name, &rty);
            let shadowed = self.record_var_type(param.name.clone(), rty);
            let decl_pt = self.emit_instruction(
                current_block,
                InstructionKind::VarDecl {
                    var: cfg_pname.clone(),
                    is_mutable: param.is_mutable,
                },
                span,
            );
            self.emit_instruction(
                current_block,
                InstructionKind::Assign {
                    target: Place::from_var(cfg_pname.clone()),
                    is_decl: true,
                },
                span,
            );
            self.record_scoped_local(param.name.clone(), cfg_pname, decl_pt, shadowed, span);
        }

        let loan_before = self.next_loan_id;
        let blocks_start = self.blocks.len();
        let entry_inst_start = self.blocks[current_block.0].instructions.len();
        let saved_assign_place = self.current_assign_place.take();
        let body_end = if let Some(expr) = body_expr {
            let end = self.build_escaped_value_expr(
                expr,
                current_block,
                Some(cl_ret_var.as_str()),
                "<closure_ret>",
                span,
            );
            if self.arg_may_carry_ref(expr) {
                self.record_expr_ref_aliases(&cl_ret_var, expr);
            }
            end
        } else if let Some(stmts) = body_stmts {
            self.build_expr_body_in_current_scope_inner(
                stmts,
                current_block,
                Some(cl_ret_var.as_str()),
                true,
            )
        } else {
            current_block
        };
        self.current_assign_place = saved_assign_place;
        self.closure_return_targets.pop();

        let body_fell_through = !self.block_is_terminated(body_end);
        self.pop_lexical_scope(body_end);
        if body_fell_through {
            self.add_edge(body_end, cl_exit_bb, EdgeKind::Fallthrough);
        }

        let mut consumed_outer_single_use = false;
        if !outer_captures.is_empty() {
            let check_insts = |insts: &[super::cfg::Instruction]| {
                insts.iter().any(|inst| match &inst.kind {
                    InstructionKind::Move(moved) => {
                        outer_captures.contains(moved)
                            && (self.is_active_once_closure_var(moved)
                                || self
                                    .var_types
                                    .get(moved)
                                    .is_some_and(|t| self.type_is_single_use_or_crashout(t)))
                    }
                    _ => false,
                })
            };
            if check_insts(&self.blocks[current_block.0].instructions[entry_inst_start..])
                || self.blocks[blocks_start..]
                    .iter()
                    .any(|b| check_insts(&b.instructions))
            {
                consumed_outer_single_use = true;
            }
        }
        self.last_closure_was_single_use = consumed_outer_single_use;

        let ret_has_borrows =
            self.next_loan_id > loan_before || self.call_ref_aliases.contains_key(&cl_ret_var);
        if ret_has_borrows {
            self.var_types.insert(
                cl_ret_var.clone(),
                HrType::Ref(Box::new(HrType::Void), None),
            );
            self.emit_instruction(
                cl_exit_bb,
                InstructionKind::Use(Place::from_var(cl_ret_var.clone())),
                span,
            );
            self.emit_instruction(
                cl_exit_bb,
                InstructionKind::StorageDead(cl_ret_var.clone()),
                span,
            );
        }

        if let Some(av) = assigned_var.filter(|&a| a != "<call>") {
            let dst_depth = self.lookup_scoped_depth(av);
            for cap_var in &outer_captures {
                let cap_holds = self
                    .var_types
                    .get(cap_var)
                    .is_some_and(|t| self.type_can_hold_borrows(t));
                if cap_holds {
                    let entry = self.call_ref_aliases.entry(av.to_string()).or_default();
                    if cap_var != av && !entry.contains(cap_var) {
                        entry.push(cap_var.clone());
                    }
                    if let Some(ap) = self.current_assign_place.clone() {
                        if ap.root_name() == av && !ap.is_root() {
                            let pt = self.emit_instruction(cl_exit_bb, InstructionKind::Nop, span);
                            self.mut_sink_writes.push(super::cfg::MutSinkWrite {
                                point: pt,
                                sink_place: ap,
                                loan_ids: Vec::new(),
                                sources: alloc::vec![SinkSource::Var(cap_var.clone())],
                            });
                        }
                    }
                } else if let (Some(dd), Some(cd)) = (dst_depth, self.lookup_scoped_depth(cap_var))
                {
                    if dd < cd {
                        let target = Place::from_var(cap_var.clone());
                        let loan_id = self.next_loan_id;
                        self.next_loan_id += 1;
                        self.record_loan_metadata(loan_id, &target, Some(av));
                        self.emit_instruction(
                            cl_exit_bb,
                            InstructionKind::Borrow {
                                loan_id,
                                target,
                                is_mutable: false,
                            },
                            span,
                        );
                    }
                }
            }
        }

        cl_exit_bb
    }

    pub(super) fn collect_scrutinee_ref_roots(
        &self,
        scrutinee: &Expr,
        scrut_ty: &HrType,
    ) -> Vec<String> {
        if !self.type_can_hold_borrows(scrut_ty) {
            return Vec::new();
        }
        if let Some(p) = self.extract_place(scrutinee) {
            if !p.root.is_empty() {
                return alloc::vec![p.root];
            }
        }
        let mut rv = Vec::new();
        let mut rb = Vec::new();
        self.collect_returned_ref_exprs(scrutinee, &mut rv, &mut rb);
        rv
    }

    pub(super) fn bind_pattern_typed(
        &mut self,
        pattern: &Pattern,
        scrut_ty: Option<&HrType>,
        scrut_roots: &[String],
        block: BasicBlockId,
        span: Span,
    ) {
        let shared = alloc::rc::Rc::clone(&self.shared_ctx);
        let mut bindings: Vec<(String, Option<HrType>)> = Vec::new();
        crate::consent::type_resolution::walk_typed_pattern(
            pattern,
            scrut_ty,
            &shared.type_aliases,
            &shared.enum_defs,
            &shared.enum_type_params,
            &mut |name, bty| bindings.push((String::from(name), bty)),
        );
        for (name, bty_opt) in bindings {
            let eff_ty = HrType::or_void(bty_opt.clone());
            let cfg_bname = self.alloc_cfg_var_name(&name, &eff_ty);
            let shadowed = bty_opt
                .clone()
                .and_then(|bty| self.record_var_type(name.clone(), bty));
            let decl_pt = self.emit_instruction(
                block,
                InstructionKind::VarDecl {
                    var: cfg_bname.clone(),
                    is_mutable: false,
                },
                span,
            );
            self.emit_instruction(
                block,
                InstructionKind::Assign {
                    target: Place::from_var(cfg_bname.clone()),
                    is_decl: true,
                },
                span,
            );
            self.record_scoped_local(name.clone(), cfg_bname.clone(), decl_pt, shadowed, span);
            let holds = bty_opt
                .as_ref()
                .is_none_or(|t| self.type_can_hold_borrows(t));
            if holds && !scrut_roots.is_empty() {
                let entry = self.call_ref_aliases.entry(cfg_bname.clone()).or_default();
                for root in scrut_roots {
                    if root != &cfg_bname && !entry.contains(root) {
                        entry.push(root.clone());
                    }
                }
            }
        }
    }

    pub(super) fn collect_transitive_closure_captures(&self, roots: &[String]) -> Vec<String> {
        let mut out = roots.to_vec();
        let mut i = 0;
        while i < out.len() {
            if let Some(caps) = self.closure_captured_locals.get(&out[i]) {
                for c in caps {
                    if !out.contains(c) {
                        out.push(c.clone());
                    }
                }
            }
            i += 1;
        }
        out
    }

    pub(super) fn record_thread_spawn_captures(&mut self, args: &[Expr], span: Span) {
        let Some(first) = args.first() else {
            return;
        };
        let direct: Vec<String> = match first {
            Expr::Closure { params, body, .. } => self
                .collect_closure_outer_captures(params, Some(body), None)
                .into_iter()
                .map(|c| self.resolve_cfg_var(&c))
                .collect(),
            Expr::Lambda { params, body, .. } => self
                .collect_closure_outer_captures(params, None, Some(body))
                .into_iter()
                .map(|c| self.resolve_cfg_var(&c))
                .collect(),
            Expr::Ident { name, .. } => {
                let cfg_name = self.resolve_cfg_var(name);
                self.closure_captured_locals
                    .get(&cfg_name)
                    .cloned()
                    .unwrap_or_else(Vec::new)
            }
            _ => Vec::new(),
        };
        for cap_var in self.collect_transitive_closure_captures(&direct) {
            if self
                .var_types
                .get(&cap_var)
                .is_some_and(|t| self.type_is_non_static_for_thread(t))
            {
                self.side_quest_ref_captures.push((cap_var, span));
            }
        }
        for arg in &args[1..] {
            if let Expr::Ident { name, .. } = arg {
                let cfg_arg = self.resolve_cfg_var(name);
                if self
                    .var_types
                    .get(&cfg_arg)
                    .is_some_and(|t| self.type_is_non_static_for_thread(t))
                {
                    self.side_quest_ref_captures.push((cfg_arg, span));
                }
            } else {
                let aty = self.infer_expr_type_basic(arg);
                if self.type_is_non_static_for_thread(&aty) {
                    self.side_quest_ref_captures
                        .push((String::from("<thread_arg>"), span));
                }
            }
        }
    }

    #[inline]
    pub(super) fn is_active_once_closure_var(&self, name: &str) -> bool {
        self.lookup_scoped_decl_point(name)
            .is_some_and(|pt| self.single_use_closure_decls.contains(&pt))
    }

    #[inline]
    pub(super) fn mark_active_once_closure_var(&mut self, name: &str) {
        let mut found = None;
        for scope in self.lexical_scopes.iter().rev() {
            for local in scope.iter().rev() {
                if local.name == name || local.cfg_name == name {
                    found = Some((local.decl_point, local.cfg_name.clone()));
                    break;
                }
            }
            if found.is_some() {
                break;
            }
        }
        if let Some((pt, cfg_name)) = found {
            self.single_use_closure_decls.insert(pt);
            self.ever_single_use_closures.insert(cfg_name);
        }
    }

    pub(super) fn expr_is_inline_closure(expr: &Expr) -> bool {
        crate::consent::expr_can_yield_once_closure(expr)
    }

    pub(super) fn is_once_closure_ident(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Ident { name, .. } => self.is_active_once_closure_var(name),
            Expr::Cast { value, .. } => self.is_once_closure_ident(value),
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } if crate::consent::is_unconditional_block_if_expr(condition, else_body) => {
                crate::consent::tail_expr_of_stmts(then_body)
                    .is_some_and(|t| self.is_once_closure_ident(t))
            }
            _ => false,
        }
    }

    pub(super) fn build_callee_expr(
        &mut self,
        callee: &Expr,
        current_block: BasicBlockId,
    ) -> BasicBlockId {
        if self.is_once_closure_ident(callee) {
            let mut inner = callee;
            while let Expr::Cast { value, .. } = inner {
                inner = value;
            }
            self.build_expr(inner, current_block, Some("<call_once>"))
        } else {
            self.build_expr_as_use(callee, current_block)
        }
    }

    pub(super) fn build_rebound_expr(
        &mut self,
        value: &Expr,
        mut current_block: BasicBlockId,
        assigned_var: Option<&str>,
        span: Span,
    ) -> BasicBlockId {
        let was_once_var = self.is_once_closure_ident(value);
        self.last_closure_was_single_use = false;
        current_block = if let Expr::Ident { name, span: ispan } = value {
            let cfg_name = self.resolve_cfg_var(name);
            self.emit_instruction(
                current_block,
                InstructionKind::Use(Place::from_var(cfg_name)),
                *ispan,
            );
            if let Some(av) = assigned_var.filter(|&av| av != "<call>") {
                if self.arg_may_carry_ref(value) {
                    self.record_expr_ref_aliases(av, value);
                }
            }
            current_block
        } else if self.arg_may_carry_ref(value) {
            self.build_expr(value, current_block, assigned_var)
        } else {
            self.build_expr_as_use(value, current_block)
        };
        let inline_once = Self::expr_is_inline_closure(value) && self.last_closure_was_single_use;
        let val_ty = self.infer_expr_type_basic(value);
        if was_once_var || inline_once || self.type_is_single_use_or_crashout(&val_ty) {
            self.illegal_move_errors.push((
                String::from(
                    "🚫 Move Violation: Cannot rebound (clone) single-use Task, Crashout resource, or single-use closure",
                ),
                span,
            ));
        }
        current_block
    }

    pub(super) fn build_match_scrutinee_expr(
        &mut self,
        scrutinee: &Expr,
        scrut_ty: &HrType,
        arms: &[crate::ast::MatchArm],
        current_block: BasicBlockId,
        span: Span,
    ) -> BasicBlockId {
        if self.match_arms_extract_single_use(scrut_ty, arms) {
            let resolved = self.resolve_type(scrut_ty);
            if let HrType::Named(ename) | HrType::Generic(ename, _) = &resolved {
                if self.shared_ctx.crashout_types.contains(ename) {
                    let next = self.build_expr_as_use(scrutinee, current_block);
                    self.illegal_move_errors.push((
                        format!(
                            "🚫 Move Violation: Cannot destructure single-use or Crashout payload out of Crashout type '{ename}'"
                        ),
                        span,
                    ));
                    return next;
                }
            }
            self.build_expr(scrutinee, current_block, Some("<match>"))
        } else {
            self.build_expr(scrutinee, current_block, None)
        }
    }

    pub(super) fn build_arg_with_once_guard(
        &mut self,
        arg: &Expr,
        current_block: BasicBlockId,
        arg_assigned: Option<&str>,
        span: Span,
    ) -> BasicBlockId {
        let was_once_var = self.is_once_closure_ident(arg);
        self.last_closure_was_single_use = false;
        let eff_assigned = if was_once_var {
            Some("<call>")
        } else {
            arg_assigned
        };
        let next_bb = self.build_expr(arg, current_block, eff_assigned);
        if was_once_var || (Self::expr_is_inline_closure(arg) && self.last_closure_was_single_use) {
            self.illegal_move_errors.push((
                String::from(
                    "🚫 Move Violation: Single-use consuming closure cannot be passed or stored as a reusable function value",
                ),
                span,
            ));
        }
        next_bb
    }

    pub(super) fn build_escaped_value_expr(
        &mut self,
        expr: &Expr,
        current_block: BasicBlockId,
        assigned_var: Option<&str>,
        move_fallback: &str,
        span: Span,
    ) -> BasicBlockId {
        let was_once_var = self.is_once_closure_ident(expr);
        self.last_closure_was_single_use = false;
        let eff_assigned = assigned_var.or_else(|| {
            (was_once_var || self.type_is_single_use_or_crashout(&self.infer_expr_type_basic(expr)))
                .then_some(move_fallback)
        });
        let next_bb = self.build_expr(expr, current_block, eff_assigned);
        if was_once_var || (Self::expr_is_inline_closure(expr) && self.last_closure_was_single_use)
        {
            self.illegal_move_errors.push((
                String::from(
                    "🚫 Move Violation: Single-use consuming closure cannot be stored or returned as a reusable function value",
                ),
                span,
            ));
        }
        next_bb
    }

    pub(super) fn build_projected_expr(
        &mut self,
        expr: &Expr,
        mut current_block: BasicBlockId,
        assigned_var: Option<&str>,
        span: Span,
    ) -> BasicBlockId {
        let is_move = assigned_var.is_some()
            && self.type_is_single_use_or_crashout(&self.infer_expr_type_basic(expr));
        if !is_move {
            return match expr {
                Expr::FieldAccess { object, .. } => self.build_expr_as_use(object, current_block),
                Expr::Index { object, index, .. } => {
                    current_block = self.build_expr_as_use(object, current_block);
                    self.build_expr(index, current_block, None)
                }
                Expr::Deref { value, .. } => {
                    if self.extract_place(expr).is_some() {
                        self.build_expr_as_use(expr, current_block)
                    } else {
                        self.build_expr_as_use(value, current_block)
                    }
                }
                _ => current_block,
            };
        }

        enum CfgProjMove<'a> {
            OwnedRoot(&'a str),
            Rvalue(&'a Expr),
            BehindRef,
            IndexedCollection,
            OutOfCrashout(String),
        }

        fn classify<'a>(cfg: &ControlFlowGraph, e: &'a Expr) -> CfgProjMove<'a> {
            match e {
                Expr::Deref { .. } => CfgProjMove::BehindRef,
                Expr::Index { object, .. } => {
                    let obj_ty = cfg.resolve_type(&cfg.infer_expr_type_basic(object));
                    if matches!(obj_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                        CfgProjMove::BehindRef
                    } else if !matches!(obj_ty, HrType::Tuple(_)) {
                        CfgProjMove::IndexedCollection
                    } else {
                        classify_base(cfg, object)
                    }
                }
                Expr::FieldAccess { object, .. } => {
                    let obj_ty = cfg.resolve_type(&cfg.infer_expr_type_basic(object));
                    if matches!(obj_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                        return CfgProjMove::BehindRef;
                    }
                    if let HrType::Named(s) | HrType::Generic(s, _) = &obj_ty {
                        if cfg.shared_ctx.crashout_types.contains(s) {
                            return CfgProjMove::OutOfCrashout(s.clone());
                        }
                    }
                    classify_base(cfg, object)
                }
                Expr::Cast { value, .. } => classify(cfg, value),
                other => CfgProjMove::Rvalue(other),
            }
        }

        fn classify_base<'a>(cfg: &ControlFlowGraph, e: &'a Expr) -> CfgProjMove<'a> {
            match e {
                Expr::Ident { name, .. } => CfgProjMove::OwnedRoot(name.as_str()),
                Expr::SelfRef { .. } => CfgProjMove::BehindRef,
                Expr::Deref { .. }
                | Expr::Index { .. }
                | Expr::FieldAccess { .. }
                | Expr::Cast { .. } => classify(cfg, e),
                other => CfgProjMove::Rvalue(other),
            }
        }

        match classify(self, expr) {
            CfgProjMove::BehindRef => {
                current_block = self.emit_place_subexprs(expr, current_block);
                self.illegal_move_errors.push((
                    String::from(
                        "🚫 Move Violation: Cannot move single-use or Crashout value out from behind a reference",
                    ),
                    span,
                ));
                current_block
            }
            CfgProjMove::IndexedCollection => {
                current_block = self.emit_place_subexprs(expr, current_block);
                self.illegal_move_errors.push((
                    String::from(
                        "🚫 Move Violation: Cannot move single-use or Crashout element out of indexed collection; use withdraw instead",
                    ),
                    span,
                ));
                current_block
            }
            CfgProjMove::OutOfCrashout(sname) => {
                current_block = self.emit_place_subexprs(expr, current_block);
                self.illegal_move_errors.push((
                    format!(
                        "🚫 Move Violation: Cannot move single-use or Crashout field out of Crashout type '{sname}'"
                    ),
                    span,
                ));
                current_block
            }
            CfgProjMove::OwnedRoot(root_var) => {
                let root_owned = self.resolve_cfg_var(root_var);
                current_block = self.emit_place_subexprs(expr, current_block);
                self.emit_instruction(current_block, InstructionKind::Move(root_owned), span);
                current_block
            }
            CfgProjMove::Rvalue(rv) => self.build_expr(rv, current_block, assigned_var),
        }
    }

    pub(super) fn build_scoped_expr_stmts(
        &mut self,
        stmts: &[Stmt],
        start_block: BasicBlockId,
        assigned_var: Option<&str>,
    ) -> BasicBlockId {
        self.push_lexical_scope();
        let end =
            self.build_expr_body_in_current_scope_inner(stmts, start_block, assigned_var, false);
        self.pop_lexical_scope(end);
        end
    }

    pub(super) fn build_scoped_branch_stmts_no_once(
        &mut self,
        stmts: &[Stmt],
        start_block: BasicBlockId,
        assigned_var: Option<&str>,
    ) -> BasicBlockId {
        self.push_lexical_scope();
        let end =
            self.build_expr_body_in_current_scope_inner(stmts, start_block, assigned_var, true);
        self.pop_lexical_scope(end);
        end
    }

    pub(super) fn build_expr_body_in_current_scope_inner(
        &mut self,
        stmts: &[Stmt],
        mut current_block: BasicBlockId,
        assigned_var: Option<&str>,
        reject_once_closure_tail: bool,
    ) -> BasicBlockId {
        let mut inner_loops = Vec::new();
        match stmts.split_last() {
            Some((Stmt::ExprStmt { expr, span }, prefix)) => {
                for s in prefix {
                    current_block = self.build_stmt(s, current_block, &mut inner_loops);
                }
                if let Some(av) = assigned_var.filter(|&a| a != "<call>") {
                    if self.arg_may_carry_ref(expr) {
                        self.record_expr_ref_aliases(av, expr);
                    }
                }
                current_block = if reject_once_closure_tail {
                    self.build_escaped_value_expr(
                        expr,
                        current_block,
                        assigned_var,
                        "<branch>",
                        *span,
                    )
                } else {
                    let was_once = self.is_once_closure_ident(expr);
                    self.last_closure_was_single_use = false;
                    let eff_assigned = assigned_var.or_else(|| {
                        (was_once
                            || self
                                .type_is_single_use_or_crashout(&self.infer_expr_type_basic(expr)))
                        .then_some("<block>")
                    });
                    let next = self.build_expr(expr, current_block, eff_assigned);
                    self.last_closure_was_single_use = was_once
                        || (Self::expr_is_inline_closure(expr) && self.last_closure_was_single_use);
                    next
                };
                if !self.block_is_terminated(current_block) {
                    self.emit_instruction(
                        current_block,
                        InstructionKind::StorageDead(String::new()),
                        *span,
                    );
                }
                current_block
            }
            Some((Stmt::Block { stmts: inner, .. }, prefix)) => {
                for s in prefix {
                    current_block = self.build_stmt(s, current_block, &mut inner_loops);
                }
                if reject_once_closure_tail {
                    self.build_scoped_branch_stmts_no_once(inner, current_block, assigned_var)
                } else {
                    self.build_scoped_expr_stmts(inner, current_block, assigned_var)
                }
            }
            Some((
                Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body: Some(eb),
                    ..
                },
                prefix,
            )) => {
                for s in prefix {
                    current_block = self.build_stmt(s, current_block, &mut inner_loops);
                }
                current_block = self.build_expr(condition, current_block, None);
                let join_block = self.new_block();
                let then_block = self.new_block();
                self.add_edge(current_block, then_block, EdgeKind::Branch);
                let then_end =
                    self.build_scoped_branch_stmts_no_once(then_body, then_block, assigned_var);
                if !self.block_is_terminated(then_end) {
                    self.add_edge(then_end, join_block, EdgeKind::Fallthrough);
                }
                let mut cur_cond_bb = current_block;
                for (eif_cond, eif_body) in else_if_clauses {
                    let eif_cond_bb = self.new_block();
                    self.add_edge(cur_cond_bb, eif_cond_bb, EdgeKind::Branch);
                    let cond_end = self.build_expr(eif_cond, eif_cond_bb, None);
                    let eif_then_bb = self.new_block();
                    self.add_edge(cond_end, eif_then_bb, EdgeKind::Branch);
                    let eif_end =
                        self.build_scoped_branch_stmts_no_once(eif_body, eif_then_bb, assigned_var);
                    if !self.block_is_terminated(eif_end) {
                        self.add_edge(eif_end, join_block, EdgeKind::Fallthrough);
                    }
                    cur_cond_bb = cond_end;
                }
                let else_block = self.new_block();
                self.add_edge(cur_cond_bb, else_block, EdgeKind::Branch);
                let else_end = self.build_scoped_branch_stmts_no_once(eb, else_block, assigned_var);
                if !self.block_is_terminated(else_end) {
                    self.add_edge(else_end, join_block, EdgeKind::Fallthrough);
                }
                self.last_closure_was_single_use = false;
                join_block
            }
            Some((
                Stmt::Match {
                    scrutinee,
                    arms,
                    span,
                },
                prefix,
            )) => {
                for s in prefix {
                    current_block = self.build_stmt(s, current_block, &mut inner_loops);
                }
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
                self.last_closure_was_single_use = false;
                join_block
            }
            _ => {
                for s in stmts {
                    current_block = self.build_stmt(s, current_block, &mut inner_loops);
                }
                current_block
            }
        }
    }
}
