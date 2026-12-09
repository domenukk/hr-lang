mod str_methods;
mod tmpl_cache;

pub(crate) use str_methods::{
    copy_hashmap_key_kind, decode_hashmap_key, encode_hashmap_key, eval_hashmap_method,
    eval_string_method,
};
pub(crate) use tmpl_cache::eval_template_interpolation;

use super::*;

// ── First-class template methods ────────────────────────────────

/// Auto-register HR-lang struct and enum types from a prompt-templates Frontmatter.
///
/// Walks `type_aliases` (explicit `types: [Name = type]` declarations) and
/// inline complex param types (e.g. `param = enum<A, B>` → PascalCase of param name).
pub(crate) fn register_frontmatter_types(env: &mut Env, fm: &md_tmpl::Frontmatter) {
    // 1. Explicit type aliases: types: [Priority = enum<High, Medium, Low>]
    for (name, var_type) in &fm.type_aliases {
        register_pt_type(env, name, var_type);
    }

    // 2. Inline complex param types: param = enum<A, B> → register PascalCase(param_name)
    for decl in &fm.declarations {
        match &decl.var_type {
            md_tmpl::VarType::Enum(_) | md_tmpl::VarType::Struct(_) => {
                // Only auto-register if not already covered by an explicit alias
                let pascal_name = md_tmpl::to_pascal_case(&decl.name);
                if !fm.type_aliases.contains_key(&pascal_name) {
                    register_pt_type(env, &pascal_name, &decl.var_type);
                }
            }
            _ => {}
        }
    }
}

/// Register a single prompt-templates VarType as an HR-lang type definition.
pub(crate) fn register_pt_type(env: &mut Env, name: &str, var_type: &md_tmpl::VarType) {
    match var_type {
        md_tmpl::VarType::Enum(variants) => {
            let hr_variants: Vec<(String, usize)> = variants
                .iter()
                .map(|v| (v.name.clone(), v.fields.len()))
                .collect();
            env.define_enum(name, hr_variants);
        }
        md_tmpl::VarType::Struct(fields) => {
            let field_names: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
            env.define_struct(name, field_names);
        }
        _ => {} // Scalar types don't need registration
    }
}

/// Convert an HR-Lang `Value` to a `md_tmpl::Value`.
pub(crate) fn hr_to_pt_value(val: &Value) -> md_tmpl::Value {
    match val {
        Value::Str(s) => md_tmpl::Value::Str(s.clone()),
        Value::Int(n) => md_tmpl::Value::Int(*n),
        Value::Float(f) => md_tmpl::Value::Float(*f),
        Value::Bool(b) => md_tmpl::Value::Bool(*b),
        Value::Array(items) => {
            let guard = items.lock().unwrap();
            md_tmpl::Value::list(guard.iter().map(hr_to_pt_value))
        }
        Value::Struct { fields, .. } => {
            md_tmpl::Value::new_struct(fields.iter().map(|(k, v)| (k.clone(), hr_to_pt_value(v))))
        }
        Value::Option(Some(inner)) => hr_to_pt_value(inner),
        Value::Option(None) => md_tmpl::Value::Str(String::new()),
        Value::Template(tmpl) => md_tmpl::Value::Tmpl(tmpl.clone()),
        _ => md_tmpl::Value::Str(format!("{val}")),
    }
}

pub(crate) fn eval_template_method(
    tmpl: &std::sync::Arc<md_tmpl::Template>,
    method: &str,
    args: &[Value],
    span: Span,
) -> EvalResult {
    match method {
        // tmpl's flex ctx // → render template with context
        "flex" => {
            let ctx_val = args.first().ok_or_else(|| {
                runtime_err_eval(
                    "💥 tmpl's flex needs a context arg. No context, no rizz! 📝",
                    span,
                )
            })?;
            let ctx_arc = match ctx_val {
                Value::TemplateContext(c) => c,
                _ => {
                    return Err(runtime_err_eval(
                        "💥 flex needs a template_context, not a {type_name}. Use tmpl's blank // to create one! 📋",
                        span,
                    ))
                }
            };
            let ctx_guard = ctx_arc.lock().unwrap_or_else(|e| {
                eprintln!("💥 Template context mutex poisoned in flex: {e}");
                e.into_inner()
            });
            tmpl.render_ctx(&ctx_guard).map(Value::Str).map_err(|e| {
                runtime_err_eval(
                    &format!("💥 Template render failed: {e} — template not in the mood? 😤"),
                    span,
                )
            })
        }
        // tmpl's flex_raw ctx // → render allowing extra context keys
        "flex_raw" => {
            let ctx_val = args
                .first()
                .ok_or_else(|| runtime_err_eval("💥 flex_raw needs a context arg. 📝", span))?;
            let ctx_arc = match ctx_val {
                Value::TemplateContext(c) => c,
                _ => {
                    return Err(runtime_err_eval(
                        "💥 flex_raw needs a template_context. 📋",
                        span,
                    ))
                }
            };
            let ctx_guard = ctx_arc.lock().unwrap_or_else(|e| {
                eprintln!("💥 Template context mutex poisoned in flex_raw: {e}");
                e.into_inner()
            });
            tmpl.render_ctx(&ctx_guard)
                .map(Value::Str)
                .map_err(|e| runtime_err_eval(&format!("💥 Raw render failed: {e} 🤯"), span))
        }
        // tmpl's blank // → empty context
        "blank" => {
            let ctx = md_tmpl::Context::new();
            Ok(Value::TemplateContext(std::sync::Arc::new(
                std::sync::Mutex::new(ctx),
            )))
        }
        // tmpl's blank_full // → context pre-filled with defaults
        "blank_full" => {
            let ctx = tmpl.defaults_context();
            Ok(Value::TemplateContext(std::sync::Arc::new(
                std::sync::Mutex::new(ctx),
            )))
        }
        // tmpl's peek_at // → template metadata
        "peek_at" => {
            let decls = tmpl.declarations();
            let mut lines = Vec::new();
            lines.push("Template Info 📋".to_string());
            for d in decls {
                let mut line = format!("  - {} = {}", d.name, d.var_type);
                if let Some(default) = &d.default_value {
                    line.push_str(&format!(" := {default}"));
                }
                lines.push(line);
            }
            lines.push(format!("  Param count: {}", decls.len()));
            Ok(Value::Str(lines.join("\n")))
        }
        _ => Err(runtime_err_eval(
            &format!("💥 No template method '{method}'. Try: flex, blank, peek_at 📖"),
            span,
        )),
    }
}

