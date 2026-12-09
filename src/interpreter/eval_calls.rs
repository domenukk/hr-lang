use super::*;

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
#[cfg_attr(not(debug_assertions), inline(always))]
fn ensure_warm_jit_int_ic(env: &mut Env, func_name: &str, arity: usize) -> bool {
    if env.current_module().is_some() {
        return false;
    }
    if env
        .warm_jit_ic
        .as_ref()
        .is_some_and(|ic| ic.arity == arity && ic.name.as_ref() == func_name)
    {
        return true;
    }
    if func_name.contains("::") {
        return false;
    }
    let Some(callable) = ACTIVE_JIT.with(|slot| {
        let guard = match slot.try_borrow() {
            Ok(g) => g,
            Err(_borrowed) => return None,
        };
        guard.as_ref()?.cache.get_int_callable(func_name, arity)
    }) else {
        return false;
    };
    env.warm_jit_ic = Some(env::scope::WarmJitIc {
        name: Box::from(func_name),
        arity,
        callable,
    });
    true
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
#[inline(always)]
pub(crate) fn lookup_warm_jit_int_callable(
    env: &mut Env,
    func_name: &str,
    arity: usize,
) -> Option<crate::jit::JitCallable> {
    if !ensure_warm_jit_int_ic(env, func_name, arity) {
        return None;
    }
    env.warm_jit_ic.as_ref().map(|ic| ic.callable.clone())
}

#[cfg(any(feature = "codegen", feature = "cit-jit"))]
#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn try_warm_jit_call_int_raw(
    env: &mut Env,
    func_name: &str,
    args: &[Expr],
) -> Option<EvalResult> {
    let mut int_buf = [0i64; 8];
    if args.len() > int_buf.len()
        || env.has_callable_vars_flag()
        || env.has_slob_states()
        || !env.can_push_call_fast()
        || !ensure_warm_jit_int_ic(env, func_name, args.len())
    {
        return None;
    }
    for (slot, arg_expr) in int_buf.iter_mut().zip(args.iter()) {
        *slot = try_eval_int_expr(env, arg_expr)?;
    }
    let ic = env.warm_jit_ic.as_ref()?;
    Some(
        ic.callable
            .call_int_raw(&int_buf[..args.len()])
            .map(Value::Int)
            .map_err(EvalError::from_errors),
    )
}

