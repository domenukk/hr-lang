use super::*;

pub(crate) fn check_condition_is_bool(
    env: &mut TypeEnv,
    condition: &Expr,
    keyword: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    if let Some(cond_ty) = infer_expr_type(env, condition, errors) {
        if cond_ty != HrType::Bool {
            errors.push(type_err(
                format!(
                    "'{keyword}' needs vibes, got {}. Check the vibe! 🌡️",
                    fmt_type(&cond_ty)
                ),
                Some(*span),
            ));
        }
    }
}

/// Checks a for loop.
pub(crate) fn check_for_loop(
    env: &mut TypeEnv,
    variable: &str,
    iterable: &Expr,
    body: &[Stmt],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let elem_ty = match infer_expr_type(env, iterable, errors) {
        Some(HrType::Array(inner)) => *inner,
        Some(HrType::HashMap(k, v)) => HrType::Tuple(vec![*k, *v]),
        Some(HrType::Str) => HrType::Str, // Iterating over chars yields sub-strings
        Some(other) => {
            errors.push(type_err(
                format!(
                    "'grind' needs something iterable, got {}. Can't grind on that! 💃",
                    fmt_type(&other)
                ),
                Some(*span),
            ));
            HrType::Void
        }
        None => HrType::Void,
    };

    env.push_scope();
    env.define_var(
        variable,
        VarInfo {
            ty: elem_ty,
            is_mutable: false,
            line: span.line,
        },
    );
    for stmt in body {
        check_stmt(env, stmt, errors);
    }
    env.pop_scope();
}

/// Checks a return statement matches the function's declared return type.
pub(crate) fn check_return(
    env: &mut TypeEnv,
    value: &Option<Expr>,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let Some(expected) = env.return_type().cloned() else {
        if let Some(expr) = value {
            infer_expr_type(env, expr, errors);
        }
        return;
    };
    match value {
        Some(expr) => {
            if let Some(actual) = infer_expr_type(env, expr, errors) {
                if let Err(false) =
                    ops_check::check_expr_assignable_to(env, &expected, expr, &actual, span, errors)
                {
                    errors.push(type_err(
                        format!(
                            "cooked gives {}, but function wants {}. Wrong vibe! 🔄",
                            fmt_type(&actual),
                            fmt_type(&expected)
                        ),
                        Some(*span),
                    ));
                }
            }
        }
        None => {
            if expected != HrType::Void {
                errors.push(type_err(
                    format!(
                        "cooked with nothing, but function expects {}. Don't leave empty-handed! 🤲",
                        fmt_type(&expected)
                    ),
                    Some(*span),
                ));
            }
        }
    }
}

/// Checks a match statement.
pub(crate) fn check_match(
    env: &mut TypeEnv,
    scrutinee: &Expr,
    arms: &[MatchArm],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let scrut_ty = infer_expr_type(env, scrutinee, errors);

    for arm in arms {
        env.push_scope();
        check_pattern_bindings(env, &arm.pattern, &scrut_ty, &arm.span, errors);
        for stmt in &arm.body {
            check_stmt(env, stmt, errors);
        }
        env.pop_scope();
    }

    // Exhaustiveness: check for wildcard or Ident catch-all.
    if let Some(ref sty) = scrut_ty {
        check_exhaustiveness(env, sty, arms, span, errors);
    }
}

