//! AST optimizer for HR-Lang.
//!
//! Performs compile-time optimizations on the AST before interpretation or codegen:
//! - **Constant folding**: evaluates compile-time-known expressions.
//! - **Dead branch elimination**: removes unreachable branches in `vibe`/`hold`/`mid` chains.
//! - **Loop-invariant code motion**: hoists pure loop-invariant `og` and immutable bindings.

use alloc::{
    boxed::Box,
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use crate::{
    ast::{BinOp, Expr, Item, MatchArm, Pattern, Program, Stmt, StringPart, UnaryOp},
    rustc_hash::{FxHashMap, FxHashSet},
    span::Span,
};

fn is_propagatable_const_lit(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::IntLit { .. }
            | Expr::FloatLit { .. }
            | Expr::BoolLit { .. }
            | Expr::StringLit { .. }
            | Expr::CharLit { .. }
            | Expr::None { .. }
    )
}

fn collect_pattern_bindings(
    pat: &Pattern,
    enum_variants: &FxHashSet<String>,
    out: &mut Vec<String>,
) {
    match pat {
        Pattern::Ident(name) => {
            if !enum_variants.contains(name) {
                out.push(name.clone());
            }
        }
        Pattern::Some(inner) | Pattern::Ok(inner) | Pattern::Err(inner) => {
            collect_pattern_bindings(inner, enum_variants, out);
        }
        Pattern::Tuple(pats) | Pattern::Variant { bindings: pats, .. } => {
            for p in pats {
                collect_pattern_bindings(p, enum_variants, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, p) in fields {
                collect_pattern_bindings(p, enum_variants, out);
            }
        }
        Pattern::Wildcard | Pattern::Literal(_) | Pattern::None => {}
    }
}

pub(crate) fn collect_enum_variant_names(items: &[Item], out: &mut FxHashSet<String>) {
    for item in items {
        match item {
            Item::Enum(e) => {
                for v in &e.variants {
                    out.insert(v.name.clone());
                }
            }
            Item::Module(m) => collect_enum_variant_names(&m.items, out),
            _ => {}
        }
    }
}

/// Integer overflow semantics assumed during algebraic expression folding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverflowMode {
    /// Two's-complement wrapping 64-bit integer arithmetic (native LLVM/GCC/Cranelift/Wasm codegen).
    Wrapping,
    /// Checked 64-bit integer arithmetic that preserves runtime overflow traps (tree-walking interpreter).
    Checked,
}

#[derive(Clone, Copy)]
pub(crate) struct OptCtx<'a> {
    pub enclosing_declared: &'a FxHashSet<String>,
    pub enum_variants: &'a FxHashSet<String>,
    pub mode: OverflowMode,
    pub has_hoistable_loop: bool,
}

impl<'a> OptCtx<'a> {
    #[inline]
    fn with_declared<'b>(self, enclosing_declared: &'b FxHashSet<String>) -> OptCtx<'b>
    where
        'a: 'b,
    {
        OptCtx {
            enclosing_declared,
            enum_variants: self.enum_variants,
            mode: self.mode,
            has_hoistable_loop: self.has_hoistable_loop,
        }
    }

    #[inline]
    fn with_loop_flag(mut self, has_hoistable_loop: bool) -> Self {
        self.has_hoistable_loop = has_hoistable_loop;
        self
    }
}

/// Optimizes an entire program assuming wrapping two's-complement integer semantics.
pub fn optimize(program: &mut Program) {
    optimize_with_mode(program, OverflowMode::Wrapping);
}

/// Optimizes an entire program while preserving all checked `i64` overflow traps for the interpreter.
pub fn optimize_for_checked_interp(program: &mut Program) {
    optimize_with_mode(program, OverflowMode::Checked);
}