pub(crate) fn eval_template_ctx_method(
    ctx_arc: &std::sync::Arc<std::sync::Mutex<md_tmpl::Context>>,
    method: &str,
    args: &[Value],
    span: Span,
) -> EvalResult {
    match method {
        // ctx's put_on key / val // → set a key-value pair
        "put_on" => {
            if args.len() < 2 {
                return Err(runtime_err_eval(
                    "💥 ctx's put_on needs key and value! 📝",
                    span,
                ));
            }
            let key = expect_str_val(Some(&args[0]), span)?;
            let pt_val = hr_to_pt_value(&args[1]);
            ctx_arc
                .lock()
                .unwrap_or_else(|e| {
                    eprintln!("💥 Context mutex poisoned in put_on: {e}");
                    e.into_inner()
                })
                .set(&key, pt_val);
            Ok(Value::Void)
        }
        _ => Err(runtime_err_eval(
            &format!("💥 No template_context method '{method}'. Try: put_on 📖"),
            span,
        )),
    }
}

/// Evaluate a method call on a Channel (pipeline) value.
pub(crate) fn eval_channel_method(
    sender: &std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Sender<Value>>>,
    receiver: &std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<Value>>>,
    method: &str,
    args: &[Value],
    span: Span,
) -> EvalResult {
    match method {
        "send" => {
            if let Some(val) = args.first() {
                sender.lock().unwrap().send(val.clone()).map_err(|err| {
                    runtime_err_eval(
                        &format!(
                            "💥 pipeline send failed ({err}). Channel is closed — your memo was shredded! 📭"
                        ),
                        span,
                    )
                })?;
                Ok(Value::Void)
            } else {
                Err(runtime_err_eval(
                    "💥 pipeline send needs a value. What are you trying to send? 📬",
                    span,
                ))
            }
        }
        "recv" => match receiver.lock().unwrap().recv() {
            Ok(val) => Ok(val),
            Err(err) => Err(runtime_err_eval(
                &format!(
                    "💥 pipeline recv failed ({err}). Channel is closed — no more memos in the pipeline! 📭"
                ),
                span,
            )),
        },
        "try_recv" => match receiver.lock().unwrap().try_recv() {
            Ok(val) => Ok(Value::Option(Some(Box::new(val)))),
            Err(std::sync::mpsc::TryRecvError::Empty) => Ok(Value::Option(None)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(runtime_err_eval(
                "💥 pipeline try_recv: channel disconnected! 📭",
                span,
            )),
        },
        _ => Err(runtime_err_eval(
            &format!("💥 No pipeline method '{method}'. Try: send, recv, try_recv 📫"),
            span,
        )),
    }
}

pub(crate) fn eval_field_access(
    env: &mut Env,
    object: &Expr,
    field: &str,
    span: Span,
) -> EvalResult {
    // Fast path: direct borrow from Env when object is an identifier or `me`/`self` (avoids cloning the entire Struct FxHashMap)
    let direct_name = match object {
        Expr::Ident { name, .. } => Some(name.as_str()),
        Expr::SelfRef { .. } => Some(if env.get("self").is_some() {
            "self"
        } else {
            "me"
        }),
        _ => None,
    };
    if let Some(var_name) = direct_name {
        if let Some(Value::Struct { name, fields }) = env.get(var_name) {
            if let Some(false) = env.is_field_public(name, field) {
                let defining_module = name.rfind("::").map(|i| &name[..i]);
                if !is_same_or_child_module_rt(env.current_module(), defining_module) {
                    return Err(runtime_err_eval(
                        &format!(
                            "💥 Field '{field}' on '{name}' is private. \
                             That's confidential employee data! 🔒"
                        ),
                        span,
                    ));
                }
            }
            return fields.get(field).cloned().ok_or_else(|| {
                runtime_err_eval(&format!("💥 No field '{field}' on this struct. 🔍"), span)
            });
        }
    }

    let val = eval_expr(env, object)?;
    let mut current = val;
    while let Value::Ref(ref target) | Value::RefMut(ref target) = current {
        current = resolve_target_read(env, target, span)?;
    }
    match current {
        Value::Struct {
            ref name,
            ref fields,
            ..
        } => {
            // R4: Check field visibility
            if let Some(false) = env.is_field_public(name, field) {
                let defining_module = name.rfind("::").map(|i| &name[..i]);
                if !is_same_or_child_module_rt(env.current_module(), defining_module) {
                    return Err(runtime_err_eval(
                        &format!(
                            "💥 Field '{field}' on '{name}' is private. \
                             That's confidential employee data! 🔒"
                        ),
                        span,
                    ));
                }
            }
            fields.get(field).cloned().ok_or_else(|| {
                runtime_err_eval(&format!("💥 No field '{field}' on this struct. 🔍"), span)
            })
        }
        Value::Tuple(elems) => {
            let idx: usize = field.parse().map_err(|err| {
                runtime_err_eval(
                    &format!("💥 Invalid tuple field '{field}' ({err}). Use numbers! 🔢"),
                    span,
                )
            })?;
            elems
                .get(idx)
                .cloned()
                .ok_or_else(|| runtime_err_eval("💥 Tuple index out of bounds. 🚧", span))
        }
        _ => Err(runtime_err_eval(
            &format!("💥 Can't access field on {}. 🔍", current.type_name()),
            span,
        )),
    }
}

pub(crate) fn eval_index(env: &mut Env, object: &Expr, index: &Expr, span: Span) -> EvalResult {
    let mut obj = eval_expr(env, object)?;
    while let Value::Ref(ref target) | Value::RefMut(ref target) = obj.clone() {
        obj = resolve_target_read(env, target, span)?;
    }
    // Unwrap single-element ArrayLit: @["key"] parses as Index { index: ArrayLit(["key"]) }
    let effective_index = match index {
        Expr::ArrayLit { elements, .. } if elements.len() == 1 => &elements[0],
        other => other,
    };
    let mut idx = eval_expr(env, effective_index)?;
    while let Value::Ref(ref target) | Value::RefMut(ref target) = idx.clone() {
        idx = resolve_target_read(env, target, span)?;
    }
    match (&obj, &idx) {
        (Value::Array(arr), Value::Int(i)) => {
            if *i < 0 {
                return Err(runtime_err_eval(
                    "💥 Negative array index is NOT it bestie! Keep it positive! 🚧",
                    span,
                ));
            }
            let arr_ref = arr.lock().unwrap();
            let idx = *i as usize;
            arr_ref.get(idx).cloned().ok_or_else(|| {
                runtime_err_eval("💥 Array index out of bounds. Stay in your lane! 🚧", span)
            })
        }
        (Value::Str(s), Value::Int(i)) => {
            if *i < 0 {
                return Err(runtime_err_eval(
                    "💥 Negative string index is NOT it bestie! Keep it positive! 🚧",
                    span,
                ));
            }
            let idx = *i as usize;
            s.chars()
                .nth(idx)
                .map(Value::Char)
                .ok_or_else(|| runtime_err_eval("💥 String index out of bounds. 🚧", span))
        }
        (
            Value::HashMap(map),
            key_val @ (Value::Str(_) | Value::Int(_) | Value::Bool(_) | Value::Char(_)),
        ) => {
            let key = encode_hashmap_key(map, Some(key_val), false, span)?;
            map.lock().unwrap().get(&key).cloned().ok_or_else(|| {
                runtime_err_eval(
                    &format!("💥 Key '{key_val}' not found in hashmap. 🔑"),
                    span,
                )
            })
        }
        (Value::Tuple(elems), Value::Int(i)) => {
            if *i < 0 {
                return Err(runtime_err_eval(
                    "💥 Negative tuple index is NOT it bestie! Keep it positive! 🚧",
                    span,
                ));
            }
            let idx = *i as usize;
            elems
                .get(idx)
                .cloned()
                .ok_or_else(|| runtime_err_eval("💥 Tuple index out of bounds. 🚧", span))
        }
        // Fallback: if indexing HashMap with a single-element array, extract the scalar key
        (Value::HashMap(map), Value::Array(arr)) => {
            let arr_ref = arr.lock().unwrap();
            if arr_ref.len() == 1 {
                return match encode_hashmap_key(map, Some(&arr_ref[0]), false, span) {
                    Ok(key) => {
                        let disp = &arr_ref[0];
                        map.lock().unwrap().get(&key).cloned().ok_or_else(|| {
                            runtime_err_eval(
                                &format!("💥 Key '{disp}' not found in hashmap. 🔑"),
                                span,
                            )
                        })
                    }
                    Err(_non_scalar_err) => Err(runtime_err_eval(
                        &format!(
                            "💥 Can't index {} with {}. 📇",
                            obj.type_name(),
                            idx.type_name()
                        ),
                        span,
                    )),
                };
            }
            Err(runtime_err_eval(
                &format!(
                    "💥 Can't index {} with {}. 📇",
                    obj.type_name(),
                    idx.type_name()
                ),
                span,
            ))
        }
        _ => Err(runtime_err_eval(
            &format!(
                "💥 Can't index {} with {}. 📇",
                obj.type_name(),
                idx.type_name()
            ),
            span,
        )),
    }
}

pub(crate) fn eval_array_lit(env: &mut Env, elements: &[Expr]) -> EvalResult {
    let mut vals = Vec::with_capacity(elements.len());
    for e in elements {
        let val = eval_expr(env, e)?;
        env.ghost_moved_crashout_var(e);
        vals.push(val);
    }
    Ok(Value::Array(Arc::new(Mutex::new(vals))))
}

pub(crate) fn eval_tuple_lit(env: &mut Env, elements: &[Expr]) -> EvalResult {
    let mut vals = Vec::with_capacity(elements.len());
    for e in elements {
        let val = eval_expr(env, e)?;
        env.ghost_moved_crashout_var(e);
        vals.push(val);
    }
    Ok(Value::Tuple(vals))
}

pub(crate) fn eval_hashmap_lit(env: &mut Env, entries: &[(Expr, Expr)]) -> EvalResult {
    let arc_map = Arc::new(Mutex::new(FxHashMap::default()));
    for (k_expr, v_expr) in entries {
        let key = eval_expr(env, k_expr)?;
        let val = eval_expr(env, v_expr)?;
        env.ghost_moved_crashout_var(v_expr);
        let key_str = encode_hashmap_key(&arc_map, Some(&key), true, k_expr.span())
            .unwrap_or_else(|_non_scalar_err| format!("{key}"));
        arc_map.lock().unwrap().insert(key_str, val);
    }
    Ok(Value::HashMap(arc_map))
}

pub(crate) fn eval_struct_lit(
    env: &mut Env,
    name: &str,
    fields: &[(String, Expr)],
    _span: Span,
) -> EvalResult {
    let mut field_vals = FxHashMap::default();
    for (fname, fexpr) in fields {
        let val = eval_expr(env, fexpr)?;
        env.ghost_moved_crashout_var(fexpr);
        field_vals.insert(fname.clone(), val);
    }
    Ok(Value::Struct {
        name: name.to_string(),
        fields: field_vals,
    })
}

pub(crate) fn eval_if_expr(
    env: &mut Env,
    condition: &Expr,
    then_body: &[Stmt],
    else_body: &[Stmt],
) -> EvalResult {
    if eval_cond(env, condition)? {
        eval_block(env, then_body)
    } else {
        eval_block(env, else_body)
    }
}

pub(crate) fn eval_closure(env: &Env, params: &[Param], body: &Expr) -> EvalResult {
    let closure_body = match crate::middle::ghosting::unwrap_closure_block_body(Some(body), None) {
        (None, Some(stmts)) => ClosureBody::Block(stmts.to_vec()),
        _ => ClosureBody::Expr(body.clone()),
    };
    Ok(Value::Closure(Arc::new(value::ClosureValue {
        params: params.to_vec().into_boxed_slice(),
        body: closure_body,
        captures: env.all_bindings().into_boxed_slice(),
    })))
}

pub(crate) fn eval_lambda(env: &Env, params: &[Param], body: &[Stmt]) -> EvalResult {
    Ok(Value::Closure(Arc::new(value::ClosureValue {
        params: params.to_vec().into_boxed_slice(),
        body: ClosureBody::Block(body.to_vec()),
        captures: env.all_bindings().into_boxed_slice(),
    })))
}

pub(crate) fn eval_cast(
    env: &mut Env,
    value: &Expr,
    target_type: &HrType,
    span: Span,
) -> EvalResult {
    let val = eval_expr(env, value)?;
    match (val, target_type) {
        (v, HrType::SizedInt(kind)) => v.cast_to_sized_int(*kind, span),
        (Value::SizedInt { bits, .. }, HrType::Int) => Ok(Value::Int(bits as i64)),
        (Value::SizedInt { bits, kind }, HrType::Float) => Ok(Value::Float(if kind.is_signed() {
            (bits as i64) as f64
        } else {
            bits as f64
        })),
        (Value::SizedInt { bits, kind }, HrType::Str) => Ok(Value::Str(if kind.is_signed() {
            (bits as i64).to_string()
        } else {
            bits.to_string()
        })),
        (Value::SizedInt { bits, .. }, HrType::Bool) => Ok(Value::Bool(bits != 0)),
        (Value::SizedInt { bits, .. }, HrType::Char) => {
            let c = char::from_u32(bits as u32)
                .ok_or_else(|| runtime_err_eval("💥 Invalid char code. 🎭", span))?;
            Ok(Value::Char(c))
        }
        (Value::Int(n), HrType::Float) => Ok(Value::Float(n as f64)),
        (Value::Float(f), HrType::Int) => Ok(Value::Int(f as i64)),
        (Value::Int(n), HrType::Str) => Ok(Value::Str(n.to_string())),
        (Value::Float(f), HrType::Str) => Ok(Value::Str(f.to_string())),
        (Value::Bool(b), HrType::Str) => Ok(Value::Str(if b { "love" } else { "nah" }.to_string())),
        (Value::Str(s), HrType::Int) => match s.trim().parse::<i64>() {
            Ok(n) => Ok(Value::Int(n)),
            Err(_not_int) => {
                if env.get_function("hr_io_write_u8").is_some()
                    || env.get_function("hr_memory_write_u8").is_some()
                    || env.get_function("hr_memory_read_u8").is_some()
                    || env.get_function("can_haz_mem8").is_some()
                {
                    let addr = crate::stdlib::rust_bridge::intern_string_in_simulated_memory(&s);
                    Ok(Value::Int(addr))
                } else {
                    Ok(Value::Int(0))
                }
            }
        },
        (Value::Str(s), HrType::Float) => match s.trim().parse::<f64>() {
            Ok(f) => Ok(Value::Float(f)),
            Err(_not_float) => Ok(Value::Float(0.0)),
        },
        (Value::Int(n), HrType::Int) => Ok(Value::Int(n)),
        (Value::Float(f), HrType::Float) => Ok(Value::Float(f)),
        (Value::Str(s), HrType::Str) => Ok(Value::Str(s)),
        (Value::Bool(b), HrType::Int) => Ok(Value::Int(i64::from(b))),
        (Value::Bool(b), HrType::Float) => Ok(Value::Float(if b { 1.0 } else { 0.0 })),
        (Value::Bool(b), HrType::Bool) => Ok(Value::Bool(b)),
        (Value::Char(c), HrType::Str) => Ok(Value::Str(c.to_string())),
        (Value::Char(c), HrType::Char) => Ok(Value::Char(c)),
        (Value::Char(c), HrType::Int) => Ok(Value::Int(c as i64)),
        (Value::Struct { name, fields }, HrType::Generic(gname, _)) if name == *gname => {
            Ok(Value::Struct { name, fields })
        }
        (Value::Int(n), HrType::Char) => {
            let c = char::from_u32(n as u32)
                .ok_or_else(|| runtime_err_eval("💥 Invalid char code. 🎭", span))?;
            Ok(Value::Char(c))
        }
        (v, _) => Err(runtime_err_eval(
            &format!("💥 Can't cast {} to target type. 🎭", v.type_name()),
            span,
        )),
    }
}

pub(crate) fn eval_range(env: &mut Env, start: &Expr, end: &Expr, inclusive: bool) -> EvalResult {
    let s = eval_expr(env, start)?;
    let e = eval_expr(env, end)?;
    let s_int = match s {
        Value::Int(n) => n,
        _ => {
            return Err(runtime_err_eval(
                "💥 Range bounds must be d-_-bs (integers). Can't range over vibes! 🔢",
                dummy_span(),
            ))
        }
    };
    let e_int = match e {
        Value::Int(n) => n,
        _ => {
            return Err(runtime_err_eval(
                "💥 Range bounds must be d-_-bs (integers). Can't range over vibes! 🔢",
                dummy_span(),
            ))
        }
    };
    let vals: Vec<Value> = if inclusive {
        (s_int..=e_int).map(Value::Int).collect()
    } else {
        (s_int..e_int).map(Value::Int).collect()
    };
    Ok(Value::Array(Arc::new(Mutex::new(vals))))
}

pub(crate) fn eval_string_interp(env: &mut Env, parts: &[StringPart]) -> EvalResult {
    // Estimate capacity: sum of literal lengths + some headroom for expressions
    let estimated_len: usize = parts
        .iter()
        .map(|p| match p {
            StringPart::Literal(s) => s.len(),
            StringPart::Expr(_) => 16, // reasonable guess for formatted values
        })
        .sum();
    let mut result = String::with_capacity(estimated_len);
    for part in parts {
        match part {
            StringPart::Literal(s) => result.push_str(s),
            StringPart::Expr(expr) => {
                let val = eval_expr(env, expr)?;
                result.push_str(&format_val(env, &val));
            }
        }
    }
    Ok(Value::Str(result))
}

pub(crate) fn eval_length(env: &mut Env, value: &Expr, span: Span) -> EvalResult {
    if let Expr::Ident { name, .. } = value {
        if let Some(v) = env.get(name) {
            match v {
                Value::Array(arr) => return Ok(Value::Int(arr.lock().unwrap().len() as i64)),
                Value::Str(s) => return Ok(Value::Int(s.len() as i64)),
                Value::HashMap(map) => return Ok(Value::Int(map.lock().unwrap().len() as i64)),
                Value::Tuple(t) => return Ok(Value::Int(t.len() as i64)),
                _ => {}
            }
        }
    }
    let val = eval_expr(env, value)?;
    let mut current = val;
    while let Value::Ref(ref target) | Value::RefMut(ref target) = current {
        current = resolve_target_read(env, target, span)?;
    }
    match &current {
        Value::Array(arr) => Ok(Value::Int(arr.lock().unwrap().len() as i64)),
        Value::Str(s) => Ok(Value::Int(s.len() as i64)),
        Value::HashMap(map) => Ok(Value::Int(map.lock().unwrap().len() as i64)),
        Value::Tuple(t) => Ok(Value::Int(t.len() as i64)),
        _ => Err(runtime_err_eval(
            &format!("💥 Can't get length of {}. 📏", current.type_name()),
            span,
        )),
    }
}

pub(crate) fn eval_try_propagate(env: &mut Env, value: &Expr, span: Span) -> EvalResult {
    let val = eval_expr(env, value)?;
    match val {
        Value::Result(Ok(inner)) => Ok(*inner),
        Value::Result(Err(err)) => Err(EvalError::Signal(Signal::Return(Value::Result(Err(err))))),
        Value::Option(Some(inner)) => Ok(*inner),
        Value::Option(None) => Err(EvalError::Signal(Signal::Return(Value::Option(None)))),
        _ => Err(runtime_err_eval(
            "💥 sep only works on Result/Option. 🤔",
            span,
        )),
    }
}

pub(crate) fn eval_path_expr(env: &Env, segments: &[String], span: Span) -> EvalResult {
    let full_name = segments.join("::");
    if let Some(val) = env.get(&full_name).or_else(|| env.get_function(&full_name)) {
        return Ok(val.clone());
    }
    if let Some((enum_name, variant, 0)) = env.find_enum_variant(segments) {
        return Ok(Value::new_enum(enum_name, variant, Vec::new()));
    }
    Err(EvalError::single_error(runtime_err(
        format!("💥 Path '{full_name}' not found. 🔍"),
        span,
    )))
}

pub(crate) fn eval_yeet(env: &mut Env, collection: &Expr, value: &Expr, span: Span) -> EvalResult {
    if let Expr::Ident { name, .. } = collection {
        if let Some(iv) = try_eval_int_leaf(env, value) {
            if let Some(binding) = env.get_binding(name) {
                if let Value::Array(arr) = &binding.value {
                    arr.lock().unwrap().push(Value::Int(iv));
                    return Ok(Value::Void);
                }
            }
        }
        let is_arr = env
            .get_binding(name)
            .is_some_and(|b| matches!(b.value, Value::Array(_)));
        if is_arr {
            let val = eval_expr(env, value)?;
            env.ghost_moved_crashout_var(value);
            if let Some(binding) = env.get_binding(name) {
                if let Value::Array(arr) = &binding.value {
                    arr.lock().unwrap().push(val);
                    return Ok(Value::Void);
                }
            }
        }
    }
    let mut col = eval_expr(env, collection)?;
    while let Value::RefMut(ref target) = col.clone() {
        col = resolve_target_read(env, target, span)?;
    }
    let val = eval_expr(env, value)?;
    match col {
        Value::Array(arr) => {
            arr.lock().unwrap().push(val);
            env.ghost_moved_crashout_var(value);
            Ok(Value::Void)
        }
        _ => Err(runtime_err_eval("💥 yeet only works on arrays. 📦", span)),
    }
}

pub(crate) fn eval_withdraw(env: &mut Env, collection: &Expr, span: Span) -> EvalResult {
    if let Expr::Ident { name, .. } = collection {
        if let Some(Value::Array(arr)) = env.get(name) {
            let popped = arr.lock().unwrap().pop();
            return Ok(Value::Option(popped.map(Box::new)));
        }
    }
    let mut col = eval_expr(env, collection)?;
    while let Value::RefMut(ref target) = col.clone() {
        col = resolve_target_read(env, target, span)?;
    }
    match col {
        Value::Array(arr) => {
            let popped = arr.lock().unwrap().pop();
            Ok(Value::Option(popped.map(Box::new)))
        }
        _ => Err(runtime_err_eval(
            "💥 withdraw only works on arrays. 📦",
            span,
        )),
    }
}

pub(crate) fn eval_stdlib_call(
    env: &mut Env,
    segments: &[String],
    args: &[Expr],
    span: Span,
) -> EvalResult {
    let mut arg_vals: Vec<Value> = args
        .iter()
        .map(|a| eval_expr(env, a))
        .collect::<Result<_, _>>()?;
    let module = segments.first().map_or("", |s| s.as_str());
    let func = segments.last().map_or("", |s| s.as_str());

    if module == "fmt" && func == "format" {
        for arg in arg_vals.iter_mut().skip(1) {
            if matches!(arg, Value::Ref(_) | Value::RefMut(_)) {
                *arg = Value::Str(format_val(env, arg));
            }
        }
    } else if module == "hr" && func == "performance_review" {
        for arg in &mut arg_vals {
            while let Value::Ref(target) | Value::RefMut(target) = arg.clone() {
                *arg = resolve_target_read(env, &target, span)?;
            }
        }
    }

    if module == "thread" && func == "spawn" {
        if arg_vals.is_empty() {
            return Err(runtime_err_eval(
                "💥 thread::spawn expects at least 1 argument. 🧵",
                span,
            ));
        }
        let func_val = arg_vals[0].clone();
        let thread_args = arg_vals[1..].to_vec();

        let mut thread_env = env.clone();
        thread_env.clear_scopes();

        std::thread::spawn(move || {
            let result = call_value(&mut thread_env, &func_val, &thread_args, span);
            if let Err(e) = result {
                eprintln!("💥 Thread execution failed: {:?}", e);
            }
        });

        return Ok(Value::Void);
    }

    // Try vibe_check crate bindings first (e.g., rx::vibes_with)
    if let Some(result) = crate::hookups::try_call_hookup(module, func, &arg_vals, span) {
        return result.map_err(EvalError::from_errors);
    }

    // Fall through to built-in stdlib
    crate::stdlib::call_stdlib(module, func, &arg_vals, span).map_err(EvalError::from_errors)
}

// ── Pattern matching ────────────────────────────────────────────

pub(crate) fn match_pattern(val: &Value, pattern: &Pattern) -> Option<Vec<(String, Value)>> {
    match pattern {
        Pattern::Wildcard => Some(vec![]),
        Pattern::Ident(name) => {
            if let Value::Enum(ev) = val {
                if name.bytes().next().is_some_and(|b| b.is_ascii_uppercase()) {
                    return (name == &ev.variant && ev.data.is_empty()).then_some(vec![]);
                }
            }
            Some(vec![(name.clone(), val.clone())])
        }
        Pattern::Literal(expr) => match_literal(val, expr),
        Pattern::Some(inner) => match val {
            Value::Option(Some(v)) => match_pattern(v, inner),
            _ => None,
        },
        Pattern::None => matches!(val, Value::Option(None)).then_some(vec![]),
        Pattern::Ok(inner) => match val {
            Value::Result(Ok(v)) => match_pattern(v, inner),
            _ => None,
        },
        Pattern::Err(inner) => match val {
            Value::Result(Err(v)) => match_pattern(v, inner),
            _ => None,
        },
        Pattern::Tuple(pats) => {
            let Value::Tuple(vals) = val else { return None };
            if vals.len() != pats.len() {
                return None;
            }
            let mut bindings = vec![];
            for (p, v) in pats.iter().zip(vals.iter()) {
                bindings.extend(match_pattern(v, p)?);
            }
            Some(bindings)
        }
        Pattern::Variant { path, bindings } => match_variant(val, path, bindings),
        Pattern::Struct {
            path,
            fields: pat_fields,
            ..
        } => {
            if matches!(val, Value::Enum(_)) {
                let bindings: Vec<Pattern> = pat_fields.iter().map(|(_, p)| p.clone()).collect();
                return match_variant(val, path, &bindings);
            }
            let Value::Struct {
                name,
                fields: val_fields,
            } = val
            else {
                return None;
            };
            let joined = path.join("::");
            let matches_name =
                name == &joined || name.rsplit("::").next() == path.last().map(String::as_str);
            if !matches_name {
                return None;
            }
            let mut bindings = Vec::new();
            for (fname, fpat) in pat_fields {
                let fval = val_fields.get(fname)?;
                bindings.extend(match_pattern(fval, fpat)?);
            }
            Some(bindings)
        }
    }
}

pub(crate) fn eval_loop(env: &mut Env, body: &[Stmt]) -> EvalResult {
    let declares_vars = block_declares_vars(body);
    loop {
        let step_res = if declares_vars {
            eval_block_discard_with_scope(env, body)
        } else {
            eval_block_discard_no_scope(env, body)
        };
        match step_res {
            Ok(()) => {}
            Err(EvalError::Signal(sig)) => match sig {
                Signal::Break(v) => return Ok(v.unwrap_or_else(|| Value::Void)),
                Signal::Continue => continue,
                Signal::Return(v) => return Err(EvalError::Signal(Signal::Return(v))),
            },
            Err(e) => return Err(e),
        }
    }
}

#[inline(always)]
pub(crate) fn eval_break(env: &mut Env, value: &Option<Expr>) -> EvalResult {
    let val = value
        .as_ref()
        .map(|expr| eval_expr(env, expr))
        .transpose()?;
    Err(EvalError::Signal(Signal::Break(val)))
}

#[inline(always)]
pub(crate) fn eval_return(env: &mut Env, value: &Option<Expr>) -> EvalResult {
    let val = match value {
        Some(expr) => {
            if let Some(iv) = try_eval_int_expr(env, expr) {
                Value::Int(iv)
            } else {
                let v = eval_expr(env, expr)?;
                env.ghost_moved_crashout_var(expr);
                v
            }
        }
        None => Value::Void,
    };
    Err(EvalError::Signal(Signal::Return(val)))
}

pub(crate) fn eval_array_fold(
    arr: &Arc<Mutex<Vec<Value>>>,
    args: &[Value],
    env: &mut Env,
    span: Span,
) -> EvalResult {
    if args.len() < 2 {
        return Err(runtime_err_eval(
            "💥 fold needs initial value and function. 🎯",
            span,
        ));
    }
    let mut acc = args[0].clone();
    let func = &args[1];
    for item in arr.lock().unwrap().iter() {
        acc = call_value(env, func, &[acc, item.clone()], span)?;
    }
    Ok(acc)
}

pub(crate) fn match_literal(val: &Value, expr: &Expr) -> Option<Vec<(String, Value)>> {
    let lit_val = match expr {
        Expr::IntLit { value, .. } => Value::Int(*value),
        Expr::FloatLit { value, .. } => match value.parse() {
            Ok(f) => Value::Float(f),
            Err(_parse_err) => return None,
        },
        Expr::StringLit { value, .. } => Value::Str(value.clone()),
        Expr::CharLit { value, .. } => Value::Char(*value),
        Expr::BoolLit { value, .. } => Value::Bool(*value),
        _ => return None,
    };
    if val.is_equal(&lit_val) {
        Some(vec![])
    } else {
        None
    }
}

pub(crate) fn match_variant(
    val: &Value,
    path: &[String],
    binding_pats: &[Pattern],
) -> Option<Vec<(String, Value)>> {
    if let Value::Enum(ev) = val {
        let pat_variant = path.last()?;
        if &ev.variant != pat_variant || ev.data.len() != binding_pats.len() {
            return None;
        }
        let mut bindings = Vec::with_capacity(binding_pats.len());
        for (p, v) in binding_pats.iter().zip(ev.data.iter()) {
            match p {
                Pattern::Wildcard => {}
                Pattern::Ident(name)
                    if !matches!(v, Value::Enum(_))
                        || !name.bytes().next().is_some_and(|b| b.is_ascii_uppercase()) =>
                {
                    bindings.push((name.clone(), v.clone()));
                }
                _ => bindings.extend(match_pattern(v, p)?),
            }
        }
        Some(bindings)
    } else {
        None
    }
}

// ── Helpers ─────────────────────────────────────────────────────

pub(crate) fn is_truthy(val: &Value) -> bool {
    match val {
        Value::Bool(b) => *b,
        Value::Int(n) => *n != 0,
        Value::Float(n) => *n != 0.0 && !n.is_nan(),
        Value::Str(s) => !s.is_empty(),
        Value::Array(arr) => !arr.lock().unwrap().is_empty(),
        Value::HashMap(map) => !map.lock().unwrap().is_empty(),
        Value::Option(opt) => opt.is_some(),
        Value::Void => false,
        _ => true,
    }
}

pub(crate) fn value_to_iterable(val: Value, span: Span) -> Result<Vec<Value>, EvalError> {
    match val {
        Value::Array(arr) => Ok(arr.lock().unwrap().clone()),
        Value::Str(s) => {
            let chars: Vec<Value> = s.chars().map(Value::Char).collect();
            Ok(chars)
        }
        Value::HashMap(map) => {
            let pairs: Vec<Value> = map
                .lock()
                .unwrap()
                .iter()
                .map(|(k, v)| Value::Tuple(vec![decode_hashmap_key(&map, k), v.clone()]))
                .collect();
            Ok(pairs)
        }
        _ => Err(runtime_err_eval(
            "💥 Can't iterate over this. Not iterable! 🔄",
            span,
        )),
    }
}

pub(crate) fn expect_int(val: &Value, span: Span) -> Result<i64, EvalError> {
    match val {
        Value::Int(n) => Ok(*n),
        _ => Err(runtime_err_eval("💥 Expected d-_-b (integer). 🔢", span)),
    }
}

pub(crate) fn expect_str_val(val: Option<&Value>, span: Span) -> Result<String, EvalError> {
    match val {
        Some(Value::Str(s)) => Ok(s.clone()),
        _ => Err(runtime_err_eval(
            "💥 Expected $_$ (string) argument. 🧵",
            span,
        )),
    }
}

pub(crate) fn compare_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => match x.partial_cmp(y) {
            Some(ord) => ord,
            None => std::cmp::Ordering::Equal,
        },
        (Value::Str(x), Value::Str(y)) => x.cmp(y),
        _ => std::cmp::Ordering::Equal,
    }
}