fn pattern_is_irrefutable(env: &TypeEnv, pat: &Pattern, ty: Option<&HrType>) -> bool {
    match pat {
        Pattern::Wildcard => true,
        Pattern::Ident(name) => {
            if let Some(t) = ty {
                let mut resolved = resolve_type_via_aliases(env, t);
                while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = resolved {
                    resolved = resolve_type_via_aliases(env, &inner);
                }
                if let HrType::Named(ref ename) | HrType::Generic(ref ename, _) = resolved {
                    if let Some(variants) = env.lookup_enum(ename) {
                        if variants.iter().any(|(vn, _)| vn == name) {
                            return false;
                        }
                    }
                }
            }
            true
        }
        Pattern::Tuple(pats) => match ty.map(|t| resolve_type_via_aliases(env, t)) {
            Some(HrType::Tuple(elems)) => {
                pats.len() == elems.len()
                    && pats
                        .iter()
                        .zip(elems.iter())
                        .all(|(p, et)| pattern_is_irrefutable(env, p, Some(et)))
            }
            None | Some(HrType::Void) => pats.iter().all(|p| pattern_is_irrefutable(env, p, None)),
            _ => false,
        },
        Pattern::Struct { path, fields, .. } => {
            patterns::struct_pattern_is_irrefutable(env, path, fields, ty, pattern_is_irrefutable)
        }
        Pattern::Variant { .. }
        | Pattern::Literal(_)
        | Pattern::Some(_)
        | Pattern::None
        | Pattern::Ok(_) => false,
        Pattern::Err(_inner) => false,
    }
}

fn patterns_are_exhaustive(env: &TypeEnv, scrut_ty: &HrType, pats: &[&Pattern]) -> bool {
    let mut base_ty = resolve_type_via_aliases(env, scrut_ty);
    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = base_ty {
        base_ty = resolve_type_via_aliases(env, &inner);
    }
    if pats
        .iter()
        .any(|p| pattern_is_irrefutable(env, p, Some(&base_ty)))
    {
        return true;
    }
    match &base_ty {
        HrType::Void => !pats.is_empty(),
        HrType::Bool => {
            let has_t = pats
                .iter()
                .any(|p| matches!(p, Pattern::Literal(Expr::BoolLit { value: true, .. })));
            let has_f = pats
                .iter()
                .any(|p| matches!(p, Pattern::Literal(Expr::BoolLit { value: false, .. })));
            has_t && has_f
        }
        HrType::Option(inner_ty) => {
            let some_inners: Vec<&Pattern> = pats
                .iter()
                .filter_map(|p| match p {
                    Pattern::Some(inner) => Some(inner.as_ref()),
                    _ => None,
                })
                .collect();
            let has_none = pats.iter().any(|p| matches!(p, Pattern::None));
            has_none
                && !some_inners.is_empty()
                && patterns_are_exhaustive(env, inner_ty, &some_inners)
        }
        HrType::Result(ok_ty, err_ty) => {
            let ok_inners: Vec<&Pattern> = pats
                .iter()
                .filter_map(|p| match p {
                    Pattern::Ok(inner) => Some(inner.as_ref()),
                    _ => None,
                })
                .collect();
            let err_inners: Vec<&Pattern> = pats
                .iter()
                .filter_map(|p| match p {
                    Pattern::Err(inner) => Some(inner.as_ref()),
                    _ => None,
                })
                .collect();
            !ok_inners.is_empty()
                && !err_inners.is_empty()
                && patterns_are_exhaustive(env, ok_ty, &ok_inners)
                && patterns_are_exhaustive(env, err_ty, &err_inners)
        }
        HrType::Named(name) | HrType::Generic(name, _) => {
            if let Some(variants) = env.lookup_enum(name) {
                variants
                    .iter()
                    .all(|(vname, vfields)| variant_is_covered(env, &base_ty, vname, vfields, pats))
            } else {
                false
            }
        }
        _ => false,
    }
}

