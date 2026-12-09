//! Function-level conditional move/ghosting flow analysis (`baggage_flags` discovery)
//! shared across both the GCC (`libgccjit`) and LLVM (`inkwell`) compiler backends.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

pub use super::free_vars::{
    collect_items_closure_captured_names, collect_stmts_closure_captured_names,
};
use super::{find_enum_variant_in, has_plot_armor, OwnershipState};
use crate::ast::{types::HrType, EnumDecl, Expr, FunctionDecl, Param, Pattern, Stmt};

/// Analyzes a function body for variables that are conditionally moved/ghosted across branches.
pub fn analyze_function_ghosting(f: &FunctionDecl) -> HashSet<String> {
    analyze_function_ghosting_with_enums(f, &HashMap::default())
}

/// Analyzes a function body for conditionally moved/ghosted variables using the program's
/// registered enum declarations to resolve unqualified, qualified, and module-prefixed variants.
pub fn analyze_function_ghosting_with_enums(
    f: &FunctionDecl,
    enums: &HashMap<String, EnumDecl>,
) -> HashSet<String> {
    let mut vars = HashMap::default();
    let mut types = HashMap::default();
    let mut ctx = GhostingCtx {
        enums,
        cond_vars: HashSet::default(),
        loop_break_stack: Vec::new(),
        guarded_frames: Vec::new(),
    };

    for param in &f.params {
        types.insert(param.name.clone(), param.ty.clone());
        let init_state = if matches!(param.ty, HrType::Str) {
            OwnershipState::Borrowed
        } else {
            OwnershipState::Owned
        };
        vars.insert(param.name.clone(), init_state);
    }

    if matches!(f.return_type, None | Some(HrType::Void)) {
        ctx.analyze_stmts(&f.body, &mut vars, &mut types);
    } else {
        ctx.analyze_value_stmts(&f.body, &mut vars, &mut types);
    }
    ctx.cond_vars
}

struct GuardedFrame {
    outer_vars: HashSet<String>,
    shadowed_locals: HashSet<String>,
    touched_outer: HashSet<String>,
}

impl GuardedFrame {
    fn from_vars(vars: &HashMap<String, OwnershipState>) -> Self {
        Self {
            outer_vars: vars.keys().cloned().collect(),
            shadowed_locals: HashSet::default(),
            touched_outer: HashSet::default(),
        }
    }
}

struct GhostingCtx<'a> {
    enums: &'a HashMap<String, EnumDecl>,
    cond_vars: HashSet<String>,
    loop_break_stack: Vec<Vec<HashMap<String, OwnershipState>>>,
    guarded_frames: Vec<GuardedFrame>,
}

impl<'a> GhostingCtx<'a> {
    fn push_guarded_frame(&mut self, vars: &HashMap<String, OwnershipState>) {
        self.guarded_frames.push(GuardedFrame::from_vars(vars));
    }

    fn pop_guarded_frame(&mut self) -> HashSet<String> {
        let Some(frame) = self.guarded_frames.pop() else {
            return HashSet::default();
        };
        for name in &frame.touched_outer {
            self.cond_vars.insert(name.clone());
        }
        frame.touched_outer
    }

    fn record_local_shadow(&mut self, name: &str) {
        if let Some(top) = self.guarded_frames.last_mut() {
            top.shadowed_locals.insert(name.to_string());
        }
    }

    fn record_outer_transition(&mut self, name: &str) {
        for frame in self.guarded_frames.iter_mut().rev() {
            if frame.shadowed_locals.contains(name) {
                break;
            }
            if frame.outer_vars.contains(name) {
                frame.touched_outer.insert(name.to_string());
            }
        }
    }

    fn mark_moved_ident(
        &mut self,
        expr: &Expr,
        vars: &mut HashMap<String, OwnershipState>,
        types: &HashMap<String, HrType>,
    ) {
        if let Expr::Ident { name, .. } = expr {
            if types.get(name).is_some_and(is_move_tracked_type) {
                vars.insert(name.clone(), OwnershipState::Ghosted);
                self.record_outer_transition(name);
            }
        }
    }

    fn mark_moved_call_arg(
        &mut self,
        arg: &Expr,
        vars: &mut HashMap<String, OwnershipState>,
        types: &HashMap<String, HrType>,
    ) {
        if let Expr::Ident { name, .. } = arg {
            if types.get(name).is_some_and(is_non_copy_call_arg_type) {
                vars.insert(name.clone(), OwnershipState::Ghosted);
                self.record_outer_transition(name);
            }
        }
    }

