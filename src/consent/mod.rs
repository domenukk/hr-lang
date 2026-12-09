pub mod env;
mod env_queries;
mod lock_graph;

use alloc::{
    boxed::Box,
    format,
    rc::Rc,
    string::{String, ToString},
    vec::Vec,
};

use env::{BorrowPath, ConsentEnv, FlingKind};

use crate::{
    ast::{types::HrType, Expr, FunctionDecl, Item, Program, Stmt},
    error::{ErrorKind, HrError, HrResult},
    rustc_hash::{FxHashMap, FxHashSet},
    span::Span,
    types::has_plot_armor,
};

#[inline(always)]
fn record_consent_mutability(env: &mut ConsentEnv, name: &str, is_mutable: bool) {
    env.set_var_mutability(name, is_mutable);
}

#[inline(always)]
fn trim_consent_mut_scopes(_env: &ConsentEnv) {}

#[inline(always)]
fn lookup_consent_mutability(env: &ConsentEnv, name: &str) -> Option<bool> {
    env.lookup_mutability(name)
}

pub use sig_registry::ProgramDeclTables;

/// Collects program-wide static declaration and signature tables once for shared reuse across
/// `consent::check_consent_with_tables` and `borrow_checker::check_program_with_tables`.
pub fn collect_program_decl_tables(program: &Program) -> Rc<ProgramDeclTables> {
    Rc::new(sig_registry::collect_program_decl_tables(&program.items))
}

/// Runs the consent checker (ownership/borrowing analysis) on a program.
pub fn check_consent(program: &Program) -> HrResult<()> {
    let tables = collect_program_decl_tables(program);
    check_consent_with_tables(program, &tables)
}