/// R4: Check if `current` module is the same as or a child of `defining` module.
/// Used for runtime visibility enforcement.
pub(crate) fn is_same_or_child_module_rt(current: Option<&str>, defining: Option<&str>) -> bool {
    match (current, defining) {
        // No defining module means top-level — always accessible
        (_, None) => true,
        // No current module accessing a module-scoped item — deny
        (None, Some(_)) => false,
        // Same module or current is a child of defining
        (Some(cur), Some(def)) => cur == def || cur.starts_with(&format!("{def}::")),
    }
}

pub(crate) fn runtime_err_eval(msg: &str, span: Span) -> EvalError {
    EvalError::single_error(runtime_err(msg.to_string(), span))
}

pub(crate) fn eval_array_method(
    arr: &Arc<Mutex<Vec<Value>>>,
    method: &str,
    args: &[Value],
    env: &mut Env,
    span: Span,
) -> EvalResult {
    match method {
        "len" => Ok(Value::Int(arr.lock().unwrap().len() as i64)),
        "is_empty" => Ok(Value::Bool(arr.lock().unwrap().is_empty())),
        "clear" => {
            arr.lock().unwrap().clear();
            Ok(Value::Void)
        }
        "map" => eval_array_higher_order(arr, args, env, span, "map"),
        "filter" => eval_array_higher_order(arr, args, env, span, "filter"),
        "fold" => eval_array_fold(arr, args, env, span),
        "reverse" => {
            let mut v = arr.lock().unwrap().clone();
            v.reverse();
            Ok(Value::Array(Arc::new(Mutex::new(v))))
        }
        "sort" => {
            let mut v = arr.lock().unwrap().clone();
            v.sort_by(compare_values);
            Ok(Value::Array(Arc::new(Mutex::new(v))))
        }
        "contains" => {
            if let Some(target) = args.first() {
                let found = arr.lock().unwrap().iter().any(|v| v.is_equal(target));
                Ok(Value::Bool(found))
            } else {
                Err(runtime_err_eval("💥 contains needs an argument. 🔍", span))
            }
        }
        "join" => {
            let sep = match args.first() {
                Some(Value::Str(s)) => s.as_str(),
                _ => "",
            };
            let items: Vec<String> = arr.lock().unwrap().iter().map(|v| format!("{v}")).collect();
            Ok(Value::Str(items.join(sep)))
        }
        _ => Err(runtime_err_eval(
            &format!("💥 Unknown array method '{method}'. 🔍"),
            span,
        )),
    }
}

pub(crate) fn eval_array_higher_order(
    arr: &Arc<Mutex<Vec<Value>>>,
    args: &[Value],
    env: &mut Env,
    span: Span,
    kind: &str,
) -> EvalResult {
    let func = args.first().ok_or_else(|| {
        runtime_err_eval(&format!("💥 {kind} needs a function argument. 🎯"), span)
    })?;
    let items = arr.lock().unwrap().clone();
    let mut result = Vec::new();
    for item in items {
        let call_result = call_value(env, func, std::slice::from_ref(&item), span)?;
        match kind {
            "map" => result.push(call_result),
            "filter" if is_truthy(&call_result) => result.push(item),
            _ => {}
        }
    }
    Ok(Value::Array(Arc::new(Mutex::new(result))))
}