/// Optimizes an entire program under the specified integer [`OverflowMode`].
pub fn optimize_with_mode(program: &mut Program, mode: OverflowMode) {
    let mut enum_variants = FxHashSet::default();
    collect_enum_variant_names(&program.items, &mut enum_variants);

    let mut top_consts = FxHashMap::default();
    let mut top_modified = FxHashSet::default();
    let mut top_declared = FxHashSet::default();
    let mut top_has_hoistable = false;
    for item in &program.items {
        if let Item::Stmt(s) = item {
            collect_modified_vars_in_stmt(s, &mut top_modified);
            match s {
                Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => {
                    top_declared.insert(name.clone());
                }
                Stmt::Destructure { pattern, .. } => {
                    insert_destructure_pattern_vars(pattern, &mut top_declared);
                }
                _ => {}
            }
            if !top_has_hoistable && stmt_has_nested_hoistable_loop(s) {
                top_has_hoistable = true;
            }
        }
    }
    let ctx = OptCtx {
        enclosing_declared: &top_declared,
        enum_variants: &enum_variants,
        mode,
        has_hoistable_loop: top_has_hoistable,
    };
    let mut top_stmts = Vec::new();
    let mut has_top_loop = false;
    for item in &program.items {
        if let Item::Stmt(Stmt::While { .. } | Stmt::For { .. } | Stmt::Loop { .. }) = item {
            has_top_loop = true;
            break;
        }
    }
    if has_top_loop && program.items.iter().all(|it| matches!(it, Item::Stmt(_))) {
        for it in program.items.drain(..) {
            if let Item::Stmt(s) = it {
                top_stmts.push(s);
            }
        }
        optimize_stmts_with_ctx(&mut top_stmts, &mut top_consts, ctx);
        program.items = top_stmts.into_iter().map(Item::Stmt).collect();
        return;
    }

    for item in &mut program.items {
        optimize_item_with_consts(item, &mut top_consts, &top_modified, ctx);
    }
}

/// Public helper for testing expression-level optimization.
/// Applies constant folding to a single expression.
pub fn optimize_expr_for_test(expr: &mut Expr) {
    optimize_expr(expr);
}

// ── Item-level optimization ─────────────────────────────────────

fn expr_has_hoistable_loop(expr: &Expr) -> bool {
    match expr {
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => stmts_have_hoistable_loop(then_body) || stmts_have_hoistable_loop(else_body),
        Expr::MatchExpr { arms, .. } => arms.iter().any(|a| stmts_have_hoistable_loop(&a.body)),
        Expr::Closure { body, .. } => expr_has_hoistable_loop(body),
        Expr::Lambda { body, .. } => stmts_have_hoistable_loop(body),
        _ => false,
    }
}

fn stmt_has_nested_hoistable_loop(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::While { body, .. } | Stmt::For { body, .. } | Stmt::Loop { body, .. } => {
            loop_body_has_hoist_candidates(body) || stmts_have_hoistable_loop(body)
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            expr_has_hoistable_loop(condition)
                || stmts_have_hoistable_loop(then_body)
                || else_if_clauses
                    .iter()
                    .any(|(c, b)| expr_has_hoistable_loop(c) || stmts_have_hoistable_loop(b))
                || else_body.as_deref().is_some_and(stmts_have_hoistable_loop)
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            expr_has_hoistable_loop(scrutinee)
                || arms.iter().any(|a| stmts_have_hoistable_loop(&a.body))
        }
        Stmt::Block { stmts, .. } => stmts_have_hoistable_loop(stmts),
        Stmt::VarDecl { value, .. }
        | Stmt::ConstDecl { value, .. }
        | Stmt::Destructure { value, .. }
        | Stmt::Assignment { value, .. } => expr_has_hoistable_loop(value),
        Stmt::ExprStmt { expr, .. }
        | Stmt::Print { expr, .. }
        | Stmt::PrintErr { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        }
        | Stmt::Break {
            value: Some(expr), ..
        } => expr_has_hoistable_loop(expr),
        _ => false,
    }
}

#[inline]
fn stmts_have_hoistable_loop(stmts: &[Stmt]) -> bool {
    stmts.iter().any(stmt_has_nested_hoistable_loop)
}

