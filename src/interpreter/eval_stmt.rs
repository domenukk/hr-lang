use super::*;

pub(crate) fn eval_stmt(env: &mut Env, stmt: &Stmt) -> EvalResult {
    env.step_count = env.step_count.saturating_add(1);
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            is_mutable,
            ..
        } => {
            if let Some(decl_ty @ HrType::SizedInt(_)) = ty {
                let raw = eval_expr(env, value)?;
                env.define(name, raw.coerce_for_type(decl_ty), *is_mutable, false);
                Ok(Value::Void)
            } else {
                eval_var_decl(env, name, value, *is_mutable)
            }
        }
        Stmt::Destructure {
            pattern,
            ty,
            value,
            is_mutable,
            span,
        } => {
            let mut last = Value::Void;
            for s in crate::middle::lower_destructure_stmt(pattern, ty, value, *is_mutable, *span) {
                last = eval_stmt(env, &s)?;
            }
            Ok(last)
        }
        Stmt::ConstDecl {
            name, ty, value, ..
        } => {
            if matches!(ty, HrType::SizedInt(_)) {
                let raw = eval_expr(env, value)?;
                env.define(name, raw.coerce_for_type(ty), false, true);
                Ok(Value::Void)
            } else {
                eval_const_decl(env, name, value)
            }
        }
        Stmt::ExprStmt { expr, .. } => eval_expr(env, expr),
        Stmt::Print { expr, .. } => eval_print(env, expr, false),
        Stmt::PrintErr { expr, .. } => eval_print(env, expr, true),
        Stmt::ReadIn { target, span } => eval_read_in(env, target, *span),
        Stmt::Assignment {
            target,
            value,
            span,
        } => eval_assignment(env, target, value, *span),
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => eval_if(env, condition, then_body, else_if_clauses, else_body),
        Stmt::While {
            condition, body, ..
        } => eval_while(env, condition, body),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => eval_for(env, variable, iterable, body),
        Stmt::Loop { body, .. } => eval_loop(env, body),
        Stmt::Break { value, .. } => eval_break(env, value),
        Stmt::Continue { .. } => Err(EvalError::Signal(Signal::Continue)),
        Stmt::Return { value, .. } => eval_return(env, value),
        Stmt::Block { stmts, .. } => eval_block(env, stmts),
        Stmt::Match {
            scrutinee,
            arms,
            span,
        } => eval_match(env, scrutinee, arms, *span),
        Stmt::Ghosted { name, .. } => {
            env.ghost_stan(name);
            Ok(Value::Void)
        }
    }
}

#[inline(always)]
pub(crate) fn compute_tracked_ref_origin(
    env: &Env,
    value_expr: &Expr,
    val: &Value,
) -> Option<(String, usize)> {
    if !Env::value_contains_ref(val) {
        return None;
    }
    match val {
        Value::Ref(RefTarget::Place {
            scope_depth, root, ..
        })
        | Value::RefMut(RefTarget::Place {
            scope_depth, root, ..
        }) => Some((root.clone(), *scope_depth)),
        _ => extract_ref_target_name(value_expr).and_then(|referent_name| {
            env.find_var_scope_depth(&referent_name)
                .map(|depth| (referent_name, depth))
        }),
    }
}

pub(crate) fn eval_var_decl(
    env: &mut Env,
    name: &str,
    value: &Expr,
    is_mutable: bool,
) -> EvalResult {
    if let Some(iv) = try_eval_int_expr(env, value) {
        env.define(name, Value::Int(iv), is_mutable, false);
        return Ok(Value::Void);
    }
    let val = eval_expr(env, value)?;
    let tracked_origin = compute_tracked_ref_origin(env, value, &val);
    env.ghost_moved_crashout_var(value);
    env.define(name, val, is_mutable, false);
    if let Some((referent_name, referent_scope)) = tracked_origin {
        env.track_ref_origin(name, &referent_name, referent_scope);
    }
    Ok(Value::Void)
}

