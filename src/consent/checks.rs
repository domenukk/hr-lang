use super::*;
use crate::borrow_checker::place::Projection;

/// Synthetic borrow-origin prefix recorded when taking `&<rvalue>` / `&jk <rvalue>`
/// of a temporary expression without a named place, so returning it is flagged as dangling.
pub(crate) const TEMP_BORROW_ORIGIN_PREFIX: &str = "<temporary#";

fn consent_field_allows_plot_armor(env: &ConsentEnv, field_ty: &HrType) -> bool {
    let resolved = env.resolve_type(field_ty);
    match &resolved {
        HrType::RefMut(..) => false,
        HrType::Int
        | HrType::SizedInt(_)
        | HrType::Float
        | HrType::Bool
        | HrType::Char
        | HrType::Ref(..) => true,
        HrType::Tuple(elems) => elems
            .iter()
            .all(|e| consent_field_allows_plot_armor(env, e)),
        HrType::Named(n) => !env.has_crashout_impl(n) && env.type_has_plot_armor(&resolved),
        HrType::Generic(n, args) => {
            n != "Task"
                && !env.has_crashout_impl(n)
                && env.has_plot_armor_impl(n)
                && args.iter().all(|a| consent_field_allows_plot_armor(env, a))
        }
        _ => false,
    }
}

pub(crate) fn validate_plot_armor_impl_consent(
    env: &ConsentEnv,
    resolved_target: &HrType,
    target_name: Option<&str>,
    type_args: &[HrType],
    span: Span,
    errors: &mut Vec<HrError>,
) {
    let trait_name = crate::lexer::token::TRAIT_PLOT_ARMOR;
    if let Some(tname) = target_name {
        if let Some(fields) = env.lookup_struct(tname).cloned() {
            let subst: Vec<(String, HrType)> = match env.lookup_struct_type_params(tname) {
                Some(tparams) if !type_args.is_empty() => tparams
                    .iter()
                    .cloned()
                    .zip(type_args.iter().cloned())
                    .collect(),
                _ => Vec::new(),
            };
            for (field_name, field_ty) in &fields {
                let eff_ty = if subst.is_empty() {
                    field_ty.clone()
                } else {
                    crate::types::substitute_type_vars(field_ty, &subst)
                };
                if !consent_field_allows_plot_armor(env, &eff_ty) {
                    errors.push(consent_err(
                        format!(
                            "🚫 Type '{tname}' cannot implement {trait_name} (Copy) because field '{field_name}' does not have {trait_name}. All fields of a PlotArmor struct must also have PlotArmor! 🛡️",
                        ),
                        Some(span),
                    ));
                }
            }
            return;
        }
        if let Some(variants) = env.lookup_enum(tname).cloned() {
            let subst: Vec<(String, HrType)> = match env.lookup_enum_type_params(tname) {
                Some(tparams) if !type_args.is_empty() => tparams
                    .iter()
                    .cloned()
                    .zip(type_args.iter().cloned())
                    .collect(),
                _ => Vec::new(),
            };
            for (variant_name, payload_tys) in &variants {
                for (idx, field_ty) in payload_tys.iter().enumerate() {
                    let eff_ty = if subst.is_empty() {
                        field_ty.clone()
                    } else {
                        crate::types::substitute_type_vars(field_ty, &subst)
                    };
                    if !consent_field_allows_plot_armor(env, &eff_ty) {
                        errors.push(consent_err(
                            format!(
                                "🚫 Type '{tname}' cannot implement {trait_name} (Copy) because variant '{variant_name}' field {idx} does not have {trait_name}. All variant fields of a PlotArmor enum must also have PlotArmor! 🛡️",
                            ),
                            Some(span),
                        ));
                    }
                }
            }
            return;
        }
    }
    if !has_plot_armor(resolved_target) {
        errors.push(consent_err(
            format!(
                "🚫 Type cannot implement {trait_name} (Copy) because its underlying representation is not Copy! 🛡️",
            ),
            Some(span),
        ));
    }
}

