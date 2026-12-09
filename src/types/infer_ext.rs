use super::*;

/// Infers the type of an array literal.
pub(crate) fn infer_array_lit(
    env: &mut TypeEnv,
    elements: &[Expr],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if elements.is_empty() {
        return Some(HrType::Array(Box::new(HrType::Void)));
    }

    let first_ty = infer_expr_type(env, &elements[0], errors)?;
    for elem in elements.iter().skip(1) {
        if let Some(elem_ty) = infer_expr_type(env, elem, errors) {
            if !types_compatible(&first_ty, &elem_ty) {
                errors.push(type_err(
                    format!(
                        "Array elements must match. Got {} and {}. Pick a type! 🎯",
                        fmt_type(&first_ty),
                        fmt_type(&elem_ty)
                    ),
                    Some(*span),
                ));
            }
        }
    }
    Some(HrType::Array(Box::new(first_ty)))
}

/// Infers the type of a tuple literal.
pub(crate) fn infer_tuple_lit(
    env: &mut TypeEnv,
    elements: &[Expr],
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let types: Vec<HrType> = elements
        .iter()
        .filter_map(|e| infer_expr_type(env, e, errors))
        .collect();
    Some(HrType::Tuple(types))
}

/// Infers field access type.
pub(crate) fn infer_field_access(
    env: &mut TypeEnv,
    object: &Expr,
    field: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let obj_ty = infer_expr_type(env, object, errors)?;
    let mut resolved_ty = resolve_type_via_aliases(env, &obj_ty);
    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = resolved_ty {
        resolved_ty = resolve_type_via_aliases(env, &inner);
    }
    if let HrType::Tuple(ref elems) = resolved_ty {
        match field.parse::<usize>() {
            Ok(idx) => {
                if let Some(elem_ty) = elems.get(idx) {
                    return Some(elem_ty.clone());
                }
                errors.push(type_err(
                    format!(
                        "Tuple index {} out of bounds (tuple has {} elements). 📍",
                        idx,
                        elems.len()
                    ),
                    Some(*span),
                ));
            }
            Err(_parse_err) => {
                errors.push(type_err(
                    format!("Invalid tuple field '{field}'. Use integer index! 📍"),
                    Some(*span),
                ));
            }
        }
        return None;
    }
    let type_name = type_to_name(&resolved_ty);
    let generic_subst: Vec<(String, HrType)> = match &resolved_ty {
        HrType::Generic(gname, gargs) => env
            .lookup_struct_type_params(gname)
            .map_or_else(Vec::new, |tps| {
                tps.iter().cloned().zip(gargs.iter().cloned()).collect()
            }),
        _ => Vec::new(),
    };

    if let Some(fields) = env.lookup_struct(&type_name).cloned() {
        for (fname, fty) in &fields {
            if fname == field {
                // R4: Check field visibility
                if let Some(false) = env.is_field_public(&type_name, field) {
                    let defining_module = extract_module_prefix(&type_name);
                    if !is_same_or_child_module(env.current_module(), defining_module.as_deref()) {
                        errors.push(type_err(
                            format!(
                                "💥 Field '{field}' on '{type_name}' is private. \
                                 That's confidential employee data! 🔒"
                            ),
                            Some(*span),
                        ));
                        return None;
                    }
                }
                let substituted = substitute_type_vars(fty, &generic_subst);
                return Some(resolve_type_via_aliases(env, &substituted));
            }
        }
        errors.push(type_err(
            format!("'{type_name}' has no field '{field}'. Stalking much? 🔍"),
            Some(*span),
        ));
    } else {
        errors.push(type_err(
            format!(
                "Cannot access field '{field}' on non-struct type '{type_name}'. That's not in the job description! 📋"
            ),
            Some(*span),
        ));
    }
    None
}