/// Extracts the name of the variable being referenced from a `&ident` or `&jk ident` expression.
/// Returns `None` if the expression is not a reference to a simple identifier.
pub(crate) fn extract_ref_target_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ref { value, .. } | Expr::RefMut { value, .. } => {
            if let Expr::Ident { name, .. } = value.as_ref() {
                Some(name.clone())
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(crate) fn eval_const_decl(env: &mut Env, name: &str, value: &Expr) -> EvalResult {
    let val = eval_expr(env, value)?;
    env.ghost_moved_crashout_var(value);
    env.define(name, val, false, true);
    Ok(Value::Void)
}

/// Formats a value for display, resolving references from the environment when available.
pub(crate) fn format_val(env: &Env, val: &Value) -> String {
    match val {
        Value::Str(s) => s.clone(),
        Value::Int(n) => n.to_string(),
        Value::Bool(b) => {
            if *b {
                "love".to_string()
            } else {
                "nah".to_string()
            }
        }
        Value::Ref(target) => match resolve_target_read(env, target, dummy_span()) {
            Ok(resolved) => format!("&{}", format_val(env, &resolved)),
            Err(_read_err) => format!("{val}"),
        },
        Value::RefMut(target) => match resolve_target_read(env, target, dummy_span()) {
            Ok(resolved) => format!("&jk {}", format_val(env, &resolved)),
            Err(_read_err) => format!("{val}"),
        },
        Value::Struct { name, fields } => {
            let mut sorted: Vec<(&String, &Value)> = fields.iter().collect();
            sorted.sort_by_key(|(k, _)| k.as_str());
            let mut out = format!("{name} {{| ");
            for (i, (k, v)) in sorted.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(k);
                out.push_str(": ");
                out.push_str(&format_val(env, v));
            }
            out.push_str(" |}");
            out
        }
        Value::Tuple(elems) => {
            let parts: Vec<String> = elems.iter().map(|e| format_val(env, e)).collect();
            format!("({})", parts.join(", "))
        }
        _ => format!("{val}"),
    }
}

pub(crate) fn eval_print(env: &mut Env, expr: &Expr, is_stderr: bool) -> EvalResult {
    let val = eval_expr(env, expr)?;
    let s = match val {
        Value::Str(s) => s,
        other => format_val(env, &other),
    };
    if is_stderr {
        eprintln!("{s}");
    } else {
        println!("{s}");
    }
    env.record_output(s);
    Ok(Value::Void)
}

pub(crate) fn eval_read_in(env: &mut Env, target: &str, span: Span) -> EvalResult {
    let mut input = String::new();
    std::io::stdin().read_line(&mut input).map_err(|e| {
        EvalError::single_error(HrError::new(
            ErrorKind::Io,
            format!("📁 Failed to read stdin: {e}"),
            Some(span),
        ))
    })?;
    let trimmed = input.trim_end_matches(['\r', '\n']).to_string();
    if env.get(target).is_some() {
        env.set(target, Value::Str(trimmed), span)?;
    } else {
        env.define(target, Value::Str(trimmed), true, false);
    }
    Ok(Value::Void)
}

pub(crate) fn eval_assignment(
    env: &mut Env,
    target: &Expr,
    value: &Expr,
    span: Span,
) -> EvalResult {
    if let Some(fast_res) = try_eval_fast_assignment(env, target, value, span) {
        return fast_res;
    }

    let val = eval_expr(env, value)?;
    match target {
        Expr::Ident { name, .. } => {
            if let Some(Value::SizedInt { kind, .. }) = env.get(name) {
                let coerced = val.coerce_for_type(&HrType::SizedInt(*kind));
                env.set(name, coerced, span)?;
                return Ok(Value::Void);
            }
            if let Value::Int(n) = val {
                if let Some(res) = env.try_set_int_in_place(name, n, span) {
                    res?;
                    return Ok(Value::Void);
                }
            }
            let tracked_origin = compute_tracked_ref_origin(env, value, &val);
            if !matches!(value, Expr::Ident { name: src_name, .. } if src_name == name) {
                env.ghost_moved_crashout_var(value);
            }
            env.set(name, val, span)?;
            if let Some((referent_name, referent_scope)) = tracked_origin {
                env.track_ref_origin(name, &referent_name, referent_scope);
            }
            Ok(Value::Void)
        }
        Expr::SelfRef { .. } => {
            let name = if env.get("self").is_some() {
                "self"
            } else {
                "me"
            };
            if !matches!(value, Expr::SelfRef { .. })
                && !matches!(value, Expr::Ident { name: src_name, .. } if src_name == name)
            {
                env.ghost_moved_crashout_var(value);
            }
            env.set(name, val, span)?;
            Ok(Value::Void)
        }
        Expr::Deref {
            value: ref_expr,
            span: deref_span,
        } => {
            let ref_val = eval_expr(env, ref_expr)?;
            match ref_val {
                Value::RefMut(ref target) => {
                    resolve_target_write(env, target, val, *deref_span)?;
                    env.ghost_moved_crashout_var(value);
                    Ok(Value::Void)
                }
                Value::Ref(_) => Err(runtime_err_eval(
                    "💥 Cannot mutate through an immutable reference (&). Commit to jk fling (&jk)! 🧊",
                    *deref_span,
                )),
                _ => Err(runtime_err_eval(
                    "💥 Cannot dereference a non-reference value. 🎯",
                    *deref_span,
                )),
            }
        }
        Expr::FieldAccess { object, field, .. } => {
            eval_field_assign(env, object, field, val, span)?;
            env.ghost_moved_crashout_var(value);
            Ok(Value::Void)
        }
        Expr::Index { object, index, .. } => {
            eval_index_assign(env, object, index, val, span)?;
            env.ghost_moved_crashout_var(value);
            Ok(Value::Void)
        }
        _ => Err(runtime_err_eval(
            "💥 Invalid assignment target. Pick something you can actually change! 🎯",
            span,
        )),
    }
}

pub(crate) fn eval_if(
    env: &mut Env,
    condition: &Expr,
    then_body: &[Stmt],
    else_if_clauses: &[(Expr, Vec<Stmt>)],
    else_body: &Option<Vec<Stmt>>,
) -> EvalResult {
    let discard = else_body.is_none();
    if eval_cond(env, condition)? {
        return if discard {
            eval_block_discard(env, then_body)
        } else {
            eval_block(env, then_body)
        };
    }
    for (cond_expr, body) in else_if_clauses {
        if eval_cond(env, cond_expr)? {
            return if discard {
                eval_block_discard(env, body)
            } else {
                eval_block(env, body)
            };
        }
    }
    if let Some(else_stmts) = else_body {
        return eval_block(env, else_stmts);
    }
    Ok(Value::Void)
}

pub(crate) fn eval_while(env: &mut Env, condition: &Expr, body: &[Stmt]) -> EvalResult {
    if let Some(fast_res) = fast_int::try_run_tight_int_while(env, condition, body) {
        return fast_res;
    }
    let declares_vars = block_declares_vars(body);
    loop {
        if !eval_cond(env, condition)? {
            break;
        }
        let step_err = if declares_vars {
            eval_block_discard_with_scope(env, body).err()
        } else {
            eval_block_discard_no_scope(env, body).err()
        };
        if let Some(err) = step_err {
            match err {
                EvalError::Signal(Signal::Break(v)) => return Ok(v.unwrap_or_else(|| Value::Void)),
                EvalError::Signal(Signal::Continue) => continue,
                EvalError::Signal(Signal::Return(v)) => {
                    return Err(EvalError::Signal(Signal::Return(v)));
                }
                other => return Err(other),
            }
        }
    }
    Ok(Value::Void)
}

#[inline(always)]
pub(crate) fn eval_for_step(
    env: &mut Env,
    variable: &str,
    item: Value,
    body: &[Stmt],
    reuse_scope: bool,
) -> Result<Option<Value>, EvalError> {
    if reuse_scope {
        env.reset_for_loop_scope(item);
        match eval_block_discard_no_scope(env, body) {
            Ok(()) => Ok(None),
            Err(EvalError::Signal(sig)) => match sig {
                Signal::Break(v) => Ok(Some(v.unwrap_or_else(|| Value::Void))),
                Signal::Continue => Ok(None),
                Signal::Return(v) => Err(EvalError::Signal(Signal::Return(v))),
            },
            Err(e) => Err(e),
        }
    } else {
        env.push_scope();
        env.define(variable, item, false, false);
        let res = eval_block_discard_no_scope(env, body);
        let scope_bindings = env.pop_scope();
        run_crashout_handlers(env, scope_bindings);
        match res {
            Ok(()) => Ok(None),
            Err(EvalError::Signal(sig)) => match sig {
                Signal::Break(v) => Ok(Some(v.unwrap_or_else(|| Value::Void))),
                Signal::Continue => Ok(None),
                Signal::Return(v) => Err(EvalError::Signal(Signal::Return(v))),
            },
            Err(e) => Err(e),
        }
    }
}

pub(crate) fn eval_for(
    env: &mut Env,
    variable: &str,
    iterable: &Expr,
    body: &[Stmt],
) -> EvalResult {
    let reuse_scope = !env.has_crashout_impls();
    if let Expr::Range { start, end, .. } | Expr::RangeInclusive { start, end, .. } = iterable {
        let inclusive = matches!(iterable, Expr::RangeInclusive { .. });
        let (Value::Int(s_int), Value::Int(e_int)) = (eval_expr(env, start)?, eval_expr(env, end)?)
        else {
            return Err(runtime_err_eval(
                "💥 Range bounds must be d-_-bs (integers). Can't range over vibes! 🔢",
                dummy_span(),
            ));
        };
        let body_declares_vars = block_declares_vars(body);
        if reuse_scope {
            if !body_declares_vars {
                if let Some(fast_res) =
                    fast_int::try_run_fast_range_for(env, variable, s_int, e_int, inclusive, body)
                {
                    return fast_res;
                }
            }
            if let Some(fast_res) =
                fast_int::try_run_tight_int_for(env, variable, s_int, e_int, inclusive, body)
            {
                return fast_res;
            }
        }
        if reuse_scope {
            env.push_scope();
            env.define(variable, Value::Void, false, false);
        }
        let mut loop_res = Ok(Value::Void);
        let fast_body = reuse_scope && !body_declares_vars;
        let mut step_index = |i: i64| -> bool {
            if fast_body {
                env.set_for_loop_int_fast(i);
                match eval_block_discard_no_scope(env, body) {
                    Ok(()) | Err(EvalError::Signal(Signal::Continue)) => true,
                    Err(EvalError::Signal(Signal::Break(v))) => {
                        loop_res = Ok(v.unwrap_or_else(|| Value::Void));
                        false
                    }
                    Err(other) => {
                        loop_res = Err(other);
                        false
                    }
                }
            } else {
                match eval_for_step(env, variable, Value::Int(i), body, reuse_scope) {
                    Ok(None) => true,
                    Ok(Some(break_val)) => {
                        loop_res = Ok(break_val);
                        false
                    }
                    Err(e) => {
                        loop_res = Err(e);
                        false
                    }
                }
            }
        };
        if inclusive {
            for i in s_int..=e_int {
                if !step_index(i) {
                    break;
                }
            }
        } else {
            for i in s_int..e_int {
                if !step_index(i) {
                    break;
                }
            }
        }
        if reuse_scope {
            env.pop_and_recycle_scope_fast();
        }
        return loop_res;
    }
    let iter_val = eval_expr(env, iterable)?;
    let items = value_to_iterable(iter_val, dummy_span())?;
    if reuse_scope {
        env.push_scope();
        env.define(variable, Value::Void, false, false);
    }
    let mut loop_res = Ok(Value::Void);
    for item in items {
        match eval_for_step(env, variable, item, body, reuse_scope) {
            Ok(Some(break_val)) => {
                loop_res = Ok(break_val);
                break;
            }
            Ok(None) => {}
            Err(e) => {
                loop_res = Err(e);
                break;
            }
        }
    }
    if reuse_scope {
        let scope_bindings = env.pop_scope();
        run_crashout_handlers(env, scope_bindings);
    }
    loop_res
}

#[inline(always)]
pub(crate) fn block_declares_vars(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| {
        matches!(
            s,
            Stmt::VarDecl { .. }
                | Stmt::Destructure { .. }
                | Stmt::ConstDecl { .. }
                | Stmt::ReadIn { .. }
        )
    })
}