    fn infer_value_state(
        &self,
        resolved_ty: &HrType,
        value: &Expr,
        vars: &HashMap<String, OwnershipState>,
    ) -> OwnershipState {
        if let Expr::Ident { name, .. } = value {
            if self.cond_vars.contains(name) {
                return OwnershipState::ConditionallyGhosted;
            }
            if let Some(st) = vars.get(name) {
                return st.clone();
            }
        }
        if matches!(resolved_ty, HrType::Str) && is_borrowed_str_expr(value) {
            return OwnershipState::Borrowed;
        }
        OwnershipState::Owned
    }

    fn analyze_guarded_stmts(
        &mut self,
        stmts: &[Stmt],
        is_value: bool,
        base_vars: &HashMap<String, OwnershipState>,
        base_types: &HashMap<String, HrType>,
    ) -> (HashMap<String, OwnershipState>, HashSet<String>) {
        let mut branch_vars = base_vars.clone();
        let mut branch_types = base_types.clone();
        self.push_guarded_frame(base_vars);
        if is_value {
            self.analyze_value_stmts(stmts, &mut branch_vars, &mut branch_types);
        } else {
            self.analyze_stmts(stmts, &mut branch_vars, &mut branch_types);
        }
        let touched = self.pop_guarded_frame();
        (branch_vars, touched)
    }