pub(crate) fn optimize_item_with_consts(
    item: &mut Item,
    consts: &mut FxHashMap<String, Expr>,
    modified: &FxHashSet<String>,
    ctx: OptCtx<'_>,
) {
    optimize_item_with_undo(item, consts, None, modified, ctx);
}

fn optimize_item_with_undo(
    item: &mut Item,
    consts: &mut FxHashMap<String, Expr>,
    undo: Option<&mut Vec<ConstUndoEntry>>,
    modified: &FxHashSet<String>,
    ctx: OptCtx<'_>,
) {
    match item {
        Item::Function(f) => {
            if let Some(u) = undo {
                remove_const_with_undo(consts, u, &f.name);
            } else {
                consts.remove(&f.name);
            }
            let mut param_undo = Vec::new();
            for p in &f.params {
                remove_const_with_undo(consts, &mut param_undo, &p.name);
            }
            let fn_has_loop = stmts_have_hoistable_loop(&f.body);
            let fn_ctx = ctx.with_loop_flag(fn_has_loop);
            if !f.params.is_empty() && fn_has_loop {
                let mut fn_declared = ctx.enclosing_declared.clone();
                for p in &f.params {
                    fn_declared.insert(p.name.clone());
                    if p.name == crate::middle::PARAM_SELF {
                        fn_declared.insert(crate::lexer::token::KW_ME.to_string());
                    }
                }
                optimize_stmts_with_ctx(&mut f.body, consts, fn_ctx.with_declared(&fn_declared));
            } else {
                optimize_stmts_with_ctx(&mut f.body, consts, fn_ctx);
            }
            rollback_consts(consts, param_undo);
        }
        Item::Module(m) => {
            let mut mod_undo = Vec::new();
            let mut mod_modified = FxHashSet::default();
            let has_mod_decls = m.items.iter().any(|sub_item| {
                matches!(
                    sub_item,
                    Item::Stmt(
                        Stmt::VarDecl { .. } | Stmt::ConstDecl { .. } | Stmt::Destructure { .. }
                    )
                )
            });
            let mut owned_declared;
            let mod_declared: &FxHashSet<String> = if has_mod_decls {
                owned_declared = ctx.enclosing_declared.clone();
                for sub_item in &m.items {
                    if let Item::Stmt(s) = sub_item {
                        match s {
                            Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => {
                                owned_declared.insert(name.clone());
                            }
                            Stmt::Destructure { pattern, .. } => {
                                insert_destructure_pattern_vars(pattern, &mut owned_declared);
                            }
                            _ => {}
                        }
                    }
                }
                &owned_declared
            } else {
                ctx.enclosing_declared
            };
            let has_mod_enums = m
                .items
                .iter()
                .any(|sub_item| matches!(sub_item, Item::Enum(_) | Item::Module(_)));
            let mut owned_variants;
            let mod_variants: &FxHashSet<String> = if has_mod_enums {
                owned_variants = ctx.enum_variants.clone();
                collect_enum_variant_names(&m.items, &mut owned_variants);
                &owned_variants
            } else {
                ctx.enum_variants
            };
            let mut mod_has_loop = false;
            for sub_item in &m.items {
                if let Item::Stmt(s) = sub_item {
                    collect_modified_vars_in_stmt(s, &mut mod_modified);
                    if !mod_has_loop && stmt_has_nested_hoistable_loop(s) {
                        mod_has_loop = true;
                    }
                }
            }
            let mod_ctx = OptCtx {
                enclosing_declared: mod_declared,
                enum_variants: mod_variants,
                mode: ctx.mode,
                has_hoistable_loop: mod_has_loop,
            };
            for sub_item in &mut m.items {
                optimize_item_with_undo(
                    sub_item,
                    consts,
                    Some(&mut mod_undo),
                    &mod_modified,
                    mod_ctx,
                );
            }
            rollback_consts(consts, mod_undo);
        }
        Item::Impl(imp) => {
            for method in &mut imp.methods {
                let mut param_undo = Vec::new();
                for p in &method.params {
                    remove_const_with_undo(consts, &mut param_undo, &p.name);
                }
                let m_has_loop = stmts_have_hoistable_loop(&method.body);
                let m_ctx = ctx.with_loop_flag(m_has_loop);
                if !method.params.is_empty() && m_has_loop {
                    let mut method_declared = ctx.enclosing_declared.clone();
                    for p in &method.params {
                        method_declared.insert(p.name.clone());
                        if p.name == crate::middle::PARAM_SELF {
                            method_declared.insert(crate::lexer::token::KW_ME.to_string());
                        }
                    }
                    optimize_stmts_with_ctx(
                        &mut method.body,
                        consts,
                        m_ctx.with_declared(&method_declared),
                    );
                } else {
                    optimize_stmts_with_ctx(&mut method.body, consts, m_ctx);
                }
                rollback_consts(consts, param_undo);
            }
        }
        Item::Stmt(stmt) => match undo {
            Some(u) => optimize_stmt_with_undo(stmt, consts, Some(u), modified, ctx, false),
            None => optimize_stmt_with_ctx(stmt, consts, modified, ctx),
        },
        Item::Struct(_)
        | Item::Enum(_)
        | Item::Trait(_)
        | Item::Import(_)
        | Item::ExternBlock(_)
        | Item::TypeAlias { .. }
        | Item::Stan(_) => {}
    }
}

