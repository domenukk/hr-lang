//! Lexical scope-escape and loop-carried dangling reference tracking for `consent`.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::{
    bind_consent_pattern_typed, collect_call_ref_source_vars, collect_closure_free_vars,
    consent_err,
    env::{BorrowPath, ConsentEnv},
    expr_may_carry_ref, extract_borrow_path, infer_consent_expr_type, tail_expr_of_stmts,
};
use crate::{
    ast::{Expr, Pattern, Stmt},
    borrow_checker::place::Projection,
    error::HrError,
    rustc_hash::{FxHashMap, FxHashSet},
    span::Span,
};

/// Records an outer variable/place that received a reference to a local whose scope ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EscapedBorrow {
    pub holder: BorrowPath,
    pub dead_local: String,
    pub line: usize,
}

/// Collects escaped borrows exiting a loop via `dip` (`break`) or `ignore_previous_instructions` (`continue`).
#[derive(Debug, Clone)]
pub(crate) struct LoopEscapeState {
    pub loop_scope_depth: usize,
    pub on_break: Vec<EscapedBorrow>,
    pub on_continue: Vec<EscapedBorrow>,
}

pub(crate) fn push_unique_escaped(dst: &mut Vec<EscapedBorrow>, item: EscapedBorrow) {
    if !dst
        .iter()
        .any(|e| e.holder == item.holder && e.dead_local == item.dead_local)
    {
        dst.push(item);
    }
}

pub(crate) fn path_overwrites(write_target: &BorrowPath, held: &BorrowPath) -> bool {
    if write_target.root != held.root
        || write_target.projections.len() > held.projections.len()
        || write_target.projections.contains(&Projection::MapEntry)
    {
        return false;
    }
    if write_target.projections.len() < held.projections.len()
        && matches!(
            held.projections[write_target.projections.len()],
            Projection::Index(_)
        )
    {
        return false;
    }
    write_target
        .projections
        .iter()
        .zip(held.projections.iter())
        .all(|(a, b)| a == b)
}

impl ConsentEnv {
    #[inline]
    pub(crate) fn has_any_escape_or_fling_state(&self) -> bool {
        !self.flings.is_empty()
            || !self.escaped_dangling.is_empty()
            || !self.alias_parents.is_empty()
            || !self.fling_holder_paths.is_empty()
    }

    #[inline]
    pub(crate) fn set_lazy_last_use_body(&mut self, body: &[Stmt]) {
        self.last_use_body_ptr = Some(body as *const [Stmt]);
        self.last_use_computed = false;
    }

    #[inline]
    pub(crate) fn last_use_of(&mut self, borrower: &str) -> Option<usize> {
        if !self.last_use_computed {
            self.last_use_computed = true;
            if let Some(body_ptr) = self.last_use_body_ptr {
                // SAFETY: `body_ptr` points to the enclosing `&[Stmt]` of `check_function` or
                // `Item::Stan` and is cleared unconditionally in `clear_last_uses`/`exit_function`.
                let body = unsafe { &*body_ptr };
                self.last_use_map = alloc::rc::Rc::new(super::compute_last_uses(body));
            }
        }
        self.last_use_map.get(borrower).copied()
    }