/// Infers index access type.
pub(crate) fn infer_index(
    env: &mut TypeEnv,
    object: &Expr,
    index: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let obj_ty = infer_expr_type(env, object, errors)?;
    let idx_ty = infer_expr_type(env, index, errors);

    let mut resolved_ty = &obj_ty;
    while let HrType::Ref(inner, _) | HrType::RefMut(inner, _) = resolved_ty {
        resolved_ty = inner;
    }

    match resolved_ty {
        HrType::Array(inner) => {
            if let Some(ref it) = idx_ty {
                if *it != HrType::Int {
                    errors.push(type_err(
                        format!("Array index must be d-_-b, got {}. 📍", fmt_type(it)),
                        Some(*span),
                    ));
                }
            }
            Some(*inner.clone())
        }
        HrType::Tuple(types) => {
            // Support tuple indexing with constant integer index.
            if let Expr::IntLit { value, .. } = index {
                let idx = *value as usize;
                if idx < types.len() {
                    Some(types[idx].clone())
                } else {
                    errors.push(type_err(
                        format!(
                            "Tuple index {} out of bounds (tuple has {} elements). 📍",
                            idx,
                            types.len()
                        ),
                        Some(*span),
                    ));
                    None
                }
            } else {
                if let Some(ref it) = idx_ty {
                    if *it != HrType::Int {
                        errors.push(type_err(
                            format!("Tuple index must be d-_-b, got {}. 📍", fmt_type(it)),
                            Some(*span),
                        ));
                    }
                }
                // Homogeneous tuples have a unique static element type under dynamic indexing.
                if let Some(first) = types.first() {
                    if types[1..]
                        .iter()
                        .all(|t| types_equal_invariant_with_aliases(env, first, t))
                    {
                        return Some(first.clone());
                    }
                }
                // Heterogeneous dynamic tuple indexing has no single static type.
                Some(HrType::Void)
            }
        }
        HrType::Str => {
            if let Some(ref it) = idx_ty {
                if *it != HrType::Int {
                    errors.push(type_err(
                        format!("String index must be d-_-b, got {}. 📍", fmt_type(it)),
                        Some(*span),
                    ));
                }
            }
            Some(HrType::Char)
        }
        HrType::HashMap(k, v) => {
            if let Some(ref it) = idx_ty {
                let rk = resolve_type_via_aliases(env, k);
                if rk != HrType::Void {
                    let effective_key_ty = match (index, it) {
                        (Expr::ArrayLit { elements, .. }, HrType::Array(inner))
                            if elements.len() == 1 =>
                        {
                            inner.as_ref()
                        }
                        _ => it,
                    };
                    if !types_compatible_with_aliases(env, &rk, effective_key_ty) {
                        errors.push(type_err(
                            format!(
                                "HashMap key must be {}, got {}. 🗺️",
                                fmt_type(&rk),
                                fmt_type(effective_key_ty)
                            ),
                            Some(*span),
                        ));
                    }
                }
            }
            Some(*v.clone())
        }
        _ => {
            errors.push(type_err(
                format!("Can't index into {}. Not indexable! 📇", fmt_type(&obj_ty)),
                Some(*span),
            ));
            None
        }
    }
}

/// Infers the type of an if expression from its then/else branches.
pub(crate) fn infer_if_expr(
    env: &mut TypeEnv,
    condition: &Expr,
    then_body: &[Stmt],
    else_body: &[Stmt],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    check_condition_is_bool(env, condition, "vibe", span, errors);
    let then_ty = infer_block_type(env, then_body, errors);
    let else_ty = infer_block_type(env, else_body, errors);
    let is_block_expr = crate::consent::is_unconditional_block_if_expr(condition, else_body);
    match (&then_ty, &else_ty) {
        (Some(t), Some(e)) => {
            if is_dynamic_type(t) && is_dynamic_coercible_to(env, e, t) {
                return else_ty;
            }
            if is_dynamic_type(e) && is_dynamic_coercible_to(env, t, e) {
                return then_ty;
            }
            if !types_compatible(t, e) {
                errors.push(type_err(
                    format!(
                        "if branches have different types: {} vs {}. Pick a lane! 🛣️",
                        fmt_type(t),
                        fmt_type(e)
                    ),
                    Some(*span),
                ));
            }
            then_ty
        }
        (Some(t), None) => {
            if else_body.is_empty() && !is_block_expr && *t != HrType::Void {
                errors.push(type_err(
                    format!(
                        "`vibe` expression producing {} requires a `mid` (else) branch! 🛣️",
                        fmt_type(t)
                    ),
                    Some(*span),
                ));
            }
            then_ty
        }
        (None, Some(_)) => else_ty,
        (None, None) => Some(HrType::Void),
    }
}

/// Infers the type of a match expression from its arm bodies.
pub(crate) fn infer_match_expr(
    env: &mut TypeEnv,
    scrutinee: &Expr,
    arms: &[MatchArm],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    check_match(env, scrutinee, arms, span, errors);
    let mut ignore = Vec::new();
    let scrut_ty = infer_expr_type(env, scrutinee, &mut ignore);
    // Infer types from all arms (with pattern bindings in scope) and check consistency.
    let mut first_ty: Option<HrType> = None;
    for arm in arms {
        env.push_scope();
        check_pattern_bindings(env, &arm.pattern, &scrut_ty, &arm.span, &mut ignore);
        let arm_ty = infer_block_type(env, &arm.body, &mut ignore);
        env.pop_scope();
        match (&first_ty, &arm_ty) {
            (None, Some(_)) => first_ty = arm_ty,
            (Some(ft), Some(at)) if !types_compatible_with_aliases(env, ft, at) => {
                errors.push(type_err(
                    format!(
                        "match arms have different types: {} vs {}. Consistency is key! 🔑",
                        fmt_type(ft),
                        fmt_type(at)
                    ),
                    Some(*span),
                ));
            }
            _ => {}
        }
    }
    first_ty.or(Some(HrType::Void))
}

