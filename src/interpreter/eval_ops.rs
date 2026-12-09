use super::*;

pub(crate) fn eval_expr(env: &mut Env, expr: &Expr) -> EvalResult {
    match expr {
        Expr::IntLit { value, .. } => Ok(Value::Int(*value)),
        Expr::FloatLit { value, .. } => eval_float_lit(value),
        Expr::StringLit { value, .. } => Ok(Value::Str(value.clone())),
        Expr::CharLit { value, .. } => Ok(Value::Char(*value)),
        Expr::BoolLit { value, .. } => Ok(Value::Bool(*value)),
        Expr::Ident { name, span } => eval_ident(env, name, *span),
        Expr::BinaryOp {
            left,
            op,
            right,
            span,
        } => eval_binop(env, left, *op, right, *span),
        Expr::UnaryOp { op, operand, span } => eval_unaryop(env, *op, operand, *span),
        Expr::Call {
            callee,
            args,
            labels,
            span,
        } => eval_call(env, callee, args, labels, *span),
        Expr::MethodCall {
            receiver,
            method,
            args,
            labels,
            span,
        } => eval_method_call(env, receiver, method, args, labels, *span),
        Expr::FieldAccess {
            object,
            field,
            span,
        } => eval_field_access(env, object, field, *span),
        Expr::Index {
            object,
            index,
            span,
        } => eval_index(env, object, index, *span),
        Expr::ArrayLit { elements, .. } => eval_array_lit(env, elements),
        Expr::TupleLit { elements, .. } => eval_tuple_lit(env, elements),
        Expr::HashMapLit { entries, .. } => eval_hashmap_lit(env, entries),
        Expr::StructLit { name, fields, span } => eval_struct_lit(env, name, fields, *span),
        Expr::IfExpr {
            condition,
            then_body,
            else_body,
            ..
        } => eval_if_expr(env, condition, then_body, else_body),
        Expr::MatchExpr {
            scrutinee,
            arms,
            span,
        } => eval_match(env, scrutinee, arms, *span),
        Expr::Closure { params, body, .. } => eval_closure(env, params, body),
        Expr::Lambda { params, body, .. } => eval_lambda(env, params, body),
        Expr::Some { value, .. } => {
            let v = eval_expr(env, value)?;
            env.ghost_moved_crashout_var(value);
            Ok(Value::Option(Some(Box::new(v))))
        }
        Expr::None { .. } => Ok(Value::Option(None)),
        Expr::Ok { value, .. } => {
            let v = eval_expr(env, value)?;
            env.ghost_moved_crashout_var(value);
            Ok(Value::Result(Ok(Box::new(v))))
        }
        Expr::Err { value, .. } => {
            let v = eval_expr(env, value)?;
            env.ghost_moved_crashout_var(value);
            Ok(Value::Result(Err(Box::new(v))))
        }
        Expr::Ref { value, .. } => {
            let target = eval_to_ref_target(env, value)?;
            Ok(Value::Ref(target))
        }
        Expr::RefMut { value, .. } => {
            let target = eval_to_ref_target(env, value)?;
            Ok(Value::RefMut(target))
        }
        Expr::Deref { value, span } => {
            let v = eval_expr(env, value)?;
            match v {
                Value::Ref(ref target) | Value::RefMut(ref target) => {
                    resolve_target_read(env, target, *span)
                }
                other => Ok(other),
            }
        }
        Expr::Rebound { value, .. } => {
            let v = eval_expr(env, value)?;
            Ok(v.deep_clone())
        }
        Expr::Cast {
            value,
            target_type,
            span,
        } => eval_cast(env, value, target_type, *span),
        Expr::Range { start, end, .. } => eval_range(env, start, end, false),
        Expr::RangeInclusive { start, end, .. } => eval_range(env, start, end, true),
        Expr::StringInterpolation { parts, .. } => eval_string_interp(env, parts),
        Expr::Length { value, span } => eval_length(env, value, *span),
        Expr::TryPropagate { value, span } => eval_try_propagate(env, value, *span),
        Expr::PathExpr { segments, span } => eval_path_expr(env, segments, *span),
        Expr::SelfRef { span } => {
            // Inside a method, "self" is bound → use it.
            // Outside a method, fall back to a regular variable named "me".
            if env.get("self").is_some() {
                eval_ident(env, "self", *span)
            } else {
                eval_ident(env, "me", *span)
            }
        }
        Expr::Yeet {
            collection,
            value,
            span,
        } => eval_yeet(env, collection, value, *span),
        Expr::Withdraw { collection, span } => eval_withdraw(env, collection, *span),
        Expr::TemplateLit { source, span } => {
            // {{{ ---\n... }}} → Value::Template (first-class typed template)
            // {{{ text }}} → Value::Str (multiline string literal)
            if source.trim_start().starts_with("---") {
                let opts = md_tmpl::CompileOptions::default().allow_unused(true);
                match md_tmpl::Template::compile(source, opts) {
                    Ok((tmpl, frontmatter)) => {
                        // Auto-register types from frontmatter type_aliases
                        register_frontmatter_types(env, &frontmatter);
                        Ok(Value::Template(std::sync::Arc::new(tmpl)))
                    }
                    Err(e) => Err(runtime_err_eval(
                        &format!("💥 Bad template frontmatter: {e} — proofread your rizz! 📝"),
                        *span,
                    )),
                }
            } else {
                eval_template_interpolation(env, source, *span)
            }
        }
        Expr::SideQuest { body, span } => {
            let free_vars = collect_side_quest_free_vars(env, body);
            let mut thread_env = env.spawn_thread_env_for_body(&free_vars);
            for fv in &free_vars {
                env.ghost_moved_crashout_name(fv);
            }
            let body_clone = body.clone();
            let _span_copy = *span;

            let handle = std::thread::spawn(move || {
                let final_res = match eval_block_no_scope(&mut thread_env, &body_clone) {
                    Ok(v) => {
                        if let Some(Stmt::ExprStmt { expr, .. }) = body_clone.last() {
                            thread_env.ghost_moved_crashout_var(expr);
                        }
                        Ok(v)
                    }
                    Err(EvalError::Signal(Signal::Return(v))) => Ok(v),
                    Err(EvalError::Signal(_non_return_sig)) => Ok(Value::Void),
                    Err(EvalError::Errors(errs)) => Err(errs.into_vec()),
                };
                let worker_scope = thread_env.pop_scope();
                run_crashout_handlers(&mut thread_env, worker_scope);
                final_res
            });

            let id = env.register_thread_handle(handle);
            Ok(Value::Int(id))
        }
        Expr::Loot { handle, span } => {
            let handle_val = eval_expr(env, handle)?;
            let handle_id = expect_int(&handle_val, *span)?;

            match env.take_thread_handle(handle_id) {
                Some(jh) => match jh.join() {
                    Ok(Ok(val)) => Ok(val),
                    Ok(Err(errs)) => Err(EvalError::from_errors(errs)),
                    Err(_panic) => Err(runtime_err_eval(
                        "💥 Delegated contractor panicked! Their exit interview was... dramatic. 🔥",
                        *span,
                    )),
                },
                None => Err(runtime_err_eval(
                    "💥 Invalid delegate handle. This contractor doesn't exist! 👻",
                    *span,
                )),
            }
        }
    }
}