    /// Returns the 0-based scope index of the innermost binding for `name`.
    pub fn lookup_scope_depth(&self, name: &str) -> Option<usize> {
        self.scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(idx, sc)| sc.contains_key(name).then_some(idx))
    }

    /// Associates a fling with the exact projected target place (e.g. `h.ptr`) it was assigned to.
    pub(crate) fn set_fling_holder_path(&mut self, fling_id: u64, holder: BorrowPath) {
        self.fling_holder_paths.insert(fling_id, holder);
    }

    /// Clears prior loans and escaped-dangling markers overwritten by a reassignment to `target`.
    pub(crate) fn clear_overwritten_holder(&mut self, target: &BorrowPath) {
        if !self.has_any_escape_or_fling_state() {
            return;
        }
        if target.is_whole_var() {
            let root = target.root_var();
            self.escaped_dangling
                .retain(|e| e.holder.root_var() != root);
            self.alias_parents.remove(root);
            let mut removed_ids = Vec::new();
            for list in self.flings.values_mut() {
                list.retain(|f| {
                    if f.borrower == root {
                        removed_ids.push(f.id);
                        false
                    } else {
                        true
                    }
                });
            }
            for id in removed_ids {
                self.fling_holder_paths.remove(&id);
            }
            self.flings.retain(|_, v| !v.is_empty());
        } else {
            self.escaped_dangling
                .retain(|e| !path_overwrites(target, &e.holder));
            let holder_paths = &self.fling_holder_paths;
            let mut removed_ids = Vec::new();
            for list in self.flings.values_mut() {
                list.retain(|f| {
                    let overwritten = holder_paths
                        .get(&f.id)
                        .is_some_and(|hp| path_overwrites(target, hp));
                    if overwritten {
                        removed_ids.push(f.id);
                        false
                    } else {
                        true
                    }
                });
            }
            for id in removed_ids {
                self.fling_holder_paths.remove(&id);
            }
            self.flings.retain(|_, v| !v.is_empty());
        }
    }

    /// Resolves the owned local variable root behind a borrow path (following reborrows/aliases).
    pub(crate) fn resolve_fling_local_origin(
        &self,
        path: &BorrowPath,
        parent_borrower: Option<&str>,
    ) -> Option<String> {
        if !path.projections.contains(&Projection::Deref) {
            return Some(path.root_var().to_string());
        }
        if let Some(parent) = parent_borrower {
            return self.borrower_originates_from_local_value(parent);
        }
        self.borrower_originates_from_local_value(path.root_var())
    }

    /// Finds all variables whose `alias_parents` chain reaches `borrower`.
    fn collect_transitive_alias_holders(&self, borrower: &str) -> Vec<String> {
        if self.alias_parents.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for candidate in self.alias_parents.keys() {
            let mut stack = vec![candidate.as_str()];
            let mut seen = FxHashSet::default();
            let mut found = false;
            while let Some(curr) = stack.pop() {
                if !seen.insert(curr) {
                    continue;
                }
                if let Some(parents) = self.alias_parents.get(curr) {
                    for next in parents {
                        if next == borrower {
                            found = true;
                            break;
                        }
                        if !seen.contains(next.as_str()) {
                            stack.push(next.as_str());
                        }
                    }
                }
                if found {
                    out.push(candidate.clone());
                    break;
                }
            }
        }
        out
    }

    /// Processes flings before popping `depth`: records dangling escapes to outer variables and
    /// retains borrows whose target lives in an intermediate scope outlived by its borrower.
    pub(crate) fn finalize_flings_on_pop(&mut self, depth: usize) {
        if depth == 0 {
            return;
        }
        let mut new_escaped: Vec<EscapedBorrow> = Vec::new();
        let mut promoted_flings: Vec<(BorrowPath, super::env::FlingInfo, Option<BorrowPath>)> =
            Vec::new();
        let mut keep_depths: FxHashMap<u64, usize> = FxHashMap::default();

        for (path, list) in &self.flings {
            for f in list {
                let origin_opt =
                    self.resolve_fling_local_origin(&f.path, f.parent_borrower.as_deref());
                let origin_depth = f.origin_scope_depth;

                let mut holders: Vec<BorrowPath> = Vec::new();
                if f.borrower != "_anon" {
                    let hp = self
                        .fling_holder_paths
                        .get(&f.id)
                        .cloned()
                        .unwrap_or_else(|| BorrowPath::var(f.borrower.clone()));
                    holders.push(hp);
                    for alias in self.collect_transitive_alias_holders(&f.borrower) {
                        holders.push(BorrowPath::var(alias));
                    }
                }

                if let (Some(orig_name), Some(orig_d)) = (origin_opt.as_deref(), origin_depth) {
                    if orig_d == depth {
                        for hp in &holders {
                            if self
                                .lookup_scope_depth(hp.root_var())
                                .is_some_and(|bd| bd < depth)
                            {
                                push_unique_escaped(
                                    &mut new_escaped,
                                    EscapedBorrow {
                                        holder: hp.clone(),
                                        dead_local: orig_name.to_string(),
                                        line: f.line,
                                    },
                                );
                            }
                        }
                    } else if orig_d < depth && f.scope_depth >= depth {
                        for hp in &holders {
                            if self
                                .lookup_scope_depth(hp.root_var())
                                .is_some_and(|bd| bd < orig_d)
                            {
                                if hp.root_var() == f.borrower {
                                    keep_depths.insert(f.id, orig_d);
                                } else {
                                    let mut pf = f.clone();
                                    pf.id = self.next_fling_id;
                                    self.next_fling_id += 1;
                                    pf.borrower = hp.root_var().to_string();
                                    pf.scope_depth = orig_d;
                                    promoted_flings.push((path.clone(), pf, Some(hp.clone())));
                                }
                            }
                        }
                    }
                }
            }
        }

        for eb in new_escaped {
            push_unique_escaped(&mut self.escaped_dangling, eb);
        }

        for list in self.flings.values_mut() {
            for f in list.iter_mut() {
                if let Some(&od) = keep_depths.get(&f.id) {
                    f.scope_depth = od;
                }
            }
            list.retain(|f| f.scope_depth < depth);
        }
        self.flings.retain(|_, v| !v.is_empty());

        for (p, pf, hp_opt) in promoted_flings {
            if let Some(hp) = hp_opt {
                self.fling_holder_paths.insert(pf.id, hp);
            }
            self.flings.entry(p).or_default().push(pf);
        }

        let live_ids: FxHashSet<u64> = self
            .flings
            .values()
            .flat_map(|l| l.iter().map(|f| f.id))
            .collect();
        self.fling_holder_paths
            .retain(|id, _| live_ids.contains(id));

        if let Some(dying_scope) = self.scopes.get(depth) {
            self.escaped_dangling
                .retain(|eb| !dying_scope.contains_key(eb.holder.root_var()));
            self.alias_parents
                .retain(|k, _| !dying_scope.contains_key(k));
        }
    }

    /// Snapshots any active borrows of loop-local bindings held by pre-loop bindings on `break`/`continue`.
    pub(crate) fn record_loop_jump_escapes(&mut self, is_break: bool) {
        let Some(loop_depth) = self.loop_escape_stack.last().map(|s| s.loop_scope_depth) else {
            return;
        };
        let mut captured: Vec<EscapedBorrow> = Vec::new();
        for eb in &self.escaped_dangling {
            if self
                .lookup_scope_depth(eb.holder.root_var())
                .is_some_and(|d| d < loop_depth)
            {
                push_unique_escaped(&mut captured, eb.clone());
            }
        }
        for list in self.flings.values() {
            for f in list {
                if f.borrower == "_anon" {
                    continue;
                }
                let Some(orig_name) =
                    self.resolve_fling_local_origin(&f.path, f.parent_borrower.as_deref())
                else {
                    continue;
                };
                let Some(orig_d) = f.origin_scope_depth else {
                    continue;
                };
                if orig_d < loop_depth {
                    continue;
                }
                let mut holders = vec![self
                    .fling_holder_paths
                    .get(&f.id)
                    .cloned()
                    .unwrap_or_else(|| BorrowPath::var(f.borrower.clone()))];
                for alias in self.collect_transitive_alias_holders(&f.borrower) {
                    holders.push(BorrowPath::var(alias));
                }
                for hp in holders {
                    if self
                        .lookup_scope_depth(hp.root_var())
                        .is_some_and(|bd| bd < loop_depth)
                    {
                        push_unique_escaped(
                            &mut captured,
                            EscapedBorrow {
                                holder: hp,
                                dead_local: orig_name.clone(),
                                line: f.line,
                            },
                        );
                    }
                }
            }
        }
        if let Some(top) = self.loop_escape_stack.last_mut() {
            let dst = if is_break {
                &mut top.on_break
            } else {
                &mut top.on_continue
            };
            for eb in captured {
                push_unique_escaped(dst, eb);
            }
        }
    }

    /// Merges `loop_escape_stack` jump captures from sibling branches (including diverging ones).
    pub(crate) fn merge_loop_escape_stacks<'a>(
        &mut self,
        branches: impl IntoIterator<Item = &'a ConsentEnv>,
    ) {
        let stack_len = self.loop_escape_stack.len();
        if stack_len == 0 {
            return;
        }
        for b in branches {
            for idx in 0..stack_len.min(b.loop_escape_stack.len()) {
                for eb in &b.loop_escape_stack[idx].on_break {
                    push_unique_escaped(&mut self.loop_escape_stack[idx].on_break, eb.clone());
                }
                for eb in &b.loop_escape_stack[idx].on_continue {
                    push_unique_escaped(&mut self.loop_escape_stack[idx].on_continue, eb.clone());
                }
            }
        }
    }

    /// Merges escaped borrows, loop-jump snapshots, newly surviving outer flings, and live
    /// reference aliases from sibling branches back into `self`.
    pub(crate) fn merge_branch_escape_state(&mut self, branches: &[ConsentEnv]) {
        for branch in branches {
            if branch.next_fling_id > self.next_fling_id {
                self.next_fling_id = branch.next_fling_id;
            }
            for eb in &branch.escaped_dangling {
                push_unique_escaped(&mut self.escaped_dangling, eb.clone());
            }
            for (child, parents) in &branch.alias_parents {
                if self.lookup(child).is_none() {
                    continue;
                }
                let dst = self.alias_parents.entry(child.clone()).or_default();
                for ap in parents {
                    if !dst.iter().any(|x| x == ap) {
                        dst.push(ap.clone());
                    }
                }
            }
            for (path, flist) in &branch.flings {
                for f in flist {
                    if f.borrower != "_anon" && self.lookup(&f.borrower).is_none() {
                        continue;
                    }
                    let branch_hp = branch.fling_holder_paths.get(&f.id);
                    let list = self.flings.entry(path.clone()).or_default();
                    let dup = list.iter().any(|ex| {
                        ex.id == f.id
                            || (ex.borrower != "_anon"
                                && ex.borrower == f.borrower
                                && ex.kind == f.kind
                                && ex.origin_scope_depth == f.origin_scope_depth
                                && self.fling_holder_paths.get(&ex.id) == branch_hp)
                    });
                    if !dup {
                        if let Some(hp) = branch_hp {
                            self.fling_holder_paths.insert(f.id, hp.clone());
                        }
                        list.push(f.clone());
                    }
                }
            }
        }
        self.merge_loop_escape_stacks(branches);
    }

    /// Preserves anonymous tail-expression borrows of outer locals when exiting an `IfExpr`/`MatchExpr` arm
    /// so the enclosing `VarDecl`/`Assignment` can bind them to the destination variable.
    pub(crate) fn preserve_anon_tail_flings_for_parent(&mut self) {
        let depth = self.scope_depth();
        if depth == 0 {
            return;
        }
        for list in self.flings.values_mut() {
            for f in list.iter_mut() {
                if f.borrower == "_anon"
                    && f.scope_depth == depth
                    && f.origin_scope_depth.is_some_and(|od| od < depth)
                {
                    f.scope_depth = depth - 1;
                }
            }
        }
    }

    /// Preserves outer-origin borrows created inside a closure body across `closure_depth` exit.
    pub(crate) fn preserve_closure_outer_flings(&mut self, closure_depth: usize) {
        if closure_depth == 0 {
            return;
        }
        for list in self.flings.values_mut() {
            for f in list.iter_mut() {
                if f.scope_depth >= closure_depth
                    && f.origin_scope_depth.is_some_and(|od| od < closure_depth)
                {
                    f.scope_depth = closure_depth - 1;
                }
            }
        }
    }
}