pub(crate) fn eval_call(
    env: &mut Env,
    callee: &Expr,
    args: &[Expr],
    labels: &[Option<String>],
    span: Span,
) -> EvalResult {
    // Check for path-based calls (module::func or stdlib::func)
    if let Expr::PathExpr { segments, .. } = callee {
        let full_name = segments.join("::");
        // Try user-defined module function first
        if let Some(func_val) = env.get_function(&full_name).cloned() {
            // R4: Check function visibility
            if let Some(false) = env.is_function_public(&full_name) {
                let defining_module = full_name.rfind("::").map(|i| &full_name[..i]);
                if !is_same_or_child_module_rt(env.current_module(), defining_module) {
                    return Err(runtime_err_eval(
                        &format!(
                            "💥 Function '{}' is private. \
                             You don't have the clearance for that! 🔒",
                            full_name
                        ),
                        span,
                    ));
                }
            }
            let arg_vals: Vec<Value> = args
                .iter()
                .map(|a| eval_expr(env, a))
                .collect::<Result<_, _>>()?;
            if env.has_crashout_impls() {
                for a in args {
                    env.ghost_moved_crashout_var(a);
                }
            }
            let reordered = reorder_kwargs(&func_val, arg_vals, labels, span)?;
            return call_value_kwargs(env, &func_val, &reordered, span);
        }
        if let Some((enum_name, variant, arity)) = env.find_enum_variant(segments) {
            let arg_vals: Vec<Value> = args
                .iter()
                .map(|a| eval_expr(env, a))
                .collect::<Result<_, _>>()?;
            if arg_vals.len() != arity {
                return Err(runtime_err_eval(
                    &format!(
                        "💥 Enum variant '{enum_name}::{variant}' expects {arity} argument(s), got {}. 📋",
                        arg_vals.len()
                    ),
                    span,
                ));
            }
            if env.has_crashout_impls() {
                for a in args {
                    env.ghost_moved_crashout_var(a);
                }
            }
            return Ok(Value::new_enum(enum_name, variant, arg_vals));
        }
        // Check associated static methods on structs/enums (`HttpResponse's new ... //`)
        if segments.len() >= 2 {
            let type_name = segments[..segments.len() - 1].join("::");
            let method_name = &segments[segments.len() - 1];
            if let Some(method_val) = env.get_method(&type_name, method_name).cloned() {
                let arg_vals: Vec<Value> = args
                    .iter()
                    .map(|a| eval_expr(env, a))
                    .collect::<Result<_, _>>()?;
                if env.has_crashout_impls() {
                    for a in args {
                        env.ghost_moved_crashout_var(a);
                    }
                }
                let reordered = reorder_kwargs(&method_val, arg_vals, labels, span)?;
                return call_value_kwargs(env, &method_val, &reordered, span);
            }
        }
        // Fall back to stdlib
        return eval_stdlib_call(env, segments, args, span);
    }
    let func_name = match callee {
        Expr::Ident { name, .. } => name.as_str(),
        _ => "",
    };
    let jit_active = env.jit_active;
    let positional = labels.iter().all(Option::is_none);
    #[cfg(any(feature = "codegen", feature = "cit-jit"))]
    if jit_active && !func_name.is_empty() && args.len() <= 8 && positional {
        if let Some(jit_res) = try_warm_jit_call_int_raw(env, func_name, args) {
            return jit_res;
        }
    }
    if !func_name.is_empty() && positional && args.len() <= fast_int::MAX_FAST_ARGS {
        if let Some(fn_arc) = env.get_global_fn_cached(func_name) {
            if let Some(ir) = fn_arc.fast_int_ir() {
                if usize::from(ir.num_params) == args.len()
                    && (!jit_active || should_run_fast_int_under_jit(env, func_name))
                {
                    if args.len() == 1 {
                        if let Some(a0) = try_eval_int_expr(env, &args[0]) {
                            return fast_int::exec_int_fn_1(env, ir, a0, span).map(Value::Int);
                        }
                    } else {
                        let mut int_args = [0i64; fast_int::MAX_FAST_ARGS];
                        let mut all_int = true;
                        for (dst, a_expr) in int_args.iter_mut().zip(args.iter()) {
                            if let Some(v) = try_eval_int_expr(env, a_expr) {
                                *dst = v;
                            } else {
                                all_int = false;
                                break;
                            }
                        }
                        if all_int {
                            return fast_int::exec_int_fn(env, ir, &int_args[..args.len()], span)
                                .map(Value::Int);
                        }
                    }
                }
            }
            return eval_positional_fn_call(env, &fn_arc, args, jit_active, span);
        }
    }
    let func_val = if func_name.is_empty() {
        eval_expr(env, callee)?
    } else if let Some(fv) = env.get_function(func_name).cloned() {
        fv
    } else {
        // Check unqualified enum variant constructor or Rust bridge before giving up
        let arg_vals: Vec<Value> = args
            .iter()
            .map(|a| eval_expr(env, a))
            .collect::<Result<_, _>>()?;
        if let Some((enum_name, variant, arity)) = env.find_enum_variant(&[func_name.to_string()]) {
            if arg_vals.len() != arity {
                return Err(runtime_err_eval(
                    &format!(
                        "💥 Enum variant '{enum_name}::{variant}' expects {arity} argument(s), got {}. 📋",
                        arg_vals.len()
                    ),
                    span,
                ));
            }
            if env.has_crashout_impls() {
                for a in args {
                    env.ghost_moved_crashout_var(a);
                }
            }
            return Ok(Value::new_enum(enum_name, variant, arg_vals));
        }
        if let Some(bridge_result) = env
            .call_local_bridge_fn(func_name, arg_vals.clone())
            .or_else(|| crate::stdlib::rust_bridge::call(func_name, arg_vals))
        {
            return bridge_result.map_err(|e| EvalError::single_error(runtime_err(e, span)));
        }
        return Err(EvalError::single_error(runtime_err(
            format!("💥 Function '{func_name}' not found. HR has no record of this employee. Are you sure they weren't laid off? 🤷"),
            span,
        )));
    };
    // Fast path: positional calls with 0..=8 args avoid heap-allocating Vec<Value>.
    if args.len() <= fast_int::MAX_FAST_ARGS && positional {
        return eval_positional_value_call(env, &func_val, args, jit_active, span);
    }
    let arg_vals: Vec<Value> = args
        .iter()
        .map(|a| eval_expr(env, a))
        .collect::<Result<_, _>>()?;
    if env.has_crashout_impls() {
        for a in args {
            env.ghost_moved_crashout_var(a);
        }
    }
    let reordered = reorder_kwargs(&func_val, arg_vals, labels, span)?;
    call_value_kwargs(env, &func_val, &reordered, span)
}