/// Infers the type of the last expression-statement in a block.
pub(crate) fn infer_block_type(
    env: &mut TypeEnv,
    stmts: &[Stmt],
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    env.push_scope();
    let mut last_ty = None;
    for (i, stmt) in stmts.iter().enumerate() {
        let is_last = i == stmts.len() - 1;
        match stmt {
            Stmt::ExprStmt { expr, .. } => {
                last_ty = infer_expr_type(env, expr, errors);
            }
            Stmt::Return { value, .. } => {
                if let Some(val) = value {
                    last_ty = infer_expr_type(env, val, errors);
                }
            }
            // Handle if/match/block as trailing statements that can produce values.
            Stmt::If {
                condition,
                then_body,
                else_if_clauses,
                else_body,
                span,
            } if is_last && else_body.is_some() => {
                check_condition_is_bool(env, condition, "vibe", span, errors);
                let then_ty = infer_block_type(env, then_body, errors);
                for (cond, body) in else_if_clauses {
                    let cond_span = expr_span(cond);
                    check_condition_is_bool(env, cond, "hold", &cond_span, errors);
                    infer_block_type(env, body, errors);
                }
                let else_ty = else_body
                    .as_ref()
                    .and_then(|eb| infer_block_type(env, eb, errors));
                last_ty = then_ty.or(else_ty);
            }
            Stmt::Match {
                scrutinee,
                arms,
                span,
            } if is_last => {
                let scrut_ty = infer_expr_type(env, scrutinee, errors);
                for arm in arms {
                    env.push_scope();
                    check_pattern_bindings(env, &arm.pattern, &scrut_ty, &arm.span, errors);
                    let arm_ty = infer_block_type(env, &arm.body, errors);
                    if last_ty.is_none() {
                        last_ty = arm_ty;
                    }
                    env.pop_scope();
                }
            }
            Stmt::Block { stmts: inner, .. } if is_last => {
                last_ty = infer_block_type(env, inner, errors);
            }
            other => {
                check_stmt(env, other, errors);
                if is_last {
                    // Non-expression trailing statements don't produce a value.
                    last_ty = None;
                }
            }
        }
    }
    env.pop_scope();
    last_ty
}

pub(crate) fn infer_fn_type_call(
    env: &mut TypeEnv,
    label: &str,
    param_types: &[HrType],
    ret_ty: HrType,
    args: &[Expr],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if args.len() != param_types.len() {
        errors.push(type_err(
            format!(
                "'{label}' wants {} args, got {}. Read the room! 🧐",
                param_types.len(),
                args.len()
            ),
            Some(*span),
        ));
    }
    for (i, arg) in args.iter().enumerate() {
        if let Some(expected_pty) = param_types.get(i) {
            if is_closure_expr(arg) {
                let mut subst = Vec::new();
                let ctx = super::ClosureArgCtx {
                    expected_param_ty: expected_pty,
                    callee_type_params: &[],
                    func_name: label,
                    arg_index: i,
                };
                check_closure_arg(env, arg, &ctx, &mut subst, errors);
            } else if let Some(arg_ty) = infer_expr_type(env, arg, errors) {
                if !types_compatible_with_aliases(env, expected_pty, &arg_ty) {
                    errors.push(type_err(
                        format!(
                            "'{label}' arg {} expects {}, got {}. Wrong type! 🎭",
                            i + 1,
                            fmt_type(expected_pty),
                            fmt_type(&arg_ty)
                        ),
                        Some(*span),
                    ));
                }
            }
        } else {
            infer_expr_type(env, arg, errors);
        }
    }
    Some(ret_ty)
}

/// Infers try-propagate (`sep`) type, rejecting concrete non-Option/Result values.
pub(crate) fn infer_try_propagate(
    env: &mut TypeEnv,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let raw_ty = infer_expr_type(env, value, errors)?;
    let resolved = resolve_type_via_aliases(env, &raw_ty);
    match resolved {
        HrType::Result(ok, _) => Some(*ok),
        HrType::Option(inner) => Some(*inner),
        HrType::Generic(ref name, ref args) if name == "Option" && args.len() == 1 => {
            Some(args[0].clone())
        }
        HrType::Generic(ref name, ref args) if name == "Result" && args.len() == 2 => {
            Some(args[0].clone())
        }
        other if is_dynamic_type(&other) => Some(other),
        other if is_type_variable(env, &other) => None,
        other => {
            errors.push(type_err(
                format!(
                    "`sep` requires an Option or Result value, got {}. Can't propagate that! 🚫",
                    fmt_type(&other)
                ),
                Some(*span),
            ));
            None
        }
    }
}