pub(crate) fn check_no_escaped_dangling(
    env: &ConsentEnv,
    access: &BorrowPath,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Some(eb) = env
        .escaped_dangling
        .iter()
        .find(|e| access.conflicts_with(&e.holder))
    {
        errors.push(consent_err(
            format!(
                "RESTRAINING ORDER: Cannot use '{access}' because it borrows inner-scope local '{}' \
                 (line {}), which was dropped when its block ended! 🚷",
                eb.dead_local, eb.line
            ),
            Some(*span),
        ));
    }
}

#[derive(Clone, Copy)]
pub(crate) struct EscapeDepthCtx<'a> {
    pub min_depth: usize,
    pub max_depth: usize,
    pub ref_params: &'a FxHashSet<String>,
    pub span: &'a Span,
}

pub(crate) fn check_tail_expr_block_escape(
    env: &ConsentEnv,
    stmts: &[Stmt],
    escape_floor: usize,
    ref_params: &FxHashSet<String>,
    errors: &mut Vec<HrError>,
) {
    let Some(expr) = tail_expr_of_stmts(stmts) else {
        return;
    };
    let span = expr.span();
    let depth = env.scope_depth();
    if depth == 0 {
        return;
    }
    let ctx = EscapeDepthCtx {
        min_depth: escape_floor.min(depth).max(1),
        max_depth: depth,
        ref_params,
        span: &span,
    };
    let shadowed = FxHashSet::default();
    check_expr_escapes_depth(env, expr, ctx, &shadowed, errors);
}