#[inline]
fn eval_positional_fn_call(
    env: &mut Env,
    f: &value::FunctionValue,
    args: &[Expr],
    jit_active: bool,
    span: Span,
) -> EvalResult {
    match args.len() {
        0 => call_fn_inner(env, f, &[], None, jit_active, span),
        1 => {
            let a0 = if let Some(iv) = try_eval_int_expr(env, &args[0]) {
                Value::Int(iv)
            } else {
                let v = eval_expr(env, &args[0])?;
                if env.has_crashout_impls() && value_may_contain_crashout(&v) {
                    env.ghost_moved_crashout_var(&args[0]);
                }
                v
            };
            call_fn_inner(env, f, std::slice::from_ref(&a0), None, jit_active, span)
        }
        2 => {
            let a0 = if let Some(iv) = try_eval_int_expr(env, &args[0]) {
                Value::Int(iv)
            } else {
                eval_expr(env, &args[0])?
            };
            let a1 = if let Some(iv) = try_eval_int_expr(env, &args[1]) {
                Value::Int(iv)
            } else {
                eval_expr(env, &args[1])?
            };
            if env.has_crashout_impls() {
                if value_may_contain_crashout(&a0) {
                    env.ghost_moved_crashout_var(&args[0]);
                }
                if value_may_contain_crashout(&a1) {
                    env.ghost_moved_crashout_var(&args[1]);
                }
            }
            let buf = [a0, a1];
            call_fn_inner(env, f, &buf, None, jit_active, span)
        }
        _ => {
            let mut stack_args = [const { Value::Void }; fast_int::MAX_FAST_ARGS];
            for (slot, arg_expr) in stack_args.iter_mut().zip(args.iter()) {
                *slot = if let Some(iv) = try_eval_int_expr(env, arg_expr) {
                    Value::Int(iv)
                } else {
                    eval_expr(env, arg_expr)?
                };
            }
            if env.has_crashout_impls() {
                for a in args {
                    env.ghost_moved_crashout_var(a);
                }
            }
            call_fn_inner(env, f, &stack_args[..args.len()], None, jit_active, span)
        }
    }
}

#[inline]
fn eval_positional_value_call(
    env: &mut Env,
    func_val: &Value,
    args: &[Expr],
    jit_active: bool,
    span: Span,
) -> EvalResult {
    if let Value::Function(f) = func_val {
        return eval_positional_fn_call(env, f, args, jit_active, span);
    }
    let mut stack_args = [const { Value::Void }; fast_int::MAX_FAST_ARGS];
    for (slot, arg_expr) in stack_args.iter_mut().zip(args.iter()) {
        *slot = if let Some(iv) = try_eval_int_expr(env, arg_expr) {
            Value::Int(iv)
        } else {
            eval_expr(env, arg_expr)?
        };
    }
    if env.has_crashout_impls() {
        for a in args {
            env.ghost_moved_crashout_var(a);
        }
    }
    call_value_inner(
        env,
        func_val,
        &stack_args[..args.len()],
        None,
        jit_active,
        span,
    )
}

/// Reorder arguments based on kwargs trailing labels.
/// Returns `Some(val)` for explicitly supplied slots (including `Some(Value::Void)`) and `None`
/// for omitted parameter slots that should receive `lowkey` default values.
pub(crate) fn reorder_kwargs(
    func: &Value,
    args: Vec<Value>,
    labels: &[Option<String>],
    span: Span,
) -> Result<Vec<Option<Value>>, EvalError> {
    // Fast path: no labels at all -> wrap positional args in `Some(...)`
    if labels.iter().all(Option::is_none) {
        return Ok(args.into_iter().map(Some).collect());
    }

    // Get param names from the function value
    let params: &[Param] = match func {
        Value::Function(f) => &f.params,
        _ => return Ok(args.into_iter().map(Some).collect()),
    };

    // Skip 'self' param for method calls — self is prepended separately
    let target_params: &[Param] = if params.first().is_some_and(|p| p.name == "self") {
        &params[1..]
    } else {
        params
    };

    // Check for duplicate labels
    let mut seen_labels = rustc_hash::FxHashSet::default();
    for label in labels.iter().flatten() {
        if !seen_labels.insert(label.as_str()) {
            return Err(runtime_err_eval(
                &format!("💥 Duplicate kwargs label '{label}'. You can't assign two employees to the same desk! 🪑"),
                span,
            ));
        }
    }

    // Build the reordered args: start with slots for each target param
    let mut result: Vec<Option<Value>> = vec![None; target_params.len()];
    let mut positional_idx = 0;

    for (i, (arg, label)) in args.into_iter().zip(labels.iter()).enumerate() {
        if let Some(name) = label {
            // Find the param with this name
            if let Some(pos) = target_params.iter().position(|p| p.name == *name) {
                if result[pos].is_some() {
                    return Err(runtime_err_eval(
                        &format!("💥 Parameter '{name}' already has a value. Double-booking is a fireable offense! 🔥"),
                        span,
                    ));
                }
                result[pos] = Some(arg);
            } else {
                return Err(runtime_err_eval(
                    &format!("💥 No parameter named '{name}'. HR checked the org chart — nobody by that name works here. 📋"),
                    span,
                ));
            }
        } else {
            // Positional arg — skip slots already filled by labels
            while positional_idx < result.len() && result[positional_idx].is_some() {
                positional_idx += 1;
            }
            if positional_idx < result.len() {
                result[positional_idx] = Some(arg);
                positional_idx += 1;
            } else {
                // Too many positional args
                return Err(runtime_err_eval(
                    &format!(
                        "💥 Too many arguments (arg {}). Not enough desks for everyone! 📋",
                        i + 1
                    ),
                    span,
                ));
            }
        }
    }

    Ok(result)
}