/// Infers struct literal type, rejecting unknown structs, private structs, unknown/duplicate fields,
/// and missing required fields.
pub(crate) fn infer_struct_lit(
    env: &mut TypeEnv,
    name: &str,
    fields: &[(String, Expr)],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let resolved_name = if env.lookup_struct(name).is_some() {
        name.to_string()
    } else {
        match resolve_type_via_aliases(env, &HrType::Named(name.to_string())) {
            HrType::Named(target) if env.lookup_struct(&target).is_some() => target,
            HrType::Generic(target, _) if env.lookup_struct(&target).is_some() => target,
            _ => {
                for (_, fexpr) in fields {
                    infer_expr_type(env, fexpr, errors);
                }
                errors.push(type_err(
                    format!("Struct '{name}' is not defined. Check your `drip` declarations! 🏗️"),
                    Some(*span),
                ));
                return None;
            }
        }
    };

    check_struct_visibility_access(env, &resolved_name, span, errors);

    if let Some(expected_fields) = env.lookup_struct(&resolved_name).cloned() {
        let type_params = env
            .lookup_struct_type_params(&resolved_name)
            .cloned()
            .unwrap_or_else(Vec::new);
        let mut type_subst: Vec<(String, HrType)> = Vec::new();
        let mut seen_fields: Vec<&str> = Vec::with_capacity(fields.len());

        for (fname, fexpr) in fields {
            if seen_fields.contains(&fname.as_str()) {
                errors.push(type_err(
                    format!("Duplicate field '{fname}' in struct literal '{name}'. 🏗️"),
                    Some(*span),
                ));
            } else {
                seen_fields.push(fname.as_str());
            }

            let fty_opt = infer_expr_type(env, fexpr, errors);
            let Some((_, expected_ty)) = expected_fields.iter().find(|(n, _)| n == fname) else {
                errors.push(type_err(
                    format!("Struct '{name}' has no field '{fname}'. Check your `drip` fields! 🏗️"),
                    Some(*span),
                ));
                continue;
            };

            if let Some(fty) = fty_opt {
                if let HrType::Named(ref tname) = expected_ty {
                    if type_params.contains(tname) {
                        if let Some((_, prev_ty)) = type_subst.iter().find(|(n, _)| n == tname) {
                            if !types_compatible(prev_ty, &fty) {
                                errors.push(type_err(
                                    format!(
                                        "Struct '{}' type param {} can't be both {} and {}. \
                                         Pick one! 🎯",
                                        name,
                                        tname,
                                        fmt_type(prev_ty),
                                        fmt_type(&fty)
                                    ),
                                    Some(*span),
                                ));
                            }
                        } else {
                            type_subst.push((tname.clone(), fty.clone()));
                        }
                        continue;
                    }
                }
                if let Err(false) = super::ops_check::check_expr_assignable_to(
                    env,
                    expected_ty,
                    fexpr,
                    &fty,
                    span,
                    errors,
                ) {
                    errors.push(type_err(
                        format!(
                            "Struct '{name}' field '{fname}' expects {}, got {}. 🏗️",
                            fmt_type(expected_ty),
                            fmt_type(&fty)
                        ),
                        Some(*span),
                    ));
                }
            }
        }

        for (req_name, _) in &expected_fields {
            if !seen_fields.contains(&req_name.as_str()) {
                errors.push(type_err(
                    format!("Struct '{name}' literal is missing required field '{req_name}'. 🏗️"),
                    Some(*span),
                ));
            }
        }

        if !type_params.is_empty() {
            let args: Vec<HrType> = type_params
                .iter()
                .map(|tp| {
                    type_subst
                        .iter()
                        .find(|(n, _)| n == tp)
                        .map_or_else(|| HrType::Named(tp.clone()), |(_, ty)| ty.clone())
                })
                .collect();
            let qname = patterns::qualify_module_type(
                env,
                &HrType::Generic(resolved_name, args),
                env.current_module_or_empty(),
            );
            return Some(qname);
        }
    }
    let raw_struct_ty = patterns::qualify_module_type(
        env,
        &HrType::Named(resolved_name),
        env.current_module_or_empty(),
    );
    Some(resolve_type_via_aliases(env, &raw_struct_ty))
}