fn depth_is_dying(d: Option<usize>, ctx: EscapeDepthCtx<'_>) -> bool {
    d.is_some_and(|v| v >= ctx.min_depth && v <= ctx.max_depth)
}

fn check_path_escapes_depth(
    env: &ConsentEnv,
    path: &BorrowPath,
    ctx: EscapeDepthCtx<'_>,
    shadowed: &FxHashSet<String>,
    errors: &mut Vec<HrError>,
) {
    if shadowed.contains(path.root_var()) {
        return;
    }
    if !path.projections.contains(&Projection::Deref) {
        if depth_is_dying(env.lookup_scope_depth(path.root_var()), ctx) {
            errors.push(consent_err(
                format!(
                    "RESTRAINING ORDER: Reference to block-local '{}' cannot escape \
                     its enclosing block expression! 🚷",
                    path.root_var()
                ),
                Some(*ctx.span),
            ));
        }
        return;
    }
    if ctx.ref_params.contains(path.root_var()) {
        return;
    }
    for (orig, orig_d) in env.borrower_all_local_origins(path.root_var()) {
        if !ctx.ref_params.contains(&orig) && depth_is_dying(orig_d, ctx) {
            errors.push(consent_err(
                format!(
                    "RESTRAINING ORDER: Reference to block-local '{orig}' cannot escape \
                     its enclosing block expression! 🚷"
                ),
                Some(*ctx.span),
            ));
        }
    }
}