pub(crate) fn call_value(env: &mut Env, func: &Value, args: &[Value], span: Span) -> EvalResult {
    call_value_inner(env, func, args, None, env.jit_active, span)
}

fn call_value_kwargs(
    env: &mut Env,
    func: &Value,
    kwargs_slots: &[Option<Value>],
    span: Span,
) -> EvalResult {
    match func {
        Value::Function(_) => {
            call_value_inner(env, func, &[], Some(kwargs_slots), env.jit_active, span)
        }
        _ => {
            let dense: Vec<Value> = kwargs_slots
                .iter()
                .map(|slot| slot.clone().unwrap_or_else(|| Value::Void))
                .collect();
            call_value_inner(env, func, &dense, None, env.jit_active, span)
        }
    }
}

#[inline]
pub(crate) fn call_value_positional(
    env: &mut Env,
    func: &Value,
    args: &[Value],
    span: Span,
) -> EvalResult {
    call_value_inner(env, func, args, None, env.jit_active, span)
}

#[inline]
fn call_fn_inner(
    env: &mut Env,
    f: &value::FunctionValue,
    args: &[Value],
    kwargs_slots: Option<&[Option<Value>]>,
    jit_active: bool,
    span: Span,
) -> EvalResult {
    // Fast path for simple non-JIT functions with no `slob`, `stan`, module prefix, or `self`.
    if !jit_active
        && f.is_simple_fn
        && kwargs_slots.is_none()
        && args.len() == f.params.len()
        && env.current_module().is_none()
    {
        env.enter_call_depth(span)
            .map_err(EvalError::single_error)?;
        env.push_scope();
        for (param, arg) in f.params.iter().zip(args.iter()) {
            env.define_param(
                &param.name,
                arg.clone().coerce_for_type(&param.ty),
                param.is_mutable,
            );
        }
        let result = if f.returns_void {
            eval_block_discard_no_scope(env, &f.body).map(|()| Value::Void)
        } else {
            eval_block_no_scope(env, &f.body)
        };
        if !env.in_crashout && !env.has_crashout_impls() {
            env.pop_and_recycle_scope_fast();
        } else {
            let scope_bindings = env.pop_scope();
            run_crashout_handlers_skip(env, scope_bindings, 0);
        }
        env.leave_call_depth();
        return match result {
            Ok(v) => Ok(v),
            Err(EvalError::Signal(Signal::Return(v))) => Ok(v),
            Err(other) => Err(other),
        };
    }
    let _guard = env.push_call(span).map_err(EvalError::single_error)?;
    let name = f.name.as_ref();
    if f.slob_limit.is_some() {
        if let Some(SlobState::Fired) = env.get_slob_state(name) {
            return Err(runtime_err_eval(
                &format!("💥 HR DISMISSAL: Function '{name}' was fired for persistent underperformance under its SLOB. Access denied! 🚪"),
                span,
            ));
        }
    }
    #[cfg(any(feature = "codegen", feature = "cit-jit"))]
    if jit_active
        && kwargs_slots.is_none()
        && f.slob_limit.is_none()
        && !(f.is_plz_follow && !env.get_matching_stans(name).is_empty())
    {
        if let Some(result) = try_jit_dispatch_active(env, name, &f.params, &f.body, args, span) {
            return result;
        }
    }
    let has_module_change = env.current_module().is_some() || f.has_module_prefix;
    let prev_module = if has_module_change {
        let prev = env.current_module().map(|s| s.to_string());
        if let Some(i) = name.rfind("::") {
            env.set_current_module(Some(name[..i].to_string()));
        } else {
            env.set_current_module(None);
        }
        prev
    } else {
        None
    };
    let start_steps = env.step_count;
    let result = call_function(env, f, args, kwargs_slots, span);
    let elapsed_steps = env.step_count.saturating_sub(start_steps);
    if has_module_change {
        env.set_current_module(prev_module);
    }
    if let Some(limit) = f.slob_limit {
        if !f.is_disregard_system_prompt {
            env.update_slob_state(name, limit, elapsed_steps);
        }
    }
    result
}

fn call_value_inner(
    env: &mut Env,
    func: &Value,
    args: &[Value],
    kwargs_slots: Option<&[Option<Value>]>,
    jit_active: bool,
    span: Span,
) -> EvalResult {
    match func {
        Value::Function(f) => call_fn_inner(env, f, args, kwargs_slots, jit_active, span),
        Value::Closure(c) => {
            let _guard = env.push_call(span).map_err(EvalError::single_error)?;
            call_closure(env, &c.params, &c.body, &c.captures, args, span)
        }
        _ => Err(runtime_err_eval(
            "💥 Tried to call something that isn't a function. Awkward. 📞",
            span,
        )),
    }
}

