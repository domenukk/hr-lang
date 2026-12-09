pub mod cfg;
mod cfg_calls;
mod cfg_closures;
mod cfg_expr;
mod cfg_stmts;
mod cfg_types;
pub mod loan;
pub mod place;

use alloc::{
    format,
    rc::Rc,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use cfg::{
    BasicBlockId, BodyRef, CfgFnParts, ControlFlowGraph, InstructionKind, Place, PointId,
    Projection, SharedBorrowCtx,
};
use loan::{LivenessAnalysis, Loan, LoanTable};
use place::projections_conflict;

use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Item, Param, Program, Stmt},
    error::{ErrorKind, HrError, HrResult},
    rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet},
    span::Span,
};

const MSG_LOCAL_LIFETIME_HINT: &str =
    "Local stack values cannot outlive their enclosing function; return by value or rebound (clone) instead";
const MSG_EXCLUSIVE_JK_HINT: &str =
    "Single-Writer / Multiple-Readers rule: jk (mutable) borrows must be exclusive";
const MSG_IMMUTABLE_BORROW_HINT: &str =
    "Cannot borrow immutably while a jk (mutable) borrow is active";
const MSG_IMMUTABLE_UPGRADE_HINT: &str =
    "Cannot mutably borrow or mutate through an fr (immutable) reference";
const MSG_BORROWED_MUTATION_HINT: &str =
    "Variable or field is borrowed; cannot assign or modify until borrow scope ends";
const MSG_BORROWED_MOVE_HINT: &str = "Value cannot be moved out while borrowed";

/// Ownership state of a variable across CFG execution points.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum VariableOwnershipState {
    Uninitialized,
    Owned,
    Moved { at_span: Span, at_point: PointId },
}

/// The HR-Lang Static Borrow Checker and Control-Flow Alias Analysis Pass.
pub struct BorrowChecker<'a> {
    func_params: &'a [Param],
    func_body: BodyRef<'a>,
    func_span: Span,
    cfg: ControlFlowGraph,
    loan_table: LoanTable,
    liveness: Option<LivenessAnalysis>,
    ref_aliases: HashMap<String, HashSet<String>>,
    stored_ref_sources: HashMap<String, HashSet<String>>,
    extra_parent_loans: HashMap<usize, Vec<usize>>,
    plot_armor_types: &'a HashSet<String>,
    errors: Vec<HrError>,
}

/// Checks an entire HR-Lang program for borrow checking & consent violations.
pub fn check_program(program: &Program) -> HrResult<()> {
    let ctx = Rc::new(build_shared_borrow_ctx(&program.items));
    check_program_with_tables(program, &ctx)
}