/// Infers hashmap literal type, checking key and value homogeneity across ALL entries.
pub(crate) fn infer_hashmap_lit(
    env: &mut TypeEnv,
    entries: &[(Expr, Expr)],
    _span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    if entries.is_empty() {
        return Some(HrType::HashMap(
            Box::new(HrType::Void),
            Box::new(HrType::Void),
        ));
    }
    let mut key_ty = HrType::or_void(infer_expr_type(env, &entries[0].0, errors));
    let mut val_ty = HrType::or_void(infer_expr_type(env, &entries[0].1, errors));
    for (k_expr, v_expr) in entries.iter().skip(1) {
        if let Some(kt) = infer_expr_type(env, k_expr, errors) {
            if key_ty == HrType::Void {
                key_ty = kt;
            } else if !types_compatible_with_aliases(env, &key_ty, &kt) {
                errors.push(type_err(
                    format!(
                        "HashMap keys must match. Expected {}, got {}. 🗺️",
                        fmt_type(&key_ty),
                        fmt_type(&kt)
                    ),
                    Some(k_expr.span()),
                ));
            } else if let Some(refined) = refine_void_slots(&key_ty, &kt) {
                key_ty = refined;
            }
        }
        if let Some(vt) = infer_expr_type(env, v_expr, errors) {
            if val_ty == HrType::Void {
                val_ty = vt;
            } else if !types_compatible_with_aliases(env, &val_ty, &vt) {
                errors.push(type_err(
                    format!(
                        "HashMap values must match. Expected {}, got {}. 🗺️",
                        fmt_type(&val_ty),
                        fmt_type(&vt)
                    ),
                    Some(v_expr.span()),
                ));
            } else if let Some(refined) = refine_void_slots(&val_ty, &vt) {
                val_ty = refined;
            }
        }
    }
    Some(HrType::HashMap(Box::new(key_ty), Box::new(val_ty)))
}

/// Infers yeet (push) type — returns void and requires mutable `jk` / `&jk` array receiver.
pub(crate) fn infer_yeet(
    env: &mut TypeEnv,
    collection: &Expr,
    value: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let col_ty = infer_expr_type(env, collection, errors);
    let val_ty = infer_expr_type(env, value, errors);
    check_yeet_withdraw_mutability(env, collection, col_ty.as_ref(), "yeet", span, errors);

    let elem_ty = match col_ty.as_ref().map(|t| resolve_type_via_aliases(env, t)) {
        Some(HrType::Array(inner)) => Some(*inner),
        Some(HrType::RefMut(pointee, _)) => match resolve_type_via_aliases(env, &pointee) {
            HrType::Array(inner) => Some(*inner),
            _ => None,
        },
        _ => None,
    };

    if let (Some(inner), Some(vt)) = (&elem_ty, &val_ty) {
        if !types_compatible_with_aliases(env, inner, vt) {
            errors.push(type_err(
                format!(
                    "Can't yeet {} into array of {}. Wrong fit! 🧩",
                    fmt_type(vt),
                    fmt_type(inner)
                ),
                Some(*span),
            ));
        } else if let Expr::Ident { name, .. } = collection {
            let resolved_vt = resolve_type_via_aliases(env, vt);
            env.refine_var_type(name, &HrType::Array(Box::new(resolved_vt)));
        }
    }
    Some(HrType::Void)
}

/// Infers withdraw (pop) type and requires mutable `jk` / `&jk` array receiver.
pub(crate) fn infer_withdraw(
    env: &mut TypeEnv,
    collection: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let col_ty = infer_expr_type(env, collection, errors);
    check_yeet_withdraw_mutability(env, collection, col_ty.as_ref(), "withdraw", span, errors);
    match col_ty.map(|t| resolve_type_via_aliases(env, &t))? {
        HrType::Array(inner) => Some(HrType::Option(inner)),
        HrType::RefMut(pointee, _) => match resolve_type_via_aliases(env, &pointee) {
            HrType::Array(inner) => Some(HrType::Option(inner)),
            _ => Some(HrType::Void),
        },
        _ => Some(HrType::Void),
    }
}

fn check_yeet_withdraw_mutability(
    env: &mut TypeEnv,
    collection: &Expr,
    col_ty: Option<&HrType>,
    op_name: &str,
    span: &Span,
    errors: &mut Vec<HrError>,
) {
    let resolved_col = col_ty.map(|t| resolve_type_via_aliases(env, t));
    if matches!(resolved_col, Some(HrType::Ref(..))) {
        errors.push(type_err(
            format!(
                "Cannot `{op_name}` through fr (immutable) reference — pass `&jk` instead 🧊🙅"
            ),
            Some(*span),
        ));
        return;
    }
    if matches!(resolved_col, Some(HrType::RefMut(..))) {
        return;
    }
    match super::eval_place_target_mutability(env, collection) {
        Ok((_, false, label)) if label != "<temporary>" => {
            errors.push(type_err(
                format!(
                    "'{label}' is fr (immutable) — can't `{op_name}` on an immutable array. Declare it with `jk` or pass `&jk` 🧊🙅"
                ),
                Some(*span),
            ));
        }
        Err(super::PlaceMutFailure::SharedRef(label)) => {
            errors.push(type_err(
                format!(
                    "Cannot `{op_name}` through fr (immutable) reference '{label}'. Use `&jk` instead 🧊🙅"
                ),
                Some(*span),
            ));
        }
        _ => {}
    }
}

// ── Helpers ─────────────────────────────────────────────────────