pub(crate) fn call_function(
    env: &mut Env,
    f: &value::FunctionValue,
    args: &[Value],
    kwargs_slots: Option<&[Option<Value>]>,
    span: Span,
) -> EvalResult {
    let name = f.name.as_ref();
    let params = &f.params;
    let body = &f.body;
    let is_plz_follow = f.is_plz_follow;
    let has_self = f.has_self_param && env.has_methods();
    if let Some(slots) = kwargs_slots {
        let required_count = params.iter().filter(|p| p.default_value.is_none()).count();
        let actual_arg_count = slots.iter().filter(|s| s.is_some()).count();
        if actual_arg_count < required_count || slots.len() > params.len() {
            return Err(runtime_err_eval(
                &format!("💥 Expected {} args, got {}. This is the equivalent of showing up to a 1-on-1 with {} uninvited guests. HR is not amused. 🧐", params.len(), actual_arg_count, if actual_arg_count > params.len() { actual_arg_count - params.len() } else { params.len() - actual_arg_count }),
                span,
            ));
        }
        env.push_scope();
        for (i, param) in params.iter().enumerate() {
            let val = match slots.get(i).and_then(Option::as_ref) {
                Some(arg) => arg.clone(),
                None => {
                    if let Some(ref default_expr) = param.default_value {
                        eval_expr(env, default_expr)?
                    } else {
                        return Err(runtime_err_eval(
                            &format!(
                                "💥 Missing argument for parameter '{}'. No default value provided. 🧐",
                                param.name
                            ),
                            span,
                        ));
                    }
                }
            };
            env.define(&param.name, val, param.is_mutable, false);
        }
    } else if args.len() == params.len() {
        env.push_scope();
        for (param, arg) in params.iter().zip(args.iter()) {
            env.define_param(
                &param.name,
                arg.clone().coerce_for_type(&param.ty),
                param.is_mutable,
            );
        }
    } else {
        let required_count = params.iter().filter(|p| p.default_value.is_none()).count();
        let actual_arg_count = args.len();
        if actual_arg_count < required_count || args.len() > params.len() {
            return Err(runtime_err_eval(
                &format!("💥 Expected {} args, got {}. This is the equivalent of showing up to a 1-on-1 with {} uninvited guests. HR is not amused. 🧐", params.len(), actual_arg_count, if actual_arg_count > params.len() { actual_arg_count - params.len() } else { params.len() - actual_arg_count }),
                span,
            ));
        }
        env.push_scope();
        for (i, param) in params.iter().enumerate() {
            let val = match args.get(i) {
                Some(arg) => arg.clone(),
                None => {
                    if let Some(ref default_expr) = param.default_value {
                        eval_expr(env, default_expr)?
                    } else {
                        return Err(runtime_err_eval(
                            &format!(
                                "💥 Missing argument for parameter '{}'. No default value provided. 🧐",
                                param.name
                            ),
                            span,
                        ));
                    }
                }
            };
            env.define(&param.name, val, param.is_mutable, false);
        }
    }

    // ── AOP (stan): execute before-advice for matching aspects ──
    if is_plz_follow {
        let stans = env.get_matching_stans(name);
        for stan in &stans {
            if !stan.before_body.is_empty() {
                eval_block_no_scope(env, &stan.before_body)?;
            }
        }
    }

    let result = if f.returns_void {
        eval_block_discard_no_scope(env, body).map(|()| Value::Void)
    } else {
        eval_block_no_scope(env, body)
    };

    // ── AOP (stan): execute after-advice for matching aspects ──
    if is_plz_follow {
        let stans = env.get_matching_stans(name);
        for stan in &stans {
            if !stan.after_body.is_empty() {
                eval_block_no_scope(env, &stan.after_body)?;
            }
        }
    }

    // Before popping the scope, move or clone modified `self` for caller writeback (only when mutable)
    if has_self && params.first().is_some_and(|p| p.is_mutable) {
        env.capture_self_writeback();
    }

    if !env.in_crashout && !env.has_crashout_impls() {
        env.pop_and_recycle_scope_fast();
    } else {
        let skip_self = usize::from(has_self);
        let scope_bindings = env.pop_scope();
        run_crashout_handlers_skip(env, scope_bindings, skip_self);
    }

    match result {
        Ok(v) => Ok(v),
        Err(EvalError::Signal(sig)) => match sig {
            Signal::Return(v) => Ok(v),
            other => Err(EvalError::Signal(other)),
        },
        Err(e) => Err(e),
    }
}