pub(crate) fn eval_float_lit(value: &str) -> EvalResult {
    let f: f64 = value.parse().map_err(|e| {
        EvalError::single_error(HrError::new(
            ErrorKind::Runtime,
            format!("💥 Invalid float literal '{value}': {e}"),
            None,
        ))
    })?;
    Ok(Value::Float(f))
}

#[inline(always)]
pub(crate) fn eval_ident(env: &Env, name: &str, span: Span) -> EvalResult {
    if let Some(val) = env.get(name) {
        return Ok(val.clone());
    }
    if let Some((enum_name, variant, 0)) = env.find_enum_variant(&[name.to_string()]) {
        return Ok(Value::new_enum(enum_name, variant, Vec::new()));
    }
    Err(EvalError::single_error(runtime_err(
        format!("💥 '{name}' doesn't exist. Imaginary friends aren't variables! 👻"),
        span,
    )))
}

#[inline(always)]
pub(crate) fn try_eval_int_leaf(env: &Env, expr: &Expr) -> Option<i64> {
    match expr {
        Expr::IntLit { value, .. } => Some(*value),
        Expr::Ident { name, .. } => env.get_int(name),
        Expr::FieldAccess { object, field, .. } => match object.as_ref() {
            Expr::SelfRef { .. } => env.get_int_struct_field(None, field),
            Expr::Ident { name, .. } => env.get_int_struct_field(Some(name), field),
            _ => None,
        },
        _ => None,
    }
}

#[inline(always)]
pub(crate) fn try_eval_int_expr(env: &Env, expr: &Expr) -> Option<i64> {
    if let Some(v) = try_eval_int_leaf(env, expr) {
        return Some(v);
    }
    match expr {
        Expr::BinaryOp {
            left, op, right, ..
        } => {
            let a = try_eval_int_expr(env, left)?;
            let b = try_eval_int_expr(env, right)?;
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Div if b != 0 => Some(a.wrapping_div(b)),
                BinOp::Mod if b != 0 => Some(a.wrapping_rem(b)),
                BinOp::BitAnd => Some(a & b),
                BinOp::BitOr => Some(a | b),
                BinOp::BitXor => Some(a ^ b),
                BinOp::Shl if (0..=MAX_SHIFT_AMOUNT).contains(&b) => Some(a.wrapping_shl(b as u32)),
                BinOp::Shr if (0..=MAX_SHIFT_AMOUNT).contains(&b) => Some(a >> b),
                _ => None,
            }
        }
        Expr::UnaryOp { op, operand, .. } => match op {
            UnaryOp::Neg => try_eval_int_expr(env, operand)?.checked_neg(),
            UnaryOp::BitNot => Some(!try_eval_int_expr(env, operand)?),
            UnaryOp::Not => None,
        },
        _ => None,
    }
}