/// Returns true if `expr` dereferences any read-only `fr` (`HrType::Ref`) indirection
/// (either explicitly via `*r` or implicitly via auto-deref on `r's field` / `r@0`).
pub(crate) fn expr_derefs_fr_ref(env: &ConsentEnv, expr: &Expr) -> bool {
    match expr {
        Expr::Deref { value, .. } => {
            let val_ty = env.resolve_type(&infer_consent_expr_type(env, value));
            if matches!(val_ty, HrType::Ref(..)) {
                return true;
            }
            if matches!(val_ty, HrType::Void) {
                if let Expr::Ident { name, .. } = value.as_ref() {
                    if env.flings_by_borrower_are_fr(name) {
                        return true;
                    }
                }
            }
            expr_derefs_fr_ref(env, value)
        }
        Expr::FieldAccess { object, .. } | Expr::Index { object, .. } => {
            let mut obj_ty = env.resolve_type(&infer_consent_expr_type(env, object));
            loop {
                match obj_ty {
                    HrType::Ref(..) => return true,
                    HrType::RefMut(inner, _) => obj_ty = env.resolve_type(&inner),
                    _ => break,
                }
            }
            if matches!(obj_ty, HrType::Void) {
                if let Expr::Ident { name, .. } = object.as_ref() {
                    if env.flings_by_borrower_are_fr(name) {
                        return true;
                    }
                }
            }
            expr_derefs_fr_ref(env, object)
        }
        _ => false,
    }
}

pub(crate) fn check_fr_fling(
    env: &mut ConsentEnv,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Some(path) = extract_borrow_path(env, value) {
        let root = path.root_var().to_string();

        check_ident_use(env, &root, span, errors);
        check_place_index_subexprs(env, value, errors);

        if let Some(jk) = env.has_conflicting_jk_fling_at(&path, span.line) {
            let jk_line = jk.line;
            let jk_borrower = jk.borrower.clone();
            errors.push(consent_err(
                format!(
                    "WORKPLACE CONFLICT: '{path}' has an exclusive jk fling with \
                     '{jk_borrower}' (line {jk_line}). Can't start a fr fling \
                     too — exclusive assignments don't share! Read the employee handbook. 🚫"
                ),
                Some(*span),
            ));
        } else {
            env.add_fr_fling_path(path, "_anon", span.line);
        }
    } else {
        check_expr_use(env, value, errors);
        let temp_id = env.next_fling_id();
        env.add_fr_fling_path(
            BorrowPath::var(format!("{TEMP_BORROW_ORIGIN_PREFIX}{temp_id}>")),
            "_anon",
            span.line,
        );
    }
}

/// Checks creating a jk fling (`&jk x`, `&jk x.a.b`, `&jk t@0`, or `&jk *r`).
pub(crate) fn check_jk_fling(
    env: &mut ConsentEnv,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if expr_derefs_fr_ref(env, value) {
        let label = extract_borrow_path(env, value)
            .map(|p| p.to_string())
            .unwrap_or_else(|| "<deref>".to_string());
        errors.push(consent_err(
            format!(
                "🚨 ILLEGAL UPGRADE: Cannot create a mutable (jk) reborrow of '{label}' \
                 through a read-only (fr) reference! You can't upgrade a shared fling to \
                 an exclusive one without proper consent!"
            ),
            Some(*span),
        ));
        return;
    }

    if let Some(path) = extract_borrow_path(env, value) {
        let root = path.root_var().to_string();

        check_ident_use(env, &root, span, errors);
        check_place_index_subexprs(env, value, errors);

        if let Some(existing) = env.has_conflicting_jk_fling_at(&path, span.line) {
            let ex_line = existing.line;
            let ex_borrower = existing.borrower.clone();
            errors.push(consent_err(
                format!(
                    "Double jk fling! '{path}' already has an exclusive arrangement \
                     with '{ex_borrower}' (line {ex_line}). Two exclusive flings? \
                     That's a consent violation — HR has been notified! 🚫"
                ),
                Some(*span),
            ));
            return;
        }

        if env.has_conflicting_fr_flings_at(&path, span.line) {
            let count = env.conflicting_fr_fling_count_at(&path, span.line);
            errors.push(consent_err(
                format!(
                    "POLICY BREACH: '{path}' has {count} active fr fling(s). \
                     Can't start a jk fling while fr flings exist — that's \
                     not how consent works! Please see Section 7b of the handbook. 🚫"
                ),
                Some(*span),
            ));
            return;
        }

        env.add_jk_fling_path(path, "_anon", span.line);
    } else {
        check_expr_use(env, value, errors);
        let temp_id = env.next_fling_id();
        env.add_jk_fling_path(
            BorrowPath::var(format!("{TEMP_BORROW_ORIGIN_PREFIX}{temp_id}>")),
            "_anon",
            span.line,
        );
    }
}