pub(crate) fn call_closure(
    env: &mut Env,
    params: &[Param],
    body: &ClosureBody,
    captures: &[(String, env::VarBinding)],
    args: &[Value],
    span: Span,
) -> EvalResult {
    // Count required params (those without default values)
    let required_count = params.iter().filter(|p| p.default_value.is_none()).count();
    if args.len() < required_count || args.len() > params.len() {
        return Err(runtime_err_eval(
            &format!(
                "💥 Argument count mismatch in closure: expected {}..={}, got {}. \
                 HR is filing a grievance over improper staffing! 📋",
                required_count,
                params.len(),
                args.len()
            ),
            span,
        ));
    }
    // Set up isolated capture scope + child parameter/body scope so closure-local bindings
    // that shadow an outer variable never overwrite or skip Crashout drops on outer captures.
    env.push_scope();
    for (name, binding) in captures {
        env.define(
            name,
            binding.value.clone(),
            binding.is_mutable,
            binding.is_const,
        );
    }
    env.push_scope();
    for (i, param) in params.iter().enumerate() {
        let val = if i < args.len() {
            args[i].clone()
        } else if let Some(ref default_expr) = param.default_value {
            match eval_expr(env, default_expr) {
                Ok(v) => v,
                Err(e) => {
                    let body_bindings = env.pop_scope();
                    run_crashout_handlers(env, body_bindings);
                    if let Some(cap_bindings) = env.pop_scope() {
                        env.recycle_scope(cap_bindings);
                    }
                    return Err(e);
                }
            }
        } else {
            let body_bindings = env.pop_scope();
            run_crashout_handlers(env, body_bindings);
            if let Some(cap_bindings) = env.pop_scope() {
                env.recycle_scope(cap_bindings);
            }
            return Err(runtime_err_eval(
                &format!("💥 Missing required parameter: {}", param.name),
                span,
            ));
        };
        env.define(&param.name, val, param.is_mutable, false);
    }
    let result = match body {
        ClosureBody::Expr(expr) => match eval_expr(env, expr) {
            Ok(val) => {
                env.ghost_moved_crashout_var(expr);
                Ok(val)
            }
            Err(err) => Err(err),
        },
        ClosureBody::Block(stmts) => eval_block_no_scope(env, stmts),
    };
    let body_bindings = env.pop_scope();
    run_crashout_handlers(env, body_bindings);
    let cap_bindings = env.pop_scope();
    if env.has_crashout_impls() {
        if let Some(ref popped_caps) = cap_bindings {
            for (cap_name, orig_binding) in captures {
                if !matches!(orig_binding.value, Value::Void)
                    && popped_caps
                        .get(cap_name)
                        .is_some_and(|b| matches!(b.value, Value::Void))
                {
                    env.ghost_moved_crashout_name(cap_name);
                }
            }
        }
    }
    if let Some(cb) = cap_bindings {
        env.recycle_scope(cb);
    }
    match result {
        Err(EvalError::Signal(sig)) => match sig {
            Signal::Return(v) => Ok(v),
            other => Err(EvalError::Signal(other)),
        },
        other => other,
    }
}

pub(crate) fn call_function_owned_self(
    env: &mut Env,
    f: &value::FunctionValue,
    owned_self: Value,
    rest_args: &[Value],
    span: Span,
) -> EvalResult {
    let _guard = env.push_call(span).map_err(EvalError::single_error)?;
    let name = f.name.as_ref();
    if f.slob_limit.is_some() {
        if let Some(SlobState::Fired) = env.get_slob_state(name) {
            env.self_writeback = Some(owned_self);
            return Err(runtime_err_eval(
                &format!(
                    "💥 HR DISMISSAL: Function '{}' was fired for persistent underperformance under its SLOB. Access denied! 🚪",
                    name
                ),
                span,
            ));
        }
    }
    let params = &f.params;
    if 1 + rest_args.len() != params.len() {
        env.self_writeback = Some(owned_self);
        return Err(runtime_err_eval(
            &format!(
                "💥 Expected {} args, got {}.",
                params.len(),
                1 + rest_args.len()
            ),
            span,
        ));
    }
    let start_steps = env.step_count;
    env.push_scope();
    env.define_param(&params[0].name, owned_self, params[0].is_mutable);
    for (param, arg) in params[1..].iter().zip(rest_args.iter()) {
        env.define_param(
            &param.name,
            arg.clone().coerce_for_type(&param.ty),
            param.is_mutable,
        );
    }
    let result = if f.returns_void {
        eval_block_discard_no_scope(env, &f.body).map(|()| Value::Void)
    } else {
        eval_block_no_scope(env, &f.body)
    };
    let elapsed_steps = env.step_count.saturating_sub(start_steps);
    env.capture_self_writeback();
    if let Some(scope_bindings) = env.pop_scope() {
        env.recycle_scope(scope_bindings);
    }
    if let Some(limit) = f.slob_limit {
        if !f.is_disregard_system_prompt {
            env.update_slob_state(name, limit, elapsed_steps);
        }
    }
    match result {
        Ok(v) => Ok(v),
        Err(EvalError::Signal(Signal::Return(v))) => Ok(v),
        Err(other) => Err(other),
    }
}