/// Checks whether two types are compatible (same or coercible).
pub fn types_compatible(a: &HrType, b: &HrType) -> bool {
    // Reborrowing: &jk T (RefMut) is compatible where &T (Ref) is expected.
    if a == b || is_jk_to_fr_reborrow(a, b) {
        return true;
    }
    let compat_or_void =
        |x: &HrType, y: &HrType| *x == HrType::Void || *y == HrType::Void || types_compatible(x, y);
    match (a, b) {
        (HrType::Int, HrType::Char) | (HrType::Char, HrType::Int) => true,
        (HrType::Named(na), HrType::Named(nb)) if na == nb => true,
        (HrType::Generic(na, args), HrType::Named(nb))
        | (HrType::Named(nb), HrType::Generic(na, args))
            if na == nb && args.is_empty() =>
        {
            true
        }
        (HrType::Generic(g1, a1), HrType::Generic(g2, a2)) if g1 == g2 => {
            a1.len() == a2.len() && a1.iter().zip(a2).all(|(x, y)| compat_or_void(x, y))
        }
        (HrType::Array(a), HrType::Array(b)) | (HrType::Option(a), HrType::Option(b)) => {
            compat_or_void(a, b)
        }
        (HrType::Result(a1, a2), HrType::Result(b1, b2))
        | (HrType::HashMap(a1, a2), HrType::HashMap(b1, b2)) => {
            compat_or_void(a1, b1) && compat_or_void(a2, b2)
        }
        (HrType::Tuple(t1), HrType::Tuple(t2)) => {
            t1.len() == t2.len() && t1.iter().zip(t2).all(|(x, y)| types_compatible(x, y))
        }
        (HrType::Ref(a, _), HrType::Ref(b, _)) => types_compatible(a, b),
        (HrType::RefMut(a, _), HrType::RefMut(b, _)) => types_equal_invariant(a, b),
        (HrType::Function(pa, ra), HrType::Function(pb, rb)) => {
            pa.len() == pb.len()
                && pa.iter().zip(pb).all(|(x, y)| types_compatible(x, y))
                && compat_or_void(ra, rb)
        }
        _ => false,
    }
}

/// Checks if two types are compatible, resolving aliases through the environment
/// and honoring `aura` (trait) polymorphism (`VgaConsole` satisfies `Canvas`).
pub fn types_compatible_with_aliases(env: &TypeEnv, a: &HrType, b: &HrType) -> bool {
    let resolved_a = resolve_type_via_aliases(env, a);
    let resolved_b = resolve_type_via_aliases(env, b);
    if types_compatible(&resolved_a, &resolved_b) {
        return true;
    }
    match (&resolved_a, &resolved_b) {
        (HrType::Named(aura_name), concrete) if env.lookup_aura(aura_name).is_some() => {
            env.has_aura_impl(&type_to_name(concrete), aura_name)
        }
        (HrType::Ref(ia, _), HrType::Ref(ib, _)) | (HrType::Ref(ia, _), HrType::RefMut(ib, _)) => {
            types_compatible_with_aliases(env, ia, ib)
        }
        (HrType::RefMut(ia, _), HrType::RefMut(ib, _)) => match ia.as_ref() {
            HrType::Named(aura_name) if env.lookup_aura(aura_name).is_some() => {
                env.has_aura_impl(&type_to_name(ib), aura_name)
            }
            _ => types_equal_invariant_with_aliases(env, ia, ib),
        },
        _ => false,
    }
}

/// Returns true if `expected` is `Ref(T)` and `actual` is `RefMut(T)`,
/// indicating a jk-to-fr reborrow (implicit downgrade from exclusive to shared).
pub fn is_jk_to_fr_reborrow(expected: &HrType, actual: &HrType) -> bool {
    matches!(
        (expected, actual),
        (HrType::Ref(inner_a, _), HrType::RefMut(inner_b, _)) if types_compatible(inner_a, inner_b)
    )
}

/// Emits an informational HR note when a jk fling is implicitly downgraded to a fr fling.
pub(crate) fn emit_reborrow_info(context: &str, span: &Span) {
    eprintln!(
        "📋 HR NOTE (line {}): Your exclusive fling has been temporarily downgraded \
         to a shared reference for '{}'. HR notes this in your file.",
        span.line, context
    );
}

/// Returns true if the type is numeric (Int, SizedInt, Float, or Char).
pub fn is_numeric(ty: &HrType) -> bool {
    matches!(
        ty,
        HrType::Int | HrType::SizedInt(_) | HrType::Float | HrType::Char
    )
}

pub use crate::middle::has_plot_armor;