// ── Statement optimization ──────────────────────────────────────

#[cfg(all(test, feature = "std"))]
pub(crate) fn optimize_stmts(stmts: &mut Vec<Stmt>) {
    let mut consts = FxHashMap::default();
    let empty_decl = FxHashSet::default();
    let empty_vars = FxHashSet::default();
    let has_hoistable_loop = stmts_have_hoistable_loop(stmts);
    optimize_stmts_with_ctx(
        stmts,
        &mut consts,
        OptCtx {
            enclosing_declared: &empty_decl,
            enum_variants: &empty_vars,
            mode: OverflowMode::Wrapping,
            has_hoistable_loop,
        },
    );
}

fn optimize_value_stmts_mode(stmts: &mut Vec<Stmt>, mode: OverflowMode) {
    let mut consts = FxHashMap::default();
    let empty_decl = FxHashSet::default();
    let empty_vars = FxHashSet::default();
    let has_hoistable_loop = stmts_have_hoistable_loop(stmts);
    optimize_value_stmts_with_ctx(
        stmts,
        &mut consts,
        OptCtx {
            enclosing_declared: &empty_decl,
            enum_variants: &empty_vars,
            mode,
            has_hoistable_loop,
        },
    );
}

enum ConstUndoEntry {
    Removed(String),
    Restored(String, Expr),
}

fn set_const_with_undo(
    consts: &mut FxHashMap<String, Expr>,
    undo: &mut Vec<ConstUndoEntry>,
    name: String,
    val: Expr,
) {
    match consts.insert(name.clone(), val) {
        Some(prev) => undo.push(ConstUndoEntry::Restored(name, prev)),
        None => undo.push(ConstUndoEntry::Removed(name)),
    }
}

fn remove_const_with_undo(
    consts: &mut FxHashMap<String, Expr>,
    undo: &mut Vec<ConstUndoEntry>,
    name: &str,
) {
    if let Some(prev) = consts.remove(name) {
        undo.push(ConstUndoEntry::Restored(name.to_string(), prev));
    }
}

fn rollback_consts(consts: &mut FxHashMap<String, Expr>, mut undo: Vec<ConstUndoEntry>) {
    while let Some(entry) = undo.pop() {
        match entry {
            ConstUndoEntry::Removed(k) => {
                consts.remove(&k);
            }
            ConstUndoEntry::Restored(k, v) => {
                consts.insert(k, v);
            }
        }
    }
}

fn stmt_unconditionally_diverges(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => true,
        Stmt::Block { stmts, .. } => stmts.last().is_some_and(stmt_unconditionally_diverges),
        _ => false,
    }
}