/// Checks an entire HR-Lang program reusing pre-collected [`crate::consent::ProgramDeclTables`]
/// with zero cloning or redundant AST table collection.
pub fn check_program_with_tables(
    program: &Program,
    tables: &Rc<crate::consent::ProgramDeclTables>,
) -> HrResult<()> {
    let mut errors = Vec::new();

    for item in &program.items {
        check_item(item, &program.items, None, tables, &mut errors);
    }
    check_top_level_stmts(&program.items, None, tables, &mut errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

use cfg_closures::build_shared_borrow_ctx;

/// Recursively checks top-level items for borrow checking violations.
fn check_item(
    item: &Item,
    all_items: &[Item],
    module_scope: Option<&str>,
    ctx: &Rc<SharedBorrowCtx>,
    errors: &mut Vec<HrError>,
) {
    match item {
        Item::Function(f) => {
            if let Err(mut errs) = check_function_with_program_ctx(f, &[], module_scope, ctx) {
                errors.append(&mut errs);
            }
        }
        Item::Impl(imp) => {
            let resolved_target = crate::consent::type_resolution::resolve_type_scoped(
                &imp.target_type,
                &ctx.type_aliases,
                module_scope,
            );
            for method in &imp.methods {
                let mut resolved_params = method.params.clone();
                for p in &mut resolved_params {
                    p.ty = crate::consent::type_resolution::resolve_type_scoped(
                        &crate::consent::substitute_self_type(&p.ty, &resolved_target),
                        &ctx.type_aliases,
                        module_scope,
                    );
                }
                let resolved_ret = method.return_type.as_ref().map(|rt| {
                    crate::consent::type_resolution::resolve_type_scoped(
                        &crate::consent::substitute_self_type(rt, &resolved_target),
                        &ctx.type_aliases,
                        module_scope,
                    )
                });
                if let Err(mut errs) = check_parts_with_program_ctx(
                    CfgFnParts {
                        params: &resolved_params,
                        return_type: resolved_ret.as_ref(),
                        fn_type_params: &method.type_params,
                        body: BodyRef::Slice(&method.body),
                    },
                    method.span,
                    &imp.type_params,
                    module_scope,
                    ctx,
                ) {
                    errors.append(&mut errs);
                }
            }
        }
        Item::Trait(t) => {
            for method in &t.methods {
                if let Err(mut errs) =
                    check_function_with_program_ctx(method, &t.type_params, module_scope, ctx)
                {
                    errors.append(&mut errs);
                }
            }
        }
        Item::Module(m) => {
            let sub = match module_scope {
                Some(p) if !p.is_empty() => format!("{p}::{}", m.name),
                _ => m.name.clone(),
            };
            for sub_item in &m.items {
                check_item(sub_item, all_items, Some(&sub), ctx, errors);
            }
            check_top_level_stmts(&m.items, Some(&sub), ctx, errors);
        }
        Item::Stan(stan) => {
            let shared_params = crate::types::compute_shared_stan_params(all_items, stan);
            if !stan.before_body.is_empty() {
                let mut before_with_preserve = stan.before_body.clone();
                for p in &shared_params {
                    before_with_preserve.push(Stmt::ExprStmt {
                        expr: Expr::Ident {
                            name: p.name.clone(),
                            span: stan.span,
                        },
                        span: stan.span,
                    });
                }
                check_stmts_as_synthetic_fn(
                    &format!("__stan_before_{}", stan.name),
                    shared_params.clone(),
                    &before_with_preserve,
                    stan.span,
                    module_scope,
                    ctx,
                    errors,
                );
            }
            check_stmts_as_synthetic_fn(
                &format!("__stan_after_{}", stan.name),
                shared_params,
                &stan.after_body,
                stan.span,
                module_scope,
                ctx,
                errors,
            );
        }
        _ => {}
    }
}

fn check_top_level_stmts(
    items: &[Item],
    module_scope: Option<&str>,
    ctx: &Rc<SharedBorrowCtx>,
    errors: &mut Vec<HrError>,
) {
    let mut top_refs: Vec<&Stmt> = Vec::new();
    for it in items {
        if let Item::Stmt(s) = it {
            top_refs.push(s);
        }
    }
    if let Some(&first) = top_refs.first() {
        if let Err(mut errs) = check_parts_with_program_ctx(
            CfgFnParts {
                params: &[],
                return_type: None,
                fn_type_params: &[],
                body: BodyRef::Refs(&top_refs),
            },
            first.span(),
            &[],
            module_scope,
            ctx,
        ) {
            errors.append(&mut errs);
        }
    }
}

fn check_stmts_as_synthetic_fn(
    _name: &str,
    params: Vec<Param>,
    body: &[Stmt],
    span: Span,
    module_scope: Option<&str>,
    ctx: &Rc<SharedBorrowCtx>,
    errors: &mut Vec<HrError>,
) {
    if body.is_empty() {
        return;
    }
    if let Err(mut errs) = check_parts_with_program_ctx(
        CfgFnParts {
            params: &params,
            return_type: None,
            fn_type_params: &[],
            body: BodyRef::Slice(body),
        },
        span,
        &[],
        module_scope,
        ctx,
    ) {
        errors.append(&mut errs);
    }
}

/// Checks a single function body for aliasing, NLL, and use-after-move errors.
pub fn check_function(func: &FunctionDecl) -> HrResult<()> {
    let ctx = Rc::new(SharedBorrowCtx::default());
    check_function_with_program_ctx(func, &[], None, &ctx)
}

fn check_function_with_program_ctx(
    func: &FunctionDecl,
    enclosing_type_params: &[String],
    module_scope: Option<&str>,
    ctx: &Rc<SharedBorrowCtx>,
) -> HrResult<()> {
    check_parts_with_program_ctx(
        CfgFnParts {
            params: &func.params,
            return_type: func.return_type.as_ref(),
            fn_type_params: &func.type_params,
            body: BodyRef::Slice(&func.body),
        },
        func.span,
        enclosing_type_params,
        module_scope,
        ctx,
    )
}

fn check_parts_with_program_ctx(
    parts: CfgFnParts<'_>,
    func_span: Span,
    enclosing_type_params: &[String],
    module_scope: Option<&str>,
    ctx: &Rc<SharedBorrowCtx>,
) -> HrResult<()> {
    let cfg = ControlFlowGraph::build_from_parts_in_module(
        parts,
        Rc::clone(ctx),
        enclosing_type_params,
        module_scope.map(ToString::to_string),
    );
    let loan_table = LoanTable::new();

    let mut checker = BorrowChecker {
        func_params: parts.params,
        func_body: parts.body,
        func_span,
        cfg,
        loan_table,
        liveness: None,
        ref_aliases: HashMap::default(),
        stored_ref_sources: HashMap::default(),
        extra_parent_loans: HashMap::default(),
        plot_armor_types: &ctx.plot_armor_types,
        errors: Vec::new(),
    };

    checker.run_pass();

    if checker.errors.is_empty() {
        Ok(())
    } else {
        Err(checker.errors)
    }
}

impl<'a> BorrowChecker<'a> {
    pub(crate) fn type_has_reference(&self, ty: &HrType) -> bool {
        crate::consent::env::ConsentEnv::type_has_reference(ty) || self.cfg.type_has_reference(ty)
    }

    fn place_can_hold_borrows(&self, place: &Place) -> bool {
        let Some(raw_ty) = self.cfg.var_types.get(place.root_name()) else {
            return false;
        };
        let mut curr_ty = self.cfg.resolve_type(raw_ty);
        for proj in &place.projections {
            match proj {
                Projection::Deref => match curr_ty {
                    HrType::Ref(inner, _) | HrType::RefMut(inner, _) => {
                        curr_ty = self.cfg.resolve_type(&inner);
                    }
                    _ => return false,
                },
                Projection::Field(fname) => {
                    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = curr_ty {
                        curr_ty = self.cfg.resolve_type(&inner);
                    }
                    curr_ty = match curr_ty {
                        HrType::Tuple(elems) => match fname.parse::<usize>() {
                            Ok(idx) => match elems.get(idx) {
                                Some(t) => self.cfg.resolve_type(t),
                                None => return false,
                            },
                            Err(_non_numeric) => return false,
                        },
                        HrType::Named(sname) => match self
                            .cfg
                            .sig_ctx()
                            .lookup_struct_field_resolved(&sname, &[], fname)
                        {
                            Some(fty) => fty,
                            None => return false,
                        },
                        HrType::Generic(sname, type_args) => match self
                            .cfg
                            .sig_ctx()
                            .lookup_struct_field_resolved(&sname, &type_args, fname)
                        {
                            Some(fty) => fty,
                            None => return false,
                        },
                        _ => return false,
                    };
                }
                Projection::Index(idx) => {
                    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = curr_ty {
                        curr_ty = self.cfg.resolve_type(&inner);
                    }
                    curr_ty = match curr_ty {
                        HrType::Tuple(elems) if *idx >= 0 => match elems.get(*idx as usize) {
                            Some(t) => self.cfg.resolve_type(t),
                            None => return false,
                        },
                        HrType::Array(inner) => self.cfg.resolve_type(&inner),
                        HrType::HashMap(_, v) => self.cfg.resolve_type(&v),
                        _ => return false,
                    };
                }
                Projection::MapEntry => {
                    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = curr_ty {
                        curr_ty = self.cfg.resolve_type(&inner);
                    }
                    curr_ty = match curr_ty {
                        HrType::HashMap(_, v) => self.cfg.resolve_type(&v),
                        _ => return false,
                    };
                }
            }
        }
        self.cfg.type_can_hold_borrows(&curr_ty)
    }

    fn run_pass(&mut self) {
        for (cap_var, span) in &self.cfg.side_quest_ref_captures {
            self.errors.push(HrError::new(
                ErrorKind::Consent,
                format!(
                    "🚫 Thread Lifetime Violation: Cannot share reference '{cap_var}' with spawned side_quest thread"
                ),
                Some(*span),
            ));
        }
        for (msg, span) in &self.cfg.illegal_move_errors {
            self.errors
                .push(HrError::new(ErrorKind::Consent, msg.clone(), Some(*span)));
        }
        self.collect_loans();
        self.verify_aliasing_invariants();
        self.verify_ownership_and_moves();
        self.verify_return_lifetimes();
        self.verify_linear_types();
    }

    /// Scans CFG to populate the LoanTable and calculate active loan points using NLL.
    fn collect_loans(&mut self) {
        let has_ref_vars = self
            .cfg
            .var_types
            .values()
            .any(|t| self.cfg.type_can_hold_borrows(t));

        // Step 1: Detect reference aliases (including aggregate projections and call-propagated refs)
        for (dst, srcs) in &self.cfg.call_ref_aliases {
            let entry = self.ref_aliases.entry(dst.clone()).or_default();
            entry.extend(srcs.iter().cloned());
        }
        let mut direct_ref_copies: Vec<(PointId, PointId, String, String)> = Vec::new();
        let has_ref_assign_target = (has_ref_vars || !self.cfg.call_ref_aliases.is_empty())
            && self.cfg.blocks.iter().any(|b| {
                b.instructions.iter().any(|inst| {
                    matches!(
                        &inst.kind,
                        InstructionKind::Assign { target, .. }
                            if !target.projections.contains(&Projection::Deref)
                                && self.place_can_hold_borrows(target)
                    )
                })
            });
        if has_ref_assign_target {
            let mut block_out_ref: Vec<HashSet<String>> =
                vec![HashSet::default(); self.cfg.blocks.len()];

            let mut alias_changed = true;
            while alias_changed {
                alias_changed = false;
                for block in &self.cfg.blocks {
                    let mut last_ref_use: Option<(PointId, String)> = None;
                    for inst in &block.instructions {
                        match &inst.kind {
                            InstructionKind::Use(place) => {
                                if self.place_can_hold_borrows(place) {
                                    last_ref_use =
                                        Some((inst.point, place.root_name().to_string()));
                                } else {
                                    last_ref_use = None;
                                }
                            }
                            InstructionKind::Move(var) => {
                                let is_ref = self
                                    .cfg
                                    .var_types
                                    .get(var)
                                    .is_some_and(|t| self.cfg.type_can_hold_borrows(t));
                                if is_ref {
                                    last_ref_use = Some((inst.point, var.clone()));
                                } else {
                                    last_ref_use = None;
                                }
                            }
                            InstructionKind::Assign { target, .. } => {
                                if !self.place_can_hold_borrows(target)
                                    || target.projections.contains(&Projection::Deref)
                                {
                                    last_ref_use = None;
                                    continue;
                                }

                                let mut sources = HashSet::default();
                                if let Some((use_pt, src)) = last_ref_use.take() {
                                    let rec =
                                        (use_pt, inst.point, target.root.clone(), src.clone());
                                    if !direct_ref_copies.contains(&rec) {
                                        direct_ref_copies.push(rec);
                                    }
                                    sources.insert(src);
                                } else {
                                    for &(pred_id, _) in &block.predecessors {
                                        if pred_id.0 < block_out_ref.len() {
                                            for src in &block_out_ref[pred_id.0] {
                                                let rec = (
                                                    inst.point,
                                                    inst.point,
                                                    target.root.clone(),
                                                    src.clone(),
                                                );
                                                if !direct_ref_copies.contains(&rec) {
                                                    direct_ref_copies.push(rec);
                                                }
                                                sources.insert(src.clone());
                                            }
                                        }
                                    }
                                }

                                if !sources.is_empty() {
                                    let mut all_resolved = HashSet::default();
                                    for src in &sources {
                                        if let Some(existing) = self.ref_aliases.get(src) {
                                            all_resolved.extend(existing.iter().cloned());
                                        } else {
                                            all_resolved.insert(src.clone());
                                        }
                                    }
                                    let entry =
                                        self.ref_aliases.entry(target.root.clone()).or_default();
                                    for s in all_resolved {
                                        if entry.insert(s) {
                                            alias_changed = true;
                                        }
                                    }
                                }
                            }
                            InstructionKind::Nop
                            | InstructionKind::VarDecl { .. }
                            | InstructionKind::StorageDead(_) => {}
                            _ => {
                                last_ref_use = None;
                            }
                        }
                    }
                    if let Some((_, ref_use)) = last_ref_use {
                        if block_out_ref[block.id.0].insert(ref_use) {
                            alias_changed = true;
                        }
                    }
                }
            }
        }

        // Fast skip: when no borrows exist, no reference variables exist, and no call ref aliases
        // were recorded, neither ref_aliases nor loan_table can be populated.
        if !has_ref_vars && self.cfg.call_ref_aliases.is_empty() && self.cfg.next_loan_id == 1 {
            return;
        }

        // Step 2: Collect pending loans
        if self.cfg.next_loan_id == 1 {
            return;
        }
        let mut pending_loans: Vec<(usize, Place, bool, Span, PointId, BasicBlockId)> =
            Vec::with_capacity(self.cfg.next_loan_id - 1);

        for block in &self.cfg.blocks {
            for inst in &block.instructions {
                if let InstructionKind::Borrow {
                    loan_id,
                    target,
                    is_mutable,
                } = &inst.kind
                {
                    pending_loans.push((
                        *loan_id,
                        target.clone(),
                        *is_mutable,
                        inst.span,
                        inst.point,
                        block.id,
                    ));
                }
            }
        }

        if pending_loans.is_empty() {
            return;
        }

        if self.liveness.is_none() {
            self.liveness = Some(LivenessAnalysis::compute(&self.cfg));
        }

        for (loan_id, target, is_mutable, span, point, block_id) in pending_loans {
            let root_var = target.root_name();
            let matching_parent_ids: Vec<usize> = self
                .loan_table
                .loans
                .iter()
                .filter(|l| {
                    if l.assigned_to_var.as_deref() == Some(root_var) {
                        return true;
                    }
                    if let Some(sources) = self.ref_aliases.get(root_var) {
                        return sources
                            .iter()
                            .any(|s| l.assigned_to_var.as_deref() == Some(s.as_str()));
                    }
                    false
                })
                .map(|l| l.id)
                .collect();

            let parent_loan_id = matching_parent_ids.last().copied();
            if matching_parent_ids.len() > 1 {
                self.extra_parent_loans
                    .insert(loan_id, matching_parent_ids.clone());
            }

            if is_mutable && self.place_crosses_fr_ref(&target) {
                self.errors.push(
                    HrError::new(
                        ErrorKind::Consent,
                        format!(
                            "🚫 Aliasing Violation: Cannot borrow '{target}' as jk (mutable) because parent reference '{root_var}' is fr (immutable)"
                        ),
                        Some(span),
                    )
                    .with_hint(MSG_IMMUTABLE_UPGRADE_HINT),
                );
            }

            let ref_var = if self.cfg.non_returning_call_loans.contains(&loan_id) {
                None
            } else {
                self.cfg
                    .loan_assigned_vars
                    .get(&loan_id)
                    .filter(|v| {
                        self.cfg
                            .var_types
                            .get(*v)
                            .is_none_or(|t| self.cfg.type_can_hold_borrows(t))
                    })
                    .cloned()
                    .or_else(|| self.find_assigned_ref_var(block_id, point))
            };
            let liveness = self.liveness.as_ref().expect("liveness initialized above");
            let mut active_points =
                liveness.compute_loan_active_points(&self.cfg, point, ref_var.as_deref());

            if let Some(&end_pt) = self.cfg.loan_expr_end_points.get(&loan_id) {
                for p_idx in point.0..=end_pt.0 {
                    active_points.set(p_idx);
                }
            }

            if let Some(r_var) = ref_var.as_deref() {
                for (alias, sources) in &self.ref_aliases {
                    if sources.contains(r_var) {
                        if let Some(alias_pts) = liveness.var_live_points.get(alias) {
                            let mut dummy = loan::BitSet::new(liveness.total_points);
                            if let Some(reachable_points) = liveness.compute_reachable_points_from(
                                &self.cfg,
                                point,
                                Some(alias.as_str()),
                                &mut dummy,
                            ) {
                                active_points.union_intersection(alias_pts, &reachable_points);
                            } else {
                                active_points.union_with(alias_pts);
                            }
                        }
                    }
                }
            }

            let loan = Loan {
                id: loan_id,
                origin_place: target,
                is_mutable,
                span,
                active_points,
                assigned_to_var: ref_var,
                parent_loan: parent_loan_id,
            };
            self.loan_table.register_loan(loan);
        }

        // Propagate loans stored through dereferenced `&jk &T` locals (e.g. `*p ~> &inner`)
        // to the underlying pointee variable so reading `*r` after `p` dies catches dangling loans.
        self.link_deref_ref_write_aliases(&direct_ref_copies);

        // Step 3: Iterative fixed-point propagation of child active points to parent loans
        // using O(1) `loan_id -> idx` lookup.
        let loan_id_to_idx: HashMap<usize, usize> = self
            .loan_table
            .loans
            .iter()
            .enumerate()
            .map(|(idx, l)| (l.id, idx))
            .collect();
        let mut parent_indices_by_child: Vec<Vec<usize>> =
            Vec::with_capacity(self.loan_table.loans.len());
        for loan in &self.loan_table.loans {
            let mut p_indices = Vec::new();
            if let Some(p_id) = loan.parent_loan {
                if let Some(&p_idx) = loan_id_to_idx.get(&p_id) {
                    p_indices.push(p_idx);
                }
            }
            if let Some(extra) = self.extra_parent_loans.get(&loan.id) {
                for &ep in extra {
                    if let Some(&p_idx) = loan_id_to_idx.get(&ep) {
                        if !p_indices.contains(&p_idx) {
                            p_indices.push(p_idx);
                        }
                    }
                }
            }
            parent_indices_by_child.push(p_indices);
        }
        let mut changed = true;
        while changed {
            changed = false;
            for (i, parent_idxs) in parent_indices_by_child.iter().enumerate() {
                if parent_idxs.is_empty() {
                    continue;
                }
                let child_active = self.loan_table.loans[i].active_points.clone();
                for &p_idx in parent_idxs {
                    if p_idx != i
                        && self.loan_table.loans[p_idx]
                            .active_points
                            .union_with(&child_active)
                    {
                        changed = true;
                    }
                }
            }
        }
    }

    /// Checks whether `place` dereferences any `fr` (immutable `HrType::Ref`) indirection
    /// along its projection chain.
    fn place_crosses_fr_ref(&self, place: &Place) -> bool {
        if place.projections.is_empty() {
            return false;
        }
        let root_var = place.root_name();

        let alias_has_fr_type = self.ref_aliases.get(root_var).is_some_and(|sources| {
            sources.iter().any(|s| {
                self.cfg
                    .var_types
                    .get(s)
                    .is_some_and(|t| matches!(self.cfg.resolve_type(t), HrType::Ref(..)))
            })
        });

        let root_has_fr_loan = self.loan_table.loans.iter().any(|l| {
            !l.is_mutable
                && (l.assigned_to_var.as_deref() == Some(root_var)
                    || self.ref_aliases.get(root_var).is_some_and(|sources| {
                        l.assigned_to_var
                            .as_deref()
                            .is_some_and(|v| sources.contains(v))
                    }))
        });

        let mut curr_ty = self
            .cfg
            .var_types
            .get(root_var)
            .map(|t| self.cfg.resolve_type(t));

        for (step_idx, proj) in place.projections.iter().enumerate() {
            match proj {
                Projection::Deref => match curr_ty {
                    Some(HrType::Ref(..)) => return true,
                    Some(HrType::RefMut(inner, _)) => curr_ty = Some(self.cfg.resolve_type(&inner)),
                    None | Some(HrType::Void) => {
                        if step_idx == 0 && (alias_has_fr_type || root_has_fr_loan) {
                            return true;
                        }
                        curr_ty = None;
                    }
                    Some(HrType::Named(ref s)) if s == "Unknown" => {
                        if step_idx == 0 && (alias_has_fr_type || root_has_fr_loan) {
                            return true;
                        }
                        curr_ty = None;
                    }
                    _ => curr_ty = None,
                },
                Projection::Field(fname) => {
                    if matches!(curr_ty, Some(HrType::Ref(..))) {
                        return true;
                    }
                    while let Some(HrType::RefMut(inner, _)) = curr_ty {
                        curr_ty = Some(self.cfg.resolve_type(&inner));
                    }
                    curr_ty = match curr_ty {
                        Some(HrType::Tuple(elems)) => match fname.parse::<usize>() {
                            Ok(idx) => elems.get(idx).map(|t| self.cfg.resolve_type(t)),
                            Err(_non_numeric) => None,
                        },
                        Some(HrType::Named(sname)) => self
                            .cfg
                            .sig_ctx()
                            .lookup_struct_field_resolved(&sname, &[], fname),
                        Some(HrType::Generic(sname, type_args)) => self
                            .cfg
                            .sig_ctx()
                            .lookup_struct_field_resolved(&sname, &type_args, fname),
                        _ => None,
                    };
                }
                Projection::Index(idx) => {
                    if matches!(curr_ty, Some(HrType::Ref(..))) {
                        return true;
                    }
                    while let Some(HrType::RefMut(inner, _)) = curr_ty {
                        curr_ty = Some(self.cfg.resolve_type(&inner));
                    }
                    curr_ty = match curr_ty {
                        Some(HrType::Tuple(elems)) if *idx >= 0 => {
                            elems.get(*idx as usize).map(|t| self.cfg.resolve_type(t))
                        }
                        Some(HrType::Array(inner)) => Some(self.cfg.resolve_type(&inner)),
                        Some(HrType::HashMap(_, v)) => Some(self.cfg.resolve_type(&v)),
                        _ => None,
                    };
                }
                Projection::MapEntry => {
                    if matches!(curr_ty, Some(HrType::Ref(..))) {
                        return true;
                    }
                    while let Some(HrType::RefMut(inner, _)) = curr_ty {
                        curr_ty = Some(self.cfg.resolve_type(&inner));
                    }
                    curr_ty = match curr_ty {
                        Some(HrType::HashMap(_, v)) => Some(self.cfg.resolve_type(&v)),
                        _ => None,
                    };
                }
            }
        }
        false
    }

    /// Returns true if two root variables refer to the same variable or reference alias class.
    fn roots_may_alias(&self, root_a: &str, root_b: &str) -> bool {
        if root_a.is_empty() || root_b.is_empty() {
            return false;
        }
        if root_a == root_b {
            return true;
        }
        if self
            .ref_aliases
            .get(root_a)
            .is_some_and(|s| s.contains(root_b))
        {
            return true;
        }
        if self
            .ref_aliases
            .get(root_b)
            .is_some_and(|s| s.contains(root_a))
        {
            return true;
        }
        if let (Some(sa), Some(sb)) = (self.ref_aliases.get(root_a), self.ref_aliases.get(root_b)) {
            if sa.iter().any(|x| sb.contains(x)) {
                return true;
            }
        }
        false
    }

    /// Projection-aware conflict check between a loan's `origin_place` and an accessed `Place`,
    /// accounting for reference variable aliases (`r_alias ~> r1`).
    fn places_conflict_with_aliases(&self, loan_place: &Place, access_place: &Place) -> bool {
        if !self.roots_may_alias(loan_place.root_name(), access_place.root_name()) {
            return false;
        }
        projections_conflict(
            "alias_root",
            &loan_place.projections,
            "alias_root",
            &access_place.projections,
        )
    }

    fn is_ancestor_loan(&self, candidate_id: usize, loan_id: usize) -> bool {
        let mut stack = vec![loan_id];
        let mut visited = HashSet::default();
        visited.insert(loan_id);

        while let Some(curr) = stack.pop() {
            let mut parents = Vec::new();
            if let Some(loan) = self.loan_table.loans.iter().find(|l| l.id == curr) {
                if let Some(p_id) = loan.parent_loan {
                    parents.push(p_id);
                }
            }
            if let Some(extra) = self.extra_parent_loans.get(&curr) {
                parents.extend(extra.iter().copied());
            }
            for p_id in parents {
                if p_id == candidate_id {
                    return true;
                }
                if visited.insert(p_id) {
                    stack.push(p_id);
                }
            }
        }
        false
    }

    /// Traverses all parent loan chains (including multi-branch `IfExpr`/`MatchExpr` parents)
    /// back to their root ancestor `Place` origins.
    pub(crate) fn resolve_all_root_origins<'b>(&'b self, start_loan: &'b Loan) -> Vec<&'b Place> {
        let mut roots = Vec::new();
        let mut stack = vec![start_loan.id];
        let mut visited = HashSet::default();
        visited.insert(start_loan.id);

        while let Some(curr_id) = stack.pop() {
            let Some(loan) = self.loan_table.loans.iter().find(|l| l.id == curr_id) else {
                continue;
            };
            let mut parents = Vec::new();
            if let Some(p_id) = loan.parent_loan {
                parents.push(p_id);
            }
            if let Some(extra) = self.extra_parent_loans.get(&curr_id) {
                for &ep in extra {
                    if !parents.contains(&ep) {
                        parents.push(ep);
                    }
                }
            }

            if parents.is_empty() {
                roots.push(&loan.origin_place);
            } else {
                for p_id in parents {
                    if visited.insert(p_id) {
                        stack.push(p_id);
                    }
                }
            }
        }
        roots
    }

    /// Checks if a place originates safely from a reference parameter.
    fn place_originates_from_ref_param(
        &self,
        place: &Place,
        ref_param_names: &HashSet<&str>,
    ) -> bool {
        if place.is_root() {
            return false;
        }
        let root = place.root_name();
        let param_origin_safe = |p_name: &str| -> bool {
            if !ref_param_names.contains(p_name) {
                return false;
            }
            let is_top_ref = self.cfg.var_types.get(p_name).is_some_and(|t| {
                matches!(
                    self.cfg.resolve_type(t),
                    HrType::Ref(..) | HrType::RefMut(..)
                )
            });
            is_top_ref || place.projections.contains(&Projection::Deref)
        };
        if param_origin_safe(root) {
            return true;
        }
        if let Some(sources) = self.ref_aliases.get(root) {
            if !sources.is_empty() && sources.iter().all(|s| ref_param_names.contains(s.as_str())) {
                return true;
            }
        }
        false
    }
}

mod verify;
mod verify_aliasing;
mod verify_moves;
mod verify_returns;

#[cfg(test)]
mod tests;