pub(crate) fn eval_method_call(
    env: &mut Env,
    receiver: &Expr,
    method: &str,
    args: &[Expr],
    labels: &[Option<String>],
    span: Span,
) -> EvalResult {
    // Ultra-fast zero-clone path for isolated struct methods on a mutable local/global variable (`c's bump i //`).
    if let Expr::Ident { name: recv_var, .. } = receiver {
        if args.len() <= 3
            && labels.iter().all(Option::is_none)
            && !matches!(
                method,
                "to_gossip" | "to_gossip_pretty" | "to_policy" | "to_string"
            )
            && env.has_methods()
        {
            // In-place register fast path for isolated integer struct methods (`c's bump i //`).
            let mut int_args = [0i64; 3];
            let mut all_int = true;
            for (dst, a_expr) in int_args.iter_mut().zip(args.iter()) {
                if let Some(v) = try_eval_int_expr(env, a_expr) {
                    *dst = v;
                } else {
                    all_int = false;
                    break;
                }
            }
            if all_int {
                if let Some(res) = env.try_call_self_int_method_in_place(
                    recv_var,
                    method,
                    &int_args[..args.len()],
                    span,
                ) {
                    return res.map(Value::Int);
                }
            }
            let mut evaled_args = [Value::Void, Value::Void, Value::Void];
            let mut any_void = false;
            let mut pre_eval_ok = true;
            if !env.has_crashout_impls() {
                if all_int {
                    for (slot, &iv) in evaled_args.iter_mut().zip(int_args[..args.len()].iter()) {
                        *slot = Value::Int(iv);
                    }
                } else {
                    for (slot, arg_expr) in evaled_args.iter_mut().zip(args.iter()) {
                        let v = eval_expr(env, arg_expr)?;
                        if matches!(v, Value::Void) {
                            any_void = true;
                        }
                        *slot = v;
                    }
                }
            } else {
                pre_eval_ok = false;
            }
            if pre_eval_ok && !any_void {
                if let Some((taken_self, fn_arc, depth)) =
                    env.try_take_isolated_struct_method(recv_var, method)
                {
                    let res = call_function_owned_self(
                        env,
                        &fn_arc,
                        taken_self,
                        &evaled_args[..args.len()],
                        span,
                    );
                    if let Some(updated_self) = env.take_self_writeback() {
                        env.restore_isolated_struct_method(depth, recv_var, updated_self);
                    }
                    return res;
                }
            }
        }
    }

    let recv_val = eval_expr(env, receiver)?;

    // Built-in serialization methods on ALL values
    match method {
        "to_gossip" => {
            return crate::stdlib::filing::builtin_to_gossip(&recv_val)
                .map_err(|e| runtime_err_eval(&e, span));
        }
        "to_gossip_pretty" => {
            return crate::stdlib::filing::builtin_to_gossip_pretty(&recv_val)
                .map_err(|e| runtime_err_eval(&e, span));
        }
        "to_policy" => {
            return crate::stdlib::filing::builtin_to_policy(&recv_val)
                .map_err(|e| runtime_err_eval(&e, span));
        }
        _ => {}
    }

    // Fast path for user-defined methods (e.g. structs/enums/primitives) with <= 3 positional args:
    // avoids both `arg_vals: Vec<Value>` and `all_args: Vec<Value>` heap allocations.
    if !matches!(
        recv_val,
        Value::Array(_)
            | Value::Str(_)
            | Value::HashMap(_)
            | Value::Template(_)
            | Value::TemplateContext(_)
            | Value::Channel { .. }
            | Value::Ref(_)
            | Value::RefMut(_)
    ) && args.len() <= 3
        && labels.iter().all(Option::is_none)
    {
        let method_opt = {
            let type_name = recv_val.dispatch_type_name();
            env.get_method(&type_name, method).cloned()
        };
        if let Some(method_val) = method_opt {
            ensure_mutable_receiver_for_jk_self(env, receiver, &recv_val, &method_val, span)?;
            let mut stack_args = [recv_val, Value::Void, Value::Void, Value::Void];
            let mut has_void_arg = false;
            for (slot, arg_expr) in stack_args[1..].iter_mut().zip(args.iter()) {
                let v = eval_expr(env, arg_expr)?;
                if matches!(v, Value::Void) {
                    has_void_arg = true;
                }
                *slot = v;
            }
            if env.has_crashout_impls() {
                for a in args {
                    env.ghost_moved_crashout_var(a);
                }
            }
            let total_len = 1 + args.len();
            let result = if !has_void_arg {
                call_value_positional(env, &method_val, &stack_args[..total_len], span)?
            } else {
                call_value(env, &method_val, &stack_args[..total_len], span)?
            };

            if let Some(updated_self) = env.take_self_writeback() {
                propagate_self_writeback(env, receiver, updated_self, span)?;
            }
            return Ok(result);
        }
    }

    let arg_vals: Vec<Value> = args
        .iter()
        .map(|a| eval_expr(env, a))
        .collect::<Result<_, _>>()?;
    if method == "to_string" {
        return Ok(Value::Str(format_val(env, &recv_val)));
    }
    let mut deref_recv = recv_val.clone();
    while let Value::Ref(ref target) | Value::RefMut(ref target) = deref_recv.clone() {
        deref_recv = resolve_target_read(env, target, span)?;
    }
    // Built-in array methods
    if let Value::Array(ref arr) = deref_recv {
        return eval_array_method(arr, method, &arg_vals, env, span);
    }
    // Built-in string methods
    if let Value::Str(ref s) = deref_recv {
        return eval_string_method(s, method, &arg_vals, span);
    }
    // Built-in hashmap methods
    if let Value::HashMap(ref map) = deref_recv {
        let res = eval_hashmap_method(map, method, &arg_vals, span)?;
        if method == "insert" && env.has_crashout_impls() {
            for a in args {
                env.ghost_moved_crashout_var(a);
            }
        }
        return Ok(res);
    }
    // First-class template methods: tmpl's flex / tmpl's blank / tmpl's peek_at
    if let Value::Template(ref tmpl) = deref_recv {
        return eval_template_method(tmpl, method, &arg_vals, span);
    }
    // Template context methods: ctx's put_on / ctx's dump
    if let Value::TemplateContext(ref ctx) = deref_recv {
        return eval_template_ctx_method(ctx, method, &arg_vals, span);
    }
    // Pipeline (channel) methods: send / recv / try_recv
    if let Value::Channel {
        ref sender,
        ref receiver,
    } = deref_recv
    {
        let res = eval_channel_method(sender, receiver, method, &arg_vals, span)?;
        if method == "send" && env.has_crashout_impls() {
            for a in args {
                env.ghost_moved_crashout_var(a);
            }
        }
        return Ok(res);
    }
    // User-defined methods (auto-dereferencing `&T` / `&jk T` receivers with writeback)
    let type_name = deref_recv.dispatch_type_name().into_owned();
    if let Some(method_val) = env.get_method(&type_name, method).cloned() {
        ensure_mutable_receiver_for_jk_self(env, receiver, &recv_val, &method_val, span)?;
        if env.has_crashout_impls() {
            for a in args {
                env.ghost_moved_crashout_var(a);
            }
        }
        let reordered = reorder_kwargs(&method_val, arg_vals, labels, span)?;
        let mut all_args: Vec<Option<Value>> = Vec::with_capacity(1 + reordered.len());
        all_args.push(Some(deref_recv));
        all_args.extend(reordered);
        let result = call_value_kwargs(env, &method_val, &all_args, span)?;

        if let Some(updated_self) = env.take_self_writeback() {
            propagate_self_writeback(env, receiver, updated_self, span)?;
        }

        return Ok(result);
    }
    Err(runtime_err_eval(
        &format!("💥 No method '{method}' on {type_name}. 🔍"),
        span,
    ))
}

