//! Expression type inference, move/copy analysis, and borrow-path extraction for consent checking.

use super::*;

pub(crate) fn stmt_contains_borrow_or_closure(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::VarDecl { value, .. } | Stmt::ConstDecl { value, .. } => {
            expr_contains_borrow_or_closure(value)
        }
        Stmt::Assignment { target, value, .. } => {
            expr_contains_borrow_or_closure(target) || expr_contains_borrow_or_closure(value)
        }
        Stmt::ExprStmt { expr, .. }
        | Stmt::Print { expr, .. }
        | Stmt::PrintErr { expr, .. }
        | Stmt::Return {
            value: Some(expr), ..
        }
        | Stmt::Break {
            value: Some(expr), ..
        } => expr_contains_borrow_or_closure(expr),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            expr_contains_borrow_or_closure(condition)
                || then_body.iter().any(stmt_contains_borrow_or_closure)
                || else_if_clauses.iter().any(|(c, b)| {
                    expr_contains_borrow_or_closure(c)
                        || b.iter().any(stmt_contains_borrow_or_closure)
                })
                || else_body
                    .as_deref()
                    .is_some_and(|b| b.iter().any(stmt_contains_borrow_or_closure))
        }
        Stmt::While {
            condition, body, ..
        } => {
            expr_contains_borrow_or_closure(condition)
                || body.iter().any(stmt_contains_borrow_or_closure)
        }
        Stmt::For { iterable, body, .. } => {
            expr_contains_borrow_or_closure(iterable)
                || body.iter().any(stmt_contains_borrow_or_closure)
        }
        Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            body.iter().any(stmt_contains_borrow_or_closure)
        }
        Stmt::Match {
            scrutinee, arms, ..
        } => {
            expr_contains_borrow_or_closure(scrutinee)
                || arms
                    .iter()
                    .any(|a| a.body.iter().any(stmt_contains_borrow_or_closure))
        }
        _ => false,
    }
}

pub(crate) fn expr_contains_borrow_or_closure(expr: &Expr) -> bool {
    match expr {
        Expr::Ref { .. }
        | Expr::RefMut { .. }
        | Expr::Closure { .. }
        | Expr::Lambda { .. }
        | Expr::SideQuest { .. } => true,
        Expr::BinaryOp { left, right, .. }
        | Expr::Index {
            object: left,
            index: right,
            ..
        }
        | Expr::Range {
            start: left,
            end: right,
            ..
        }
        | Expr::RangeInclusive {
            start: left,
            end: right,
            ..
        }
        | Expr::Yeet {
            collection: left,
            value: right,
            ..
        } => expr_contains_borrow_or_closure(left) || expr_contains_borrow_or_closure(right),
        Expr::UnaryOp { operand: e, .. }
        | Expr::Deref { value: e, .. }
        | Expr::Rebound { value: e, .. }
        | Expr::Cast { value: e, .. }
        | Expr::Length { value: e, .. }
        | Expr::TryPropagate { value: e, .. }
        | Expr::Some { value: e, .. }
        | Expr::Ok { value: e, .. }
        | Expr::Err { value: e, .. }
        | Expr::Withdraw { collection: e, .. }
        | Expr::FieldAccess { object: e, .. }
        | Expr::Loot { handle: e, .. } => expr_contains_borrow_or_closure(e),
        Expr::Call { callee, args, .. } => {
            expr_contains_borrow_or_closure(callee)
                || args.iter().any(expr_contains_borrow_or_closure)
        }
        Expr::MethodCall { receiver, args, .. } => {
            expr_contains_borrow_or_closure(receiver)
                || args.iter().any(expr_contains_borrow_or_closure)
        }
        Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
            elements.iter().any(expr_contains_borrow_or_closure)
        }
        Expr::StructLit { fields, .. } => fields
            .iter()
            .any(|(_, fe)| expr_contains_borrow_or_closure(fe)),
        Expr::HashMapLit { entries, .. } => entries
            .iter()
            .any(|(k, v)| expr_contains_borrow_or_closure(k) || expr_contains_borrow_or_closure(v)),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => {
            expr_contains_borrow_or_closure(condition)
                || then_body.iter().any(stmt_contains_borrow_or_closure)
                || else_body.iter().any(stmt_contains_borrow_or_closure)
        }
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            expr_contains_borrow_or_closure(scrutinee)
                || arms
                    .iter()
                    .any(|a| a.body.iter().any(stmt_contains_borrow_or_closure))
        }
        Expr::StringInterpolation { parts, .. } => parts.iter().any(|p| match p {
            crate::ast::StringPart::Expr(e) => expr_contains_borrow_or_closure(e),
            crate::ast::StringPart::Literal(_) => false,
        }),
        _ => false,
    }
}