/// Runs the consent checker reusing pre-collected [`ProgramDeclTables`] with O(1) `Rc` sharing.
pub fn check_consent_with_tables(
    program: &Program,
    tables: &Rc<ProgramDeclTables>,
) -> HrResult<()> {
    let mut env = ConsentEnv::new();
    let mut errors: Vec<HrError> = Vec::new();

    env.set_program_tables_rc(Rc::clone(tables));

    for item in &program.items {
        check_item_in_program(&mut env, item, &program.items, &mut errors);
    }

    // Collect deadlock errors
    let lock_errors = env.lock_graph.borrow().get_errors();
    errors.extend(lock_errors);

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Checks a top-level item for consent violations.
pub(crate) fn check_item_in_program(
    env: &mut ConsentEnv,
    item: &Item,
    all_items: &[Item],
    errors: &mut Vec<HrError>,
) {
    match item {
        Item::Function(f) => check_function(env, f, errors),
        Item::Impl(imp) => {
            let resolved_target = env.resolve_type(&imp.target_type);
            if let Some(ref kink_name) = imp.trait_name {
                let (target_name, type_args): (Option<&str>, &[HrType]) = match &resolved_target {
                    HrType::Named(n) => (Some(n.as_str()), &[]),
                    HrType::Generic(n, args) => (Some(n.as_str()), args.as_slice()),
                    _ => (None, &[]),
                };
                let is_crashout_with_armor = kink_name == crate::lexer::token::TRAIT_CRASHOUT
                    && (has_plot_armor(&resolved_target)
                        || target_name.is_some_and(|n| env.has_plot_armor_impl(n)));
                let is_armor_with_crashout = kink_name == crate::lexer::token::TRAIT_PLOT_ARMOR
                    && target_name.is_some_and(|n| env.has_crashout_impl(n));
                if is_crashout_with_armor || is_armor_with_crashout {
                    errors.push(consent_err(
                        format!(
                            "🪦 This type has {}. It cannot also have {} (Copy).",
                            crate::lexer::token::TRAIT_CRASHOUT,
                            crate::lexer::token::TRAIT_PLOT_ARMOR
                        ),
                        Some(imp.span),
                    ));
                }

                if kink_name == crate::lexer::token::TRAIT_PLOT_ARMOR {
                    validate_plot_armor_impl_consent(
                        env,
                        &resolved_target,
                        target_name,
                        type_args,
                        imp.span,
                        errors,
                    );
                }
            }
            let prev_type_params = if imp.type_params.is_empty() {
                None
            } else {
                let prev = env.generic_type_params.clone();
                env.generic_type_params
                    .extend(imp.type_params.iter().cloned());
                Some(prev)
            };
            for method in &imp.methods {
                let mut resolved = method.clone();
                for p in &mut resolved.params {
                    p.ty = env.resolve_type(&substitute_self_type(&p.ty, &resolved_target));
                }
                if let Some(ref mut rt) = resolved.return_type {
                    *rt = env.resolve_type(&substitute_self_type(rt, &resolved_target));
                }
                check_function(env, &resolved, errors);
            }
            if let Some(prev) = prev_type_params {
                env.generic_type_params = prev;
            }
        }
        Item::Module(m) => {
            let prev_mod = env.current_module().map(Rc::<str>::from);
            let next_mod: Rc<str> = match prev_mod.as_deref() {
                Some(p) if !p.is_empty() => Rc::from(format!("{p}::{}", m.name)),
                _ => Rc::from(m.name.as_str()),
            };
            env.set_current_module(Some(next_mod));
            for sub_item in &m.items {
                check_item_in_program(env, sub_item, all_items, errors);
            }
            env.set_current_module(prev_mod);
        }
        Item::Stan(stan) => {
            let shared_params = crate::types::compute_shared_stan_params(all_items, stan);
            for (is_before, body) in [(true, &stan.before_body), (false, &stan.after_body)] {
                let mut augmented_body = body.clone();
                if is_before {
                    for p in &shared_params {
                        augmented_body.push(Stmt::ExprStmt {
                            expr: Expr::Ident {
                                name: p.name.clone(),
                                span: stan.span,
                            },
                            span: stan.span,
                        });
                    }
                }
                env.push_scope();
                env.set_lazy_last_use_body(&augmented_body);
                for param in &shared_params {
                    let rty = env.resolve_type(&param.ty);
                    env.define(&param.name, rty, param.span.line);
                    if param.name == crate::middle::PARAM_SELF {
                        record_consent_mutability(env, &param.name, param.is_mutable);
                    }
                }
                for stmt in &augmented_body {
                    check_stmt(env, stmt, errors);
                }
                env.pop_scope();
                trim_consent_mut_scopes(env);
                env.clear_last_uses();
            }
        }
        Item::Stmt(s) => check_stmt(env, s, errors),
        _ => {}
    }
}

/// Checks a function body for consent violations.
pub(crate) fn check_function(env: &mut ConsentEnv, f: &FunctionDecl, errors: &mut Vec<HrError>) {
    let prev_type_params = if f.type_params.is_empty() {
        None
    } else {
        let prev = env.generic_type_params.clone();
        env.generic_type_params
            .extend(f.type_params.iter().cloned());
        Some(prev)
    };
    env.enter_function(&f.name);
    env.set_current_return_type(f.return_type.as_ref().map(|rt| env.resolve_type(rt)));
    check_function_tenures(env, f, errors);
    setup_function_tenure_context(env, f);

    env.push_scope();
    env.set_lazy_last_use_body(&f.body);
    for param in &f.params {
        let rty = env.resolve_type(&param.ty);
        env.define(&param.name, rty, param.span.line);
        env.param_names.insert(param.name.clone());
        if param.name == crate::middle::PARAM_SELF {
            record_consent_mutability(env, &param.name, param.is_mutable);
        }
    }
    let body_err_start = errors.len();
    for stmt in &f.body {
        check_stmt(env, stmt, errors);
    }
    check_missing_input_tenure(env, f, body_err_start, errors);
    env.pop_scope();
    trim_consent_mut_scopes(env);
    env.clear_last_uses();
    env.exit_function();
    if let Some(prev) = prev_type_params {
        env.generic_type_params = prev;
    }
}

// ── Statement Checking ──────────────────────────────────────────

pub(crate) fn check_stmt(env: &mut ConsentEnv, stmt: &Stmt, errors: &mut Vec<HrError>) {
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            is_mutable,
            span,
        } => {
            check_var_decl(env, name, ty, value, span, errors);
            record_consent_mutability(env, name, *is_mutable);
        }
        Stmt::ConstDecl {
            name,
            ty,
            value,
            span,
        } => {
            if let Expr::Ident { name: src, .. } = value {
                if env
                    .lookup(src)
                    .is_some_and(|i| i.state != env::OwnershipState::Owned)
                {
                    check_ident_use(env, src, span, errors);
                    let rty = env.resolve_type(ty);
                    env.define(name, rty, span.line);
                    record_consent_mutability(env, name, false);
                    return;
                }
            }
            check_var_decl(env, name, &Some(ty.clone()), value, span, errors);
            record_consent_mutability(env, name, false);
        }
        Stmt::Assignment {
            target,
            value,
            span,
        } => {
            check_assignment(env, target, value, span, errors);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            check_expr_use(env, expr, errors);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            check_if(
                env,
                condition,
                then_body,
                else_if_clauses,
                else_body,
                errors,
            );
        }
        Stmt::While {
            condition, body, ..
        } => {
            run_consent_loop_body(env, Some(condition), None, body, errors);
        }
        Stmt::For {
            variable,
            iterable,
            body,
            span,
            ..
        } => {
            check_for(env, variable, iterable, body, span, errors);
        }
        Stmt::Loop { body, .. } => {
            run_consent_loop_body(env, None, None, body, errors);
        }
        Stmt::Return { value, span } => {
            if let Some(expr) = value {
                if env.is_innermost_return_side_quest() {
                    check_side_quest_return_expr(env, expr, span, errors);
                } else if let Some((cl_depth, cl_ref_params)) =
                    env.closure_return_scopes.last().cloned()
                {
                    closure_consent::check_escaped_value_or_move(
                        env,
                        "<closure_ret>",
                        expr,
                        span,
                        errors,
                    );
                    let ctx = EscapeDepthCtx {
                        min_depth: cl_depth,
                        max_depth: env.scope_depth(),
                        ref_params: &cl_ref_params,
                        span,
                    };
                    check_expr_escapes_depth(env, expr, ctx, &FxHashSet::default(), errors);
                } else {
                    check_dangling_reference(env, expr, span, errors);
                    check_return_tenure_conformance(env, expr, span, errors);
                    closure_consent::check_escaped_value_or_move(
                        env, "<return>", expr, span, errors,
                    );
                }
            }
        }
        Stmt::Block { stmts, .. } => check_block(env, stmts, errors),
        Stmt::Match {
            scrutinee,
            arms,
            span,
        } => {
            let scrut_ty = infer_consent_expr_type(env, scrutinee);
            closure_consent::check_scrutinee_extract_move(
                env, scrutinee, &scrut_ty, arms, span, errors,
            );
            check_and_merge_match_arms(env, scrutinee, arms, None, &FxHashSet::default(), errors);
        }
        Stmt::Break { value, .. } => {
            if let Some(expr) = value {
                check_expr_use(env, expr, errors);
            }
            env.record_loop_jump_escapes(true);
        }
        Stmt::ReadIn { target, span } => {
            check_ident_use(env, target, span, errors);
            if lookup_consent_mutability(env, target) == Some(false) {
                errors.push(consent_err(
                    format!(
                        "🚨 ILLEGAL MUTATION: Cannot read into '{target}' because '{target}' is fr (immutable) — \
                         declare '{target}' with `jk` if you want mutation consent! 🧊"
                    ),
                    Some(*span),
                ));
            }
            check_no_conflicting_flings(env, target, span, errors);
            env.clear_overwritten_holder(&BorrowPath::var(target));
        }
        Stmt::Continue { .. } => {
            env.record_loop_jump_escapes(false);
        }
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            span,
        } => {
            for s in crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span) {
                check_stmt(env, &s, errors);
            }
        }
        Stmt::Ghosted { .. } => {}
    }
}