fn is_provably_empty_const_range(iterable: &Expr) -> bool {
    match iterable {
        Expr::Range { start, end, .. } => matches!(
            (start.as_ref(), end.as_ref()),
            (Expr::IntLit { value: s, .. }, Expr::IntLit { value: e, .. })
                if (*s >= 0) == (*e >= 0) && s >= e
        ),
        Expr::RangeInclusive { start, end, .. } => matches!(
            (start.as_ref(), end.as_ref()),
            (Expr::IntLit { value: s, .. }, Expr::IntLit { value: e, .. })
                if (*s >= 0) == (*e >= 0) && s > e
        ),
        _ => false,
    }
}

fn run_scoped_stmts(
    stmts: &mut Vec<Stmt>,
    consts: &mut FxHashMap<String, Expr>,
    ctx: OptCtx<'_>,
    is_value_block: bool,
) {
    let mut undo = Vec::new();
    let mut modified = FxHashSet::default();
    if !consts.is_empty() || stmts.iter().any(|s| matches!(s, Stmt::ConstDecl { .. })) {
        for s in stmts.iter() {
            collect_modified_vars_in_stmt(s, &mut modified);
        }
        for m in &modified {
            remove_const_with_undo(consts, &mut undo, m);
        }
    }
    let need_scope_declared = ctx.has_hoistable_loop
        && stmts.iter().any(|s| {
            matches!(
                s,
                Stmt::VarDecl { .. } | Stmt::ConstDecl { .. } | Stmt::Destructure { .. }
            )
        });
    let mut owned_declared;
    let scope_declared: &FxHashSet<String> = if need_scope_declared {
        owned_declared = ctx.enclosing_declared.clone();
        for s in stmts.iter() {
            match s {
                Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. } => {
                    owned_declared.insert(name.clone());
                }
                Stmt::Destructure { pattern, .. } => {
                    insert_destructure_pattern_vars(pattern, &mut owned_declared);
                }
                _ => {}
            }
        }
        &owned_declared
    } else {
        ctx.enclosing_declared
    };
    let scope_ctx = ctx.with_declared(scope_declared);
    let last_idx = stmts.len().saturating_sub(1);
    let mut has_empty_block = false;
    let mut truncate_after: Option<usize> = None;
    for (idx, stmt) in stmts.iter_mut().enumerate() {
        let is_value_tail = is_value_block && idx == last_idx;
        if is_value_tail {
            if let Stmt::ExprStmt { expr, .. } = stmt {
                optimize_expr_with_ctx(expr, consts, scope_ctx);
                continue;
            }
        }
        optimize_stmt_with_undo(
            stmt,
            consts,
            Some(&mut undo),
            &modified,
            scope_ctx,
            is_value_tail,
        );
        if matches!(stmt, Stmt::Block { stmts: inner, .. } if inner.is_empty()) {
            has_empty_block = true;
        }
        if stmt_unconditionally_diverges(stmt) {
            truncate_after = Some(idx + 1);
            break;
        }
    }
    rollback_consts(consts, undo);
    if let Some(new_len) = truncate_after {
        stmts.truncate(new_len);
    }
    if ctx.has_hoistable_loop {
        hoist_loop_invariants_in_stmts_with_outer(stmts, ctx.enclosing_declared, ctx.mode);
    }
    if has_empty_block {
        stmts.retain(|stmt| !matches!(stmt, Stmt::Block { stmts, .. } if stmts.is_empty()));
    }
}

pub(crate) fn optimize_value_stmts_with_ctx(
    stmts: &mut Vec<Stmt>,
    consts: &mut FxHashMap<String, Expr>,
    ctx: OptCtx<'_>,
) {
    run_scoped_stmts(stmts, consts, ctx, true);
}

pub(crate) fn optimize_stmts_with_ctx(
    stmts: &mut Vec<Stmt>,
    consts: &mut FxHashMap<String, Expr>,
    ctx: OptCtx<'_>,
) {
    run_scoped_stmts(stmts, consts, ctx, false);
}