/// Checks that no conflicting flings prevent modification.
pub(crate) fn check_no_conflicting_flings(
    env: &ConsentEnv,
    name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let path = BorrowPath::var(name);
    check_no_conflicting_flings_path(env, &path, span, errors);
}

/// Checks that no conflicting flings prevent modification of a specific borrow path.
pub(crate) fn check_no_conflicting_flings_path(
    env: &ConsentEnv,
    path: &BorrowPath,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let flings = env.conflicting_flings_at(path, span.line);
    if !flings.is_empty() {
        let fling = flings[0];
        let kind = match fling.kind {
            FlingKind::Fr => "fr",
            FlingKind::Jk => "jk",
        };
        errors.push(consent_err(
            format!(
                "CEASE AND DESIST: Cannot modify '{path}' — they have an active \
                 {kind} fling with '{}' (line {}). Modifying an employee during an \
                 active engagement requires written consent from all parties! 🔒",
                fling.borrower, fling.line
            ),
            Some(*span),
        ));
    }
}

// ── Double-Ghosting Detection ───────────────────────────────────

pub(crate) fn report_double_ghosting(
    source_info: &env::OwnershipInfo,
    source_name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let ghosted_line = source_info.ghosted_line_or_zero();
    let to_name = source_info.ghosted_target_or("unknown");
    errors.push(consent_err(
        format!(
            "WORKPLACE INCIDENT: Attempting to transfer employee '{source_name}' \
             who was already transferred to '{to_name}' on line {ghosted_line}. \
             This is a redundancy of redundancies! You can't fire someone twice — \
             please consult legal before proceeding. ⚠️💀"
        ),
        Some(*span),
    ));
}

// ── Dangling Reference Detection ────────────────────────────────

pub(crate) fn expr_may_carry_ref(env: &ConsentEnv, expr: &Expr) -> bool {
    match expr {
        Expr::Ref { .. } | Expr::RefMut { .. } => true,
        Expr::Rebound { value, .. }
        | Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Cast { value, .. }
        | Expr::TryPropagate { value, .. } => expr_may_carry_ref(env, value),
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            elements.iter().any(|e| expr_may_carry_ref(env, e))
        }
        Expr::StructLit { fields, .. } => fields.iter().any(|(_, v)| expr_may_carry_ref(env, v)),
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .any(|(k, v)| expr_may_carry_ref(env, k) || expr_may_carry_ref(env, v)),
        Expr::Call { callee, args, .. } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_call(callee);
            resolved.may_return_ref(sig_ctx, env.current_return_may_hold_ref())
                && args.iter().enumerate().any(|(i, a)| {
                    resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, a)
                })
        }
        Expr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_method_call(receiver, method);
            resolved.may_return_ref(sig_ctx, env.current_return_may_hold_ref())
                && (args.iter().enumerate().any(|(i, a)| {
                    resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, a)
                }) || (!resolved.is_module_fn()
                    && resolved.self_flows_to_return(sig_ctx)
                    && (expr_may_carry_ref(env, receiver)
                        || extract_borrow_path(env, receiver).is_some())))
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            tail_expr_of_stmts(then_body).is_some_and(|e| expr_may_carry_ref(env, e))
                || tail_expr_of_stmts(else_body).is_some_and(|e| expr_may_carry_ref(env, e))
        }
        Expr::MatchExpr { arms, .. } => arms
            .iter()
            .any(|a| tail_expr_of_stmts(&a.body).is_some_and(|e| expr_may_carry_ref(env, e))),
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
        Expr::Closure { .. } | Expr::Lambda { .. } => {
            !super::collect_closure_free_vars(env, expr).is_empty()
        }
        _ => {
            let ty = infer_consent_expr_type(env, expr);
            env.type_can_hold_borrows(&ty)
        }
    }
}

pub(crate) fn tail_expr_of_stmts(stmts: &[Stmt]) -> Option<&Expr> {
    match stmts.last() {
        Some(Stmt::ExprStmt { expr, .. }) => Some(expr),
        Some(Stmt::Return {
            value: Some(expr), ..
        }) => Some(expr),
        Some(Stmt::Block { stmts: inner, .. }) => tail_expr_of_stmts(inner),
        _ => None,
    }
}