/// Infers the type of an expression for consent/reborrow analysis.
pub(crate) fn infer_consent_expr_type(env: &ConsentEnv, expr: &Expr) -> HrType {
    match expr {
        Expr::IntLit { .. } | Expr::Length { .. } => HrType::Int,
        Expr::FloatLit { .. } => HrType::Float,
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::StringInterpolation { .. } => {
            HrType::Str
        }
        Expr::CharLit { .. } => HrType::Char,
        Expr::BoolLit { .. } => HrType::Bool,
        Expr::Ref { value, .. } => HrType::Ref(Box::new(infer_consent_expr_type(env, value)), None),
        Expr::RefMut { value, .. } => {
            HrType::RefMut(Box::new(infer_consent_expr_type(env, value)), None)
        }
        Expr::Deref { value, .. } => match env.resolve_type(&infer_consent_expr_type(env, value)) {
            HrType::Ref(inner, _) | HrType::RefMut(inner, _) => env.resolve_type(&inner),
            other => other,
        },
        Expr::ArrayLit { elements, .. } => {
            let elem_ty = elements
                .first()
                .map_or(HrType::Void, |e| infer_consent_expr_type(env, e));
            HrType::Array(Box::new(elem_ty))
        }
        Expr::TupleLit { elements, .. } => {
            let types = elements
                .iter()
                .map(|e| infer_consent_expr_type(env, e))
                .collect();
            HrType::Tuple(types)
        }
        Expr::Ident { name, .. } => env
            .lookup(name)
            .map_or(HrType::Void, |info| env.resolve_type(&info.ty)),
        Expr::SelfRef { .. } => env
            .lookup(crate::middle::PARAM_SELF)
            .map_or(HrType::Void, |info| env.resolve_type(&info.ty)),
        Expr::FieldAccess { object, field, .. } => {
            let mut base_ty = env.resolve_type(&infer_consent_expr_type(env, object));
            while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = base_ty {
                base_ty = env.resolve_type(&inner);
            }
            match base_ty {
                HrType::Tuple(elems) => match field.parse::<usize>() {
                    Ok(idx) => elems.get(idx).map_or(HrType::Void, |t| env.resolve_type(t)),
                    Err(_non_numeric) => HrType::Void,
                },
                HrType::Named(struct_name) => HrType::or_void(
                    env.sig_ctx()
                        .lookup_struct_field_resolved(&struct_name, &[], field),
                ),
                HrType::Generic(struct_name, type_args) => HrType::or_void(
                    env.sig_ctx()
                        .lookup_struct_field_resolved(&struct_name, &type_args, field),
                ),
                _ => HrType::Void,
            }
        }
        Expr::Index { object, index, .. } => {
            let mut base_ty = env.resolve_type(&infer_consent_expr_type(env, object));
            while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = base_ty {
                base_ty = env.resolve_type(&inner);
            }
            match base_ty {
                HrType::Tuple(elems) => {
                    if let Expr::IntLit { value, .. } = index.as_ref() {
                        if *value >= 0 {
                            return elems
                                .get(*value as usize)
                                .map_or(HrType::Void, |t| env.resolve_type(t));
                        }
                    }
                    HrType::Void
                }
                HrType::Array(inner) => env.resolve_type(&inner),
                HrType::Str => HrType::Char,
                HrType::HashMap(_, v) => env.resolve_type(&v),
                _ => HrType::Void,
            }
        }
        Expr::Some { value, .. } => HrType::Option(Box::new(infer_consent_expr_type(env, value))),
        Expr::Ok { value, .. } => HrType::Result(
            Box::new(infer_consent_expr_type(env, value)),
            Box::new(HrType::Void),
        ),
        Expr::Err { value, .. } => HrType::Result(
            Box::new(HrType::Void),
            Box::new(infer_consent_expr_type(env, value)),
        ),
        Expr::Rebound { value, .. } => infer_consent_expr_type(env, value),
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
            _ => infer_consent_expr_type(env, left),
        },
        Expr::Cast { target_type, .. } => env.resolve_type(target_type),
        Expr::StructLit { name, fields, .. } => {
            if env.sig_ctx().lookup_struct_type_params(name).is_some() {
                let field_tys: Vec<(&str, HrType)> = fields
                    .iter()
                    .map(|(fnm, fexpr)| (fnm.as_str(), infer_consent_expr_type(env, fexpr)))
                    .collect();
                env.sig_ctx().infer_struct_lit_type(name, &field_tys)
            } else {
                HrType::Named(name.clone())
            }
        }
        Expr::HashMapLit { entries, .. } => {
            let (k_ty, v_ty) = entries
                .first()
                .map_or((HrType::Void, HrType::Void), |(k, v)| {
                    (
                        infer_consent_expr_type(env, k),
                        infer_consent_expr_type(env, v),
                    )
                });
            HrType::HashMap(Box::new(k_ty), Box::new(v_ty))
        }
        Expr::Call { callee, .. } => env
            .resolve_call(callee)
            .inferred_return_type(env.sig_ctx())
            .map_or(HrType::Void, |t| env.resolve_type(&t)),
        Expr::MethodCall {
            receiver, method, ..
        } => infer_consent_method_return_type(env, receiver, method),
        Expr::TryPropagate { value, .. } => {
            match env.resolve_type(&infer_consent_expr_type(env, value)) {
                HrType::Option(inner) | HrType::Result(inner, _) => env.resolve_type(&inner),
                other => other,
            }
        }
        Expr::Closure { params, body, .. } => {
            let ps = params.iter().map(|p| env.resolve_type(&p.ty)).collect();
            HrType::Function(ps, Box::new(infer_consent_expr_type(env, body)))
        }
        Expr::Lambda { params, body, .. } => {
            let ps = params.iter().map(|p| env.resolve_type(&p.ty)).collect();
            let ret =
                tail_expr_of_stmts(body).map_or(HrType::Void, |e| infer_consent_expr_type(env, e));
            HrType::Function(ps, Box::new(ret))
        }
        Expr::IfExpr {
            then_body,
            else_body,
            ..
        } => HrType::or_void(
            tail_expr_of_stmts(then_body)
                .map(|e| infer_consent_expr_type(env, e))
                .filter(|t| !matches!(t, HrType::Void))
                .or_else(|| tail_expr_of_stmts(else_body).map(|e| infer_consent_expr_type(env, e))),
        ),
        Expr::MatchExpr {
            scrutinee, arms, ..
        } => {
            let scrut_ty = infer_consent_expr_type(env, scrutinee);
            let ctx = env.sig_ctx();
            HrType::or_void(arms.iter().find_map(|a| {
                let tail = tail_expr_of_stmts(&a.body)?;
                if let Expr::Ident { name, .. } = tail {
                    let mut bound_ty: Option<HrType> = None;
                    crate::consent::type_resolution::walk_typed_pattern(
                        &a.pattern,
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
                        return Some(bt);
                    }
                }
                let t = infer_consent_expr_type(env, tail);
                (!matches!(t, HrType::Void)).then_some(t)
            }))
        }
        Expr::SideQuest { body, .. } => {
            let ret =
                tail_expr_of_stmts(body).map_or(HrType::Void, |e| infer_consent_expr_type(env, e));
            HrType::Generic(String::from("Task"), alloc::vec![ret])
        }
        Expr::Loot { handle, .. } => {
            match env.resolve_type(&infer_consent_expr_type(env, handle)) {
                HrType::Generic(name, args) if name == "Task" && !args.is_empty() => {
                    env.resolve_type(&args[0])
                }
                other => other,
            }
        }
        _ => HrType::Void,
    }
}