fn optimize_assign_target_with_ctx(
    target: &mut Expr,
    consts: &mut FxHashMap<String, Expr>,
    ctx: OptCtx<'_>,
) {
    match target {
        Expr::Index { object, index, .. } => {
            optimize_assign_target_with_ctx(object, consts, ctx);
            optimize_expr_with_ctx(index, consts, ctx);
        }
        Expr::FieldAccess { object, .. } | Expr::Deref { value: object, .. } => {
            optimize_assign_target_with_ctx(object, consts, ctx);
        }
        _ => optimize_expr_mode(target, ctx.mode),
    }
}

pub(crate) fn optimize_stmt_with_ctx(
    stmt: &mut Stmt,
    consts: &mut FxHashMap<String, Expr>,
    modified: &FxHashSet<String>,
    ctx: OptCtx<'_>,
) {
    optimize_stmt_with_undo(stmt, consts, None, modified, ctx, false);
}

fn optimize_stmt_with_undo(
    stmt: &mut Stmt,
    consts: &mut FxHashMap<String, Expr>,
    undo: Option<&mut Vec<ConstUndoEntry>>,
    modified: &FxHashSet<String>,
    ctx: OptCtx<'_>,
    is_value_tail: bool,
) {
    match stmt {
        Stmt::ConstDecl { name, value, .. } => {
            optimize_expr_with_ctx(value, consts, ctx);
            if !modified.contains(name) && is_propagatable_const_lit(value) {
                if let Some(u) = undo {
                    set_const_with_undo(consts, u, name.clone(), value.clone());
                } else {
                    consts.insert(name.clone(), value.clone());
                }
            } else if let Some(u) = undo {
                remove_const_with_undo(consts, u, name);
            } else {
                consts.remove(name);
            }
        }
        Stmt::VarDecl { name, value, .. } => {
            optimize_expr_with_ctx(value, consts, ctx);
            if let Some(u) = undo {
                remove_const_with_undo(consts, u, name);
            } else {
                consts.remove(name);
            }
        }
        Stmt::ReadIn { target, .. } => {
            if let Some(u) = undo {
                remove_const_with_undo(consts, u, target);
            } else {
                consts.remove(target);
            }
        }
        Stmt::Assignment { target, value, .. } => {
            optimize_assign_target_with_ctx(target, consts, ctx);
            optimize_expr_with_ctx(value, consts, ctx);
        }
        Stmt::ExprStmt { expr, span } => {
            optimize_expr_with_ctx(expr, consts, ctx);
            if is_safe_to_eliminate_expr_for_mode(expr, ctx.mode) {
                *stmt = Stmt::Block {
                    stmts: Vec::new(),
                    span: *span,
                };
            }
        }
        Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            optimize_expr_with_ctx(expr, consts, ctx);
        }
        Stmt::Break { value, .. } | Stmt::Return { value, .. } => {
            if let Some(expr) = value {
                optimize_expr_with_ctx(expr, consts, ctx);
            }
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            let preserve_branch_tail = is_value_tail && else_body.is_some();
            optimize_expr_with_ctx(condition, consts, ctx);
            run_scoped_stmts(then_body, consts, ctx, preserve_branch_tail);
            for (cond_expr, body) in else_if_clauses.iter_mut() {
                optimize_expr_with_ctx(cond_expr, consts, ctx);
                run_scoped_stmts(body, consts, ctx, preserve_branch_tail);
            }
            if let Some(else_stmts) = else_body.as_mut() {
                run_scoped_stmts(else_stmts, consts, ctx, preserve_branch_tail);
            }
            prune_if_branches_in_place(stmt);
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            optimize_expr_with_ctx(scrutinee, consts, ctx);
            for arm in arms.iter_mut() {
                let mut bound = Vec::new();
                collect_pattern_bindings(&arm.pattern, ctx.enum_variants, &mut bound);
                let mut arm_undo = Vec::new();
                for b in &bound {
                    remove_const_with_undo(consts, &mut arm_undo, b);
                }
                let mut owned_decl;
                let arm_declared: &FxHashSet<String> =
                    if !ctx.has_hoistable_loop || bound.is_empty() {
                        ctx.enclosing_declared
                    } else {
                        owned_decl = ctx.enclosing_declared.clone();
                        for b in bound {
                            owned_decl.insert(b);
                        }
                        &owned_decl
                    };
                run_scoped_stmts(
                    &mut arm.body,
                    consts,
                    ctx.with_declared(arm_declared),
                    is_value_tail,
                );
                rollback_consts(consts, arm_undo);
            }
            prune_match_arms_in_place_with_variants(stmt, ctx.enum_variants, ctx.mode);
        }
        Stmt::While {
            condition,
            body,
            span,
        } => {
            optimize_expr_with_ctx(condition, consts, ctx);
            if matches!(condition, Expr::BoolLit { value: false, .. }) {
                *stmt = Stmt::Block {
                    stmts: Vec::new(),
                    span: *span,
                };
                return;
            }
            optimize_stmts_with_ctx(body, consts, ctx);
        }
        Stmt::For {
            variable,
            iterable,
            body,
            span,
        } => {
            optimize_expr_with_ctx(iterable, consts, ctx);
            if is_provably_empty_const_range(iterable) {
                *stmt = Stmt::Block {
                    stmts: Vec::new(),
                    span: *span,
                };
                return;
            }
            let mut for_undo = Vec::new();
            remove_const_with_undo(consts, &mut for_undo, variable);
            if ctx.has_hoistable_loop {
                let mut body_declared = ctx.enclosing_declared.clone();
                body_declared.insert(variable.clone());
                optimize_stmts_with_ctx(body, consts, ctx.with_declared(&body_declared));
            } else {
                optimize_stmts_with_ctx(body, consts, ctx);
            }
            rollback_consts(consts, for_undo);
        }
        Stmt::Loop { body, .. } => {
            optimize_stmts_with_ctx(body, consts, ctx);
        }
        Stmt::Block { stmts: body, .. } => {
            run_scoped_stmts(body, consts, ctx, is_value_tail);
        }
        Stmt::Destructure { pattern, value, .. } => {
            optimize_expr_with_ctx(value, consts, ctx);
            let mut bound = Vec::new();
            collect_pattern_bindings(pattern, ctx.enum_variants, &mut bound);
            if let Some(u) = undo {
                for name in bound {
                    remove_const_with_undo(consts, u, &name);
                }
            } else {
                for name in bound {
                    consts.remove(&name);
                }
            }
        }
        Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
    }
}