/// Evaluates common boolean expressions (integer comparisons, boolean literals, and logical `!>`)
/// directly to an unboxed `bool` without constructing intermediate `Value::Int` or `Value::Bool`.
#[inline(always)]
pub(crate) fn try_eval_bool_expr(env: &Env, expr: &Expr) -> Option<bool> {
    match expr {
        Expr::BoolLit { value, .. } => Some(*value),
        Expr::UnaryOp {
            op: UnaryOp::Not,
            operand,
            ..
        } => Some(!try_eval_bool_expr(env, operand)?),
        Expr::BinaryOp {
            left, op, right, ..
        } => match op {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                let a = try_eval_int_expr(env, left)?;
                let b = try_eval_int_expr(env, right)?;
                Some(match op {
                    BinOp::Eq => a == b,
                    BinOp::Ne => a != b,
                    BinOp::Lt => a < b,
                    BinOp::Gt => a > b,
                    BinOp::Le => a <= b,
                    BinOp::Ge => a >= b,
                    _ => unreachable!(),
                })
            }
            BinOp::And => {
                if !try_eval_bool_expr(env, left)? {
                    Some(false)
                } else {
                    try_eval_bool_expr(env, right)
                }
            }
            BinOp::Or => {
                if try_eval_bool_expr(env, left)? {
                    Some(true)
                } else {
                    try_eval_bool_expr(env, right)
                }
            }
            _ => None,
        },
        _ => None,
    }
}

#[inline(always)]
pub(crate) fn try_eval_fast_assignment(
    env: &mut Env,
    target: &Expr,
    value: &Expr,
    span: Span,
) -> Option<EvalResult> {
    // 1. In-place self-compound assignment (`x ~> x <op> rhs` / `s ~> s o_o rhs`) in 2 lookups
    if let (
        Expr::Ident { name, .. },
        Expr::BinaryOp {
            left,
            op:
                op @ (BinOp::Concat
                | BinOp::Add
                | BinOp::Sub
                | BinOp::Mul
                | BinOp::BitXor
                | BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::Shl
                | BinOp::Shr),
            right,
            span: op_span,
        },
    ) = (target, value)
    {
        if matches!(left.as_ref(), Expr::Ident { name: lhs_name, .. } if lhs_name == name) {
            if *op != BinOp::Concat {
                if let Some(r_int) = try_eval_int_expr(env, right) {
                    if let Some(res) =
                        env.try_int_arith_assign_in_place(name, *op, r_int, span, *op_span)
                    {
                        return Some(res.map(|()| Value::Void).map_err(EvalError::from_errors));
                    }
                }
            }
            let rv = match eval_expr(env, right) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            if *op == BinOp::Concat {
                if let Some(res) = env.try_concat_assign_in_place(name, &rv, span) {
                    return Some(res.map(|()| Value::Void).map_err(EvalError::from_errors));
                }
            } else if let Value::Int(r_int) = rv {
                if let Some(res) =
                    env.try_int_arith_assign_in_place(name, *op, r_int, span, *op_span)
                {
                    return Some(res.map(|()| Value::Void).map_err(EvalError::from_errors));
                }
            }
            let lv = match eval_expr(env, left) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            let val = match eval_binary_values(lv, *op, rv, *op_span) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            };
            return Some(
                env.set(name, val, span)
                    .map(|()| Value::Void)
                    .map_err(EvalError::from_errors),
            );
        }
    }

    // 2. Register-direct `my field ~> <int_expr>` inside struct methods
    if let Expr::FieldAccess { object, field, .. } = target {
        if matches!(object.as_ref(), Expr::SelfRef { .. }) {
            if let Some(rhs_int) = try_eval_int_expr(env, value) {
                if env.try_set_self_int_field(field, rhs_int) {
                    return Some(Ok(Value::Void));
                }
            }
        }
    }

    // 3. Register-direct `x ~> <int_expr>` for pure arithmetic expressions (skipping Call/MethodCall)
    if let Expr::Ident { name, .. } = target {
        if matches!(
            value,
            Expr::IntLit { .. }
                | Expr::Ident { .. }
                | Expr::BinaryOp { .. }
                | Expr::FieldAccess { .. }
        ) {
            if let Some(rhs_int) = try_eval_int_expr(env, value) {
                if let Some(res) = env.try_set_int_in_place(name, rhs_int, span) {
                    return Some(res.map(|()| Value::Void).map_err(EvalError::from_errors));
                }
            }
        }
    }

    None
}