pub(crate) fn block_always_diverges(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => true,
        Stmt::Block { stmts: inner, .. } => block_always_diverges(inner),
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body: Some(else_stmts),
            ..
        } => {
            block_always_diverges(then_body)
                && else_if_clauses
                    .iter()
                    .all(|(_, b)| block_always_diverges(b))
                && block_always_diverges(else_stmts)
        }
        Stmt::Match { arms, .. } => {
            !arms.is_empty() && arms.iter().all(|a| block_always_diverges(&a.body))
        }
        _ => false,
    })
}

pub(crate) fn check_if(
    env: &mut ConsentEnv,
    condition: &Expr,
    then_body: &[Stmt],
    else_if_clauses: &[(Expr, Vec<Stmt>)],
    else_body: &Option<Vec<Stmt>>,
    errors: &mut Vec<HrError>,
) {
    check_expr_use(env, condition, errors);

    // Zero-clone fast path: when all currently live outer bindings have `PlotArmor` (cannot be
    // moved/ghosted), no flings or ref aliases are active, and no branch borrows an outer var,
    // each branch can be checked in-place in its own lexical scope with identical semantics.
    if env.can_check_branches_in_place()
        && !then_body.iter().any(stmt_contains_borrow_or_closure)
        && else_if_clauses.iter().all(|(c, b)| {
            !expr_contains_borrow_or_closure(c) && !b.iter().any(stmt_contains_borrow_or_closure)
        })
        && else_body
            .as_deref()
            .is_none_or(|b| !b.iter().any(stmt_contains_borrow_or_closure))
    {
        check_block(env, then_body, errors);
        for (cond, body) in else_if_clauses {
            check_expr_use(env, cond, errors);
            check_block(env, body, errors);
        }
        if let Some(else_stmts) = else_body {
            check_block(env, else_stmts, errors);
        }
        return;
    }

    let cap = 2 + else_if_clauses.len();
    let mut branch_envs: Vec<(ConsentEnv, bool)> = Vec::with_capacity(cap);
    let mut any_fallthrough = false;

    let mut then_env = env.clone();
    check_block(&mut then_env, then_body, errors);
    let then_ft = !block_always_diverges(then_body);
    any_fallthrough |= then_ft;
    branch_envs.push((then_env, then_ft));

    for (cond, body) in else_if_clauses {
        check_expr_use(env, cond, errors);
        let mut elseif_env = env.clone();
        check_block(&mut elseif_env, body, errors);
        let eif_ft = !block_always_diverges(body);
        any_fallthrough |= eif_ft;
        branch_envs.push((elseif_env, eif_ft));
    }

    if let Some(else_stmts) = else_body {
        let mut else_env = env.clone();
        check_block(&mut else_env, else_stmts, errors);
        let else_ft = !block_always_diverges(else_stmts);
        any_fallthrough |= else_ft;
        branch_envs.push((else_env, else_ft));
    } else {
        any_fallthrough = true;
        branch_envs.push((env.clone(), true));
    }

    finalize_branch_merge(env, branch_envs, any_fallthrough, errors);
}