pub(crate) fn infer_consent_method_return_type(
    env: &ConsentEnv,
    receiver: &Expr,
    method: &str,
) -> HrType {
    env.resolve_method_call(receiver, method)
        .inferred_return_type(env.sig_ctx())
        .map_or(HrType::Void, |t| env.resolve_type(&t))
}

/// Substitutes `HrType::SelfType` with `target` inside `impl` method parameter and return types.
pub(crate) fn substitute_self_type(ty: &HrType, target: &HrType) -> HrType {
    match ty {
        HrType::SelfType => target.clone(),
        HrType::Ref(inner, lt) => {
            HrType::Ref(Box::new(substitute_self_type(inner, target)), lt.clone())
        }
        HrType::RefMut(inner, lt) => {
            HrType::RefMut(Box::new(substitute_self_type(inner, target)), lt.clone())
        }
        HrType::Array(inner) => HrType::Array(Box::new(substitute_self_type(inner, target))),
        HrType::Option(inner) => HrType::Option(Box::new(substitute_self_type(inner, target))),
        HrType::Result(ok, err) => HrType::Result(
            Box::new(substitute_self_type(ok, target)),
            Box::new(substitute_self_type(err, target)),
        ),
        HrType::HashMap(k, v) => HrType::HashMap(
            Box::new(substitute_self_type(k, target)),
            Box::new(substitute_self_type(v, target)),
        ),
        HrType::Tuple(elems) => HrType::Tuple(
            elems
                .iter()
                .map(|e| substitute_self_type(e, target))
                .collect(),
        ),
        HrType::Function(ps, r) => HrType::Function(
            ps.iter().map(|p| substitute_self_type(p, target)).collect(),
            Box::new(substitute_self_type(r, target)),
        ),
        HrType::Generic(n, args) => HrType::Generic(
            n.clone(),
            args.iter()
                .map(|a| substitute_self_type(a, target))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Returns true if assigning to `target` writes a dynamic array/map entry (weak update that must
/// NOT erase earlier loans stored in other entries of the container).
pub(crate) fn is_weak_index_target(expr: &Expr) -> bool {
    match expr {
        Expr::Index { index, .. } => {
            !matches!(index.as_ref(), Expr::IntLit { value, .. } if *value >= 0)
        }
        _ => false,
    }
}

pub(crate) fn struct_moves_on_by_val_call(env: &ConsentEnv, sname: &str, depth: usize) -> bool {
    if env.has_plot_armor_impl(sname) || depth > 8 {
        return false;
    }
    if env.has_crashout_impl(sname) {
        return true;
    }
    let Some(fields) = env.lookup_struct(sname) else {
        return false;
    };
    fields
        .iter()
        .any(|(_, fty)| field_requires_call_move(env, fty, depth + 1))
}

fn field_requires_call_move(env: &ConsentEnv, ty: &HrType, depth: usize) -> bool {
    let resolved = env.resolve_type(ty);
    if env.type_has_plot_armor(&resolved) {
        return false;
    }
    match &resolved {
        HrType::Named(sname) | HrType::Generic(sname, _) => {
            if env.has_plot_armor_impl(sname) {
                false
            } else if env.lookup_struct(sname).is_some() {
                struct_moves_on_by_val_call(env, sname, depth)
            } else {
                true
            }
        }
        HrType::Tuple(elems) => elems
            .iter()
            .any(|e| field_requires_call_move(env, e, depth)),
        _ => true,
    }
}

pub(crate) fn check_move_or_copy(
    env: &mut ConsentEnv,
    target_name: &str,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Expr::Ident {
        name: source_name, ..
    } = value
    {
        if let Some(source_info) = env.lookup(source_name).cloned() {
            if source_info.state == env::OwnershipState::Ghosted
                || source_info.state == env::OwnershipState::ConditionallyGhosted
            {
                report_double_ghosting(&source_info, source_name, span, errors);
                return;
            }
            let is_once_cl = env.is_single_use_closure_var(source_name);
            check_expr_use(env, value, errors);
            if !is_once_cl && env.type_has_plot_armor(&source_info.ty) {
                return;
            }
            check_no_conflicting_flings(env, source_name, span, errors);
            env.ghost(source_name, span.line, target_name);
            return;
        }
    }

    let val_ty = infer_consent_expr_type(env, value);
    if env.type_is_single_use_or_crashout(&val_ty)
        && check_projected_single_use_move(env, target_name, value, span, errors)
    {
        return;
    }

    check_expr_use(env, value, errors);
}

enum ProjectedMovePlace<'a> {
    OwnedRoot(&'a str),
    RvalueRoot,
    BehindRef,
    IndexedCollection,
    OutOfCrashout(String),
}

fn classify_projected_move_place<'a>(
    env: &ConsentEnv,
    expr: &'a Expr,
) -> Option<ProjectedMovePlace<'a>> {
    match expr {
        Expr::Deref { .. } => Some(ProjectedMovePlace::BehindRef),
        Expr::Index { object, .. } => {
            let obj_ty = env.resolve_type(&infer_consent_expr_type(env, object));
            if matches!(obj_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                return Some(ProjectedMovePlace::BehindRef);
            }
            if !matches!(obj_ty, HrType::Tuple(_)) {
                return Some(ProjectedMovePlace::IndexedCollection);
            }
            Some(classify_projected_chain_base(env, object))
        }
        Expr::FieldAccess { object, .. } => {
            let obj_ty = env.resolve_type(&infer_consent_expr_type(env, object));
            if matches!(obj_ty, HrType::Ref(..) | HrType::RefMut(..)) {
                return Some(ProjectedMovePlace::BehindRef);
            }
            if let HrType::Named(sname) | HrType::Generic(sname, _) = &obj_ty {
                if env.has_crashout_impl(sname) {
                    return Some(ProjectedMovePlace::OutOfCrashout(sname.clone()));
                }
            }
            Some(classify_projected_chain_base(env, object))
        }
        Expr::Cast { value, .. } => classify_projected_move_place(env, value),
        _ => None,
    }
}

fn classify_projected_chain_base<'a>(env: &ConsentEnv, expr: &'a Expr) -> ProjectedMovePlace<'a> {
    match expr {
        Expr::Ident { name, .. } => ProjectedMovePlace::OwnedRoot(name.as_str()),
        Expr::SelfRef { .. } => ProjectedMovePlace::BehindRef,
        Expr::Deref { .. } | Expr::Index { .. } | Expr::FieldAccess { .. } | Expr::Cast { .. } => {
            match classify_projected_move_place(env, expr) {
                Some(place) => place,
                None => ProjectedMovePlace::RvalueRoot,
            }
        }
        _ => ProjectedMovePlace::RvalueRoot,
    }
}