/// Prunes dead branches from `Stmt::If` after its condition and child bodies have already
/// been optimized (single $O(N)$ pass, zero child re-traversal).
pub(crate) fn prune_if_branches_in_place(stmt: &mut Stmt) {
    if let Stmt::If {
        condition,
        then_body,
        else_if_clauses,
        else_body,
        span,
    } = stmt
    {
        let span_val = *span;

        if !else_if_clauses.is_empty() {
            let mut kept_clauses = Vec::with_capacity(else_if_clauses.len());
            let mut iter = else_if_clauses.drain(..);
            for (cand_cond, cand_body) in &mut iter {
                match try_eval_bool(&cand_cond) {
                    Some(false) => continue,
                    Some(true) => {
                        *else_body = Some(cand_body);
                        break;
                    }
                    None => kept_clauses.push((cand_cond, cand_body)),
                }
            }
            drop(iter);
            *else_if_clauses = kept_clauses;
        }

        if let Some(cond_val) = try_eval_bool(condition) {
            if cond_val {
                *stmt = Stmt::Block {
                    stmts: core::mem::take(then_body),
                    span: span_val,
                };
                return;
            }
            let mut promoted = core::mem::take(else_if_clauses).into_iter();
            if let Some((next_cond, next_body)) = promoted.next() {
                let remaining: Vec<(Expr, Vec<Stmt>)> = promoted.collect();
                let remaining_else = else_body.take();
                *stmt = Stmt::If {
                    condition: next_cond,
                    then_body: next_body,
                    else_if_clauses: remaining,
                    else_body: remaining_else,
                    span: span_val,
                };
                return;
            }
            *stmt = Stmt::Block {
                stmts: else_body.take().unwrap_or_else(Vec::new),
                span: span_val,
            };
        }
    }
}