pub(crate) fn check_for(
    env: &mut ConsentEnv,
    variable: &str,
    iterable: &Expr,
    body: &[Stmt],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    check_expr_use(env, iterable, errors);
    let elem_ty = infer_for_loop_element_type(iterable);
    run_consent_loop_body(
        env,
        None,
        Some((variable, elem_ty, span.line)),
        body,
        errors,
    );
}

pub(crate) fn infer_for_loop_element_type(iterable: &Expr) -> HrType {
    match iterable {
        Expr::StringLit { .. } | Expr::StringInterpolation { .. } => HrType::Char,
        Expr::Range { .. } | Expr::RangeInclusive { .. } => HrType::Int,
        Expr::ArrayLit { elements, .. } => {
            if let Some(first) = elements.first() {
                infer_literal_type(first)
            } else {
                HrType::Void
            }
        }
        _ => HrType::Void,
    }
}

pub(crate) fn infer_literal_type(expr: &Expr) -> HrType {
    match expr {
        Expr::IntLit { .. } => HrType::Int,
        Expr::FloatLit { .. } => HrType::Float,
        Expr::StringLit { .. } => HrType::Str,
        Expr::CharLit { .. } => HrType::Char,
        Expr::BoolLit { .. } => HrType::Bool,
        _ => HrType::Void,
    }
}

pub(crate) fn check_block(env: &mut ConsentEnv, stmts: &[Stmt], errors: &mut Vec<HrError>) {
    env.push_scope();
    for stmt in stmts {
        check_stmt(env, stmt, errors);
    }
    env.pop_scope();
    trim_consent_mut_scopes(env);
}