fn variant_is_covered(
    env: &TypeEnv,
    scrut_ty: &HrType,
    vname: &str,
    vfields: &[HrType],
    pats: &[&Pattern],
) -> bool {
    let type_subst: Vec<(String, HrType)> = match scrut_ty {
        HrType::Generic(gname, gargs) => env
            .lookup_enum_type_params(gname)
            .map_or_else(Vec::new, |tps| {
                tps.iter().cloned().zip(gargs.iter().cloned()).collect()
            }),
        _ => Vec::new(),
    };
    let mut matching_bindings: Vec<Vec<&Pattern>> = Vec::new();
    for p in pats {
        match p {
            Pattern::Variant { path, bindings } if path.last().is_some_and(|s| s == vname) => {
                matching_bindings.push(bindings.iter().collect());
            }
            Pattern::Struct { path, fields, .. } if path.last().is_some_and(|s| s == vname) => {
                matching_bindings.push(fields.iter().map(|(_, sub)| sub).collect());
            }
            Pattern::Ident(id) if vfields.is_empty() && id == vname => {
                return true;
            }
            _ => {}
        }
    }
    if matching_bindings.is_empty() {
        return false;
    }
    if vfields.is_empty() {
        return true;
    }
    if matching_bindings.iter().any(|bs| {
        bs.len() == vfields.len()
            && bs.iter().zip(vfields.iter()).all(|(b, ft)| {
                let sub = substitute_type_vars(ft, &type_subst);
                pattern_is_irrefutable(env, b, Some(&sub))
            })
    }) {
        return true;
    }
    if vfields.len() == 1 {
        let sub = substitute_type_vars(&vfields[0], &type_subst);
        let col0: Vec<&Pattern> = matching_bindings
            .iter()
            .filter_map(|bs| bs.first().copied())
            .collect();
        return !col0.is_empty() && patterns_are_exhaustive(env, &sub, &col0);
    }
    false
}

/// Checks that match arms cover all possibilities.
pub(crate) fn check_exhaustiveness(
    env: &TypeEnv,
    scrut_ty: &HrType,
    arms: &[MatchArm],
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let mut base_ty = resolve_type_via_aliases(env, scrut_ty);
    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = base_ty {
        base_ty = resolve_type_via_aliases(env, &inner);
    }
    let arm_pats: Vec<&Pattern> = arms.iter().map(|a| &a.pattern).collect();
    if patterns_are_exhaustive(env, &base_ty, &arm_pats) {
        return;
    }

    match &base_ty {
        HrType::Bool => {
            errors.push(type_err(
                "vibe_check on vibes isn't exhaustive. Your vibe_check has 2 options but you swiped right on 1. Love AND nah, bestie! 💅"
                    .to_string(),
                Some(*span),
            ));
        }
        HrType::Option(_) => {
            errors.push(type_err(
                "vibe_check on Option isn't exhaustive. Don't leave anyone hanging — handle all bet(_) AND nope cases! 🎰"
                    .to_string(),
                Some(*span),
            ));
        }
        HrType::Result(_, _) => {
            errors.push(type_err(
                "vibe_check on Result isn't exhaustive. Don't ghost anyone — handle all nice(_) AND dang(_) cases! 😤"
                    .to_string(),
                Some(*span),
            ));
        }
        HrType::Named(name) | HrType::Generic(name, _) => {
            if let Some(variants) = env.lookup_enum(name) {
                for (vname, vfields) in variants {
                    if !variant_is_covered(env, &base_ty, vname, vfields, &arm_pats) {
                        errors.push(type_err(
                            format!(
                                "vibe_check missing variant '{vname}'. Everyone deserves representation — don't leave anyone hanging! 🏳‍🌈"
                            ),
                            Some(*span),
                        ));
                        break;
                    }
                }
            } else {
                errors.push(type_err(
                    format!(
                        "vibe_check on '{}' isn't exhaustive — add a `|> _ =>` catch-all arm! 🎯",
                        fmt_type(&base_ty)
                    ),
                    Some(*span),
                ));
            }
        }
        HrType::Int
        | HrType::Float
        | HrType::Str
        | HrType::Char
        | HrType::Tuple(_)
        | HrType::Array(_)
        | HrType::HashMap(_, _) => {
            errors.push(type_err(
                format!(
                    "vibe_check on {} isn't exhaustive — add a `|> _ =>` catch-all arm so unexpected values don't crash out! 🎯",
                    fmt_type(&base_ty)
                ),
                Some(*span),
            ));
        }
        _ => {}
    }
}

pub(crate) use super::patterns::check_pattern_bindings;

