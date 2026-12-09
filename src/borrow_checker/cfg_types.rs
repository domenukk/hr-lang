//! Basic expression type inference and `side_quest` capture analysis for [`ControlFlowGraph`].

use alloc::{boxed::Box, string::String, vec::Vec};

use super::cfg::ControlFlowGraph;
use crate::ast::{types::HrType, Expr, Pattern, Stmt};

impl ControlFlowGraph {
    pub(super) fn infer_expr_type_basic(&self, expr: &Expr) -> HrType {
        match expr {
            Expr::IntLit { .. } | Expr::Length { .. } => HrType::Int,
            Expr::FloatLit { .. } => HrType::Float,
            Expr::StringLit { .. }
            | Expr::TemplateLit { .. }
            | Expr::StringInterpolation { .. } => HrType::Str,
            Expr::CharLit { .. } => HrType::Char,
            Expr::BoolLit { .. } => HrType::Bool,
            Expr::Ref { value, .. } => {
                HrType::Ref(Box::new(self.infer_expr_type_basic(value)), None)
            }
            Expr::RefMut { value, .. } => {
                HrType::RefMut(Box::new(self.infer_expr_type_basic(value)), None)
            }
            Expr::Deref { value, .. } => {
                match self.resolve_type(&self.infer_expr_type_basic(value)) {
                    HrType::Ref(inner, _) | HrType::RefMut(inner, _) => self.resolve_type(&inner),
                    other => other,
                }
            }
            Expr::Ident { name, .. } => self
                .var_types
                .get(name)
                .map(|t| self.resolve_type(t))
                .unwrap_or_else(|| HrType::Named(String::from("Unknown"))),
            Expr::SelfRef { .. } => self
                .var_types
                .get(crate::middle::PARAM_SELF)
                .map(|t| self.resolve_type(t))
                .unwrap_or_else(|| HrType::Named(String::from("Unknown"))),
            Expr::Call { callee, .. } => self
                .resolve_call(callee)
                .inferred_return_type(self.sig_ctx())
                .map_or(HrType::Str, |t| self.resolve_type(&t)),
            Expr::MethodCall {
                receiver, method, ..
            } => self.infer_method_return_type_basic(receiver, method),
            Expr::HashMapLit { entries, .. } => {
                let (k_ty, v_ty) = entries
                    .first()
                    .map_or((HrType::Void, HrType::Void), |(k, v)| {
                        (self.infer_expr_type_basic(k), self.infer_expr_type_basic(v))
                    });
                HrType::HashMap(Box::new(k_ty), Box::new(v_ty))
            }
            Expr::TryPropagate { value, .. } => {
                match self.resolve_type(&self.infer_expr_type_basic(value)) {
                    HrType::Option(inner) | HrType::Result(inner, _) => self.resolve_type(&inner),
                    other => other,
                }
            }
            Expr::ArrayLit { elements, .. } => {
                let elem_t = elements
                    .first()
                    .map_or(HrType::Void, |e| self.infer_expr_type_basic(e));
                HrType::Array(Box::new(elem_t))
            }
            Expr::FieldAccess { object, field, .. } => {
                let mut base_ty = self.resolve_type(&self.infer_expr_type_basic(object));
                while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = base_ty {
                    base_ty = self.resolve_type(&inner);
                }
                match base_ty {
                    HrType::Tuple(elems) => match field.parse::<usize>() {
                        Ok(idx) => elems
                            .get(idx)
                            .map_or(HrType::Void, |t| self.resolve_type(t)),
                        Err(_non_numeric) => HrType::Void,
                    },
                    HrType::Named(struct_name) => HrType::or_str(
                        self.sig_ctx()
                            .lookup_struct_field_resolved(&struct_name, &[], field),
                    ),
                    HrType::Generic(struct_name, type_args) => {
                        HrType::or_str(self.sig_ctx().lookup_struct_field_resolved(
                            &struct_name,
                            &type_args,
                            field,
                        ))
                    }
                    _ => HrType::Str,
                }
            }
            Expr::Index { object, index, .. } => {
                let mut base_ty = self.resolve_type(&self.infer_expr_type_basic(object));
                while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = base_ty {
                    base_ty = self.resolve_type(&inner);
                }
                match base_ty {
                    HrType::Tuple(elems) => {
                        if let Expr::IntLit { value, .. } = index.as_ref() {
                            if *value >= 0 {
                                return elems
                                    .get(*value as usize)
                                    .map_or(HrType::Void, |t| self.resolve_type(t));
                            }
                        }
                        HrType::Str
                    }
                    HrType::Array(inner) => self.resolve_type(&inner),
                    HrType::Str => HrType::Char,
                    HrType::HashMap(_, v) => self.resolve_type(&v),
                    _ => HrType::Str,
                }
            }
            Expr::Rebound { value, .. } => self.infer_expr_type_basic(value),
            Expr::BinaryOp { left, op, .. } => match op {
                crate::ast::BinOp::Eq
                | crate::ast::BinOp::Ne
                | crate::ast::BinOp::Lt
                | crate::ast::BinOp::Gt
                | crate::ast::BinOp::Le
                | crate::ast::BinOp::Ge
                | crate::ast::BinOp::And
                | crate::ast::BinOp::Or => HrType::Bool,
                crate::ast::BinOp::Concat => HrType::Str,
                _ => self.infer_expr_type_basic(left),
            },
            Expr::Cast { target_type, .. } => self.resolve_type(target_type),
            Expr::TupleLit { elements, .. } => {
                let types = elements
                    .iter()
                    .map(|e| self.infer_expr_type_basic(e))
                    .collect();
                HrType::Tuple(types)
            }
            Expr::StructLit { name, fields, .. } => {
                if self.sig_ctx().lookup_struct_type_params(name).is_some() {
                    let field_tys: Vec<(&str, HrType)> = fields
                        .iter()
                        .map(|(fnm, fexpr)| (fnm.as_str(), self.infer_expr_type_basic(fexpr)))
                        .collect();
                    self.sig_ctx().infer_struct_lit_type(name, &field_tys)
                } else {
                    HrType::Named(name.clone())
                }
            }
            Expr::IfExpr {
                then_body,
                else_body,
                ..
            } => {
                let check_stmt = |stmt: Option<&Stmt>| -> Option<HrType> {
                    match stmt {
                        Some(Stmt::ExprStmt { expr, .. }) => Some(self.infer_expr_type_basic(expr)),
                        Some(Stmt::Return {
                            value: Some(expr), ..
                        }) => Some(self.infer_expr_type_basic(expr)),
                        _ => None,
                    }
                };
                HrType::or_void(
                    check_stmt(then_body.last()).or_else(|| check_stmt(else_body.last())),
                )
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                let scrut_ty = self.infer_expr_type_basic(scrutinee);
                let ctx = self.sig_ctx();
                for arm in arms {
                    let tail_expr = match arm.body.last() {
                        Some(Stmt::ExprStmt { expr, .. })
                        | Some(Stmt::Return {
                            value: Some(expr), ..
                        }) => Some(expr),
                        _ => None,
                    };
                    if let Some(expr) = tail_expr {
                        if let Expr::Ident { name, .. } = expr {
                            let mut bound_ty: Option<HrType> = None;
                            crate::consent::type_resolution::walk_typed_pattern(
                                &arm.pattern,
                                Some(&scrut_ty),
                                ctx.aliases,
                                ctx.enums,
                                ctx.enum_type_params,
                                &mut |n, ty| {
                                    if n == name {
                                        bound_ty = ty;
                                    }
                                },
                            );
                            if let Some(bt) = bound_ty.filter(|t| !matches!(t, HrType::Void)) {
                                return bt;
                            }
                        }
                        return self.infer_expr_type_basic(expr);
                    }
                }
                HrType::Void
            }
            Expr::Some { value, .. } => HrType::Option(Box::new(self.infer_expr_type_basic(value))),
            Expr::None { .. } => HrType::Option(Box::new(HrType::Void)),
            Expr::Ok { value, .. } => HrType::Result(
                Box::new(self.infer_expr_type_basic(value)),
                Box::new(HrType::Void),
            ),
            Expr::Err { value, .. } => HrType::Result(
                Box::new(HrType::Void),
                Box::new(self.infer_expr_type_basic(value)),
            ),
            Expr::Closure { params, body, .. } => {
                let ps = params.iter().map(|p| self.resolve_type(&p.ty)).collect();
                HrType::Function(ps, Box::new(self.infer_expr_type_basic(body)))
            }
            Expr::Lambda { params, body, .. } => {
                let ps = params.iter().map(|p| self.resolve_type(&p.ty)).collect();
                let ret = crate::consent::tail_expr_of_stmts(body)
                    .map_or(HrType::Void, |e| self.infer_expr_type_basic(e));
                HrType::Function(ps, Box::new(ret))
            }
            Expr::SideQuest { body, .. } => {
                let ret = crate::consent::tail_expr_of_stmts(body)
                    .map_or(HrType::Void, |e| self.infer_expr_type_basic(e));
                HrType::Generic(String::from("Task"), alloc::vec![ret])
            }
            Expr::Loot { handle, .. } => {
                match self.resolve_type(&self.infer_expr_type_basic(handle)) {
                    HrType::Generic(name, args) if name == "Task" && !args.is_empty() => {
                        self.resolve_type(&args[0])
                    }
                    other => other,
                }
            }
            _ => HrType::Str,
        }
    }