pub(crate) fn check_dangling_reference(
    env: &ConsentEnv,
    expr: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    match expr {
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            if let Some(path) = extract_borrow_path(env, value) {
                if path.is_whole_var() || path.projections.first() != Some(&Projection::Deref) {
                    report_dangling_ref(env, path.root_var(), span, errors);
                } else {
                    for (local_root, _) in env.borrower_all_local_origins(path.root_var()) {
                        report_dangling_ref(env, &local_root, span, errors);
                    }
                }
            } else {
                errors.push(consent_err(
                    "RESTRAINING ORDER: You cannot return a reference to a temporary value \
                     that ceases to exist when this function ends. Return the value directly instead. 🚷"
                        .to_string(),
                    Some(*span),
                ));
                check_dangling_reference(env, value, span, errors);
            }
        }
        Expr::Ident { name, .. } => {
            for (local_root, _) in env.borrower_all_local_origins(name) {
                report_dangling_ref(env, &local_root, span, errors);
            }
            if let Some(caps) = env.get_captures(name) {
                for cap in &caps {
                    report_dangling_ref(env, cap, span, errors);
                    for (local_root, _) in env.borrower_all_local_origins(cap) {
                        report_dangling_ref(env, &local_root, span, errors);
                    }
                }
            }
        }
        Expr::Closure { .. } | Expr::Lambda { .. } => {
            let captured = super::collect_closure_free_vars(env, expr);
            super::validate_captured_vars_tenure(env, "<return>", &captured, span, errors);
            for cap in &captured {
                report_dangling_ref(env, cap, span, errors);
                for (local_root, _) in env.borrower_all_local_origins(cap) {
                    report_dangling_ref(env, &local_root, span, errors);
                }
            }
        }
        Expr::FieldAccess { .. } | Expr::Index { .. } | Expr::Deref { .. } => {
            let expr_ty = infer_consent_expr_type(env, expr);
            if env.type_can_hold_borrows(&expr_ty) {
                if let Some(path) = extract_borrow_path(env, expr) {
                    for (local_root, _) in env.borrower_all_local_origins(path.root_var()) {
                        report_dangling_ref(env, &local_root, span, errors);
                    }
                }
            }
        }
        Expr::Call { callee, args, .. } => {
            let sig_ctx = env.sig_ctx();
            let resolved = env.resolve_call(callee);
            if !resolved.is_known_non_ref(sig_ctx) {
                for (i, arg) in args.iter().enumerate() {
                    if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, arg) {
                        check_dangling_reference(env, arg, span, errors);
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
                    check_dangling_reference(env, receiver, span, errors);
                }
                if !env.type_has_reference_in_env(&recv_ty)
                    && resolved.may_return_syntactic_ref(sig_ctx, enclosing_ret)
                    && resolved.borrows_self(sig_ctx)
                {
                    if let Some(path) = extract_borrow_path(env, receiver) {
                        if path.is_whole_var()
                            || path.projections.first() != Some(&Projection::Deref)
                        {
                            report_dangling_ref(env, path.root_var(), span, errors);
                        } else {
                            for (local_root, _) in env.borrower_all_local_origins(path.root_var()) {
                                report_dangling_ref(env, &local_root, span, errors);
                            }
                        }
                    }
                }
            }
            for (i, arg) in args.iter().enumerate() {
                if resolved.arg_flows_to_return(i, sig_ctx) && expr_may_carry_ref(env, arg) {
                    check_dangling_reference(env, arg, span, errors);
                }
            }
        }
        Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Cast { value, .. }
        | Expr::TryPropagate { value, .. } => {
            check_dangling_reference(env, value, span, errors);
        }
        Expr::TupleLit { elements, .. } | Expr::ArrayLit { elements, .. } => {
            for elem in elements {
                check_dangling_reference(env, elem, span, errors);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, fexpr) in fields {
                check_dangling_reference(env, fexpr, span, errors);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                check_dangling_reference(env, k, span, errors);
                check_dangling_reference(env, v, span, errors);
            }
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => {
            if let Some(tail) = tail_expr_of_stmts(then_body) {
                check_dangling_reference(env, tail, span, errors);
            }
            if let Some(tail) = tail_expr_of_stmts(else_body) {
                check_dangling_reference(env, tail, span, errors);
            }
        }
        Expr::MatchExpr { arms, .. } => {
            for arm in arms {
                if let Some(tail) = tail_expr_of_stmts(&arm.body) {
                    check_dangling_reference(env, tail, span, errors);
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn report_dangling_ref(
    env: &ConsentEnv,
    name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if name.starts_with(TEMP_BORROW_ORIGIN_PREFIX) {
        errors.push(consent_err(
            "RESTRAINING ORDER: You cannot return a reference to a temporary value \
             that ceases to exist when this function ends. Return the value directly instead. 🚷"
                .to_string(),
            Some(*span),
        ));
        return;
    }
    if env.lookup(name).is_some() {
        errors.push(consent_err(
            format!(
                "RESTRAINING ORDER: You cannot take a reference to '{name}' outside \
                 their office (scope). They have a strict 'no contact after hours' \
                 policy. Once this function ends, '{name}' ceases to exist — \
                 and so does your reference! Return the value directly instead. 🚷"
            ),
            Some(*span),
        ));
    }
}

/// Checks a function call argument for invalid reborrowing (`fr` -> `jk` upgrade).
pub(crate) fn check_reborrow_at_call(
    env: &ConsentEnv,
    arg: &Expr,
    param_ty: &HrType,
    call_span: &Span,
    errors: &mut Vec<HrError>,
) {
    let arg_is_fr_ref = matches!(arg, Expr::Ref { .. })
        || matches!(
            env.resolve_type(&infer_consent_expr_type(env, arg)),
            HrType::Ref(..)
        );
    let param_expects_jk = matches!(env.resolve_type(param_ty), HrType::RefMut(_, _));

    if arg_is_fr_ref && param_expects_jk {
        errors.push(consent_err(
            "🚨 ILLEGAL UPGRADE: You're attempting to pass a read-only (fr) reference \
             where a mutable (jk) reference is required. You can't upgrade a \
             shared fling to an exclusive one without proper consent! \
             Pass a `&jk` reference instead."
                .to_string(),
            Some(*call_span),
        ));
    }
}

// ── Helpers ─────────────────────────────────────────────────────

pub(crate) fn consent_err(message: String, span: Option<Span>) -> HrError {
    HrError::new(ErrorKind::Consent, message, span)
}

pub(crate) fn emit_conditional_ghosting_errors(cond_ghosted: &[String], errors: &mut Vec<HrError>) {
    for name in cond_ghosted {
        errors.push(consent_err(
            format!(
                "🚨 COMPLIANCE VIOLATION: Variable '{}' was ghosted in the \
                 `vibe` branch but not the `hold` branch. HR requires consistent \
                 employment status across all departments.",
                name
            ),
            None,
        ));
    }
}

// ── Thread & SideQuest Consent ──────────────────────────────────

fn collect_transitive_closure_captures(env: &ConsentEnv, roots: &[String]) -> Vec<String> {
    let mut out = roots.to_vec();
    let mut i = 0;
    while i < out.len() {
        if let Some(caps) = env.get_captures(&out[i]) {
            for c in caps {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
        i += 1;
    }
    out
}

pub(crate) fn check_thread_spawn_consent(
    env: &mut ConsentEnv,
    args: &[Expr],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if args.is_empty() {
        errors.push(consent_err(
            "💥 thread::spawn expects at least 1 argument. 🧵".to_string(),
            Some(*span),
        ));
        return;
    }

    let closure_expr = &args[0];
    let mut direct_captures = Vec::new();

    match closure_expr {
        Expr::Closure { .. } | Expr::Lambda { .. } => {
            direct_captures = super::collect_closure_free_vars(env, closure_expr);
        }
        Expr::Ident { name, .. } => {
            if let Some(vars) = env.get_captures(name) {
                direct_captures = vars;
            }
        }
        _ => {
            check_expr_use(env, closure_expr, errors);
        }
    }

    let captured_vars = collect_transitive_closure_captures(env, &direct_captures);
    for var_name in &captured_vars {
        if let Some(info) = env.get_ownership(var_name).cloned() {
            if env.type_is_non_static_for_thread(&info.ty) {
                let msg = if env.type_has_reference_in_env(&info.ty) {
                    format!(
                        "📋 CASE #T-001 | THREAD SHARING VIOLATION: Closure captures reference '{var_name}'. \
                         You cannot share references with a spawned thread because they might outlive their tenure (lifetime)! 🚫"
                    )
                } else {
                    format!(
                        "📋 CASE #T-001 | THREAD SHARING VIOLATION: Closure captures non-'static generic value '{var_name}'. \
                         Unbounded generic type parameters may contain borrowed references and cannot cross thread boundaries! 🚫"
                    )
                };
                errors.push(consent_err(msg, Some(*span)));
            } else if direct_captures.contains(var_name) && !env.type_has_plot_armor(&info.ty) {
                check_no_conflicting_flings(env, var_name, span, errors);
                env.ghost(var_name, span.line, "spawned thread");
            }
        }
    }

    for arg in &args[1..] {
        if let Expr::Ident { name: arg_name, .. } = arg {
            if let Some(info) = env.get_ownership(arg_name).cloned() {
                if env.type_is_non_static_for_thread(&info.ty) {
                    let msg = if env.type_has_reference_in_env(&info.ty) {
                        format!(
                            "📋 CASE #T-002 | THREAD SHARING VIOLATION: Argument '{arg_name}' passed to thread is a reference. \
                             You cannot share references with a spawned thread! 🚫"
                        )
                    } else {
                        format!(
                            "📋 CASE #T-002 | THREAD SHARING VIOLATION: Argument '{arg_name}' passed to thread has a non-'static generic type. \
                             Unbounded generic values may contain references and cannot be sent to a spawned thread! 🚫"
                        )
                    };
                    errors.push(consent_err(msg, Some(*span)));
                } else if !env.type_has_plot_armor(&info.ty) {
                    check_no_conflicting_flings(env, arg_name, span, errors);
                    env.ghost(arg_name, span.line, "spawned thread");
                }
            }
        } else {
            let arg_ty = env.resolve_type(&infer_consent_expr_type(env, arg));
            if env.type_is_non_static_for_thread(&arg_ty) {
                errors.push(consent_err(
                    "📋 CASE #T-002 | THREAD SHARING VIOLATION: Argument passed to thread contains a reference or non-'static generic type. \
                     You cannot share borrowed or non-'static values with a spawned thread! 🚫"
                        .to_string(),
                    Some(*span),
                ));
            }
        }
        check_expr_use(env, arg, errors);
    }

    check_expr_use(env, closure_expr, errors);
}

pub(crate) fn check_side_quest_consent(
    env: &mut ConsentEnv,
    body: &[Stmt],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let mut bound = Vec::new();
    let mut direct_captured = Vec::new();
    for stmt in body {
        super::collect_free_vars_scoped_stmt(stmt, &mut bound, env, &mut direct_captured);
    }
    let all_captured = collect_transitive_closure_captures(env, &direct_captured);

    for var_name in &all_captured {
        if let Some(info) = env.get_ownership(var_name) {
            if env.type_is_non_static_for_thread(&info.ty) {
                let msg = if env.type_has_reference_in_env(&info.ty) {
                    format!(
                        "📋 CASE #T-001 | THREAD SHARING VIOLATION: Side quest captures reference '{var_name}'. \
                         You cannot share references with a spawned side_quest thread because they might outlive their tenure (lifetime)! 🚫"
                    )
                } else {
                    format!(
                        "📋 CASE #T-001 | THREAD SHARING VIOLATION: Side quest captures non-'static generic value '{var_name}'. \
                         Unbounded generic type parameters may contain borrowed references and cannot cross side_quest thread boundaries! 🚫"
                    )
                };
                errors.push(consent_err(msg, Some(*span)));
            }
        }
    }

    env.push_scope();
    let sq_depth = env.scope_depth();
    env.side_quest_return_depths.push(sq_depth);
    for stmt in body {
        super::check_stmt(env, stmt, errors);
    }
    check_side_quest_tail_stmts(env, body, span, errors);
    env.side_quest_return_depths.pop();
    env.pop_scope();

    for var_name in &direct_captured {
        if let Some(info) = env.get_ownership(var_name).cloned() {
            if !env.type_is_non_static_for_thread(&info.ty) && !env.type_has_plot_armor(&info.ty) {
                check_no_conflicting_flings(env, var_name, span, errors);
                env.ghost(var_name, span.line, "side_quest");
            }
        }
    }
}

pub(crate) fn check_side_quest_return_expr(
    env: &mut ConsentEnv,
    expr: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    check_side_quest_no_ref_return(env, expr, span, errors);
    closure_consent::check_escaped_value_or_move(env, "<side_quest_ret>", expr, span, errors);
}

fn check_side_quest_no_ref_return(
    env: &ConsentEnv,
    expr: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let before = errors.len();
    check_dangling_reference(env, expr, span, errors);
    if errors.len() == before {
        let ret_ty = env.resolve_type(&infer_consent_expr_type(env, expr));
        if expr_may_carry_ref(env, expr) || env.type_is_non_static_for_thread(&ret_ty) {
            errors.push(consent_err(
                "📋 CASE #T-003 | THREAD ESCAPE VIOLATION: Side quest cannot return a reference \
                 or borrowed value — thread-local values are dropped when the side_quest completes! 🚫"
                    .to_string(),
                Some(*span),
            ));
        }
    }
}

fn check_side_quest_tail_stmts(
    env: &mut ConsentEnv,
    stmts: &[Stmt],
    _fallback_span: &Span,
    errors: &mut Vec<HrError>,
) {
    let Some(last) = stmts.last() else {
        return;
    };
    let needs_scope = stmts[..stmts.len() - 1]
        .iter()
        .any(|s| matches!(s, Stmt::VarDecl { .. }));
    if needs_scope {
        env.push_scope();
        for stmt in &stmts[..stmts.len() - 1] {
            if let Stmt::VarDecl {
                name,
                ty,
                value,
                span,
                ..
            } = stmt
            {
                let var_ty = match ty {
                    Some(t) => env.resolve_type(t),
                    None => env.resolve_type(&infer_consent_expr_type(env, value)),
                };
                env.define(name, var_ty, span.line);
            }
        }
    }
    match last {
        Stmt::ExprStmt { expr, span } => {
            check_side_quest_no_ref_return(env, expr, span, errors);
        }
        Stmt::Block { stmts: inner, .. } => {
            check_side_quest_tail_stmts(env, inner, _fallback_span, errors);
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            check_side_quest_tail_stmts(env, then_body, _fallback_span, errors);
            for (_, body) in else_if_clauses {
                check_side_quest_tail_stmts(env, body, _fallback_span, errors);
            }
            if let Some(eb) = else_body {
                check_side_quest_tail_stmts(env, eb, _fallback_span, errors);
            }
        }
        Stmt::Match { arms, .. } => {
            for arm in arms {
                check_side_quest_tail_stmts(env, &arm.body, &arm.span, errors);
            }
        }
        _ => {}
    }
    if needs_scope {
        env.pop_scope();
    }
}

// ── F7: NLL-lite — Last-Use Pre-Scan ───────────────────────────

pub(crate) fn compute_last_uses(body: &[Stmt]) -> FxHashMap<String, usize> {
    let mut last_uses = FxHashMap::default();
    for stmt in body {
        last_use_stmt(stmt, &mut last_uses);
    }
    last_uses
}

pub(crate) fn last_use_stmt(stmt: &Stmt, last_uses: &mut FxHashMap<String, usize>) {
    match stmt {
        Stmt::VarDecl { value, .. } | Stmt::ConstDecl { value, .. } => {
            last_use_expr(value, last_uses);
        }
        Stmt::Assignment { target, value, .. } => {
            last_use_expr(target, last_uses);
            last_use_expr(value, last_uses);
        }
        Stmt::ExprStmt { expr, .. } | Stmt::Print { expr, .. } | Stmt::PrintErr { expr, .. } => {
            last_use_expr(expr, last_uses);
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            last_use_expr(condition, last_uses);
            for s in then_body {
                last_use_stmt(s, last_uses);
            }
            for (cond, body) in else_if_clauses {
                last_use_expr(cond, last_uses);
                for s in body {
                    last_use_stmt(s, last_uses);
                }
            }
            if let Some(else_stmts) = else_body {
                for s in else_stmts {
                    last_use_stmt(s, last_uses);
                }
            }
        }
        Stmt::While {
            condition, body, ..
        } => {
            last_use_expr(condition, last_uses);
            for s in body {
                last_use_stmt(s, last_uses);
            }
        }
        Stmt::For { iterable, body, .. } => {
            last_use_expr(iterable, last_uses);
            for s in body {
                last_use_stmt(s, last_uses);
            }
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            for s in body {
                last_use_stmt(s, last_uses);
            }
        }
        Stmt::Return { value, .. } | Stmt::Break { value, .. } => {
            if let Some(expr) = value {
                last_use_expr(expr, last_uses);
            }
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            last_use_expr(scrutinee, last_uses);
            for arm in arms {
                for s in &arm.body {
                    last_use_stmt(s, last_uses);
                }
            }
        }
        Stmt::Destructure { value, .. } => last_use_expr(value, last_uses),
        Stmt::Continue { .. } | Stmt::ReadIn { .. } | Stmt::Ghosted { .. } => {}
    }
}

pub(crate) fn last_use_expr(expr: &Expr, last_uses: &mut FxHashMap<String, usize>) {
    match expr {
        Expr::Ident { name, span } => {
            if let Some(entry) = last_uses.get_mut(name.as_str()) {
                if span.line > *entry {
                    *entry = span.line;
                }
            } else {
                last_uses.insert(name.clone(), span.line);
            }
        }
        Expr::BinaryOp { left, right, .. } => {
            last_use_expr(left, last_uses);
            last_use_expr(right, last_uses);
        }
        Expr::UnaryOp { operand, .. } => last_use_expr(operand, last_uses),
        Expr::Call { callee, args, .. } => {
            last_use_expr(callee, last_uses);
            for arg in args {
                last_use_expr(arg, last_uses);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            last_use_expr(receiver, last_uses);
            for arg in args {
                last_use_expr(arg, last_uses);
            }
        }
        Expr::FieldAccess { object, .. } => last_use_expr(object, last_uses),
        Expr::Index { object, index, .. } => {
            last_use_expr(object, last_uses);
            last_use_expr(index, last_uses);
        }
        Expr::Ref { value, .. }
        | Expr::RefMut { value, .. }
        | Expr::Deref { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::Cast { value, .. }
        | Expr::Length { value, .. }
        | Expr::TryPropagate { value, .. }
        | Expr::Some { value, .. }
        | Expr::Ok { value, .. }
        | Expr::Err { value, .. } => {
            last_use_expr(value, last_uses);
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            for elem in elements {
                last_use_expr(elem, last_uses);
            }
        }
        Expr::HashMapLit { entries, .. } => {
            for (k, v) in entries {
                last_use_expr(k, last_uses);
                last_use_expr(v, last_uses);
            }
        }
        Expr::StructLit { fields, .. } => {
            for (_, fexpr) in fields {
                last_use_expr(fexpr, last_uses);
            }
        }
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            last_use_expr(condition, last_uses);
            for s in then_body {
                last_use_stmt(s, last_uses);
            }
            for s in else_body {
                last_use_stmt(s, last_uses);
            }
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            last_use_expr(scrutinee, last_uses);
            for arm in arms {
                for s in &arm.body {
                    last_use_stmt(s, last_uses);
                }
            }
        }
        Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } => {
            last_use_expr(start, last_uses);
            last_use_expr(end, last_uses);
        }
        Expr::Yeet {
            collection, value, ..
        } => {
            last_use_expr(collection, last_uses);
            last_use_expr(value, last_uses);
        }
        Expr::Withdraw { collection, .. } => last_use_expr(collection, last_uses),
        Expr::Closure { body, .. } => last_use_expr(body, last_uses),
        Expr::Lambda { body, .. } => {
            for s in body {
                last_use_stmt(s, last_uses);
            }
        }
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let crate::ast::StringPart::Expr(e) = part {
                    last_use_expr(e, last_uses);
                }
            }
        }
        Expr::TemplateLit { source, span } => {
            if let Some(parts) =
                crate::middle::parse_template_interpolation_parts_with_span(source, *span)
            {
                for part in &parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        last_use_expr(e, last_uses);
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
        Expr::SideQuest { body, .. } => {
            for stmt in body {
                last_use_stmt(stmt, last_uses);
            }
        }
        Expr::Loot { handle, .. } => last_use_expr(handle, last_uses),
    }
}