    fn analyze_value_stmts(
        &mut self,
        stmts: &[Stmt],
        vars: &mut HashMap<String, OwnershipState>,
        types: &mut HashMap<String, HrType>,
    ) {
        let Some((last, prefix)) = stmts.split_last() else {
            return;
        };
        self.analyze_stmts(prefix, vars, types);
        match last {
            Stmt::ExprStmt { expr, .. } => {
                self.analyze_expr(expr, vars, types);
                self.mark_moved_ident(expr, vars, types);
            }
            Stmt::Block { stmts: inner, .. } => {
                let mut inner_types = types.clone();
                self.analyze_value_stmts(inner, vars, &mut inner_types);
            }
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body: Some(eb),
                ..
            } => {
                self.analyze_expr(condition, vars, types);
                let mut branch_states = Vec::with_capacity(2 + else_if_clauses.len());
                let mut touched_union = HashSet::default();
                let (tv, tt) = self.analyze_guarded_stmts(then_body, true, vars, types);
                touched_union.extend(tt);
                branch_states.push(tv);
                for (c, b) in else_if_clauses {
                    self.analyze_expr(c, vars, types);
                    let (bv, bt) = self.analyze_guarded_stmts(b, true, vars, types);
                    touched_union.extend(bt);
                    branch_states.push(bv);
                }
                let (ev, et) = self.analyze_guarded_stmts(eb, true, vars, types);
                touched_union.extend(et);
                branch_states.push(ev);
                merge_branch_states(vars, branch_states, &mut self.cond_vars);
                self.mark_touched_conditional(touched_union, vars);
            }
            Stmt::Match {
                scrutinee, arms, ..
            } => {
                self.analyze_expr(scrutinee, vars, types);
                let scrut_ty = infer_ghosting_var_type(scrutinee, types, self.enums);
                self.analyze_match_arms_mode(arms, true, Some(&scrut_ty), vars, types);
            }
            other => {
                self.analyze_stmts(std::slice::from_ref(other), vars, types);
            }
        }
    }

    fn mark_touched_conditional(
        &mut self,
        touched: HashSet<String>,
        vars: &mut HashMap<String, OwnershipState>,
    ) {
        for key in touched {
            if let Some(slot) = vars.get_mut(&key) {
                self.cond_vars.insert(key);
                *slot = OwnershipState::ConditionallyGhosted;
            }
        }
    }

    fn analyze_callable_body(
        &mut self,
        params: &[Param],
        body_stmts: Option<&[Stmt]>,
        body_expr: Option<&Expr>,
        vars: &mut HashMap<String, OwnershipState>,
        types: &HashMap<String, HrType>,
    ) {
        let mut inner_vars = vars.clone();
        let mut inner_types = types.clone();
        self.push_guarded_frame(vars);
        for param in params {
            self.record_local_shadow(&param.name);
            inner_types.insert(param.name.clone(), param.ty.clone());
            inner_vars.insert(param.name.clone(), OwnershipState::Owned);
        }
        if let Some(stmts) = body_stmts {
            self.analyze_value_stmts(stmts, &mut inner_vars, &mut inner_types);
        }
        if let Some(expr) = body_expr {
            self.analyze_expr(expr, &mut inner_vars, &mut inner_types);
            self.mark_moved_ident(expr, &mut inner_vars, &inner_types);
        }
        let touched = self.pop_guarded_frame();
        self.mark_touched_conditional(touched, vars);
    }

    fn analyze_loop_body(
        &mut self,
        body: &[Stmt],
        loop_binding: Option<(&str, HrType)>,
        include_zero_iter_path: bool,
        vars: &mut HashMap<String, OwnershipState>,
        types: &HashMap<String, HrType>,
    ) {
        let pre_loop = vars.clone();
        let mut body_vars = vars.clone();
        let mut body_types = types.clone();

        self.loop_break_stack.push(Vec::new());
        self.push_guarded_frame(&pre_loop);
        if let Some((bname, bty)) = loop_binding {
            self.record_local_shadow(bname);
            body_types.insert(bname.to_string(), bty);
            body_vars.insert(bname.to_string(), OwnershipState::Owned);
        }
        self.analyze_stmts(body, &mut body_vars, &mut body_types);
        let touched = self.pop_guarded_frame();
        let break_states = match self.loop_break_stack.pop() {
            Some(states) => states,
            None => Vec::with_capacity(0),
        };

        let mut states = Vec::with_capacity(break_states.len() + 2);
        if include_zero_iter_path {
            states.push(pre_loop);
        }
        states.push(body_vars);
        states.extend(break_states);

        merge_branch_states(vars, states, &mut self.cond_vars);
        self.mark_touched_conditional(touched, vars);
    }

    fn record_pattern_shadows(
        &mut self,
        pat: &Pattern,
        scrut_ty: Option<&HrType>,
        vars: &mut HashMap<String, OwnershipState>,
        types: &mut HashMap<String, HrType>,
    ) {
        match pat {
            Pattern::Ident(name) => {
                let is_unit_variant = name.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
                    && find_enum_variant_in(std::slice::from_ref(name), self.enums)
                        .is_some_and(|(_, _, fields)| fields.is_empty());
                if !is_unit_variant {
                    self.record_local_shadow(name);
                    let bound_ty =
                        HrType::or_void(scrut_ty.cloned().filter(|t| *t != HrType::Void));
                    let init_state = if is_move_tracked_type(&bound_ty) {
                        OwnershipState::Owned
                    } else {
                        OwnershipState::Borrowed
                    };
                    types.insert(name.clone(), bound_ty);
                    vars.insert(name.clone(), init_state);
                }
            }
            Pattern::Some(inner) => {
                let inner_ty = match scrut_ty {
                    Some(HrType::Option(t)) => Some(t.as_ref()),
                    Some(HrType::Generic(g, args)) if g == "Option" => args.first(),
                    _ => None,
                };
                self.record_pattern_shadows(inner, inner_ty, vars, types);
            }
            Pattern::Ok(inner) => {
                let inner_ty = match scrut_ty {
                    Some(HrType::Result(ok, _)) => Some(ok.as_ref()),
                    Some(HrType::Generic(g, args)) if g == "Result" => args.first(),
                    _ => None,
                };
                self.record_pattern_shadows(inner, inner_ty, vars, types);
            }
            Pattern::Err(inner) => {
                let inner_ty = match scrut_ty {
                    Some(HrType::Result(_, err)) => Some(err.as_ref()),
                    Some(HrType::Generic(g, args)) if g == "Result" => args.get(1),
                    _ => None,
                };
                self.record_pattern_shadows(inner, inner_ty, vars, types);
            }
            Pattern::Tuple(subs) => {
                let elem_tys = match scrut_ty {
                    Some(HrType::Tuple(ts)) => Some(ts.as_slice()),
                    _ => None,
                };
                for (i, sub) in subs.iter().enumerate() {
                    self.record_pattern_shadows(
                        sub,
                        elem_tys.and_then(|ts| ts.get(i)),
                        vars,
                        types,
                    );
                }
            }
            Pattern::Struct { fields, .. } => {
                fields
                    .iter()
                    .for_each(|(_, s)| self.record_pattern_shadows(s, None, vars, types));
            }
            Pattern::Variant {
                path,
                bindings: subs,
            } => {
                let field_tys = find_enum_variant_in(path, self.enums).map(|(_, _, fs)| fs);
                for (i, sub) in subs.iter().enumerate() {
                    self.record_pattern_shadows(
                        sub,
                        field_tys.as_ref().and_then(|fs| fs.get(i)),
                        vars,
                        types,
                    );
                }
            }
            Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
        }
    }

    fn analyze_match_arms_mode(
        &mut self,
        arms: &[crate::ast::MatchArm],
        is_value: bool,
        scrut_ty: Option<&HrType>,
        vars: &mut HashMap<String, OwnershipState>,
        types: &HashMap<String, HrType>,
    ) {
        let mut branch_states = Vec::with_capacity(arms.len());
        let mut touched_union = HashSet::default();
        for arm in arms {
            let mut arm_vars = vars.clone();
            let mut arm_types = types.clone();
            self.push_guarded_frame(vars);
            self.record_pattern_shadows(&arm.pattern, scrut_ty, &mut arm_vars, &mut arm_types);
            if is_value {
                self.analyze_value_stmts(&arm.body, &mut arm_vars, &mut arm_types);
            } else {
                self.analyze_stmts(&arm.body, &mut arm_vars, &mut arm_types);
            }
            touched_union.extend(self.pop_guarded_frame());
            branch_states.push(arm_vars);
        }
        if !branch_states.is_empty() {
            merge_branch_states(vars, branch_states, &mut self.cond_vars);
        }
        self.mark_touched_conditional(touched_union, vars);
    }

    fn analyze_stmts(
        &mut self,
        stmts: &[Stmt],
        vars: &mut HashMap<String, OwnershipState>,
        types: &mut HashMap<String, HrType>,
    ) {
        for stmt in stmts {
            match stmt {
                Stmt::VarDecl {
                    name, ty, value, ..
                } => {
                    let resolved_ty = ty
                        .clone()
                        .unwrap_or_else(|| infer_ghosting_var_type(value, types, self.enums));
                    self.analyze_expr(value, vars, types);
                    let init_state = self.infer_value_state(&resolved_ty, value, vars);
                    self.mark_moved_ident(value, vars, types);
                    self.record_local_shadow(name);
                    if init_state == OwnershipState::ConditionallyGhosted
                        && is_move_tracked_type(&resolved_ty)
                    {
                        self.cond_vars.insert(name.clone());
                    }
                    types.insert(name.clone(), resolved_ty);
                    vars.insert(name.clone(), init_state);
                }
                Stmt::ConstDecl {
                    name, ty, value, ..
                } => {
                    self.analyze_expr(value, vars, types);
                    let init_state = self.infer_value_state(ty, value, vars);
                    self.mark_moved_ident(value, vars, types);
                    self.record_local_shadow(name);
                    if init_state == OwnershipState::ConditionallyGhosted
                        && is_move_tracked_type(ty)
                    {
                        self.cond_vars.insert(name.clone());
                    }
                    types.insert(name.clone(), ty.clone());
                    vars.insert(name.clone(), init_state);
                }
                Stmt::Assignment { target, value, .. } => {
                    self.analyze_expr(target, vars, types);
                    self.analyze_expr(value, vars, types);
                    let assigned_name = match target.as_ref() {
                        Expr::Ident { name, .. } => Some(name.clone()),
                        _ => None,
                    };
                    let new_state = assigned_name.as_ref().map(|tname| {
                        let target_ty = HrType::or_void(types.get(tname).cloned());
                        (
                            target_ty.clone(),
                            self.infer_value_state(&target_ty, value, vars),
                        )
                    });
                    self.mark_moved_ident(value, vars, types);
                    if let (Some(tname), Some((target_ty, next_state))) = (assigned_name, new_state)
                    {
                        let prev_state = vars.get(&tname).cloned();
                        if is_move_tracked_type(&target_ty) {
                            self.record_outer_transition(&tname);
                            if next_state == OwnershipState::ConditionallyGhosted
                                || matches!(
                                    (&prev_state, &next_state),
                                    (Some(OwnershipState::Borrowed), OwnershipState::Owned)
                                        | (Some(OwnershipState::Owned), OwnershipState::Borrowed)
                                        | (
                                            Some(OwnershipState::ConditionallyGhosted),
                                            OwnershipState::Owned | OwnershipState::Borrowed
                                        )
                                )
                            {
                                self.cond_vars.insert(tname.clone());
                            }
                        }
                        vars.insert(tname, next_state);
                    }
                }
                Stmt::ReadIn { target, .. } => {
                    if vars.contains_key(target) {
                        let prev = vars.get(target).cloned();
                        self.record_outer_transition(target);
                        if matches!(
                            prev,
                            Some(OwnershipState::Borrowed | OwnershipState::ConditionallyGhosted)
                        ) {
                            self.cond_vars.insert(target.clone());
                        }
                        vars.insert(target.clone(), OwnershipState::Owned);
                    } else {
                        self.record_local_shadow(target);
                        types.insert(target.clone(), HrType::Str);
                        vars.insert(target.clone(), OwnershipState::Owned);
                    }
                }
                Stmt::ExprStmt { expr, .. }
                | Stmt::Print { expr, .. }
                | Stmt::PrintErr { expr, .. } => {
                    self.analyze_expr(expr, vars, types);
                }
                Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body,
                    ..
                } => {
                    self.analyze_expr(condition, vars, types);
                    let mut branch_states = Vec::with_capacity(else_if_clauses.len() + 2);
                    let mut touched_union = HashSet::default();

                    let mut then_vars = vars.clone();
                    let mut then_types = types.clone();
                    self.push_guarded_frame(vars);
                    self.analyze_stmts(then_body, &mut then_vars, &mut then_types);
                    touched_union.extend(self.pop_guarded_frame());
                    branch_states.push(then_vars);

                    let mut fallthrough_vars = vars.clone();
                    let mut fallthrough_types = types.clone();
                    for (cond, body) in else_if_clauses {
                        let mut cond_vars_state = fallthrough_vars.clone();
                        let mut cond_types_state = fallthrough_types.clone();
                        self.push_guarded_frame(vars);
                        self.analyze_expr(cond, &mut cond_vars_state, &mut cond_types_state);
                        touched_union.extend(self.pop_guarded_frame());

                        let mut elseif_vars = cond_vars_state.clone();
                        let mut elseif_types = cond_types_state.clone();
                        self.push_guarded_frame(vars);
                        self.analyze_stmts(body, &mut elseif_vars, &mut elseif_types);
                        touched_union.extend(self.pop_guarded_frame());
                        branch_states.push(elseif_vars);

                        fallthrough_vars = cond_vars_state;
                        fallthrough_types = cond_types_state;
                    }

                    if let Some(else_stmts) = else_body {
                        let mut else_vars = fallthrough_vars;
                        let mut else_types = fallthrough_types;
                        self.push_guarded_frame(vars);
                        self.analyze_stmts(else_stmts, &mut else_vars, &mut else_types);
                        touched_union.extend(self.pop_guarded_frame());
                        branch_states.push(else_vars);
                    } else {
                        branch_states.push(fallthrough_vars);
                    }

                    merge_branch_states(vars, branch_states, &mut self.cond_vars);
                    self.mark_touched_conditional(touched_union, vars);
                }
                Stmt::Match {
                    scrutinee, arms, ..
                } => {
                    self.analyze_expr(scrutinee, vars, types);
                    let scrut_ty = infer_ghosting_var_type(scrutinee, types, self.enums);
                    self.analyze_match_arms_mode(arms, false, Some(&scrut_ty), vars, types);
                }
                Stmt::While {
                    condition, body, ..
                } => {
                    let pre_cond = vars.clone();
                    self.push_guarded_frame(&pre_cond);
                    self.analyze_expr(condition, vars, types);
                    let cond_touched = self.pop_guarded_frame();
                    self.analyze_loop_body(body, None, true, vars, types);
                    self.mark_touched_conditional(cond_touched, vars);
                }
                Stmt::For {
                    variable,
                    iterable,
                    body,
                    ..
                } => {
                    self.analyze_expr(iterable, vars, types);
                    let elem_ty = match iterable {
                        Expr::StringLit { .. } | Expr::StringInterpolation { .. } => HrType::Str,
                        Expr::Range { .. } | Expr::RangeInclusive { .. } => HrType::Int,
                        _ => HrType::Void,
                    };
                    self.analyze_loop_body(body, Some((variable, elem_ty)), true, vars, types);
                }
                Stmt::Loop { body, .. } => {
                    self.analyze_loop_body(body, None, false, vars, types);
                }
                Stmt::Block { stmts: inner, .. } => {
                    let outer_keys: HashSet<String> = vars.keys().cloned().collect();
                    let saved_types = types.clone();
                    let saved_vars = vars.clone();
                    self.push_guarded_frame(&saved_vars);
                    let frame_idx = self.guarded_frames.len() - 1;
                    self.analyze_stmts(inner, vars, types);
                    let shadowed = self.guarded_frames.remove(frame_idx).shadowed_locals;
                    for sh in shadowed {
                        match saved_types.get(&sh) {
                            Some(t) => {
                                types.insert(sh.clone(), t.clone());
                            }
                            None => {
                                types.remove(&sh);
                            }
                        }
                        match saved_vars.get(&sh) {
                            Some(v) => {
                                vars.insert(sh, v.clone());
                            }
                            None => {
                                vars.remove(&sh);
                            }
                        }
                    }
                    vars.retain(|k, _| outer_keys.contains(k));
                }
                Stmt::Return { value, .. } => {
                    if let Some(expr) = value {
                        self.analyze_expr(expr, vars, types);
                        self.mark_moved_ident(expr, vars, types);
                    }
                }
                Stmt::Break { value, .. } => {
                    if let Some(expr) = value {
                        self.analyze_expr(expr, vars, types);
                        self.mark_moved_ident(expr, vars, types);
                    }
                    if let Some(active_loop_breaks) = self.loop_break_stack.last_mut() {
                        active_loop_breaks.push(vars.clone());
                    }
                }
                Stmt::Destructure {
                    pattern,
                    ty,
                    value,
                    is_mutable,
                    span,
                } => {
                    let lowered = crate::middle::lower_destructure_stmt(
                        pattern,
                        ty,
                        value,
                        *is_mutable,
                        *span,
                    );
                    self.analyze_stmts(&lowered, vars, types);
                }
                Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
            }
        }
    }

    fn analyze_expr(
        &mut self,
        expr: &Expr,
        vars: &mut HashMap<String, OwnershipState>,
        types: &mut HashMap<String, HrType>,
    ) {
        match expr {
            Expr::Ident { .. }
            | Expr::IntLit { .. }
            | Expr::FloatLit { .. }
            | Expr::BoolLit { .. }
            | Expr::CharLit { .. }
            | Expr::StringLit { .. }
            | Expr::TemplateLit { .. }
            | Expr::None { .. }
            | Expr::SelfRef { .. }
            | Expr::PathExpr { .. } => {}
            Expr::Call { callee, args, .. } => {
                self.analyze_expr(callee, vars, types);
                let is_enum_ctor = match callee.as_ref() {
                    Expr::Ident { name, .. } => {
                        find_enum_variant_in(std::slice::from_ref(name), self.enums).is_some()
                    }
                    Expr::PathExpr { segments, .. } => {
                        find_enum_variant_in(segments, self.enums).is_some()
                    }
                    _ => false,
                };
                for arg in args {
                    self.analyze_expr(arg, vars, types);
                    if is_enum_ctor {
                        self.mark_moved_ident(arg, vars, types);
                    } else {
                        self.mark_moved_call_arg(arg, vars, types);
                    }
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                self.analyze_expr(receiver, vars, types);
                for arg in args {
                    self.analyze_expr(arg, vars, types);
                    self.mark_moved_call_arg(arg, vars, types);
                }
            }
            Expr::BinaryOp { left, right, .. } => {
                self.analyze_expr(left, vars, types);
                self.analyze_expr(right, vars, types);
            }
            Expr::UnaryOp { operand, .. }
            | Expr::FieldAccess {
                object: operand, ..
            }
            | Expr::Ref { value: operand, .. }
            | Expr::RefMut { value: operand, .. }
            | Expr::Deref { value: operand, .. }
            | Expr::Rebound { value: operand, .. }
            | Expr::Cast { value: operand, .. }
            | Expr::Length { value: operand, .. }
            | Expr::TryPropagate { value: operand, .. }
            | Expr::Withdraw {
                collection: operand,
                ..
            }
            | Expr::Loot {
                handle: operand, ..
            } => {
                self.analyze_expr(operand, vars, types);
            }
            Expr::Index { object, index, .. } => {
                self.analyze_expr(object, vars, types);
                self.analyze_expr(index, vars, types);
            }
            Expr::Yeet {
                collection, value, ..
            } => {
                self.analyze_expr(collection, vars, types);
                self.analyze_expr(value, vars, types);
                self.mark_moved_ident(value, vars, types);
            }
            Expr::StringInterpolation { parts, .. } => {
                for part in parts {
                    if let crate::ast::StringPart::Expr(sub) = part {
                        self.analyze_expr(sub, vars, types);
                    }
                }
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for elem in elements {
                    self.analyze_expr(elem, vars, types);
                    self.mark_moved_ident(elem, vars, types);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.analyze_expr(k, vars, types);
                    self.mark_moved_ident(k, vars, types);
                    self.analyze_expr(v, vars, types);
                    self.mark_moved_ident(v, vars, types);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, fexpr) in fields {
                    self.analyze_expr(fexpr, vars, types);
                    self.mark_moved_ident(fexpr, vars, types);
                }
            }
            Expr::Some { value, .. } | Expr::Ok { value, .. } | Expr::Err { value, .. } => {
                self.analyze_expr(value, vars, types);
                self.mark_moved_ident(value, vars, types);
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                self.analyze_expr(condition, vars, types);
                let (then_vars, mut touched) =
                    self.analyze_guarded_stmts(then_body, true, vars, types);
                let (else_vars, else_touched) =
                    self.analyze_guarded_stmts(else_body, true, vars, types);
                touched.extend(else_touched);
                merge_branch_states(vars, vec![then_vars, else_vars], &mut self.cond_vars);
                self.mark_touched_conditional(touched, vars);
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                self.analyze_expr(scrutinee, vars, types);
                let scrut_ty = infer_ghosting_var_type(scrutinee, types, self.enums);
                self.analyze_match_arms_mode(arms, true, Some(&scrut_ty), vars, types);
            }
            Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
                self.analyze_expr(start, vars, types);
                self.analyze_expr(end, vars, types);
            }
            Expr::SideQuest { body, .. } => {
                self.analyze_callable_body(&[], Some(body), None, vars, types);
            }
            Expr::Lambda { params, body, .. } => {
                self.analyze_callable_body(params, Some(body), None, vars, types);
            }
            Expr::Closure { params, body, .. } => {
                self.analyze_callable_body(params, None, Some(body), vars, types);
            }
        }
    }
}