/// Formats a type for display in error messages.
pub fn fmt_type(ty: &HrType) -> &str {
    match ty {
        HrType::Int => "d-_-b",
        HrType::SizedInt(kind) => kind.as_str(),
        HrType::Float => "d-__-b",
        HrType::Bool => "vibes",
        HrType::Str => "$_$",
        HrType::Char => crate::lexer::token::LIT_TYPE_CHAR,
        HrType::Void => crate::lexer::token::LIT_TYPE_VOID,
        HrType::Array(_) => "array",
        HrType::Tuple(_) => "tuple",
        HrType::HashMap(_, _) => "hashmap",
        HrType::Option(_) => "Option",
        HrType::Result(_, _) => "Result",
        HrType::Ref(_, _) => "&ref",
        HrType::RefMut(_, _) => "&jk ref",
        HrType::Named(name) => name.as_str(),
        HrType::Generic(name, _) => name.as_str(),
        HrType::Function(_, _) => "function",
        HrType::SelfType => "me",
    }
}

/// Formats a binary operator for display in diagnostics.
pub(crate) fn fmt_binop(op: BinOp) -> &'static str {
    op.as_str()
}

/// Creates a TypeError with emoji.
pub(crate) fn type_err(message: String, span: Option<Span>) -> HrError {
    HrError::new(ErrorKind::Type, message, span)
}

/// Extracts the span from an expression.
pub(crate) fn expr_span(expr: &Expr) -> Span {
    expr.span()
}

/// Converts a type to a simple name string (for struct/enum lookup).
pub(crate) fn type_to_name(ty: &HrType) -> String {
    match ty {
        HrType::Ref(inner, _) => type_to_name(inner),
        HrType::RefMut(inner, _) => type_to_name(inner),
        HrType::Named(n) => n.clone(),
        HrType::Generic(n, _) => n.clone(),
        HrType::Int => "d-_-b".to_string(),
        HrType::SizedInt(kind) => kind.as_str().to_string(),
        HrType::Float => "d-__-b".to_string(),
        HrType::Bool => "vibes".to_string(),
        HrType::Str => "$_$".to_string(),
        HrType::Char => crate::lexer::token::LIT_TYPE_CHAR.to_string(),
        HrType::Void => crate::lexer::token::LIT_TYPE_VOID.to_string(),
        _ => format!("{ty:?}"),
    }
}

// ── Visibility helpers (R4) ────────────────────────────────────

/// Extracts the module prefix from a qualified name.
/// e.g. "mymod::Foo" -> Some("mymod"), "mymod::inner::Bar" -> Some("mymod::inner"), "Foo" -> None
pub(crate) fn extract_module_prefix(qualified_name: &str) -> Option<String> {
    qualified_name
        .rfind("::")
        .map(|i| qualified_name[..i].to_string())
}

/// Checks if the current module is the same as or a child of the target module.
/// This determines whether access to a private item is allowed.
///
/// Rules:
/// - If defining_module is None (item is top-level): always accessible
/// - If current_module is None and defining_module is Some: denied (outside the module)
/// - If current_module matches defining_module: access is allowed
/// - If current_module is a child of defining_module: access is allowed
pub(crate) fn is_same_or_child_module(
    current_module: Option<&str>,
    defining_module: Option<&str>,
) -> bool {
    match (current_module, defining_module) {
        // No defining module means top-level — always accessible
        (_, None) => true,
        // No current module accessing a module-scoped item — deny
        (None, Some(_)) => false,
        // Same module or current is a child of defining
        (Some(current), Some(defining)) => {
            current == defining || current.starts_with(&format!("{defining}::"))
        }
    }
}

pub(crate) fn infer_side_quest(
    env: &mut TypeEnv,
    body: &[Stmt],
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    env.push_scope();
    let prev_ret = env.return_type().cloned();
    env.set_return_type(None);
    let mut ret_ty: Option<HrType> = None;
    for stmt in body {
        if let Stmt::Return { value, .. } = stmt {
            if let Some(expr) = value {
                if let Some(t) = infer_expr_type(env, expr, errors) {
                    ret_ty = Some(t);
                }
            }
        } else {
            check_stmt(env, stmt, errors);
        }
    }
    if ret_ty.is_none() {
        ret_ty = find_nested_return_type(env, body);
    }
    if ret_ty.is_none() {
        let mut ignore = Vec::new();
        ret_ty = infer_block_type(env, body, &mut ignore);
    }
    env.set_return_type(prev_ret);
    env.pop_scope();
    Some(HrType::Generic(
        "Task".to_string(),
        vec![HrType::or_void(ret_ty)],
    ))
}

pub(crate) fn infer_loot(
    env: &mut TypeEnv,
    handle: &Expr,
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let handle_ty = infer_expr_type(env, handle, errors)?;
    let resolved = resolve_type_via_aliases(env, &handle_ty);
    match resolved {
        HrType::Generic(name, args) if name == "Task" && !args.is_empty() => Some(args[0].clone()),
        other if is_dynamic_type(&other) => Some(other),
        other if is_type_variable(env, &other) => Some(HrType::Void),
        other => {
            errors.push(type_err(
                format!(
                    "`loot` expects a `Task[T]` handle from `side_quest`, got {}. 🧵",
                    fmt_type(&other)
                ),
                Some(*span),
            ));
            None
        }
    }
}