#[inline(always)]
pub(crate) fn eval_cond(env: &mut Env, expr: &Expr) -> Result<bool, EvalError> {
    if let Some(b) = try_eval_bool_expr(env, expr) {
        return Ok(b);
    }
    match expr {
        Expr::BinaryOp {
            left,
            op: BinOp::And,
            right,
            ..
        } => {
            if !eval_cond(env, left)? {
                Ok(false)
            } else {
                eval_cond(env, right)
            }
        }
        Expr::BinaryOp {
            left,
            op: BinOp::Or,
            right,
            ..
        } => {
            if eval_cond(env, left)? {
                Ok(true)
            } else {
                eval_cond(env, right)
            }
        }
        _ => {
            let val = eval_expr(env, expr)?;
            Ok(is_truthy(&val))
        }
    }
}

pub(crate) fn eval_binop(
    env: &mut Env,
    left: &Expr,
    op: BinOp,
    right: &Expr,
    span: Span,
) -> EvalResult {
    if let (Some(a), Some(b)) = (try_eval_int_leaf(env, left), try_eval_int_leaf(env, right)) {
        match op {
            BinOp::Add => {
                if let Some(res) = a.checked_add(b) {
                    return Ok(Value::Int(res));
                }
            }
            BinOp::Sub => {
                if let Some(res) = a.checked_sub(b) {
                    return Ok(Value::Int(res));
                }
            }
            BinOp::Mul => {
                if let Some(res) = a.checked_mul(b) {
                    return Ok(Value::Int(res));
                }
            }
            BinOp::Eq => return Ok(Value::Bool(a == b)),
            BinOp::Ne => return Ok(Value::Bool(a != b)),
            BinOp::Lt => return Ok(Value::Bool(a < b)),
            BinOp::Gt => return Ok(Value::Bool(a > b)),
            BinOp::Le => return Ok(Value::Bool(a <= b)),
            BinOp::Ge => return Ok(Value::Bool(a >= b)),
            BinOp::BitAnd => return Ok(Value::Int(a & b)),
            BinOp::BitOr => return Ok(Value::Int(a | b)),
            BinOp::BitXor => return Ok(Value::Int(a ^ b)),
            _ => {}
        }
    }
    // Short-circuit for logical ops
    if op == BinOp::And {
        if !eval_cond(env, left)? {
            return Ok(Value::Bool(false));
        }
        return Ok(Value::Bool(eval_cond(env, right)?));
    }
    if op == BinOp::Or {
        if eval_cond(env, left)? {
            return Ok(Value::Bool(true));
        }
        return Ok(Value::Bool(eval_cond(env, right)?));
    }
    let mut lv = eval_expr(env, left)?;
    let mut rv = eval_expr(env, right)?;
    if matches!(op, BinOp::Eq | BinOp::Ne) {
        while let Value::Ref(target) | Value::RefMut(target) = lv {
            lv = resolve_target_read(env, &target, span)?;
        }
        while let Value::Ref(target) | Value::RefMut(target) = rv {
            rv = resolve_target_read(env, &target, span)?;
        }
    }
    eval_binary_values(lv, op, rv, span)
}