fn is_move_tracked_type(ty: &HrType) -> bool {
    !has_plot_armor(ty)
}

fn is_non_copy_call_arg_type(ty: &HrType) -> bool {
    matches!(
        ty,
        HrType::Named(_)
            | HrType::Generic(_, _)
            | HrType::Str
            | HrType::Array(_)
            | HrType::HashMap(_, _)
            | HrType::Tuple(_)
            | HrType::Option(_)
            | HrType::Result(_, _)
    ) && !has_plot_armor(ty)
}

fn is_borrowed_str_expr(expr: &Expr) -> bool {
    match expr {
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::FieldAccess { .. } => true,
        Expr::Index { index, .. } => {
            let effective = match index.as_ref() {
                Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
                other => other,
            };
            matches!(effective, Expr::StringLit { .. })
        }
        Expr::Call { callee, .. } => {
            if let Expr::PathExpr { segments, .. } = callee.as_ref() {
                matches!(
                    segments.join("::").as_str(),
                    "http::status_text" | "io::mime_type" | "fax::mime_type"
                )
            } else {
                false
            }
        }
        _ => false,
    }
}

fn infer_ghosting_var_type(
    value: &Expr,
    types: &HashMap<String, HrType>,
    enums: &HashMap<String, EnumDecl>,
) -> HrType {
    match value {
        Expr::IntLit { .. } | Expr::Length { .. } => HrType::Int,
        Expr::FloatLit { .. } => HrType::Float,
        Expr::BoolLit { .. } => HrType::Bool,
        Expr::CharLit { .. } => HrType::Char,
        Expr::StringLit { .. }
        | Expr::StringInterpolation { .. }
        | Expr::TemplateLit { .. }
        | Expr::BinaryOp {
            op: crate::ast::BinOp::Concat,
            ..
        } => HrType::Str,
        Expr::StructLit { name, .. } => HrType::Named(name.clone()),
        Expr::ArrayLit { elements, .. } => {
            let elem_ty = elements
                .first()
                .map_or(HrType::Int, |e| infer_ghosting_var_type(e, types, enums));
            HrType::Array(Box::new(elem_ty))
        }
        Expr::HashMapLit { .. } => HrType::HashMap(Box::new(HrType::Str), Box::new(HrType::Str)),
        Expr::TupleLit { elements, .. } => HrType::Tuple(
            elements
                .iter()
                .map(|e| infer_ghosting_var_type(e, types, enums))
                .collect(),
        ),
        Expr::Some { value: inner, .. } => {
            HrType::Option(Box::new(infer_ghosting_var_type(inner, types, enums)))
        }
        Expr::None { .. } => HrType::Option(Box::new(HrType::Int)),
        Expr::Ok { value: inner, .. } => HrType::Result(
            Box::new(infer_ghosting_var_type(inner, types, enums)),
            Box::new(HrType::Str),
        ),
        Expr::Err { value: inner, .. } => HrType::Result(
            Box::new(HrType::Int),
            Box::new(infer_ghosting_var_type(inner, types, enums)),
        ),
        Expr::Rebound { value: inner, .. } => infer_ghosting_var_type(inner, types, enums),
        Expr::TryPropagate { value: inner, .. } => {
            match infer_ghosting_var_type(inner, types, enums) {
                HrType::Option(ok) | HrType::Result(ok, _) => *ok,
                HrType::Generic(g, mut args)
                    if (g == "Option" || g == "Result") && !args.is_empty() =>
                {
                    args.swap_remove(0)
                }
                _ => HrType::Void,
            }
        }
        Expr::Ident { name, .. } => {
            if let Some((enum_name, _, _)) = find_enum_variant_in(std::slice::from_ref(name), enums)
            {
                return HrType::Named(enum_name);
            }
            HrType::or_void(types.get(name).cloned())
        }
        Expr::PathExpr { segments, .. } => find_enum_variant_in(segments, enums)
            .map_or(HrType::Void, |(enum_name, _, _)| HrType::Named(enum_name)),
        Expr::Call { callee, .. } => match callee.as_ref() {
            Expr::Ident { name, .. } => find_enum_variant_in(std::slice::from_ref(name), enums)
                .map_or(HrType::Void, |(enum_name, _, _)| HrType::Named(enum_name)),
            Expr::PathExpr { segments, .. } => find_enum_variant_in(segments, enums)
                .map_or(HrType::Void, |(enum_name, _, _)| HrType::Named(enum_name)),
            _ => HrType::Void,
        },
        _ => HrType::Void,
    }
}