    pub(super) fn infer_method_return_type_basic(&self, receiver: &Expr, method: &str) -> HrType {
        self.resolve_method_call(receiver, method)
            .inferred_return_type(self.sig_ctx())
            .map_or(HrType::Str, |t| self.resolve_type(&t))
    }

    #[inline]
    pub(crate) fn type_can_hold_borrows(&self, ty: &HrType) -> bool {
        crate::consent::type_resolution::type_can_hold_borrows_full(ty, self.sig_ctx())
    }

    #[inline]
    pub(crate) fn type_is_non_static_for_thread(&self, ty: &HrType) -> bool {
        crate::consent::type_resolution::type_has_ref_or_generic_param_full(ty, self.sig_ctx())
    }

    #[inline]
    pub(super) fn type_contains_ref_mut_out_slot(&self, ty: &HrType, allow_unk: bool) -> bool {
        crate::consent::type_resolution::type_contains_ref_mut_out_slot_full(
            ty,
            self.sig_ctx(),
            allow_unk,
        )
    }

    #[inline]
    pub(super) fn extract_ref_mut_sink_pointee(&self, ty: &HrType) -> Option<HrType> {
        crate::consent::type_resolution::extract_ref_mut_sink_pointee_full(ty, self.sig_ctx(), true)
    }

