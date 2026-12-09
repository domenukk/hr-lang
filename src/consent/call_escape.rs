//! Transitive `&jk` holder resolution and call/method/`yeet`/deref escape propagation for `consent`.

use alloc::{
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::ops::Range;

use super::{
    attach_closure_captures_to_holders, check_dangling_reference, collect_closure_free_vars,
    env::{BorrowPath, ConsentEnv, FlingKind},
    expr_may_carry_ref, extract_borrow_path, infer_consent_expr_type, is_weak_index_target,
    tail_expr_of_stmts,
};
use crate::{
    ast::{types::HrType, Expr},
    borrow_checker::place::{projections_conflict, Projection},
    error::HrError,
    rustc_hash::FxHashSet,
    span::Span,
};

pub(super) fn push_unique_path(dst: &mut Vec<BorrowPath>, path: BorrowPath) {
    if !dst.contains(&path) {
        dst.push(path);
    }
}

/// Returns true if `ty` has an uninferred `HrType::Void` element/value slot (e.g. empty `[]` or `{||}`).
pub(crate) fn type_has_unknown_slot(ty: &HrType) -> bool {
    match ty {
        HrType::Void => true,
        HrType::Ref(inner, _)
        | HrType::RefMut(inner, _)
        | HrType::Array(inner)
        | HrType::Option(inner) => type_has_unknown_slot(inner),
        HrType::HashMap(k, v) | HrType::Result(k, v) => {
            type_has_unknown_slot(k) || type_has_unknown_slot(v)
        }
        HrType::Tuple(elems) => elems.iter().any(type_has_unknown_slot),
        _ => false,
    }
}

/// Returns true if `method` is a built-in read/remove query that never stores arguments into `self`.
pub(crate) fn is_readonly_or_remove_builtin_method(method: &str) -> bool {
    matches!(
        method,
        "get"
            | "contains"
            | "len"
            | "is_empty"
            | "keys"
            | "values"
            | "remove"
            | "clear"
            | "first"
            | "last"
            | "slice"
            | "index_of"
            | "starts_with"
            | "ends_with"
            | "trim"
            | "trim_start"
            | "trim_end"
            | "to_upper"
            | "to_lower"
            | "replace"
            | "split"
            | "repeat"
            | "reverse"
            | "pad_start"
            | "pad_end"
            | "chars"
            | "bytes"
            | "char_code_at"
            | "parse"
    )
}

impl ConsentEnv {
    /// Transitively walks `Jk` flings and `alias_parents` (cycle-guarded by `visited`) to resolve
    /// ALL ultimate holder `BorrowPath`s behind `start`, preserving field/tuple/index projections
    /// across arbitrary multi-hop `**pp` derefs and `&jk (*p)` reborrows.
    pub(crate) fn resolve_mut_target_holders(&self, start: &BorrowPath) -> Vec<BorrowPath> {
        let mut stack = vec![start.clone()];
        let mut visited: FxHashSet<BorrowPath> = FxHashSet::default();
        let mut out: Vec<BorrowPath> = Vec::new();

        while let Some(cur) = stack.pop() {
            if !visited.insert(cur.clone()) {
                continue;
            }
            let Some(d_idx) = cur.projections.iter().position(|p| *p == Projection::Deref) else {
                push_unique_path(&mut out, cur);
                continue;
            };
            if self.is_ref_out_param(&cur.root) {
                push_unique_path(&mut out, cur.clone());
            }
            let prefix = &cur.projections[..d_idx];
            let suffix = &cur.projections[d_idx + 1..];
            let mut expanded = false;

            for list in self.flings.values() {
                for f in list {
                    if f.kind != FlingKind::Jk || f.borrower != cur.root {
                        continue;
                    }
                    let holder_proj = self
                        .fling_holder_paths
                        .get(&f.id)
                        .map_or(&[][..], |hp| hp.projections.as_slice());
                    if holder_proj.contains(&Projection::Deref) {
                        continue;
                    }
                    if !prefix.is_empty()
                        && !projections_conflict(&cur.root, prefix, &cur.root, holder_proj)
                    {
                        continue;
                    }
                    let mut next = f.path.clone();
                    next.projections.extend(suffix.iter().cloned());
                    if !visited.contains(&next) {
                        stack.push(next);
                    }
                    expanded = true;
                }
            }

            if let Some(parents) = self.alias_parents.get(&cur.root) {
                for ap in parents {
                    let next = BorrowPath {
                        root: ap.clone(),
                        projections: cur.projections.clone(),
                    };
                    if !visited.contains(&next) {
                        stack.push(next);
                    }
                    expanded = true;
                }
            }

            if !expanded {
                push_unique_path(&mut out, cur);
            }
        }

        out
    }

    /// Returns true if `name` is a function parameter whose mutation escapes to the caller with
    /// a reference-carrying value (`&jk T`, aggregate wrapping `&jk T`, or mutable `self: T`).
    pub(crate) fn is_ref_out_param(&self, name: &str) -> bool {
        if !self.param_names.contains(name) {
            return false;
        }
        let Some(info) = self.lookup(name) else {
            return false;
        };
        self.type_contains_ref_mut_out_slot(&info.ty, false)
            || (name == crate::middle::PARAM_SELF
                && info.is_mutable == Some(true)
                && self.type_can_hold_borrows(&info.ty))
    }

    /// Attaches newly created flings in `fling_range` and transitive flings/aliases from
    /// `source_vars` to every resolved holder in `holders`.
    pub(crate) fn attach_flings_and_sources_to_holders(
        &mut self,
        holders: &[BorrowPath],
        fling_range: Range<u64>,
        source_vars: &[String],
    ) {
        let ids: Vec<u64> = fling_range.collect();
        self.attach_fling_ids_and_sources_to_holders(holders, &ids, source_vars);
    }

    pub(crate) fn attach_fling_ids_and_sources_to_holders(
        &mut self,
        holders: &[BorrowPath],
        fling_ids: &[u64],
        source_vars: &[String],
    ) {
        if holders.is_empty() {
            return;
        }
        let primary = &holders[0];
        let extra = &holders[1..];
        let mut to_clone: Vec<(BorrowPath, super::env::FlingInfo, BorrowPath)> = Vec::new();

        for &id in fling_ids {
            self.update_fling_borrower(id, primary.root_var());
            if !primary.is_whole_var() {
                self.set_fling_holder_path(id, primary.clone());
            }
            if !extra.is_empty() {
                if let Some((orig_path, base_fling)) = self.find_fling_by_id(id) {
                    for hp in extra {
                        to_clone.push((orig_path.clone(), base_fling.clone(), hp.clone()));
                    }
                }
            }
        }

        // Propagate source-variable aliases and clone local-origin flings for projected holders.
        let mut src_stack: Vec<String> = source_vars.to_vec();
        let mut seen_src: FxHashSet<String> = FxHashSet::default();
        while let Some(src) = src_stack.pop() {
            if src.is_empty() || !seen_src.insert(src.clone()) {
                continue;
            }
            for hp in holders {
                if !hp.projections.contains(&Projection::Deref) {
                    self.register_ref_projection_alias(hp.root_var(), &src);
                }
                for (orig_path, list) in &self.flings {
                    for f in list {
                        if f.borrower == src && f.origin_scope_depth.is_some() {
                            to_clone.push((orig_path.clone(), f.clone(), hp.clone()));
                        }
                    }
                }
            }
            if let Some(parents) = self.alias_parents.get(&src) {
                for ap in parents {
                    if !seen_src.contains(ap) {
                        src_stack.push(ap.clone());
                    }
                }
            }
        }

        for (orig_path, mut cf, hp) in to_clone {
            let root = hp.root_var().to_string();
            let already = self.flings.get(&orig_path).is_some_and(|list| {
                list.iter().any(|ex| {
                    ex.borrower == root
                        && ex.kind == cf.kind
                        && ex.origin_scope_depth == cf.origin_scope_depth
                        && self.fling_holder_paths.get(&ex.id)
                            == (!hp.is_whole_var()).then_some(&hp)
                })
            });
            if already {
                continue;
            }
            let new_id = self.next_fling_id;
            self.next_fling_id += 1;
            cf.id = new_id;
            cf.borrower = root.clone();
            cf.last_use_line = self.last_use_of(&root);
            if !hp.is_whole_var() {
                self.fling_holder_paths.insert(new_id, hp);
            }
            self.flings.entry(orig_path).or_default().push(cf);
        }
    }

    fn find_fling_by_id(&self, id: u64) -> Option<(BorrowPath, super::env::FlingInfo)> {
        for (p, list) in &self.flings {
            if let Some(f) = list.iter().find(|f| f.id == id) {
                return Some((p.clone(), f.clone()));
            }
        }
        None
    }
}

/// Resolves mutable holder paths from an arbitrary `&jk` or aggregate-sink expression (including
/// `&jk r`, `OutWrap {| slot: &jk r |}`, `(&jk r, 0)`, `[&jk r]`, `bet(&jk r)`, `w`, and calls).
pub(super) fn resolve_mut_arg_holders(env: &ConsentEnv, expr: &Expr) -> Vec<BorrowPath> {
    match expr {
        Expr::RefMut { value, .. } => {
            if let Some(path) = extract_borrow_path(env, value) {
                env.resolve_mut_target_holders(&path)
            } else {
                resolve_mut_arg_holders(env, value)
            }
        }
        Expr::Ref { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Cast { value, .. }
        | Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::TryPropagate { value, .. } => resolve_mut_arg_holders(env, value),
        Expr::StructLit { fields, .. } => {
            let mut out = Vec::new();
            for (_, fexpr) in fields {
                for hp in resolve_mut_arg_holders(env, fexpr) {
                    push_unique_path(&mut out, hp);
                }
            }
            out
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            let mut out = Vec::new();
            for elem in elements {
                for hp in resolve_mut_arg_holders(env, elem) {
                    push_unique_path(&mut out, hp);
                }
            }
            out
        }
        Expr::HashMapLit { entries, .. } => {
            let mut out = Vec::new();
            for (k, v) in entries {
                for hp in resolve_mut_arg_holders(env, k) {
                    push_unique_path(&mut out, hp);
                }
                for hp in resolve_mut_arg_holders(env, v) {
                    push_unique_path(&mut out, hp);
                }
            }
            out
        }
        Expr::Call { args, .. } => {
            let mut out = Vec::new();
            for a in args {
                let aty = infer_consent_expr_type(env, a);
                if matches!(a, Expr::RefMut { .. })
                    || matches!(aty, HrType::RefMut(..))
                    || env.type_contains_ref_mut_out_slot(&aty, true)
                {
                    for hp in resolve_mut_arg_holders(env, a) {
                        push_unique_path(&mut out, hp);
                    }
                }
            }
            out
        }
        Expr::MethodCall { receiver, args, .. } => {
            let mut out = Vec::new();
            for candidate in core::iter::once(receiver.as_ref()).chain(args.iter()) {
                let cty = infer_consent_expr_type(env, candidate);
                if matches!(candidate, Expr::RefMut { .. })
                    || matches!(cty, HrType::RefMut(..))
                    || env.type_contains_ref_mut_out_slot(&cty, true)
                {
                    for hp in resolve_mut_arg_holders(env, candidate) {
                        push_unique_path(&mut out, hp);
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
                if let Some(tail) = super::tail_expr_of_stmts(body) {
                    for hp in resolve_mut_arg_holders(env, tail) {
                        push_unique_path(&mut out, hp);
                    }
                }
            }
            out
        }
        Expr::MatchExpr { arms, .. } => {
            let mut out = Vec::new();
            for arm in arms {
                if let Some(tail) = super::tail_expr_of_stmts(&arm.body) {
                    for hp in resolve_mut_arg_holders(env, tail) {
                        push_unique_path(&mut out, hp);
                    }
                }
            }
            out
        }
        _ => {
            let ty = infer_consent_expr_type(env, expr);
            if matches!(ty, HrType::Void | HrType::RefMut(..))
                || env.type_contains_ref_mut_out_slot(&ty, true)
            {
                if let Some(path) = extract_borrow_path(env, expr) {
                    return env.resolve_mut_target_holders(&path.project_deref());
                }
            }
            Vec::new()
        }
    }
}

fn push_unique_src(out: &mut Vec<String>, name: &str) {
    if !name.is_empty() && !out.iter().any(|s| s == name) {
        out.push(name.to_string());
    }
}

pub(crate) fn collect_call_ref_source_vars(env: &ConsentEnv, expr: &Expr, out: &mut Vec<String>) {
    if let Some(p) = extract_borrow_path(env, expr) {
        let ty = infer_consent_expr_type(env, expr);
        if env.type_can_hold_borrows(&ty) {
            push_unique_src(out, p.root_var());
        }
        return;
    }
    match expr {
        Expr::Closure { .. } | Expr::Lambda { .. } => {
            for v in collect_closure_free_vars(env, expr) {
                if env
                    .lookup(&v)
                    .is_some_and(|info| env.type_can_hold_borrows(&info.ty))
                {
                    push_unique_src(out, &v);
                }
            }
        }
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            if let Some(p) = extract_borrow_path(env, value) {
                if p.projections.contains(&Projection::Deref) {
                    push_unique_src(out, p.root_var());
                }
            } else {
                collect_call_ref_source_vars(env, value, out);
            }
        }
        Expr::Rebound { value, .. }
        | Expr::Cast { value, .. }
        | Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::TryPropagate { value, .. } => {
            collect_call_ref_source_vars(env, value, out);
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            if let Some(tail) = tail_expr_of_stmts(then_body) {
                collect_call_ref_source_vars(env, tail, out);
            }
            if let Some(tail) = tail_expr_of_stmts(else_body) {
                collect_call_ref_source_vars(env, tail, out);
            }
        }
        Expr::MatchExpr { arms, .. } => {
            for arm in arms {
                if let Some(tail) = tail_expr_of_stmts(&arm.body) {
                    collect_call_ref_source_vars(env, tail, out);
                }
            }
        }
        Expr::Call { callee, args, .. } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_call(callee);
            if !resolved.is_known_non_ref(sig_ctx) {
                for (i, a) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, a) {
                        collect_call_ref_source_vars(env, a, out);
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
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_method_call(receiver, method);
            if resolved.may_return_ref(sig_ctx, env.current_return_may_hold_ref()) {
                if !resolved.is_module_fn() && resolved.self_flows_to_return(sig_ctx) {
                    let recv_ty = infer_consent_expr_type(env, receiver);
                    if env.type_can_hold_borrows(&recv_ty) {
                        collect_call_ref_source_vars(env, receiver, out);
                    }
                }
                for (i, a) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, a) {
                        collect_call_ref_source_vars(env, a, out);
                    }
                }
            }
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for e in elements {
                collect_call_ref_source_vars(env, e, out);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_call_ref_source_vars(env, v, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_call_ref_source_vars(env, k, out);
                collect_call_ref_source_vars(env, v, out);
            }
        }
        _ => {}
    }
}

pub(super) fn collect_value_ref_sources(env: &ConsentEnv, value: &Expr) -> Vec<String> {
    let mut srcs = Vec::new();
    if let Some(src_path) = extract_borrow_path(env, value) {
        let ty = infer_consent_expr_type(env, value);
        if env.type_can_hold_borrows(&ty) {
            srcs.push(src_path.root_var().to_string());
        }
    } else {
        collect_call_ref_source_vars(env, value, &mut srcs);
    }
    srcs
}

/// Propagates flings, ref aliases, closure captures, and out-parameter dangling checks on projected / deref writes.
pub(crate) fn finish_projected_or_deref_assignment(
    env: &mut ConsentEnv,
    target: &Expr,
    path_opt: Option<BorrowPath>,
    value: &Expr,
    fling_range: Range<u64>,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let holders: Vec<BorrowPath> = if let Some(ref path) = path_opt {
        let has_deref = path.projections.contains(&Projection::Deref);
        let is_map_entry = path.projections.contains(&Projection::MapEntry);
        if !has_deref && !is_map_entry && !is_weak_index_target(target) {
            env.clear_overwritten_holder(path);
        }
        if has_deref {
            let mut resolved = env.resolve_mut_target_holders(path);
            if resolved.is_empty() {
                resolved.push(BorrowPath::var(path.root_var()));
            }
            resolved
        } else {
            vec![path.clone()]
        }
    } else if let Expr::Deref {
        value: ptr_expr, ..
    } = target
    {
        resolve_mut_arg_holders(env, ptr_expr)
    } else {
        return;
    };

    attach_closure_captures_to_holders(env, &holders, "<projected>", value, span, errors);

    let val_ty = infer_consent_expr_type(env, value);
    let carries_ref = fling_range.start < fling_range.end
        || env.type_can_hold_borrows(&val_ty)
        || expr_may_carry_ref(env, value);
    let srcs = if carries_ref {
        collect_value_ref_sources(env, value)
    } else {
        Vec::new()
    };

    if carries_ref {
        env.attach_flings_and_sources_to_holders(&holders, fling_range, &srcs);
        upgrade_empty_container_type(env, &holders, &val_ty, false);
    }

    if holders.iter().any(|hp| env.is_ref_out_param(hp.root_var())) {
        check_dangling_reference(env, value, span, errors);
    }
}

pub(super) fn upgrade_empty_container_type(
    env: &mut ConsentEnv,
    holders: &[BorrowPath],
    elem_ty: &HrType,
    is_map_val: bool,
) {
    if !env.type_is_non_static_for_thread(elem_ty) {
        return;
    }
    for hp in holders {
        if !hp.is_whole_var() {
            continue;
        }
        if let Some(info) = env.lookup_mut(hp.root_var()) {
            match &info.ty {
                HrType::Array(inner) if matches!(inner.as_ref(), HrType::Void) && !is_map_val => {
                    info.ty = HrType::Array(Box::new(elem_ty.clone()));
                }
                HrType::HashMap(k, v) if matches!(v.as_ref(), HrType::Void) && is_map_val => {
                    info.ty = HrType::HashMap(k.clone(), Box::new(elem_ty.clone()));
                }
                _ => {}
            }
        }
    }
}

enum PeeledSinkExpr<'a> {
    Val(&'a Expr),
    HigherPlace(&'a Expr),
}

fn peel_consent_sink_exprs<'a>(
    env: &ConsentEnv,
    expr: &'a Expr,
    target_depth: usize,
    out: &mut Vec<PeeledSinkExpr<'a>>,
) {
    let ty = infer_consent_expr_type(env, expr);
    if env
        .max_type_ref_depth(&ty)
        .is_none_or(|d| d <= target_depth)
    {
        out.push(PeeledSinkExpr::Val(expr));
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
            peel_consent_sink_exprs(env, value, target_depth, out);
        }
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                peel_consent_sink_exprs(env, v, target_depth, out);
            }
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for el in elements {
                peel_consent_sink_exprs(env, el, target_depth, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                peel_consent_sink_exprs(env, k, target_depth, out);
                peel_consent_sink_exprs(env, v, target_depth, out);
            }
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            for body in [then_body.as_slice(), else_body.as_slice()] {
                if let Some(tail) = tail_expr_of_stmts(body) {
                    peel_consent_sink_exprs(env, tail, target_depth, out);
                }
            }
        }
        Expr::MatchExpr { arms, .. } => {
            for arm in arms {
                if let Some(tail) = tail_expr_of_stmts(&arm.body) {
                    peel_consent_sink_exprs(env, tail, target_depth, out);
                }
            }
        }
        _ => out.push(PeeledSinkExpr::HigherPlace(expr)),
    }
}