// ── Expression Checking ─────────────────────────────────────────

/// Checks dynamic index subexpressions inside a projected place without treating the base place
/// itself as a whole-variable read.
pub(crate) fn check_place_index_subexprs(
    env: &mut ConsentEnv,
    expr: &Expr,
    errors: &mut Vec<HrError>,
) {
    match expr {
        Expr::FieldAccess { object, .. } | Expr::Deref { value: object, .. } => {
            check_place_index_subexprs(env, object, errors);
        }
        Expr::Index { object, index, .. } => {
            check_place_index_subexprs(env, object, errors);
            check_expr_use(env, index, errors);
        }
        _ => {}
    }
}

/// Checks an expression for consent violations (use-after-ghosting, reading during active `jk`, etc.).
pub(crate) fn check_expr_use(env: &mut ConsentEnv, expr: &Expr, errors: &mut Vec<HrError>) {
    match expr {
        Expr::Ident { name, span } => {
            check_ident_use(env, name, span, errors);
            if !env.escaped_dangling.is_empty() || !env.flings.is_empty() {
                let path = BorrowPath::var(name.as_str());
                check_no_escaped_dangling(env, &path, span, errors);
                if let Some(jk) = env.has_conflicting_jk_fling_at(&path, span.line) {
                    let jk_line = jk.line;
                    let jk_borrower = jk.borrower.clone();
                    let jk_path = jk.path.clone();
                    errors.push(consent_err(
                        format!(
                            "WORKPLACE CONFLICT: Cannot read '{path}' while '{jk_path}' has an \
                             exclusive jk fling with '{jk_borrower}' (line {jk_line}). \
                             Exclusive assignments don't share! Read the employee handbook. 🚫"
                        ),
                        Some(*span),
                    ));
                }
            }
        }
        Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => {
            if let Some(path) = extract_borrow_path(env, expr) {
                let span = expr.span();
                check_ident_use(env, path.root_var(), &span, errors);
                check_no_escaped_dangling(env, &path, &span, errors);
                check_place_index_subexprs(env, expr, errors);

                if let Some(jk) = env.has_conflicting_jk_fling_at(&path, span.line) {
                    let jk_line = jk.line;
                    let jk_borrower = jk.borrower.clone();
                    let jk_path = jk.path.clone();
                    errors.push(consent_err(
                        format!(
                            "WORKPLACE CONFLICT: Cannot read '{path}' while '{jk_path}' has an \
                             exclusive jk fling with '{jk_borrower}' (line {jk_line}). \
                             Exclusive assignments don't share! Read the employee handbook. 🚫"
                        ),
                        Some(span),
                    ));
                }
                return;
            }
            match expr {
                Expr::FieldAccess { object, .. } | Expr::Deref { value: object, .. } => {
                    check_expr_use(env, object, errors);
                }
                Expr::Index { object, index, .. } => {
                    check_expr_use(env, object, errors);
                    check_expr_use(env, index, errors);
                }
                _ => {}
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            check_expr_use(env, left, errors);
            check_expr_use(env, right, errors);
        }
        Expr::UnaryOp { operand, .. } => check_expr_use(env, operand, errors),
        Expr::Call {
            callee, args, span, ..
        } => check_call_consent(env, callee, args, span, errors),
        Expr::MethodCall {
            receiver,
            method,
            args,
            span,
            ..
        } => check_method_call_consent(env, receiver, method, args, span, errors),
        Expr::Ref { value, span } => check_fr_fling(env, value, span, errors),
        Expr::RefMut { value, span } => check_jk_fling(env, value, span, errors),
        Expr::Rebound { value, span } => {
            closure_consent::check_rebound_consent(env, value, span, errors);
        }
        Expr::ArrayLit { elements, span } | Expr::TupleLit { elements, span } => {
            for elem in elements {
                closure_consent::check_escaped_value_or_move(env, "<wrap>", elem, span, errors);
            }
        }
        Expr::HashMapLit { entries, span } => {
            for (k, v) in entries {
                closure_consent::check_escaped_value_or_move(env, "<wrap>", k, span, errors);
                closure_consent::check_escaped_value_or_move(env, "<wrap>", v, span, errors);
            }
        }
        Expr::StructLit { fields, span, .. } => {
            for (_, fexpr) in fields {
                closure_consent::check_escaped_value_or_move(env, "<struct>", fexpr, span, errors);
            }
        }
        Expr::Some { value, span }
        | Expr::Ok { value, span }
        | Expr::Err { value, span }
        | Expr::TryPropagate { value, span } => {
            closure_consent::check_escaped_value_or_move(env, "<wrap>", value, span, errors);
        }
        Expr::Cast { value, .. } | Expr::Length { value, .. } => {
            check_expr_use(env, value, errors);
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            check_expr_use(env, condition, errors);
            let floor = env.scope_depth() + 1;
            check_and_merge_branch_bodies(
                env,
                &[then_body.as_slice(), else_body.as_slice()],
                Some(floor),
                &FxHashSet::default(),
                errors,
            );
        }
        Expr::MatchExpr {
            scrutinee,
            arms,
            span,
        } => {
            let scrut_ty = infer_consent_expr_type(env, scrutinee);
            closure_consent::check_scrutinee_extract_move(
                env, scrutinee, &scrut_ty, arms, span, errors,
            );
            let floor = env.scope_depth() + 1;
            check_and_merge_match_arms(
                env,
                scrutinee,
                arms,
                Some(floor),
                &FxHashSet::default(),
                errors,
            );
        }
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            check_expr_use(env, start, errors);
            check_expr_use(env, end, errors);
        }
        Expr::Yeet {
            collection,
            value,
            span,
        } => check_yeet_consent(env, collection, value, span, errors),
        Expr::Withdraw { collection, span } => {
            check_collection_mutation_consent(env, collection, "withdraw", span, errors);
        }
        Expr::Closure {
            params, body, span, ..
        } => check_closure_expr_consent(env, params, Some(body), None, span, errors),
        Expr::Lambda {
            params, body, span, ..
        } => check_closure_expr_consent(env, params, None, Some(body), span, errors),
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let crate::ast::StringPart::Expr(e) = part {
                    check_expr_use(env, e, errors);
                }
            }
        }
        Expr::TemplateLit { source, span } => {
            if let Some(parts) =
                crate::middle::parse_template_interpolation_parts_with_span(source, *span)
            {
                for part in &parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        check_expr_use(env, e, errors);
                    }
                }
            }
        }
        Expr::IntLit { .. }
        | Expr::FloatLit { .. }
        | Expr::StringLit { .. }
        | Expr::CharLit { .. }
        | Expr::BoolLit { .. }
        | Expr::None { .. }
        | Expr::PathExpr { .. }
        | Expr::SelfRef { .. } => {}
        Expr::SideQuest { body, span } => check_side_quest_consent(env, body, span, errors),
        Expr::Loot { handle, span } => check_move_or_copy(env, "loot", handle, span, errors),
    }
}