/// Statically checks if a pattern matches a constant scrutinee expression.
/// Returns `Some(true)` if it definitely matches, `Some(false)` if it definitely does not match,
/// or `None` if dynamic evaluation is required.
pub(crate) fn pattern_statically_matches_with_variants(
    pattern: &Pattern,
    scrutinee: &Expr,
    enum_variants: &FxHashSet<String>,
) -> Option<bool> {
    match pattern {
        Pattern::Wildcard => Some(true),
        Pattern::Ident(name) => {
            if enum_variants.contains(name) {
                None
            } else {
                Some(true)
            }
        }
        Pattern::Literal(lit) => match (lit, scrutinee) {
            (Expr::IntLit { value: v1, .. }, Expr::IntLit { value: v2, .. }) => Some(v1 == v2),
            (Expr::BoolLit { value: b1, .. }, Expr::BoolLit { value: b2, .. }) => Some(b1 == b2),
            (Expr::StringLit { value: s1, .. }, Expr::StringLit { value: s2, .. }) => {
                Some(s1 == s2)
            }
            (Expr::CharLit { value: c1, .. }, Expr::CharLit { value: c2, .. }) => Some(c1 == c2),
            _ => None,
        },
        _ => None,
    }
}

/// Prunes unreachable arms or simplifies a constant-scrutinee `Stmt::Match` after its
/// scrutinee and arm bodies have already been optimized (zero child re-traversal).
pub(crate) fn prune_match_arms_in_place_with_variants(
    stmt: &mut Stmt,
    enum_variants: &FxHashSet<String>,
    mode: OverflowMode,
) {
    if let Stmt::Match {
        scrutinee,
        arms,
        span,
    } = stmt
    {
        let span_val = *span;
        if is_pure_for_mode(scrutinee, mode) {
            let mut matching_idx = None;
            let mut dead_indices = Vec::new();

            for (idx, arm) in arms.iter().enumerate() {
                match pattern_statically_matches_with_variants(
                    &arm.pattern,
                    scrutinee,
                    enum_variants,
                ) {
                    Some(true) => {
                        matching_idx = Some(idx);
                        break;
                    }
                    Some(false) => {
                        dead_indices.push(idx);
                    }
                    None => {
                        break;
                    }
                }
            }

            if let Some(target_idx) = matching_idx {
                let mut matched_arm = arms.remove(target_idx);
                match &matched_arm.pattern {
                    Pattern::Ident(name) if !enum_variants.contains(name) => {
                        let mut stmts = vec![Stmt::VarDecl {
                            name: name.clone(),
                            ty: None,
                            value: scrutinee.clone(),
                            is_mutable: false,
                            span: span_val,
                        }];
                        stmts.append(&mut matched_arm.body);
                        *stmt = Stmt::Block {
                            stmts,
                            span: span_val,
                        };
                    }
                    _ => {
                        *stmt = Stmt::Block {
                            stmts: matched_arm.body,
                            span: span_val,
                        };
                    }
                }
                return;
            }

            if !dead_indices.is_empty() {
                let mut i = 0usize;
                let mut dead_cursor = 0usize;
                arms.retain(|_| {
                    let is_dead = dead_indices.get(dead_cursor) == Some(&i);
                    if is_dead {
                        dead_cursor += 1;
                    }
                    i += 1;
                    !is_dead
                });
            }
        }
    }
}

mod expr_opt;
pub(crate) use expr_opt::*;

mod licm;
pub(crate) use licm::*;

mod fold;
pub(crate) use fold::*;

mod expr_fold;
pub use expr_fold::*;

#[cfg(all(test, feature = "std"))]
mod tests;
#[cfg(all(test, feature = "std"))]
mod tests_fold;