/// Checks a block of statements, skipping scope push/pop when the block declares no variables.
#[inline]
pub(crate) fn check_block_stmts(env: &mut TypeEnv, stmts: &[Stmt], errors: &mut Vec<HrError>) {
    let has_decls = stmts.iter().any(|s| {
        matches!(
            s,
            Stmt::VarDecl { .. } | Stmt::Destructure { .. } | Stmt::ConstDecl { .. }
        )
    });
    if has_decls {
        env.push_scope();
        for stmt in stmts {
            check_stmt(env, stmt, errors);
        }
        env.pop_scope();
    } else {
        for stmt in stmts {
            check_stmt(env, stmt, errors);
        }
    }
}

// ── Expression Type Inference ───────────────────────────────────

/// Infers the type of an expression. Returns None if the type can't be determined.
pub fn infer_expr_type(
    env: &mut TypeEnv,
    expr: &Expr,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    match expr {
        Expr::IntLit { .. } => Some(HrType::Int),
        Expr::FloatLit { .. } => Some(HrType::Float),
        Expr::StringLit { .. } => Some(HrType::Str),
        Expr::StringInterpolation { parts, .. } => {
            for part in parts {
                if let crate::ast::StringPart::Expr(e) = part {
                    infer_expr_type(env, e, errors);
                }
            }
            Some(HrType::Str)
        }
        Expr::CharLit { .. } => Some(HrType::Char),
        Expr::BoolLit { .. } => Some(HrType::Bool),
        Expr::Ident { name, span } => infer_ident(env, name, span, errors),
        Expr::BinaryOp {
            left,
            op,
            right,
            span,
        } => infer_binary_op(env, left, *op, right, span, errors),
        Expr::UnaryOp { op, operand, span } => infer_unary_op(env, *op, operand, span, errors),
        Expr::Call {
            callee,
            args,
            labels,
            span,
        } => infer_call(env, callee, args, labels, span, errors),
        Expr::ArrayLit { elements, span } => infer_array_lit(env, elements, span, errors),
        Expr::TupleLit { elements, .. } => infer_tuple_lit(env, elements, errors),
        Expr::Ref { value, .. } => {
            infer_expr_type(env, value, errors).map(|t| HrType::Ref(Box::new(t), None))
        }
        Expr::RefMut { value, span } => infer_ref_mut(env, value, span, errors),
        Expr::Deref { value, span } => infer_deref(env, value, span, errors),
        Expr::Rebound { value, .. } => infer_expr_type(env, value, errors),
        Expr::Some { value, .. } => {
            infer_expr_type(env, value, errors).map(|t| HrType::Option(Box::new(t)))
        }
        Expr::None { .. } => Some(HrType::Option(Box::new(HrType::Void))),
        Expr::Ok { value, .. } => infer_expr_type(env, value, errors)
            .map(|t| HrType::Result(Box::new(t), Box::new(HrType::Void))),
        Expr::Err { value, .. } => infer_expr_type(env, value, errors)
            .map(|t| HrType::Result(Box::new(HrType::Void), Box::new(t))),
        Expr::Cast {
            value,
            target_type,
            span,
        } => infer_cast(env, value, target_type, span, errors),
        Expr::Range {
            start, end, span, ..
        }
        | Expr::RangeInclusive {
            start, end, span, ..
        } => {
            let mut elem_ty = HrType::Int;
            let mut first_sized: Option<HrType> = None;
            for bound in [start, end] {
                if let Some(bty) = infer_expr_type(env, bound, errors) {
                    let resolved = resolve_type_via_aliases(env, &bty);
                    if !matches!(resolved, HrType::Int | HrType::SizedInt(_) | HrType::Void)
                        && !is_type_variable(env, &resolved)
                    {
                        errors.push(type_err(
                            format!(
                                "Range bounds must be integers (`d-_-b` or sized int), found '{}' 🎯",
                                fmt_type(&resolved),
                            ),
                            Some(*span),
                        ));
                    } else if let HrType::SizedInt(_) = resolved {
                        if let Some(ref prev) = first_sized {
                            if *prev != resolved {
                                errors.push(type_err(
                                    format!(
                                        "Range bounds must have matching integer types, found '{}' and '{}' 🎯",
                                        fmt_type(prev),
                                        fmt_type(&resolved),
                                    ),
                                    Some(*span),
                                ));
                            }
                        } else {
                            first_sized = Some(resolved.clone());
                            elem_ty = resolved;
                        }
                    }
                }
            }
            Some(HrType::Array(Box::new(elem_ty)))
        }
        Expr::FieldAccess {
            object,
            field,
            span,
        } => infer_field_access(env, object, field, span, errors),
        Expr::Index {
            object,
            index,
            span,
        } => infer_index(env, object, index, span, errors),
        Expr::MethodCall {
            receiver,
            method,
            args,
            labels,
            span,
        } => infer_method_call(env, receiver, method, args, labels, span, errors),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            span,
        } => infer_if_expr(env, condition, then_body, else_body, span, errors),
        Expr::MatchExpr {
            scrutinee,
            arms,
            span,
        } => infer_match_expr(env, scrutinee, arms, span, errors),
        Expr::Closure { params, body, .. } => {
            infer_closure_like(env, params, Some(body), None, None, errors)
        }
        Expr::Lambda { params, body, .. } => {
            infer_closure_like(env, params, None, Some(body), None, errors)
        }
        Expr::Length { value, .. } => {
            infer_expr_type(env, value, errors);
            Some(HrType::Int)
        }
        Expr::TryPropagate { value, span } => infer_try_propagate(env, value, span, errors),
        Expr::StructLit { name, fields, span } => infer_struct_lit(env, name, fields, span, errors),
        Expr::HashMapLit { entries, span } => infer_hashmap_lit(env, entries, span, errors),
        Expr::Yeet {
            collection,
            value,
            span,
        } => infer_yeet(env, collection, value, span, errors),
        Expr::Withdraw { collection, span } => infer_withdraw(env, collection, span, errors),
        Expr::PathExpr { segments, .. } => {
            let full_name = segments.join("::");
            if let Some(sig) = env.lookup_function(&full_name) {
                return Some(sig.return_type.clone());
            }
            if let Some(var) = env.lookup_var(&full_name) {
                return Some(var.ty.clone());
            }
            if segments.len() >= 2 {
                let enum_name = segments[..segments.len() - 1].join("::");
                let variant_name = &segments[segments.len() - 1];
                if let Some(variants) = env.lookup_enum(&enum_name) {
                    if variants.iter().any(|(vname, _)| vname == variant_name) {
                        return Some(patterns::qualify_module_type(
                            env,
                            &HrType::Named(enum_name),
                            env.current_module_or_empty(),
                        ));
                    }
                }
            }
            Some(
                segments
                    .last()
                    .and_then(|last| env.lookup_var(last))
                    .map_or(HrType::Void, |var| var.ty.clone()),
            )
        }
        Expr::SelfRef { span } => {
            if let Some(self_ty) = env.self_type() {
                Some(self_ty.clone())
            } else {
                errors.push(type_err(
                    "me can only be used inside method blocks. Don't get ahead of yourself! 👤"
                        .to_string(),
                    Some(*span),
                ));
                None
            }
        }
        Expr::TemplateLit { source, span } => {
            if let Some(parts) =
                crate::middle::parse_template_interpolation_parts_with_span(source, *span)
            {
                for part in &parts {
                    if let crate::ast::StringPart::Expr(e) = part {
                        infer_expr_type(env, e, errors);
                    }
                }
            }
            Some(HrType::Str)
        }
        Expr::SideQuest { body, .. } => infer_side_quest(env, body, errors),
        Expr::Loot { handle, span } => infer_loot(env, handle, span, errors),
    }
}