fn merge_branch_states(
    parent: &mut HashMap<String, OwnershipState>,
    branches: Vec<HashMap<String, OwnershipState>>,
    cond_vars: &mut HashSet<String>,
) {
    let keys: Vec<String> = parent.keys().cloned().collect();
    for key in keys {
        let mut states = Vec::with_capacity(branches.len());
        for branch in &branches {
            if let Some(state) = branch.get(&key) {
                states.push(state.clone());
            }
        }
        if states.is_empty() {
            continue;
        }
        let merged = if states.iter().all(|s| *s == OwnershipState::Owned) {
            OwnershipState::Owned
        } else if states.iter().all(|s| *s == OwnershipState::Borrowed) {
            OwnershipState::Borrowed
        } else if states.iter().all(|s| *s == OwnershipState::Ghosted) {
            OwnershipState::Ghosted
        } else {
            cond_vars.insert(key.clone());
            OwnershipState::ConditionallyGhosted
        };
        parent.insert(key, merged);
    }
}

/// Unwraps a `{uwu} ... {owo}` block closure body (`Expr::IfExpr` with `BoolLit(true)` and empty `else`).
pub fn unwrap_closure_block_body<'a>(
    body_expr: Option<&'a Expr>,
    body_stmts: Option<&'a [Stmt]>,
) -> (Option<&'a Expr>, Option<&'a [Stmt]>) {
    match (body_expr, body_stmts) {
        (
            Some(Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            }),
            _,
        ) if else_body.is_empty()
            && matches!(condition.as_ref(), Expr::BoolLit { value: true, .. }) =>
        {
            (None, Some(then_body.as_slice()))
        }
        other => other,
    }
}

pub use super::free_vars::collect_closure_free_var_names;