fn collect_fresh_borrow_paths(env: &ConsentEnv, expr: &Expr, out: &mut Vec<BorrowPath>) {
    match expr {
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            if let Some(p) = extract_borrow_path(env, value) {
                push_unique_path(out, p);
            } else {
                collect_fresh_borrow_paths(env, value, out);
            }
        }
        Expr::Rebound { value, .. }
        | Expr::Cast { value, .. }
        | Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::TryPropagate { value, .. } => collect_fresh_borrow_paths(env, value, out),
        Expr::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_fresh_borrow_paths(env, v, out);
            }
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for el in elements {
                collect_fresh_borrow_paths(env, el, out);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                collect_fresh_borrow_paths(env, k, out);
                collect_fresh_borrow_paths(env, v, out);
            }
        }
        Expr::Call { callee, args, .. } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_call(callee);
            if !resolved.is_known_non_ref(sig_ctx) {
                for (i, a) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, a) {
                        collect_fresh_borrow_paths(env, a, out);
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
            if resolved.may_return_ref(sig_ctx, enclosing_ret) {
                if !resolved.is_module_fn() && resolved.self_flows_to_return(sig_ctx) {
                    let recv_ty = infer_consent_expr_type(env, receiver);
                    if env.type_can_hold_borrows(&recv_ty) {
                        collect_fresh_borrow_paths(env, receiver, out);
                    }
                    if !env.type_has_reference_in_env(&recv_ty)
                        && resolved.may_return_syntactic_ref(sig_ctx, enclosing_ret)
                        && resolved.borrows_self(sig_ctx)
                    {
                        if let Some(p) = extract_borrow_path(env, receiver) {
                            push_unique_path(out, p);
                        }
                    }
                }
                for (i, a) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, a) {
                        collect_fresh_borrow_paths(env, a, out);
                    }
                }
            }
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            for body in [then_body.as_slice(), else_body.as_slice()] {
                if let Some(tail) = tail_expr_of_stmts(body) {
                    collect_fresh_borrow_paths(env, tail, out);
                }
            }
        }
        Expr::MatchExpr { arms, .. } => {
            for arm in arms {
                if let Some(tail) = tail_expr_of_stmts(&arm.body) {
                    collect_fresh_borrow_paths(env, tail, out);
                }
            }
        }
        _ => {}
    }
}