#[inline(always)]
pub(crate) fn eval_block(env: &mut Env, stmts: &[Stmt]) -> EvalResult {
    if stmts.len() == 1
        && !matches!(
            stmts[0],
            Stmt::VarDecl { .. }
                | Stmt::Destructure { .. }
                | Stmt::ConstDecl { .. }
                | Stmt::ReadIn { .. }
        )
    {
        let val = eval_stmt(env, &stmts[0])?;
        if let Stmt::ExprStmt { expr, .. } = &stmts[0] {
            env.ghost_moved_crashout_var(expr);
        }
        return Ok(val);
    }
    if !block_declares_vars(stmts) {
        return eval_block_no_scope(env, stmts);
    }
    eval_block_with_scope(env, stmts)
}

pub(crate) fn eval_block_with_scope(env: &mut Env, stmts: &[Stmt]) -> EvalResult {
    env.push_scope();
    let result = eval_block_no_scope(env, stmts);

    let current_depth = env.scope_depth();
    let dangles = env.find_dangling_refs(current_depth);
    if !dangles.is_empty() {
        let (holder, referent) = &dangles[0];
        let scope_bindings = env.pop_scope();
        run_crashout_handlers(env, scope_bindings);
        return Err(runtime_err_eval(
            &format!(
                "💥 Tenure violation! Variable '{}' holds a reference to '{}' \
                 which is going out of scope. This employee's contract has expired \
                 — stop trying to reach them! 📋🚫",
                holder, referent
            ),
            dummy_span(),
        ));
    }

    let scope_bindings = env.pop_scope();
    run_crashout_handlers(env, scope_bindings);
    result
}