pub(crate) fn eval_binary_values(lv: Value, op: BinOp, rv: Value, span: Span) -> EvalResult {
    if let Some(sized_res) = Value::eval_sized_binop(&lv, op, &rv, span) {
        return sized_res;
    }
    // Fast path: Pure integer arithmetic & comparisons (most frequent operations in loops/interpreters)
    if let (Value::Int(a), Value::Int(b)) = (&lv, &rv) {
        match op {
            BinOp::Add => {
                return match a.checked_add(*b) {
                    Some(res) => Ok(Value::Int(res)),
                    None => Err(runtime_err_eval(
                        "💥 Integer overflow during addition! HR is auditing your ambition. 📈",
                        span,
                    )),
                };
            }
            BinOp::Sub => {
                return match a.checked_sub(*b) {
                    Some(res) => Ok(Value::Int(res)),
                    None => Err(runtime_err_eval(
                        "💥 Integer overflow during subtraction! HR is auditing your ambition. 📈",
                        span,
                    )),
                };
            }
            BinOp::Mul => {
                return match a.checked_mul(*b) {
                    Some(res) => Ok(Value::Int(res)),
                    None => Err(runtime_err_eval(
                        "💥 Integer overflow during multiplication! HR is auditing your ambition. 📈",
                        span,
                    )),
                };
            }
            BinOp::Div => {
                if *b == 0 {
                    return Err(runtime_err_eval(
                        "💥 Division by zero. This relationship is divided by nothing — HR is filing for dissolution. Your assets will be split 0/0. 🚫",
                        span,
                    ));
                }
                return Ok(Value::Int(a.wrapping_div(*b)));
            }
            BinOp::Mod => {
                if *b == 0 {
                    return Err(runtime_err_eval("💥 Modulo by zero. 🚫", span));
                }
                return Ok(Value::Int(a.wrapping_rem(*b)));
            }
            BinOp::Eq => return Ok(Value::Bool(a == b)),
            BinOp::Ne => return Ok(Value::Bool(a != b)),
            BinOp::Lt => return Ok(Value::Bool(a < b)),
            BinOp::Gt => return Ok(Value::Bool(a > b)),
            BinOp::Le => return Ok(Value::Bool(a <= b)),
            BinOp::Ge => return Ok(Value::Bool(a >= b)),
            BinOp::BitAnd => return Ok(Value::Int(a & b)),
            BinOp::BitOr => return Ok(Value::Int(a | b)),
            BinOp::BitXor => return Ok(Value::Int(a ^ b)),
            _ => {}
        }
    }

    match op {
        BinOp::Add => eval_arith_op(&lv, &rv, span, i64::checked_add, |a, b| a + b, "addition"),
        BinOp::Sub => eval_arith_op(
            &lv,
            &rv,
            span,
            i64::checked_sub,
            |a, b| a - b,
            "subtraction",
        ),
        BinOp::Mul => eval_arith_op(
            &lv,
            &rv,
            span,
            i64::checked_mul,
            |a, b| a * b,
            "multiplication",
        ),
        BinOp::Div => eval_div(&lv, &rv, span),
        BinOp::Mod => eval_mod(&lv, &rv, span),
        BinOp::Pow => eval_pow(&lv, &rv, span),
        BinOp::Concat => eval_concat(&lv, &rv, span),
        BinOp::Lt => eval_cmp_op(&lv, &rv, span, |o| matches!(o, std::cmp::Ordering::Less)),
        BinOp::Gt => eval_cmp_op(&lv, &rv, span, |o| matches!(o, std::cmp::Ordering::Greater)),
        BinOp::Le => eval_cmp_op(&lv, &rv, span, |o| {
            !matches!(o, std::cmp::Ordering::Greater)
        }),
        BinOp::Ge => eval_cmp_op(&lv, &rv, span, |o| !matches!(o, std::cmp::Ordering::Less)),
        BinOp::Eq => Ok(Value::Bool(lv.is_equal(&rv))),
        BinOp::Ne => Ok(Value::Bool(!lv.is_equal(&rv))),
        BinOp::And => Ok(Value::Bool(is_truthy(&lv) && is_truthy(&rv))),
        BinOp::Or => Ok(Value::Bool(is_truthy(&lv) || is_truthy(&rv))),
        BinOp::BitAnd => eval_bitop(&lv, &rv, span, |a, b| a & b),
        BinOp::BitOr => eval_bitop(&lv, &rv, span, |a, b| a | b),
        BinOp::BitXor => eval_bitop(&lv, &rv, span, |a, b| a ^ b),
        BinOp::Shl => eval_shift(&lv, &rv, span, ShiftDirection::Left),
        BinOp::Shr => eval_shift(&lv, &rv, span, ShiftDirection::Right),
    }
}

pub(crate) fn eval_arith_op(
    lv: &Value,
    rv: &Value,
    span: Span,
    int_op: fn(i64, i64) -> Option<i64>,
    float_op: fn(f64, f64) -> f64,
    op_name: &str,
) -> EvalResult {
    match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => match int_op(*a, *b) {
            Some(res) => Ok(Value::Int(res)),
            None => Err(runtime_err_eval(
                &format!(
                    "💥 Integer overflow during {}! HR is auditing your ambition. 📈",
                    op_name
                ),
                span,
            )),
        },
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(float_op(*a, *b))),
        _ => Err(runtime_err_eval(
            &format!(
                "💥 Can't do arithmetic on {} and {}. Math is for numbers! 🧮",
                lv.type_name(),
                rv.type_name()
            ),
            span,
        )),
    }
}

pub(crate) fn eval_div(lv: &Value, rv: &Value, span: Span) -> EvalResult {
    match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => {
            if *b == 0 { return Err(runtime_err_eval("💥 Division by zero. This relationship is divided by nothing — HR is filing for dissolution. Your assets will be split 0/0. 🚫", span)); }
            Ok(Value::Int(a.wrapping_div(*b)))
        }
        (Value::Float(a), Value::Float(b)) => {
            if *b == 0.0 { return Err(runtime_err_eval("💥 Float division by zero. Congratulations, you've created a singularity in the break room. HR is evacuating the building. 🚫", span)); }
            Ok(Value::Float(a / b))
        }
        _ => Err(runtime_err_eval("💥 Can't divide these types. HR has determined this pairing is incompatible. Please see the company therapist. 🧮", span)),
    }
}