pub(super) fn propagate_arg_into_sink(
    env: &mut ConsentEnv,
    sink_holders: &[BorrowPath],
    sink_pointee_ty: &HrType,
    arg: &Expr,
    arg_flings: Range<u64>,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let arg_ty = infer_consent_expr_type(env, arg);
    let sink_depth = env.max_type_ref_depth(sink_pointee_ty);
    let arg_depth = env.max_type_ref_depth(&arg_ty);
    let any_out_param = sink_holders
        .iter()
        .any(|hp| env.is_ref_out_param(hp.root_var()));

    // When `arg` has strictly higher reference depth than the sink pointee (e.g. `swap(&jk r1, &jk r2)`,
    // `&(&inner)`, `&(Holder {| ptr: &inner |})`, `&(&(&inner))`), peel outer wrappers down to `sd`.
    if let (Some(sd), Some(ad)) = (sink_depth, arg_depth) {
        if ad > sd && sd > 0 {
            let mut peeled = Vec::new();
            peel_consent_sink_exprs(env, arg, sd, &mut peeled);
            for item in peeled {
                match item {
                    PeeledSinkExpr::Val(sub) => {
                        let sub_ty = infer_consent_expr_type(env, sub);
                        if !env.type_can_hold_borrows(&sub_ty) && !expr_may_carry_ref(env, sub) {
                            continue;
                        }
                        let inner_srcs = collect_value_ref_sources(env, sub);
                        let mut fresh_paths = Vec::new();
                        collect_fresh_borrow_paths(env, sub, &mut fresh_paths);
                        let matched_ids: Vec<u64> = arg_flings
                            .clone()
                            .filter(|&id| {
                                env.find_fling_by_id(id)
                                    .is_some_and(|(p, _)| fresh_paths.contains(&p))
                            })
                            .collect();
                        env.attach_fling_ids_and_sources_to_holders(
                            sink_holders,
                            &matched_ids,
                            &inner_srcs,
                        );
                        if any_out_param {
                            check_dangling_reference(env, sub, span, errors);
                        }
                    }
                    PeeledSinkExpr::HigherPlace(hi_expr) => {
                        let inner_holders = resolve_mut_arg_holders(env, hi_expr);
                        let inner_srcs: Vec<String> = inner_holders
                            .iter()
                            .filter(|hp| !hp.projections.contains(&Projection::Deref))
                            .map(|hp| hp.root_var().to_string())
                            .collect();
                        if !inner_srcs.is_empty() {
                            env.attach_fling_ids_and_sources_to_holders(
                                sink_holders,
                                &[],
                                &inner_srcs,
                            );
                            if any_out_param {
                                for src in &inner_srcs {
                                    for (local_root, _) in env.borrower_all_local_origins(src) {
                                        super::report_dangling_ref(env, &local_root, span, errors);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            return;
        }
    }

    attach_closure_captures_to_holders(env, sink_holders, "<call_sink>", arg, span, errors);

    let arg_carries_ref = matches!(arg, Expr::Ref { .. } | Expr::RefMut { .. })
        || env.type_can_hold_borrows(&arg_ty)
        || expr_may_carry_ref(env, arg);
    if !arg_carries_ref {
        return;
    }

    let srcs = collect_value_ref_sources(env, arg);
    env.attach_flings_and_sources_to_holders(sink_holders, arg_flings, &srcs);
    if any_out_param {
        check_dangling_reference(env, arg, span, errors);
    }
}

pub(super) fn propagate_sibling_out_params(
    env: &mut ConsentEnv,
    args: &[Expr],
    param_sink_pointee: impl Fn(usize) -> Option<HrType>,
    arg_ranges: &[Range<u64>],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let sinks: Vec<(usize, Vec<BorrowPath>, HrType)> = args
        .iter()
        .enumerate()
        .filter_map(|(i, arg)| {
            let arg_ty = infer_consent_expr_type(env, arg);
            let pointee = env
                .extract_ref_mut_sink_pointee(&arg_ty)
                .or_else(|| param_sink_pointee(i))?;
            let holders = resolve_mut_arg_holders(env, arg);
            (!holders.is_empty()).then_some((i, holders, pointee))
        })
        .collect();

    if sinks.is_empty() {
        return;
    }
    for (sink_idx, holders, pointee_ty) in &sinks {
        for (j, arg) in args.iter().enumerate() {
            if j == *sink_idx {
                continue;
            }
            propagate_arg_into_sink(
                env,
                holders,
                pointee_ty,
                arg,
                arg_ranges[j].clone(),
                span,
                errors,
            );
        }
    }
}