pub(crate) use super::infer_ext::{infer_loot, infer_side_quest};

/// Infers type of an identifier lookup.
pub(crate) fn infer_ident(
    env: &TypeEnv,
    name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if let Some(info) = env.lookup_var(name) {
        return Some(info.ty.clone());
    }
    if let Some(sig) = env.lookup_function(name) {
        let param_types: Vec<HrType> = sig.params.iter().map(|(_, t, _, _)| t.clone()).collect();
        return Some(HrType::Function(
            param_types,
            Box::new(sig.return_type.clone()),
        ));
    }
    if let Some(enum_name) = env.find_enum_by_variant(name) {
        return Some(HrType::Named(enum_name));
    }
    errors.push(type_err(
        format!(
            "'{name}' doesn't exist. Did you manifest it? Because that's not how coding works 👻"
        ),
        Some(*span),
    ));
    None
}

pub(crate) fn infer_call(
    env: &mut TypeEnv,
    callee: &Expr,
    args: &[Expr],
    labels: &[Option<String>],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let func_name = match callee {
        Expr::Ident { name, .. } => name.clone(),
        Expr::PathExpr { segments, .. } => {
            let full_name = segments.join("::");
            let is_qualified_enum = segments.len() >= 2
                && env
                    .lookup_enum(&segments[..segments.len() - 1].join("::"))
                    .is_some();
            // Try full qualified function or enum variant first, fall back to last segment (stdlib)
            if env.lookup_function(&full_name).is_some() || is_qualified_enum {
                full_name
            } else {
                segments.last().cloned().unwrap_or_else(String::new)
            }
        }
        _ => {
            if let Some(cty) = infer_expr_type(env, callee, errors) {
                let resolved_cty = resolve_type_via_aliases(env, &cty);
                if let HrType::Function(param_types, ret_ty) = resolved_cty {
                    return infer_fn_type_call(
                        env,
                        "<closure>",
                        &param_types,
                        *ret_ty,
                        args,
                        span,
                        errors,
                    );
                }
                if is_active_type_param_type(env, &resolved_cty).is_some() {
                    for arg in args {
                        infer_expr_type(env, arg, errors);
                    }
                    return None;
                }
                errors.push(type_err(
                    format!(
                        "Tried to call a value of type {} that isn't a function. Remove trailing '//' if this is not a function call! 📞",
                        fmt_type(&resolved_cty)
                    ),
                    Some(*span),
                ));
            }
            for arg in args {
                infer_expr_type(env, arg, errors);
            }
            return None;
        }
    };

    // Try to resolve as an enum variant constructor call first
    if let Some(ty) = infer_enum_variant_call(env, &func_name, args, span, errors) {
        return Some(ty);
    }

    if let Some(math_ty) =
        stdlib_sigs::try_infer_stdlib_math_call(env, &func_name, args, labels, span, errors)
    {
        return Some(math_ty);
    }

    if func_name == "thread::spawn" || func_name == "spawn" {
        if args.is_empty() {
            errors.push(type_err(
                "💥 thread::spawn expects at least 1 argument (the function to spawn). 🧵"
                    .to_string(),
                Some(*span),
            ));
            return Some(HrType::Void);
        }

        let first_ty = infer_expr_type(env, &args[0], errors);
        match first_ty {
            Some(HrType::Function(param_types, _)) => {
                let passed_args = &args[1..];
                if passed_args.len() != param_types.len() {
                    errors.push(type_err(
                        format!(
                            "💥 Spawned function expects {} arguments, but {} were provided. 🧵",
                            param_types.len(),
                            passed_args.len()
                        ),
                        Some(*span),
                    ));
                } else {
                    for (i, arg) in passed_args.iter().enumerate() {
                        if let Some(arg_ty) = infer_expr_type(env, arg, errors) {
                            if !types_compatible(&param_types[i], &arg_ty) {
                                errors.push(type_err(
                                    format!(
                                        "💥 Argument {} to spawned function expected type {}, got {}. 🧵",
                                        i + 1,
                                        fmt_type(&param_types[i]),
                                        fmt_type(&arg_ty)
                                    ),
                                    Some(*span)
                                ));
                            }
                        }
                    }
                }
            }
            Some(t) => {
                errors.push(type_err(
                    format!(
                        "💥 thread::spawn expects a function as the first argument, got {}. 🧵",
                        fmt_type(&t)
                    ),
                    Some(*span),
                ));
            }
            None => {}
        }
        return Some(HrType::Void);
    }

    let resolved_fn_sig = env
        .lookup_function_arc(&func_name)
        .map(|sig| (func_name.clone(), alloc::sync::Arc::clone(sig)))
        .or_else(|| {
            let cur_mod = env.current_module()?;
            let qualified = format!("{cur_mod}::{func_name}");
            env.lookup_function_arc(&qualified)
                .map(|sig| (qualified, alloc::sync::Arc::clone(sig)))
        });
    let (func_name, sig) = match resolved_fn_sig {
        Some(pair) => pair,
        None => {
            if let Some(vinfo) = env.lookup_var(&func_name).cloned() {
                let resolved_vty = resolve_type_via_aliases(env, &vinfo.ty);
                if let HrType::Function(param_types, ret_ty) = resolved_vty {
                    return infer_fn_type_call(
                        env,
                        &func_name,
                        &param_types,
                        *ret_ty,
                        args,
                        span,
                        errors,
                    );
                }
                if is_active_type_param_type(env, &resolved_vty).is_some() {
                    for arg in args {
                        infer_expr_type(env, arg, errors);
                    }
                    return None;
                }
            }
            errors.push(type_err(
                format!("💥 Function '{func_name}' is not defined. Did you spell it wrong or forget to import it? 🔍"),
                Some(*span),
            ));
            for arg in args {
                infer_expr_type(env, arg, errors);
            }
            return None;
        }
    };

    // R4: Check function visibility
    if let Some(false) = env.is_function_public(&func_name) {
        let defining_module = extract_module_prefix(&func_name);
        if !is_same_or_child_module(env.current_module(), defining_module.as_deref()) {
            errors.push(type_err(
                format!(
                    "💥 Function '{func_name}' is private. \
                     You don't have the clearance for that! 🔒"
                ),
                Some(*span),
            ));
        }
    }

    // Skip arg count check for variadic stdlib functions (e.g. fmt::format, process::command).
    let is_variadic = matches!(
        func_name.as_str(),
        "format" | "fmt::format" | "command" | "process::command"
    );
    let min_args = sig
        .params
        .iter()
        .filter(|(_, _, _, has_default)| !*has_default)
        .count();
    let max_args = sig.params.len();
    if !is_variadic && (args.len() < min_args || args.len() > max_args) {
        let expected_str = if min_args == max_args {
            format!("{}", max_args)
        } else {
            format!("between {} and {}", min_args, max_args)
        };
        errors.push(type_err(
            format!(
                "'{func_name}' wants {} args, got {}. Read the room! 🧐",
                expected_str,
                args.len()
            ),
            Some(*span),
        ));
    }

    // T1: Build a substitution map for generic type parameters.
    // A param type Named("T") that is not a known struct/enum is treated as a
    // type variable. We map it to the concrete argument type.
    let mut type_subst: Vec<(String, HrType)> = Vec::new();

    check_call_args_with_labels(
        env,
        &CallArgCheckSpec {
            func_name: &func_name,
            params: &sig.params,
            type_params: &sig.type_params,
            args,
            labels,
            is_variadic,
            span,
        },
        &mut type_subst,
        errors,
    );

    // R2: Validate where clause constraints against inferred type bindings.
    // For each `where T : aura TraitName`, check that the inferred concrete type
    // for T actually implements TraitName.
    for (type_param, bounds) in &sig.where_clauses {
        if let Some((_, concrete_ty)) = type_subst.iter().find(|(n, _)| n == type_param) {
            let concrete_name = type_to_name(concrete_ty);
            for bound in bounds {
                if !env.has_aura_impl(&concrete_name, bound) {
                    errors.push(type_err(
                        format!(
                            "🔥 HR Complaint: type '{}' doesn't lock_in {} '{}' — \
                             it's not qualified for this position, bestie 💅",
                            concrete_name,
                            crate::lexer::token::KW_AURA,
                            bound
                        ),
                        Some(*span),
                    ));
                }
            }
        }
    }

    // Apply type variable substitutions to the return type.
    Some(substitute_type_vars(&sig.return_type, &type_subst))
}