pub(crate) fn eval_mod(lv: &Value, rv: &Value, span: Span) -> EvalResult {
    match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => {
            if *b == 0 {
                return Err(runtime_err_eval("💥 Modulo by zero. 🚫", span));
            }
            Ok(Value::Int(a.wrapping_rem(*b)))
        }
        (Value::Float(a), Value::Float(b)) => {
            if *b == 0.0 {
                return Err(runtime_err_eval("💥 Float modulo by zero. 🚫", span));
            }
            Ok(Value::Float(a % b))
        }
        _ => Err(runtime_err_eval("💥 Can't modulo these types. 🧮", span)),
    }
}

pub(crate) fn eval_pow(lv: &Value, rv: &Value, span: Span) -> EvalResult {
    match (lv, rv) {
        (Value::Int(base), Value::Int(exp)) => {
            if *exp < 0 {
                return Err(runtime_err_eval("💥 Negative integer exponent. HR policy prohibits going backwards. Use floats for time travel! ➖", span));
            }
            if *exp > u32::MAX as i64 {
                return Err(runtime_err_eval("💥 Exponent too large. You've exceeded the maximum number of meetings within meetings. This is a recursion of bureaucracy! 📈", span));
            }
            match base.checked_pow(*exp as u32) {
                Some(res) => Ok(Value::Int(res)),
                None => Err(runtime_err_eval(
                    "💥 Exponentiation overflow! HR is auditing your ambition. 📈",
                    span,
                )),
            }
        }
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a.powf(*b))),
        _ => Err(runtime_err_eval(
            "💥 Can't exponentiate these types. 🧮",
            span,
        )),
    }
}

pub(crate) fn eval_concat(lv: &Value, rv: &Value, span: Span) -> EvalResult {
    match (lv, rv) {
        (Value::Str(a), Value::Str(b)) => {
            // Pre-allocate to avoid extra allocation from format!()
            let mut result = String::with_capacity(a.len() + b.len());
            result.push_str(a);
            result.push_str(b);
            Ok(Value::Str(result))
        }
        (Value::Str(a), Value::Char(b)) => {
            let mut result = String::with_capacity(a.len() + 4);
            result.push_str(a);
            result.push(*b);
            Ok(Value::Str(result))
        }
        (Value::Char(a), Value::Str(b)) => {
            let mut result = String::with_capacity(4 + b.len());
            result.push(*a);
            result.push_str(b);
            Ok(Value::Str(result))
        }
        (Value::Char(a), Value::Char(b)) => {
            let mut result = String::with_capacity(8);
            result.push(*a);
            result.push(*b);
            Ok(Value::Str(result))
        }
        _ => Err(runtime_err_eval(
            "💥 Concat needs $_$ or character on both sides. 🧵",
            span,
        )),
    }
}

pub(crate) fn eval_cmp_op(
    lv: &Value,
    rv: &Value,
    span: Span,
    pred: fn(std::cmp::Ordering) -> bool,
) -> EvalResult {
    let ord = match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => a.cmp(b),
        (Value::Float(a), Value::Float(b)) => match a.partial_cmp(b) {
            Some(ord) => ord,
            None => return Ok(Value::Bool(false)),
        },
        (Value::Str(a), Value::Str(b)) => a.cmp(b),
        (Value::Char(a), Value::Char(b)) => a.cmp(b),
        _ => return Err(runtime_err_eval("💥 Can't compare these types. 📊", span)),
    };
    Ok(Value::Bool(pred(ord)))
}

pub(crate) fn eval_bitop(
    lv: &Value,
    rv: &Value,
    span: Span,
    op: fn(i64, i64) -> i64,
) -> EvalResult {
    match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(op(*a, *b))),
        _ => Err(runtime_err_eval(
            "💥 Bitwise ops need d-_-b on both sides. 🔢",
            span,
        )),
    }
}

/// Maximum valid bit shift amount for i64.
pub(crate) const MAX_SHIFT_AMOUNT: i64 = 63;

/// Direction of a bit shift operation.
pub(crate) enum ShiftDirection {
    Left,
    Right,
}

pub(crate) fn eval_shift(
    lv: &Value,
    rv: &Value,
    span: Span,
    direction: ShiftDirection,
) -> EvalResult {
    match (lv, rv) {
        (Value::Int(a), Value::Int(b)) => {
            if *b < 0 || *b > MAX_SHIFT_AMOUNT {
                return Err(runtime_err_eval(
                    "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢",
                    span,
                ));
            }
            let result = match direction {
                ShiftDirection::Left => match a.checked_shl(*b as u32) {
                    Some(res) => res,
                    None => {
                        return Err(runtime_err_eval(
                            "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢",
                            span,
                        ));
                    }
                },
                ShiftDirection::Right => a >> b,
            };
            Ok(Value::Int(result))
        }
        _ => Err(runtime_err_eval(
            "💥 Bitwise ops need d-_-b on both sides. 🔢",
            span,
        )),
    }
}