fn check_projected_single_use_move(
    env: &mut ConsentEnv,
    target_name: &str,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> bool {
    let Some(place_kind) = classify_projected_move_place(env, value) else {
        return false;
    };
    match place_kind {
        ProjectedMovePlace::BehindRef => {
            check_expr_use(env, value, errors);
            errors.push(super::consent_err(
                "HR VIOLATION: Cannot move a single-use or Crashout value out from behind \
                 a reference — borrow it in place or rebound (clone) when permitted!"
                    .to_string(),
                Some(*span),
            ));
            true
        }
        ProjectedMovePlace::IndexedCollection => {
            check_expr_use(env, value, errors);
            errors.push(super::consent_err(
                "HR VIOLATION: Cannot move a single-use or Crashout element out of an \
                 indexed collection via `@` — use `withdraw` to take ownership!"
                    .to_string(),
                Some(*span),
            ));
            true
        }
        ProjectedMovePlace::OutOfCrashout(sname) => {
            check_expr_use(env, value, errors);
            errors.push(super::consent_err(
                alloc::format!(
                    "HR VIOLATION: Cannot move a single-use or Crashout field out of type \
                     '{sname}' because '{sname}' implements Crashout!"
                ),
                Some(*span),
            ));
            true
        }
        ProjectedMovePlace::OwnedRoot(root_var) => {
            let root_name = root_var.to_string();
            if let Some(source_info) = env.lookup(&root_name).cloned() {
                if source_info.state == env::OwnershipState::Ghosted
                    || source_info.state == env::OwnershipState::ConditionallyGhosted
                {
                    report_double_ghosting(&source_info, &root_name, span, errors);
                    return true;
                }
                check_expr_use(env, value, errors);
                check_no_conflicting_flings(env, &root_name, span, errors);
                env.ghost(&root_name, span.line, target_name);
                return true;
            }
            false
        }
        ProjectedMovePlace::RvalueRoot => false,
    }
}

/// Extracts a projected `BorrowPath` from an lvalue/place expression (`Ident`, nested `FieldAccess`,
/// tuple/array `Index`, and `Deref`, including auto-deref across reference bases).
pub(crate) fn extract_borrow_path(env: &ConsentEnv, expr: &Expr) -> Option<BorrowPath> {
    match expr {
        Expr::Ident { name, .. } => Some(BorrowPath::var(name.clone())),
        Expr::SelfRef { .. } => Some(BorrowPath::var(crate::middle::PARAM_SELF)),
        Expr::FieldAccess { object, field, .. } => {
            let mut base = extract_borrow_path(env, object)?;
            let mut obj_ty = env.resolve_type(&infer_consent_expr_type(env, object));
            while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = obj_ty {
                base = base.project_deref();
                obj_ty = env.resolve_type(&inner);
            }
            Some(base.project_field(field.clone()))
        }
        Expr::Index { object, index, .. } => {
            let mut base = extract_borrow_path(env, object)?;
            let mut obj_ty = env.resolve_type(&infer_consent_expr_type(env, object));
            while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = obj_ty {
                base = base.project_deref();
                obj_ty = env.resolve_type(&inner);
            }
            if matches!(obj_ty, HrType::HashMap(_, _)) {
                return Some(base.project_map_entry());
            }
            if let Expr::IntLit { value, .. } = index.as_ref() {
                if *value >= 0 {
                    return Some(base.project_index(*value));
                }
            }
            Some(base)
        }
        Expr::Deref { value, .. } => {
            let base = extract_borrow_path(env, value)?;
            Some(base.project_deref())
        }
        _ => None,
    }
}

pub(crate) fn bind_consent_pattern_typed(
    env: &mut ConsentEnv,
    pat: &crate::ast::Pattern,
    scrut_ty: Option<&HrType>,
    scrut_roots: &[String],
    line: usize,
) {
    let aliases = env.type_aliases().clone();
    let enums = env.enums().clone();
    let enum_type_params = env.enum_type_params().clone();
    let scrut_holds_borrows = scrut_ty.is_none_or(|t| env.type_can_hold_borrows(t));
    super::type_resolution::walk_typed_pattern(
        pat,
        scrut_ty,
        &aliases,
        &enums,
        &enum_type_params,
        &mut |name, bty| {
            let resolved_bty = HrType::or_void(bty);
            let binding_holds_borrows = env.type_can_hold_borrows(&resolved_bty);
            env.define(name, resolved_bty, line);
            env.set_var_mutability(name, false);
            if scrut_holds_borrows && binding_holds_borrows {
                for r in scrut_roots {
                    env.register_ref_projection_alias(name, r);
                }
            }
        },
    );
}