    #[inline]
    pub(super) fn max_type_ref_depth(&self, ty: &HrType) -> Option<usize> {
        crate::consent::type_resolution::max_type_ref_depth_full(ty, self.sig_ctx())
    }

    pub(super) fn extract_mut_arg_places(&self, expr: &Expr) -> Vec<super::cfg::Place> {
        let push_unique = |out: &mut Vec<super::cfg::Place>, p: super::cfg::Place| {
            if !out.contains(&p) {
                out.push(p);
            }
        };
        match expr {
            Expr::RefMut { value, .. } => {
                if let Some(p) = self.extract_place(value) {
                    alloc::vec![p]
                } else {
                    self.extract_mut_arg_places(value)
                }
            }
            Expr::Ref { value, .. }
            | Expr::Rebound { value, .. }
            | Expr::Cast { value, .. }
            | Expr::Some { value, .. }
            | Expr::Ok { value, .. }
            | Expr::Err { value, .. }
            | Expr::TryPropagate { value, .. } => self.extract_mut_arg_places(value),
            Expr::StructLit { fields, .. } => {
                let mut out = Vec::new();
                for (_, v) in fields {
                    for p in self.extract_mut_arg_places(v) {
                        push_unique(&mut out, p);
                    }
                }
                out
            }
            Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
                let mut out = Vec::new();
                for el in elements {
                    for p in self.extract_mut_arg_places(el) {
                        push_unique(&mut out, p);
                    }
                }
                out
            }
            Expr::HashMapLit { entries, .. } => {
                let mut out = Vec::new();
                for (k, v) in entries {
                    for p in self.extract_mut_arg_places(k) {
                        push_unique(&mut out, p);
                    }
                    for p in self.extract_mut_arg_places(v) {
                        push_unique(&mut out, p);
                    }
                }
                out
            }
            Expr::Call { args, .. } => {
                let mut out = Vec::new();
                for a in args {
                    let aty = self.infer_expr_type_basic(a);
                    if matches!(a, Expr::RefMut { .. })
                        || matches!(aty, HrType::RefMut(..))
                        || self.type_contains_ref_mut_out_slot(&aty, true)
                    {
                        for p in self.extract_mut_arg_places(a) {
                            push_unique(&mut out, p);
                        }
                    }
                }
                out
            }
            Expr::MethodCall { receiver, args, .. } => {
                let mut out = Vec::new();
                for cand in core::iter::once(receiver.as_ref()).chain(args.iter()) {
                    let cty = self.infer_expr_type_basic(cand);
                    if matches!(cand, Expr::RefMut { .. })
                        || matches!(cty, HrType::RefMut(..))
                        || self.type_contains_ref_mut_out_slot(&cty, true)
                    {
                        for p in self.extract_mut_arg_places(cand) {
                            push_unique(&mut out, p);
                        }
                    }
                }
                out
            }
            Expr::IfExpr {
                then_body,
                else_body,
                ..
            } => {
                let mut out = Vec::new();
                for body in [then_body.as_slice(), else_body.as_slice()] {
                    if let Some(tail) = crate::consent::tail_expr_of_stmts(body) {
                        for p in self.extract_mut_arg_places(tail) {
                            push_unique(&mut out, p);
                        }
                    }
                }
                out
            }
            Expr::MatchExpr { arms, .. } => {
                let mut out = Vec::new();
                for arm in arms {
                    if let Some(tail) = crate::consent::tail_expr_of_stmts(&arm.body) {
                        for p in self.extract_mut_arg_places(tail) {
                            push_unique(&mut out, p);
                        }
                    }
                }
                out
            }
            _ => {
                let ty = self.infer_expr_type_basic(expr);
                let is_unk = matches!(ty, HrType::Void | HrType::RefMut(..))
                    || matches!(&ty, HrType::Named(s) if s == "Unknown");
                if is_unk || self.type_contains_ref_mut_out_slot(&ty, true) {
                    return self
                        .extract_place(expr)
                        .map_or_else(Vec::new, |p| alloc::vec![p.project_deref()]);
                }
                Vec::new()
            }
        }
    }

    pub(super) fn extract_receiver_sink_places(
        &self,
        receiver: &Expr,
        recv_ty: &HrType,
    ) -> Vec<super::cfg::Place> {
        if matches!(recv_ty, HrType::RefMut(..)) {
            return self.extract_mut_arg_places(receiver);
        }
        self.extract_place(receiver)
            .map_or_else(Vec::new, |p| alloc::vec![p])
    }

    pub(super) fn upgrade_empty_container_var(
        &mut self,
        var_name: &str,
        elem_ty: &HrType,
        is_map: bool,
    ) {
        if !self.type_is_non_static_for_thread(elem_ty) {
            return;
        }
        if let Some(cur) = self.var_types.get(var_name).cloned() {
            match cur {
                HrType::Array(inner) if matches!(inner.as_ref(), HrType::Void) && !is_map => {
                    self.var_types.insert(
                        var_name.to_string(),
                        HrType::Array(Box::new(elem_ty.clone())),
                    );
                }
                HrType::HashMap(k, v) if matches!(v.as_ref(), HrType::Void) && is_map => {
                    self.var_types.insert(
                        var_name.to_string(),
                        HrType::HashMap(k, Box::new(elem_ty.clone())),
                    );
                }
                _ => {}
            }
        }
    }

    pub(super) fn record_expr_ref_aliases(&mut self, dst_var: &str, expr: &Expr) {
        let mut rv = Vec::new();
        let mut rb = Vec::new();
        self.collect_returned_ref_exprs(expr, &mut rv, &mut rb);
        rv.retain(|v| {
            v != dst_var
                && self
                    .var_types
                    .get(v)
                    .is_some_and(|t| self.type_can_hold_borrows(t))
        });
        if !rv.is_empty() {
            let entry = self
                .call_ref_aliases
                .entry(dst_var.to_string())
                .or_default();
            for v in rv {
                if !entry.contains(&v) {
                    entry.push(v);
                }
            }
        }
    }

    fn match_loans_in_range_by_places(
        &self,
        loan_range: core::ops::Range<usize>,
        places: &[super::cfg::Place],
    ) -> Vec<usize> {
        if places.is_empty() || loan_range.is_empty() {
            return Vec::new();
        }
        let mut matched = Vec::new();
        for blk in &self.blocks {
            for inst in &blk.instructions {
                if let super::cfg::InstructionKind::Borrow {
                    loan_id, target, ..
                } = &inst.kind
                {
                    if loan_range.contains(loan_id)
                        && places.contains(target)
                        && !matched.contains(loan_id)
                    {
                        matched.push(*loan_id);
                    }
                }
            }
        }
        matched
    }

    pub(super) fn record_value_into_sinks(
        &mut self,
        point: super::cfg::PointId,
        sinks: &[super::cfg::Place],
        value: &Expr,
        loan_range: core::ops::Range<usize>,
    ) {
        let mut loan_ids: Vec<usize> = loan_range
            .clone()
            .filter(|lid| !self.non_returning_call_loans.contains(lid))
            .collect();
        let mut sv = Vec::new();
        let mut sb = Vec::new();
        self.collect_returned_ref_exprs(value, &mut sv, &mut sb);
        sv.retain(|v| {
            self.var_types
                .get(v)
                .is_none_or(|t| self.type_can_hold_borrows(t))
        });
        if loan_ids.is_empty() && !sb.is_empty() {
            loan_ids = self.match_loans_in_range_by_places(1..self.next_loan_id, &sb);
        }
        if loan_ids.is_empty() && sv.is_empty() {
            return;
        }
        let sources: Vec<super::cfg::SinkSource> =
            sv.into_iter().map(super::cfg::SinkSource::Var).collect();
        for sp in sinks {
            self.mut_sink_writes.push(super::cfg::MutSinkWrite {
                point,
                sink_place: sp.clone(),
                loan_ids: loan_ids.clone(),
                sources: sources.clone(),
            });
        }
    }

    fn peel_cfg_sink_exprs<'a>(
        &self,
        expr: &'a Expr,
        target_depth: usize,
        out_vals: &mut Vec<&'a Expr>,
        out_higher: &mut Vec<&'a Expr>,
    ) {
        let ty = self.infer_expr_type_basic(expr);
        if self
            .max_type_ref_depth(&ty)
            .is_none_or(|d| d <= target_depth)
        {
            out_vals.push(expr);
            return;
        }
        match expr {
            Expr::Ref { value, .. }
            | Expr::RefMut { value, .. }
            | Expr::Rebound { value, .. }
            | Expr::Cast { value, .. }
            | Expr::Some { value, .. }
            | Expr::Ok { value, .. }
            | Expr::Err { value, .. }
            | Expr::TryPropagate { value, .. } => {
                self.peel_cfg_sink_exprs(value, target_depth, out_vals, out_higher);
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.peel_cfg_sink_exprs(v, target_depth, out_vals, out_higher);
                }
            }
            Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
                for el in elements {
                    self.peel_cfg_sink_exprs(el, target_depth, out_vals, out_higher);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.peel_cfg_sink_exprs(k, target_depth, out_vals, out_higher);
                    self.peel_cfg_sink_exprs(v, target_depth, out_vals, out_higher);
                }
            }
            Expr::IfExpr {
                then_body,
                else_body,
                ..
            } => {
                for body in [then_body.as_slice(), else_body.as_slice()] {
                    if let Some(tail) = crate::consent::tail_expr_of_stmts(body) {
                        self.peel_cfg_sink_exprs(tail, target_depth, out_vals, out_higher);
                    }
                }
            }
            Expr::MatchExpr { arms, .. } => {
                for arm in arms {
                    if let Some(tail) = crate::consent::tail_expr_of_stmts(&arm.body) {
                        self.peel_cfg_sink_exprs(tail, target_depth, out_vals, out_higher);
                    }
                }
            }
            _ => out_higher.push(expr),
        }
    }

    pub(super) fn record_arg_into_typed_sinks(
        &mut self,
        point: super::cfg::PointId,
        sinks: &[super::cfg::Place],
        sink_pointee_ty: &HrType,
        arg: &Expr,
        loan_range: core::ops::Range<usize>,
    ) {
        let arg_ty = self.infer_expr_type_basic(arg);
        let sink_depth = self.max_type_ref_depth(sink_pointee_ty);
        let arg_depth = self.max_type_ref_depth(&arg_ty);
        if let (Some(sd), Some(ad)) = (sink_depth, arg_depth) {
            if ad > sd && sd > 0 {
                let mut peeled_vals = Vec::new();
                let mut peeled_higher = Vec::new();
                self.peel_cfg_sink_exprs(arg, sd, &mut peeled_vals, &mut peeled_higher);

                for sub in peeled_vals {
                    let sub_ty = self.infer_expr_type_basic(sub);
                    if !self.arg_may_carry_ref(sub) && !self.type_can_hold_borrows(&sub_ty) {
                        continue;
                    }
                    let mut sv = Vec::new();
                    let mut sb = Vec::new();
                    self.collect_returned_ref_exprs(sub, &mut sv, &mut sb);
                    sv.retain(|v| {
                        self.var_types
                            .get(v)
                            .is_none_or(|t| self.type_can_hold_borrows(t))
                    });
                    let matched_loans =
                        self.match_loans_in_range_by_places(loan_range.clone(), &sb);
                    if matched_loans.is_empty() && sv.is_empty() {
                        continue;
                    }
                    let sources: Vec<super::cfg::SinkSource> =
                        sv.into_iter().map(super::cfg::SinkSource::Var).collect();
                    for sp in sinks {
                        self.mut_sink_writes.push(super::cfg::MutSinkWrite {
                            point,
                            sink_place: sp.clone(),
                            loan_ids: matched_loans.clone(),
                            sources: sources.clone(),
                        });
                    }
                }

                for hi_expr in peeled_higher {
                    let inner_sources: Vec<super::cfg::SinkSource> = self
                        .extract_mut_arg_places(hi_expr)
                        .into_iter()
                        .map(|p| {
                            if p.projections.contains(&super::place::Projection::Deref) {
                                super::cfg::SinkSource::Pointee(p)
                            } else {
                                super::cfg::SinkSource::Var(p.root)
                            }
                        })
                        .collect();
                    if !inner_sources.is_empty() {
                        for sp in sinks {
                            self.mut_sink_writes.push(super::cfg::MutSinkWrite {
                                point,
                                sink_place: sp.clone(),
                                loan_ids: Vec::new(),
                                sources: inner_sources.clone(),
                            });
                        }
                    }
                }
                return;
            }
        }
        if !self.arg_may_carry_ref(arg) && !self.type_can_hold_borrows(&arg_ty) {
            return;
        }
        self.record_value_into_sinks(point, sinks, arg, loan_range);
    }

    pub(super) fn record_call_sibling_out_params(
        &mut self,
        point: super::cfg::PointId,
        args: &[Expr],
        param_sink_pointee: impl Fn(usize) -> Option<HrType>,
        arg_ranges: &[core::ops::Range<usize>],
    ) {
        let sinks: Vec<(usize, Vec<super::cfg::Place>, HrType)> = args
            .iter()
            .enumerate()
            .filter_map(|(i, arg)| {
                let arg_ty = self.infer_expr_type_basic(arg);
                let pointee = self
                    .extract_ref_mut_sink_pointee(&arg_ty)
                    .or_else(|| param_sink_pointee(i))?;
                let places = self.extract_mut_arg_places(arg);
                (!places.is_empty()).then_some((i, places, pointee))
            })
            .collect();

        for (si, places, pointee_ty) in &sinks {
            for (j, arg) in args.iter().enumerate() {
                if j == *si {
                    continue;
                }
                self.record_arg_into_typed_sinks(
                    point,
                    places,
                    pointee_ty,
                    arg,
                    arg_ranges[j].clone(),
                );
            }
        }
    }

    pub(super) fn collect_side_quest_captures_stmt(
        stmt: &Stmt,
        outer_vars: &crate::rustc_hash::FxHashMap<String, HrType>,
        local_bound: &mut Vec<String>,
        captured: &mut Vec<String>,
    ) {
        match stmt {
            Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                Self::collect_side_quest_captures_expr(value, outer_vars, local_bound, captured);
                local_bound.push(name.clone());
            }
            Stmt::Destructure { pattern, value, .. } => {
                Self::collect_side_quest_captures_expr(value, outer_vars, local_bound, captured);
                Self::bind_pattern_names(pattern, local_bound);
            }
            Stmt::Assignment { target, value, .. } => {
                Self::collect_side_quest_captures_expr(target, outer_vars, local_bound, captured);
                Self::collect_side_quest_captures_expr(value, outer_vars, local_bound, captured);
            }
            Stmt::ExprStmt { expr, .. }
            | Stmt::Print { expr, .. }
            | Stmt::PrintErr { expr, .. } => {
                Self::collect_side_quest_captures_expr(expr, outer_vars, local_bound, captured);
            }
            Stmt::ReadIn { target, .. } => {
                if !local_bound.iter().any(|b| b == target)
                    && outer_vars.contains_key(target)
                    && !captured.iter().any(|c| c == target)
                {
                    captured.push(target.clone());
                }
            }
            Stmt::Return { value: Some(e), .. } | Stmt::Break { value: Some(e), .. } => {
                Self::collect_side_quest_captures_expr(e, outer_vars, local_bound, captured);
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => {
                Self::collect_side_quest_captures_expr(
                    condition,
                    outer_vars,
                    local_bound,
                    captured,
                );
                let saved = local_bound.len();
                for s in then_body {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
                for (c, b) in else_if_clauses {
                    Self::collect_side_quest_captures_expr(c, outer_vars, local_bound, captured);
                    for s in b {
                        Self::collect_side_quest_captures_stmt(
                            s,
                            outer_vars,
                            local_bound,
                            captured,
                        );
                    }
                    local_bound.truncate(saved);
                }
                if let Some(eb) = else_body {
                    for s in eb {
                        Self::collect_side_quest_captures_stmt(
                            s,
                            outer_vars,
                            local_bound,
                            captured,
                        );
                    }
                    local_bound.truncate(saved);
                }
            }
            Stmt::While {
                condition, body, ..
            } => {
                Self::collect_side_quest_captures_expr(
                    condition,
                    outer_vars,
                    local_bound,
                    captured,
                );
                let saved = local_bound.len();
                for s in body {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
            }
            Stmt::For {
                variable,
                iterable,
                body,
                ..
            } => {
                Self::collect_side_quest_captures_expr(iterable, outer_vars, local_bound, captured);
                let saved = local_bound.len();
                local_bound.push(variable.clone());
                for s in body {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
            }
            Stmt::Loop { body: inner, .. } | Stmt::Block { stmts: inner, .. } => {
                let saved = local_bound.len();
                for s in inner {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                Self::collect_side_quest_captures_expr(
                    scrutinee,
                    outer_vars,
                    local_bound,
                    captured,
                );
                for arm in arms {
                    let saved = local_bound.len();
                    Self::bind_pattern_names(&arm.pattern, local_bound);
                    for s in &arm.body {
                        Self::collect_side_quest_captures_stmt(
                            s,
                            outer_vars,
                            local_bound,
                            captured,
                        );
                    }
                    local_bound.truncate(saved);
                }
            }
            _ => {}
        }
    }

    fn bind_pattern_names(pat: &Pattern, local_bound: &mut Vec<String>) {
        match pat {
            Pattern::Ident(name) => local_bound.push(name.clone()),
            Pattern::Some(i) | Pattern::Ok(i) | Pattern::Err(i) => {
                Self::bind_pattern_names(i, local_bound);
            }
            Pattern::Tuple(ps) | Pattern::Variant { bindings: ps, .. } => {
                for p in ps {
                    Self::bind_pattern_names(p, local_bound);
                }
            }
            Pattern::Struct { fields, .. } => {
                for (_, p) in fields {
                    Self::bind_pattern_names(p, local_bound);
                }
            }
            _ => {}
        }
    }

    pub(super) fn collect_side_quest_captures_expr(
        expr: &Expr,
        outer_vars: &crate::rustc_hash::FxHashMap<String, HrType>,
        local_bound: &mut Vec<String>,
        captured: &mut Vec<String>,
    ) {
        match expr {
            Expr::Ident { name, .. } => {
                if !local_bound.iter().any(|b| b == name)
                    && outer_vars.contains_key(name)
                    && !captured.iter().any(|c| c == name)
                {
                    captured.push(name.clone());
                }
            }
            Expr::SelfRef { .. } => {
                let me = crate::middle::PARAM_SELF;
                if !local_bound.iter().any(|b| b == me)
                    && outer_vars.contains_key(me)
                    && !captured.iter().any(|c| c == me)
                {
                    captured.push(String::from(me));
                }
            }
            Expr::BinaryOp { left, right, .. }
            | Expr::Range {
                start: left,
                end: right,
                ..
            }
            | Expr::RangeInclusive {
                start: left,
                end: right,
                ..
            } => {
                Self::collect_side_quest_captures_expr(left, outer_vars, local_bound, captured);
                Self::collect_side_quest_captures_expr(right, outer_vars, local_bound, captured);
            }
            Expr::UnaryOp { operand: inner, .. }
            | Expr::Ref { value: inner, .. }
            | Expr::RefMut { value: inner, .. }
            | Expr::Deref { value: inner, .. }
            | Expr::Rebound { value: inner, .. }
            | Expr::Length { value: inner, .. }
            | Expr::Some { value: inner, .. }
            | Expr::Ok { value: inner, .. }
            | Expr::Err { value: inner, .. }
            | Expr::Cast { value: inner, .. }
            | Expr::TryPropagate { value: inner, .. }
            | Expr::Loot { handle: inner, .. }
            | Expr::Withdraw {
                collection: inner, ..
            }
            | Expr::FieldAccess { object: inner, .. } => {
                Self::collect_side_quest_captures_expr(inner, outer_vars, local_bound, captured);
            }
            Expr::Index { object, index, .. } => {
                Self::collect_side_quest_captures_expr(object, outer_vars, local_bound, captured);
                Self::collect_side_quest_captures_expr(index, outer_vars, local_bound, captured);
            }
            Expr::Yeet {
                collection, value, ..
            } => {
                Self::collect_side_quest_captures_expr(
                    collection,
                    outer_vars,
                    local_bound,
                    captured,
                );
                Self::collect_side_quest_captures_expr(value, outer_vars, local_bound, captured);
            }
            Expr::Call { callee, args, .. } => {
                Self::collect_side_quest_captures_expr(callee, outer_vars, local_bound, captured);
                for a in args {
                    Self::collect_side_quest_captures_expr(a, outer_vars, local_bound, captured);
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                Self::collect_side_quest_captures_expr(receiver, outer_vars, local_bound, captured);
                for a in args {
                    Self::collect_side_quest_captures_expr(a, outer_vars, local_bound, captured);
                }
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for el in elements {
                    Self::collect_side_quest_captures_expr(el, outer_vars, local_bound, captured);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, val) in fields {
                    Self::collect_side_quest_captures_expr(val, outer_vars, local_bound, captured);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    Self::collect_side_quest_captures_expr(k, outer_vars, local_bound, captured);
                    Self::collect_side_quest_captures_expr(v, outer_vars, local_bound, captured);
                }
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                Self::collect_side_quest_captures_expr(
                    condition,
                    outer_vars,
                    local_bound,
                    captured,
                );
                let saved = local_bound.len();
                for s in then_body {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
                for s in else_body {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                Self::collect_side_quest_captures_expr(
                    scrutinee,
                    outer_vars,
                    local_bound,
                    captured,
                );
                for arm in arms {
                    let saved = local_bound.len();
                    Self::bind_pattern_names(&arm.pattern, local_bound);
                    for s in &arm.body {
                        Self::collect_side_quest_captures_stmt(
                            s,
                            outer_vars,
                            local_bound,
                            captured,
                        );
                    }
                    local_bound.truncate(saved);
                }
            }
            Expr::SideQuest { body, .. } => {
                let saved = local_bound.len();
                for s in body {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
            }
            Expr::Closure { params, body, .. } => {
                let saved = local_bound.len();
                for p in params {
                    local_bound.push(p.name.clone());
                }
                Self::collect_side_quest_captures_expr(body, outer_vars, local_bound, captured);
                local_bound.truncate(saved);
            }
            Expr::Lambda { params, body, .. } => {
                let saved = local_bound.len();
                for p in params {
                    local_bound.push(p.name.clone());
                }
                for s in body {
                    Self::collect_side_quest_captures_stmt(s, outer_vars, local_bound, captured);
                }
                local_bound.truncate(saved);
            }
            Expr::StringInterpolation { parts, .. } => {
                for part in parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        Self::collect_side_quest_captures_expr(
                            e,
                            outer_vars,
                            local_bound,
                            captured,
                        );
                    }
                }
            }
            Expr::TemplateLit { source, span } => {
                if let Some(parts) =
                    crate::middle::parse_template_interpolation_parts_with_span(source, *span)
                {
                    for part in &parts {
                        if let crate::ast::StringPart::Expr(e) = part {
                            Self::collect_side_quest_captures_expr(
                                e,
                                outer_vars,
                                local_bound,
                                captured,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