pub(crate) fn eval_unaryop(env: &mut Env, op: UnaryOp, operand: &Expr, span: Span) -> EvalResult {
    let val = eval_expr(env, operand)?;
    match op {
        UnaryOp::Not => match val {
            Value::Bool(b) => Ok(Value::Bool(!b)),
            _ => Err(runtime_err_eval("💥 !> needs vibes. Wrong vibe! 🙅", span)),
        },
        UnaryOp::Neg => match val {
            Value::Int(n) => match n.checked_neg() {
                Some(res) => Ok(Value::Int(res)),
                None => Err(runtime_err_eval(
                    "💥 Negation overflow! i64::MIN cannot be negated. HR audit triggered! ➖",
                    span,
                )),
            },
            Value::SizedInt { bits, kind } if kind.is_signed() => Ok(Value::SizedInt {
                bits: kind.normalize_bits((bits as i64).wrapping_neg() as u64),
                kind,
            }),
            Value::Float(n) => Ok(Value::Float(-n)),
            _ => Err(runtime_err_eval(
                "💥 Can't negate this. Only numbers go negative! ➖",
                span,
            )),
        },
        UnaryOp::BitNot => match val {
            Value::Int(n) => Ok(Value::Int(!n)),
            Value::SizedInt { bits, kind } => Ok(Value::SizedInt {
                bits: kind.normalize_bits(!bits),
                kind,
            }),
            _ => Err(runtime_err_eval("💥 Bitwise NOT needs d-_-b. 🔢", span)),
        },
    }
}

struct SideQuestFreeVarScanner<'a> {
    env: &'a Env,
    seen: rustc_hash::FxHashSet<String>,
    ordered: Vec<String>,
}

impl<'a> SideQuestFreeVarScanner<'a> {
    fn record_name(&mut self, name: &str, bound: &rustc_hash::FxHashSet<String>) {
        if bound.contains(name) || self.seen.contains(name) {
            return;
        }
        if self.env.get(name).is_some() {
            self.seen.insert(name.to_string());
            self.ordered.push(name.to_string());
        }
    }

    fn collect_pat(pat: &Pattern, bound: &mut rustc_hash::FxHashSet<String>) {
        match pat {
            Pattern::Ident(n) => {
                bound.insert(n.clone());
            }
            Pattern::Some(i) | Pattern::Ok(i) | Pattern::Err(i) => Self::collect_pat(i, bound),
            Pattern::Variant { bindings, .. } | Pattern::Tuple(bindings) => {
                for b in bindings {
                    Self::collect_pat(b, bound);
                }
            }
            Pattern::Struct { fields, .. } => {
                for (_, b) in fields {
                    Self::collect_pat(b, bound);
                }
            }
            Pattern::Wildcard | Pattern::None | Pattern::Literal(_) => {}
        }
    }