/// Checks that using an identifier doesn't violate consent (not ghosted).
pub(crate) fn check_ident_use(
    env: &ConsentEnv,
    name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Some(info) = env.lookup(name) {
        if info.state == env::OwnershipState::Ghosted
            || info.state == env::OwnershipState::ConditionallyGhosted
        {
            let (ghosted_line, to_name) = (
                info.ghosted_line_or_zero(),
                info.ghosted_target_or("someone"),
            );
            errors.push(consent_err(
                format!(
                    "HR VIOLATION: Employee '{name}' has already been transferred to \
                     department '{to_name}' (line {ghosted_line}). You can't assign them \
                     work — they've been ghosted! File a transfer reversal form \
                     (use `rebound` to clone instead). 💀"
                ),
                Some(*span),
            ));
        }
    }
}

mod assign;
pub(crate) use assign::*;
mod call_escape;
pub(crate) use call_escape::*;
mod checks;
pub(crate) use checks::*;
mod closure_consent;
pub(crate) use closure_consent::*;
mod expr_types;
pub(crate) use expr_types::*;
mod loop_escape;
pub(crate) use loop_escape::*;
mod method_escape;
pub(crate) use method_escape::*;
mod scope_escape;
pub(crate) use scope_escape::*;
pub(crate) mod sig_registry;
mod tenure;
pub(crate) use tenure::*;
pub(crate) mod type_resolution;