pub(crate) fn eval_block_discard(env: &mut Env, stmts: &[Stmt]) -> EvalResult {
    if !block_declares_vars(stmts) {
        eval_block_discard_no_scope(env, stmts)?;
        return Ok(Value::Void);
    }
    eval_block_discard_with_scope(env, stmts)?;
    Ok(Value::Void)
}

pub(crate) fn eval_block_discard_with_scope(
    env: &mut Env,
    stmts: &[Stmt],
) -> Result<(), EvalError> {
    env.push_scope();
    let result = eval_block_discard_no_scope(env, stmts);

    let current_depth = env.scope_depth();
    let dangles = env.find_dangling_refs(current_depth);
    if !dangles.is_empty() {
        let (holder, referent) = &dangles[0];
        let scope_bindings = env.pop_scope();
        run_crashout_handlers(env, scope_bindings);
        return Err(runtime_err_eval(
            &format!(
                "💥 Tenure violation! Variable '{}' holds a reference to '{}' \
                 which is going out of scope. This employee's contract has expired \
                 — stop trying to reach them! 📋🚫",
                holder, referent
            ),
            dummy_span(),
        ));
    }

    let scope_bindings = env.pop_scope();
    run_crashout_handlers(env, scope_bindings);
    result
}

pub(crate) fn eval_discarded_stmt(env: &mut Env, stmt: &Stmt) -> Result<(), EvalError> {
    match stmt {
        Stmt::Block { stmts, .. } => {
            eval_block_discard(env, stmts)?;
        }
        Stmt::If {
            condition,
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            if eval_cond(env, condition)? {
                eval_block_discard(env, then_body)?;
            } else {
                let mut matched = false;
                for (cond_expr, body) in else_if_clauses {
                    if eval_cond(env, cond_expr)? {
                        eval_block_discard(env, body)?;
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    if let Some(else_stmts) = else_body {
                        eval_block_discard(env, else_stmts)?;
                    }
                }
            }
        }
        Stmt::Match {
            scrutinee,
            arms,
            span,
        } => {
            eval_match_discard(env, scrutinee, arms, *span)?;
        }
        Stmt::ExprStmt { expr, .. } => {
            let val = eval_expr(env, expr)?;
            if crate::middle::expr_produces_discardable_rvalue(expr)
                || matches!(expr, Expr::TryPropagate { .. })
            {
                run_crashout_value(env, &val);
            }
        }
        other => {
            eval_stmt(env, other)?;
        }
    }
    Ok(())
}

fn eval_match_discard(
    env: &mut Env,
    scrutinee: &Expr,
    arms: &[MatchArm],
    span: Span,
) -> Result<(), EvalError> {
    let val = eval_expr(env, scrutinee)?;
    for arm in arms {
        if let Some(bindings) = match_pattern(&val, &arm.pattern) {
            env.push_scope();
            for (name, bound_val) in bindings {
                env.define(&name, bound_val, false, false);
            }
            let result = eval_block_discard_no_scope(env, &arm.body);
            let scope_bindings = env.pop_scope();
            run_crashout_handlers(env, scope_bindings);
            return result;
        }
    }
    Err(runtime_err_eval(
        "💥 vibe_check: No matching pattern found. Your code applied to every position and got rejected by all of them. Maybe update your resume? 💔",
        span,
    ))
}

pub(crate) fn eval_block_no_scope(env: &mut Env, stmts: &[Stmt]) -> EvalResult {
    let Some((last_stmt, prefix)) = stmts.split_last() else {
        return Ok(Value::Void);
    };
    for stmt in prefix {
        eval_discarded_stmt(env, stmt)?;
    }
    let val = eval_stmt(env, last_stmt)?;
    if let Stmt::ExprStmt { expr, .. } = last_stmt {
        env.ghost_moved_crashout_var(expr);
    }
    Ok(val)
}

#[inline(always)]
pub(crate) fn eval_block_discard_no_scope(env: &mut Env, stmts: &[Stmt]) -> Result<(), EvalError> {
    for stmt in stmts {
        eval_discarded_stmt(env, stmt)?;
    }
    Ok(())
}

pub(crate) fn eval_match(
    env: &mut Env,
    scrutinee: &Expr,
    arms: &[MatchArm],
    span: Span,
) -> EvalResult {
    let val = eval_expr(env, scrutinee)?;
    for arm in arms {
        if let Some(bindings) = match_pattern(&val, &arm.pattern) {
            env.push_scope();
            for (name, bound_val) in bindings {
                env.define(&name, bound_val, false, false);
            }
            let result = eval_block_no_scope(env, &arm.body);
            let scope_bindings = env.pop_scope();
            run_crashout_handlers(env, scope_bindings);
            return result;
        }
    }
    Err(runtime_err_eval(
        "💥 vibe_check: No matching pattern found. Your code applied to every position and got rejected by all of them. Maybe update your resume? 💔",
        span,
    ))
}