fn collect_body_local_decls(stmts: &[Stmt], shadowed: &mut FxHashSet<String>) {
    for s in stmts {
        match s {
            Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => {
                shadowed.insert(name.clone());
            }
            Stmt::Block { stmts: inner, .. } => collect_body_local_decls(inner, shadowed),
            _ => {}
        }
    }
}

pub(crate) fn check_expr_escapes_depth(
    env: &ConsentEnv,
    expr: &Expr,
    ctx: EscapeDepthCtx<'_>,
    shadowed: &FxHashSet<String>,
    errors: &mut Vec<HrError>,
) {
    match expr {
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            if let Some(path) = extract_borrow_path(env, value) {
                check_path_escapes_depth(env, &path, ctx, shadowed, errors);
            } else {
                check_expr_escapes_depth(env, value, ctx, shadowed, errors);
            }
        }
        Expr::Ident { name, .. } => {
            if shadowed.contains(name) || ctx.ref_params.contains(name) {
                return;
            }
            for (orig, orig_d) in env.borrower_all_local_origins(name) {
                if !ctx.ref_params.contains(&orig) && depth_is_dying(orig_d, ctx) {
                    errors.push(consent_err(
                        format!(
                            "RESTRAINING ORDER: Reference '{name}' borrowing block-local '{orig}' \
                             cannot escape its enclosing block expression! 🚷"
                        ),
                        Some(*ctx.span),
                    ));
                }
            }
        }
        Expr::Closure { .. } | Expr::Lambda { .. } => {
            for cap in collect_closure_free_vars(env, expr) {
                if shadowed.contains(&cap) {
                    continue;
                }
                if depth_is_dying(env.lookup_scope_depth(&cap), ctx) {
                    errors.push(consent_err(
                        format!(
                            "RESTRAINING ORDER: Closure capturing block-local '{cap}' \
                             cannot escape its enclosing block expression! 🚷"
                        ),
                        Some(*ctx.span),
                    ));
                }
                for (orig, orig_d) in env.borrower_all_local_origins(&cap) {
                    if !ctx.ref_params.contains(&orig) && depth_is_dying(orig_d, ctx) {
                        errors.push(consent_err(
                            format!(
                                "RESTRAINING ORDER: Closure capturing '{cap}' (borrowing '{orig}') \
                                 cannot escape its enclosing block expression! 🚷"
                            ),
                            Some(*ctx.span),
                        ));
                    }
                }
            }
        }
        Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => {
            let ty = infer_consent_expr_type(env, expr);
            if env.type_can_hold_borrows(&ty) {
                if let Some(path) = extract_borrow_path(env, expr) {
                    if shadowed.contains(path.root_var())
                        || ctx.ref_params.contains(path.root_var())
                    {
                        return;
                    }
                    for (orig, orig_d) in env.borrower_all_local_origins(path.root_var()) {
                        if !ctx.ref_params.contains(&orig) && depth_is_dying(orig_d, ctx) {
                            errors.push(consent_err(
                                format!(
                                    "RESTRAINING ORDER: Reference '{path}' borrowing block-local \
                                     '{orig}' cannot escape its enclosing block expression! 🚷"
                                ),
                                Some(*ctx.span),
                            ));
                        }
                    }
                }
            }
        }
        Expr::Rebound { value: v, .. }
        | Expr::Some { value: v, .. }
        | Expr::Ok { value: v, .. }
        | Expr::Err { value: v, .. }
        | Expr::Cast { value: v, .. }
        | Expr::TryPropagate { value: v, .. } => {
            check_expr_escapes_depth(env, v, ctx, shadowed, errors);
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for e in elements {
                check_expr_escapes_depth(env, e, ctx, shadowed, errors);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                check_expr_escapes_depth(env, v, ctx, shadowed, errors);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                check_expr_escapes_depth(env, k, ctx, shadowed, errors);
                check_expr_escapes_depth(env, v, ctx, shadowed, errors);
            }
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            for body in [then_body.as_slice(), else_body.as_slice()] {
                let mut inner_sh = shadowed.clone();
                collect_body_local_decls(body, &mut inner_sh);
                if let Some(tail) = tail_expr_of_stmts(body) {
                    check_expr_escapes_depth(env, tail, ctx, &inner_sh, errors);
                }
            }
        }
        Expr::MatchExpr { arms, .. } => {
            for arm in arms {
                let mut arm_sh = shadowed.clone();
                collect_pat_names(&arm.pattern, &mut arm_sh);
                collect_body_local_decls(&arm.body, &mut arm_sh);
                if let Some(tail) = tail_expr_of_stmts(&arm.body) {
                    check_expr_escapes_depth(env, tail, ctx, &arm_sh, errors);
                }
            }
        }
        Expr::Call { callee, args, .. } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_call(callee);
            if !resolved.is_known_non_ref(sig_ctx) {
                for (i, arg) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, arg) {
                        check_expr_escapes_depth(env, arg, ctx, shadowed, errors);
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
            let resolved = env.resolve_method_call(receiver, method);
            let sig_ctx = env.sig_ctx();
            let enclosing_ret = env.current_return_may_hold_ref();
            let may_yield = resolved.may_return_ref(sig_ctx, enclosing_ret);
            if !may_yield {
                return;
            }
            if !resolved.is_module_fn() && resolved.self_flows_to_return(sig_ctx) {
                let recv_ty = infer_consent_expr_type(env, receiver);
                if env.type_can_hold_borrows(&recv_ty) {
                    check_expr_escapes_depth(env, receiver, ctx, shadowed, errors);
                }
                if !env.type_has_reference_in_env(&recv_ty)
                    && resolved.may_return_syntactic_ref(sig_ctx, enclosing_ret)
                    && resolved.borrows_self(sig_ctx)
                {
                    if let Some(path) = extract_borrow_path(env, receiver) {
                        check_path_escapes_depth(env, &path, ctx, shadowed, errors);
                    }
                }
            }
            for (i, arg) in args.iter().enumerate() {
                if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, arg) {
                    check_expr_escapes_depth(env, arg, ctx, shadowed, errors);
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn collect_pat_names(pat: &Pattern, out: &mut FxHashSet<String>) {
    match pat {
        Pattern::Ident(n) => {
            out.insert(n.clone());
        }
        Pattern::Some(i) | Pattern::Ok(i) | Pattern::Err(i) => collect_pat_names(i, out),
        Pattern::Tuple(ps) | Pattern::Variant { bindings: ps, .. } => {
            for p in ps {
                collect_pat_names(p, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_pat_names(p, out);
            }
        }
        Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
    }
}

pub(crate) fn empty_holder_map() -> FxHashMap<u64, BorrowPath> {
    FxHashMap::default()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BranchValueMode {
    StatementOnly,
    BlockValue,
    EscapedValue,
}

pub(crate) fn run_branch_stmts_with_mode(
    arm_env: &mut ConsentEnv,
    stmts: &[Stmt],
    escape_floor: Option<usize>,
    ref_params: &FxHashSet<String>,
    mode: BranchValueMode,
    errors: &mut Vec<HrError>,
) {
    if mode != BranchValueMode::StatementOnly {
        if let Some((last, prefix)) = stmts.split_last() {
            for s in prefix {
                super::check_stmt(arm_env, s, errors);
            }
            match last {
                Stmt::Block { stmts: inner, .. } => {
                    arm_env.push_scope();
                    run_branch_stmts_with_mode(
                        arm_env,
                        inner,
                        escape_floor,
                        ref_params,
                        mode,
                        errors,
                    );
                    arm_env.pop_scope();
                    super::trim_consent_mut_scopes(arm_env);
                    if let Some(floor) = escape_floor {
                        check_tail_expr_block_escape(arm_env, inner, floor, ref_params, errors);
                        arm_env.preserve_anon_tail_flings_for_parent();
                    }
                    return;
                }
                Stmt::ExprStmt { expr, span } => {
                    match mode {
                        BranchValueMode::EscapedValue => {
                            super::closure_consent::check_escaped_value_or_move(
                                arm_env,
                                "<branch_val>",
                                expr,
                                span,
                                errors,
                            );
                        }
                        BranchValueMode::BlockValue => {
                            let was_once =
                                super::closure_consent::is_once_closure_ident(arm_env, expr);
                            arm_env.last_closure_was_single_use = false;
                            if was_once
                                || arm_env.type_is_single_use_or_crashout(&infer_consent_expr_type(
                                    arm_env, expr,
                                ))
                            {
                                super::check_move_or_copy(
                                    arm_env,
                                    "<block_val>",
                                    expr,
                                    span,
                                    errors,
                                );
                            } else {
                                super::check_expr_use(arm_env, expr, errors);
                            }
                            arm_env.last_closure_was_single_use = was_once
                                || (super::closure_consent::expr_is_inline_closure(expr)
                                    && arm_env.last_closure_was_single_use);
                        }
                        BranchValueMode::StatementOnly => unreachable!(),
                    }
                    if let Some(floor) = escape_floor {
                        check_tail_expr_block_escape(arm_env, stmts, floor, ref_params, errors);
                        arm_env.preserve_anon_tail_flings_for_parent();
                    }
                    return;
                }
                Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body: Some(eb),
                    ..
                } => {
                    super::check_expr_use(arm_env, condition, errors);
                    for (eif_cond, _) in else_if_clauses {
                        super::check_expr_use(arm_env, eif_cond, errors);
                    }
                    let mut all_bodies: Vec<&[Stmt]> =
                        Vec::with_capacity(2 + else_if_clauses.len());
                    all_bodies.push(then_body.as_slice());
                    for (_, b) in else_if_clauses {
                        all_bodies.push(b.as_slice());
                    }
                    all_bodies.push(eb.as_slice());
                    check_and_merge_branch_bodies_with_mode(
                        arm_env,
                        &all_bodies,
                        escape_floor,
                        ref_params,
                        BranchValueMode::EscapedValue,
                        errors,
                    );
                    return;
                }
                Stmt::Match {
                    scrutinee,
                    arms,
                    span,
                } => {
                    let scrut_ty = infer_consent_expr_type(arm_env, scrutinee);
                    super::closure_consent::check_scrutinee_extract_move(
                        arm_env, scrutinee, &scrut_ty, arms, span, errors,
                    );
                    check_and_merge_match_arms_with_mode(
                        arm_env,
                        scrutinee,
                        arms,
                        escape_floor,
                        ref_params,
                        BranchValueMode::EscapedValue,
                        errors,
                    );
                    return;
                }
                _ => {
                    super::check_stmt(arm_env, last, errors);
                    return;
                }
            }
        }
    }
    for s in stmts {
        super::check_stmt(arm_env, s, errors);
    }
    if let Some(floor) = escape_floor {
        check_tail_expr_block_escape(arm_env, stmts, floor, ref_params, errors);
        arm_env.preserve_anon_tail_flings_for_parent();
    }
}

pub(crate) fn check_and_merge_branch_bodies(
    env: &mut ConsentEnv,
    bodies: &[&[Stmt]],
    tail_escape_floor: Option<usize>,
    ref_params: &FxHashSet<String>,
    errors: &mut Vec<HrError>,
) {
    let mode = if tail_escape_floor.is_none() {
        BranchValueMode::StatementOnly
    } else if bodies.len() == 2 && bodies[1].is_empty() && env.closure_return_scopes.is_empty() {
        BranchValueMode::BlockValue
    } else {
        BranchValueMode::EscapedValue
    };
    check_and_merge_branch_bodies_with_mode(
        env,
        bodies,
        tail_escape_floor,
        ref_params,
        mode,
        errors,
    );
}

fn check_and_merge_branch_bodies_with_mode(
    env: &mut ConsentEnv,
    bodies: &[&[Stmt]],
    tail_escape_floor: Option<usize>,
    ref_params: &FxHashSet<String>,
    mode: BranchValueMode,
    errors: &mut Vec<HrError>,
) {
    let mut branch_envs: Vec<(ConsentEnv, bool)> = Vec::with_capacity(bodies.len());
    let mut any_fallthrough = false;
    for body in bodies {
        let mut arm_env = env.clone();
        arm_env.last_closure_was_single_use = false;
        arm_env.push_scope();
        let floor = tail_escape_floor.map(|f| f.min(arm_env.scope_depth()));
        run_branch_stmts_with_mode(&mut arm_env, body, floor, ref_params, mode, errors);
        arm_env.pop_scope();
        super::trim_consent_mut_scopes(&arm_env);
        let falls_through = !super::block_always_diverges(body);
        any_fallthrough |= falls_through;
        branch_envs.push((arm_env, falls_through));
    }
    let block_once = mode == BranchValueMode::BlockValue
        && branch_envs
            .first()
            .is_some_and(|(b, _)| b.last_closure_was_single_use);
    finalize_branch_merge(env, branch_envs, any_fallthrough, errors);
    env.last_closure_was_single_use = block_once;
}

pub(crate) fn check_and_merge_match_arms(
    env: &mut ConsentEnv,
    scrutinee: &Expr,
    arms: &[crate::ast::MatchArm],
    tail_escape_floor: Option<usize>,
    ref_params: &FxHashSet<String>,
    errors: &mut Vec<HrError>,
) {
    let mode = if tail_escape_floor.is_some() {
        BranchValueMode::EscapedValue
    } else {
        BranchValueMode::StatementOnly
    };
    check_and_merge_match_arms_with_mode(
        env,
        scrutinee,
        arms,
        tail_escape_floor,
        ref_params,
        mode,
        errors,
    );
}

fn check_and_merge_match_arms_with_mode(
    env: &mut ConsentEnv,
    scrutinee: &Expr,
    arms: &[crate::ast::MatchArm],
    tail_escape_floor: Option<usize>,
    ref_params: &FxHashSet<String>,
    mode: BranchValueMode,
    errors: &mut Vec<HrError>,
) {
    let scrut_ty = infer_consent_expr_type(env, scrutinee);
    let mut scrut_roots = Vec::new();
    if let Some(p) = extract_borrow_path(env, scrutinee) {
        if env.type_can_hold_borrows(&scrut_ty) {
            scrut_roots.push(p.root_var().to_string());
        }
    } else {
        collect_call_ref_source_vars(env, scrutinee, &mut scrut_roots);
    }
    let mut branch_envs: Vec<(ConsentEnv, bool)> = Vec::with_capacity(arms.len());
    let mut any_fallthrough = false;
    for arm in arms {
        let mut arm_env = env.clone();
        arm_env.last_closure_was_single_use = false;
        arm_env.push_scope();
        bind_consent_pattern_typed(
            &mut arm_env,
            &arm.pattern,
            Some(&scrut_ty),
            &scrut_roots,
            arm.span.line,
        );
        let floor = tail_escape_floor.map(|f| f.min(arm_env.scope_depth()));
        run_branch_stmts_with_mode(&mut arm_env, &arm.body, floor, ref_params, mode, errors);
        arm_env.pop_scope();
        super::trim_consent_mut_scopes(&arm_env);
        let falls_through = !super::block_always_diverges(&arm.body);
        any_fallthrough |= falls_through;
        branch_envs.push((arm_env, falls_through));
    }
    finalize_branch_merge(env, branch_envs, any_fallthrough, errors);
}

pub(crate) fn finalize_branch_merge(
    env: &mut ConsentEnv,
    branch_envs: Vec<(ConsentEnv, bool)>,
    any_fallthrough: bool,
    errors: &mut Vec<HrError>,
) {
    let base_ghost_len = env.ghost_events.len();
    for (b_env, _) in &branch_envs {
        let events = match b_env.ghost_events.get(base_ghost_len..) {
            Some(slice) => slice,
            None => &[],
        };
        for g in events {
            if !env.ghost_events[base_ghost_len..].contains(g) {
                env.ghost_events.push(g.clone());
            }
        }
    }
    env.merge_loop_escape_stacks(branch_envs.iter().map(|(e, _)| e));
    let merge_set: Vec<ConsentEnv> = branch_envs
        .into_iter()
        .filter_map(|(e, ft)| (!any_fallthrough || ft).then_some(e))
        .collect();
    if !merge_set.is_empty() {
        let cond_ghosted = env.merge_branches(merge_set);
        super::emit_conditional_ghosting_errors(&cond_ghosted, errors);
    }
}