pub(crate) fn find_nested_return_type(env: &mut TypeEnv, stmts: &[Stmt]) -> Option<HrType> {
    let mut ignore = Vec::new();
    for stmt in stmts {
        let found = match stmt {
            Stmt::Return {
                value: Some(expr), ..
            } => infer_expr_type(env, expr, &mut ignore),
            Stmt::If {
                then_body,
                else_if_clauses,
                else_body,
                ..
            } => find_nested_return_type(env, then_body)
                .or_else(|| {
                    else_if_clauses
                        .iter()
                        .find_map(|(_, b)| find_nested_return_type(env, b))
                })
                .or_else(|| {
                    else_body
                        .as_deref()
                        .and_then(|eb| find_nested_return_type(env, eb))
                }),
            Stmt::Block { stmts: inner, .. }
            | Stmt::While { body: inner, .. }
            | Stmt::For { body: inner, .. }
            | Stmt::Loop { body: inner, .. } => find_nested_return_type(env, inner),
            Stmt::Match { arms, .. } => arms
                .iter()
                .find_map(|arm| find_nested_return_type(env, &arm.body)),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Infers the type of an enum variant constructor call, including generic `mood` specialization.
pub(crate) fn infer_enum_variant_call(
    env: &mut TypeEnv,
    func_name: &str,
    args: &[Expr],
    span: &Span,
    errors: &mut Vec<HrError>,
) -> Option<HrType> {
    let (enum_name, variant_fields) = if func_name.contains("::") {
        let parts: Vec<&str> = func_name.split("::").collect();
        if parts.len() >= 2 {
            let enum_name = parts[..parts.len() - 1].join("::");
            let variant_name = parts[parts.len() - 1];
            let variants = env.lookup_enum(&enum_name)?;
            let idx = variants
                .iter()
                .position(|(vname, _)| vname == variant_name)?;
            (enum_name, variants[idx].1.clone())
        } else {
            return None;
        }
    } else {
        let enum_name = env.find_enum_by_variant(func_name)?;
        let variants = env.lookup_enum(&enum_name)?;
        let idx = variants.iter().position(|(vname, _)| vname == func_name)?;
        (enum_name, variants[idx].1.clone())
    };

    if args.len() != variant_fields.len() {
        errors.push(type_err(
            format!(
                "Variant '{}::{}' expects {} arguments, but {} were provided. Wrong payload! 📦",
                enum_name,
                match func_name.split("::").last() {
                    Some(short) => short,
                    None => func_name,
                },
                variant_fields.len(),
                args.len()
            ),
            Some(*span),
        ));
    }

    let type_params = env
        .lookup_enum_type_params(&enum_name)
        .cloned()
        .unwrap_or_else(Vec::new);
    let mut type_subst: Vec<(String, HrType)> = Vec::new();

    for (i, arg) in args.iter().enumerate() {
        if let Some(expected_ty) = variant_fields.get(i) {
            if let Some(arg_ty) = infer_expr_type(env, arg, errors) {
                if let HrType::Named(ref tname) = expected_ty {
                    if type_params.contains(tname) {
                        if let Some((_, prev_ty)) = type_subst.iter().find(|(n, _)| n == tname) {
                            if !types_compatible(prev_ty, &arg_ty) {
                                errors.push(type_err(
                                    format!(
                                        "Enum '{enum_name}' type param {tname} can't be both {} and {}. 🎯",
                                        fmt_type(prev_ty),
                                        fmt_type(&arg_ty)
                                    ),
                                    Some(*span),
                                ));
                            }
                        } else {
                            type_subst.push((tname.clone(), arg_ty));
                        }
                        continue;
                    }
                }
                if let Err(false) = super::ops_check::check_expr_assignable_to(
                    env,
                    expected_ty,
                    arg,
                    &arg_ty,
                    span,
                    errors,
                ) {
                    errors.push(type_err(
                        format!(
                            "Variant argument {} expected type {}, got {}. Wrong vibe! 🔄",
                            i + 1,
                            fmt_type(expected_ty),
                            fmt_type(&arg_ty)
                        ),
                        Some(*span),
                    ));
                }
            }
        }
    }

    if !type_params.is_empty() {
        let gargs: Vec<HrType> = type_params
            .iter()
            .map(|tp| {
                type_subst
                    .iter()
                    .find(|(n, _)| n == tp)
                    .map_or(HrType::Void, |(_, ty)| ty.clone())
            })
            .collect();
        return Some(patterns::qualify_module_type(
            env,
            &HrType::Generic(enum_name, gargs),
            env.current_module_or_empty(),
        ));
    }

    Some(patterns::qualify_module_type(
        env,
        &HrType::Named(enum_name),
        env.current_module_or_empty(),
    ))
}