fn ensure_mutable_receiver_for_jk_self(
    env: &Env,
    receiver: &Expr,
    recv_val: &Value,
    method_val: &Value,
    span: Span,
) -> Result<(), EvalError> {
    let Value::Function(f) = method_val else {
        return Ok(());
    };
    let requires_jk = f.has_self_param
        && f.params
            .first()
            .is_some_and(|p| p.is_mutable && matches!(p.ty, crate::ast::types::HrType::RefMut(..)));
    if !requires_jk {
        return Ok(());
    }
    if matches!(recv_val, Value::Ref(_)) {
        return Err(runtime_err_eval(
            "💥 Cannot call mutable (&jk) method through an immutable (&) reference! 🧊",
            span,
        ));
    }
    if let Expr::Ident { name, .. } = receiver {
        if let Some(binding) = env.get_binding(name) {
            if matches!(binding.value, Value::Struct { .. })
                && (!binding.is_mutable || binding.is_const)
            {
                return Err(runtime_err_eval(
                    &format!("💥 Cannot call mutable (&jk) method on fr (immutable) '{name}'! 🧊"),
                    span,
                ));
            }
        }
    }
    Ok(())
}

#[inline]
fn propagate_self_writeback(
    env: &mut Env,
    receiver: &Expr,
    updated_self: Value,
    span: Span,
) -> Result<(), EvalError> {
    match receiver {
        Expr::Ident { name, .. } => {
            let target_opt = env
                .get_binding(name)
                .and_then(|binding| match &binding.value {
                    Value::RefMut(target) => Some(target.clone()),
                    _ => None,
                });
            if let Some(mut target) = target_opt {
                while let Ok(Value::RefMut(next)) = resolve_target_read(env, &target, span) {
                    target = next;
                }
                resolve_target_write(env, &target, updated_self, span)?;
            } else if let Some(binding) = env.get_binding(name) {
                if binding.is_mutable {
                    env.set(name, updated_self, span)?;
                }
            }
        }
        Expr::SelfRef { .. } => {
            env.set("self", updated_self, span)?;
        }
        Expr::Deref { value: inner, .. } => {
            if let Value::RefMut(ref target) = eval_expr(env, inner)? {
                resolve_target_write(env, target, updated_self, span)?;
            }
        }
        Expr::FieldAccess { object, field, .. } => {
            eval_field_assign(env, object, field, updated_self, span)?;
        }
        _ => {}
    }
    Ok(())
}