    fn scan_stmts(&mut self, stmts: &[Stmt], bound: &mut rustc_hash::FxHashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::VarDecl { name, value, .. } | Stmt::ConstDecl { name, value, .. } => {
                    self.scan_expr(value, bound);
                    bound.insert(name.clone());
                }
                Stmt::Destructure { pattern, value, .. } => {
                    self.scan_expr(value, bound);
                    Self::collect_pat(pattern, bound);
                }
                Stmt::Assignment { target, value, .. } => {
                    self.scan_expr(target, bound);
                    self.scan_expr(value, bound);
                }
                Stmt::ExprStmt { expr, .. }
                | Stmt::Print { expr, .. }
                | Stmt::PrintErr { expr, .. } => self.scan_expr(expr, bound),
                Stmt::ReadIn { target, .. } => {
                    bound.insert(target.clone());
                }
                Stmt::Return { value, .. } | Stmt::Break { value, .. } => {
                    if let Some(e) = value {
                        self.scan_expr(e, bound);
                    }
                }
                Stmt::If {
                    condition,
                    then_body,
                    else_if_clauses,
                    else_body,
                    ..
                } => {
                    self.scan_expr(condition, bound);
                    self.scan_stmts(then_body, &mut bound.clone());
                    for (c, b) in else_if_clauses {
                        self.scan_expr(c, bound);
                        self.scan_stmts(b, &mut bound.clone());
                    }
                    if let Some(eb) = else_body {
                        self.scan_stmts(eb, &mut bound.clone());
                    }
                }
                Stmt::While {
                    condition, body, ..
                } => {
                    self.scan_expr(condition, bound);
                    self.scan_stmts(body, &mut bound.clone());
                }
                Stmt::For {
                    variable,
                    iterable,
                    body,
                    ..
                } => {
                    self.scan_expr(iterable, bound);
                    let mut fb = bound.clone();
                    fb.insert(variable.clone());
                    self.scan_stmts(body, &mut fb);
                }
                Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
                    self.scan_stmts(body, &mut bound.clone());
                }
                Stmt::Match {
                    scrutinee, arms, ..
                } => {
                    self.scan_expr(scrutinee, bound);
                    for arm in arms {
                        let mut ab = bound.clone();
                        Self::collect_pat(&arm.pattern, &mut ab);
                        self.scan_stmts(&arm.body, &mut ab);
                    }
                }
                Stmt::Continue { .. } | Stmt::Ghosted { .. } => {}
            }
        }
    }

    fn scan_expr(&mut self, expr: &Expr, bound: &rustc_hash::FxHashSet<String>) {
        match expr {
            Expr::IntLit { .. }
            | Expr::FloatLit { .. }
            | Expr::StringLit { .. }
            | Expr::CharLit { .. }
            | Expr::BoolLit { .. }
            | Expr::None { .. }
            | Expr::PathExpr { .. } => {}
            Expr::Ident { name, .. } => {
                if self
                    .env
                    .find_enum_variant(std::slice::from_ref(name))
                    .is_none()
                {
                    self.record_name(name, bound);
                }
            }
            Expr::SelfRef { .. } => {
                let self_name = if self.env.get(crate::middle::PARAM_SELF).is_some() {
                    crate::middle::PARAM_SELF
                } else {
                    crate::middle::PARAM_ME
                };
                self.record_name(self_name, bound);
            }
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
            } => {
                self.scan_expr(left, bound);
                self.scan_expr(right, bound);
            }
            Expr::UnaryOp { operand, .. }
            | Expr::FieldAccess {
                object: operand, ..
            }
            | Expr::Some { value: operand, .. }
            | Expr::Ok { value: operand, .. }
            | Expr::Err { value: operand, .. }
            | Expr::Ref { value: operand, .. }
            | Expr::RefMut { value: operand, .. }
            | Expr::Deref { value: operand, .. }
            | Expr::Rebound { value: operand, .. }
            | Expr::Cast { value: operand, .. }
            | Expr::Length { value: operand, .. }
            | Expr::TryPropagate { value: operand, .. }
            | Expr::Withdraw {
                collection: operand,
                ..
            }
            | Expr::Loot {
                handle: operand, ..
            } => self.scan_expr(operand, bound),
            Expr::Call { callee, args, .. } => {
                self.scan_expr(callee, bound);
                for a in args {
                    self.scan_expr(a, bound);
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                self.scan_expr(receiver, bound);
                for a in args {
                    self.scan_expr(a, bound);
                }
            }
            Expr::ArrayLit { elements, .. } | Expr::TupleLit { elements, .. } => {
                for e in elements {
                    self.scan_expr(e, bound);
                }
            }
            Expr::HashMapLit { entries, .. } => {
                for (k, v) in entries {
                    self.scan_expr(k, bound);
                    self.scan_expr(v, bound);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.scan_expr(v, bound);
                }
            }
            Expr::IfExpr {
                condition,
                then_body,
                else_body,
                ..
            } => {
                self.scan_expr(condition, bound);
                self.scan_stmts(then_body, &mut bound.clone());
                self.scan_stmts(else_body, &mut bound.clone());
            }
            Expr::MatchExpr {
                scrutinee, arms, ..
            } => {
                self.scan_expr(scrutinee, bound);
                for arm in arms {
                    let mut ab = bound.clone();
                    Self::collect_pat(&arm.pattern, &mut ab);
                    self.scan_stmts(&arm.body, &mut ab);
                }
            }
            Expr::StringInterpolation { parts, .. } => {
                for p in parts {
                    if let StringPart::Expr(e) = p {
                        self.scan_expr(e, bound);
                    }
                }
            }
            Expr::TemplateLit { source, span } => {
                if let Some(parts) =
                    crate::middle::parse_template_interpolation_parts_with_span(source, *span)
                {
                    for p in &parts {
                        if let StringPart::Expr(e) = p {
                            self.scan_expr(e, bound);
                        }
                    }
                }
            }
            Expr::Closure { params, body, .. } => {
                let mut cb = bound.clone();
                for p in params {
                    if let Some(ref def) = p.default_value {
                        self.scan_expr(def, &cb);
                    }
                    cb.insert(p.name.clone());
                }
                self.scan_expr(body, &cb);
            }
            Expr::Lambda { params, body, .. } => {
                let mut cb = bound.clone();
                for p in params {
                    if let Some(ref def) = p.default_value {
                        self.scan_expr(def, &cb);
                    }
                    cb.insert(p.name.clone());
                }
                self.scan_stmts(body, &mut cb);
            }
            Expr::SideQuest { body, .. } => {
                self.scan_stmts(body, &mut bound.clone());
            }
        }
    }
}

fn collect_side_quest_free_vars(env: &Env, body: &[Stmt]) -> Vec<String> {
    let mut scanner = SideQuestFreeVarScanner {
        env,
        seen: rustc_hash::FxHashSet::default(),
        ordered: Vec::new(),
    };
    scanner.scan_stmts(body, &mut rustc_hash::FxHashSet::default());
    scanner.ordered
}
