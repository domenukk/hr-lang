//! Prompt-templates crate binding for HR-Lang — out as the `rizz` module.
//!
//! Templates are the ultimate form of rizz — carefully crafted charisma
//! that makes your prompts irresistible. This module wraps the
//! `prompt-templates` crate for inline template construction, file loading,
//! context building, and rendering — all through the hookup bridge handle
//! system.
//!
//! ## HR-Lang API
//!
//! | HR Name              | Rust Original              | Description                             |
//! |----------------------|----------------------------|-----------------------------------------|
//! | `rizz::ayo`          | `Template::from_source`    | Create template from inline source      |
//! | `rizz::yoink`        | `load_template`            | Load a .tmpl.md file from a directory   |
//! | `rizz::blank`        | `Context::new`             | Create an empty context                 |
//! | `rizz::put_on`       | `ctx.set`                  | Set a key-value pair on a context       |
//! | `rizz::flex`         | `tmpl.render`              | Render a template with a context        |
//! | `rizz::flex_raw`     | `tmpl.render_allowing_extra` | Render allowing extra context keys    |
//! | `rizz::dump`         | drop                       | Release a template or context handle    |
//! | `rizz::peek_at`      | template info              | Get template metadata                   |
//! | `rizz::blank_full`   | `tmpl.defaults_context`    | Get context pre-filled with defaults    |

use std::sync::Mutex;

use ::md_tmpl::{Context, Template};

use super::super::{bridge, HookupRegistry};
use crate::{error::HrResult, interpreter::value::Value, span::Span};

/// Module name this binding registers under.
const MODULE: &str = "rizz";

/// Registers all rizz functions under their HR-Lang names.
pub fn register(registry: &mut HookupRegistry) {
    let fns: &[(&str, BridgeFn)] = &[
        ("ayo", rizz_ayo),
        ("yoink", rizz_yoink),
        ("blank", rizz_blank),
        ("put_on", rizz_put_on),
        ("flex", rizz_flex),
        ("flex_raw", rizz_flex_raw),
        ("dump", rizz_dump),
        ("peek_at", rizz_peek_at),
        ("blank_full", rizz_blank_full),
    ];

    for (name, func) in fns {
        registry.register_fn(MODULE, name, *func);
    }
}

type BridgeFn = fn(&[Value], Span) -> HrResult<Value>;

// ── Bridge functions ────────────────────────────────────────────

/// `rizz::ayo(source)` — create a template from an inline source string.
/// Also accepts a first-class Value::Template (from {{{ --- }}}).
/// Returns `nice(handle)` or `dang(error_string)`.
fn rizz_ayo(args: &[Value], span: Span) -> HrResult<Value> {
    let val = args.first().ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 rizz::ayo needs a source string or template. Nothing to work with! 📝",
            span,
        )]
    })?;
    // If we already have a first-class template, wrap it in nice() directly
    if let Value::Template(tmpl) = val {
        let id = bridge::store_object(tmpl.as_ref().clone());
        return Ok(Value::Result(Ok(Box::new(Value::NativeHandle(id)))));
    }
    // Otherwise, parse from source string
    let source = bridge::require_str(args, 0, span)?;
    match Template::from_source(&source) {
        Ok(tmpl) => {
            let id = bridge::store_object(tmpl);
            Ok(Value::Result(Ok(Box::new(Value::NativeHandle(id)))))
        }
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "💥 Bad template source: {e} — check your template syntax! 📝"
        )))))),
    }
}

/// `rizz::yoink(dir, name)` — load a .tmpl.md file from a directory.
/// Returns `nice(handle)` or `dang(error_string)`.
#[cfg(all(feature = "std", feature = "templates-std"))]
fn rizz_yoink(args: &[Value], span: Span) -> HrResult<Value> {
    let dir = bridge::require_str(args, 0, span)?;
    let name = bridge::require_str(args, 1, span)?;
    if !hr_runtime::rizz_ops::is_safe_template_name(&name) {
        return Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "💥 Unsafe template path '{name}': directory traversal and absolute paths are forbidden! 🚫"
        ))))));
    }
    match md_tmpl::load_template(std::path::Path::new(&dir), &name) {
        Ok(tmpl) => {
            let id = bridge::store_object(tmpl);
            Ok(Value::Result(Ok(Box::new(Value::NativeHandle(id)))))
        }
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "💥 Couldn't load '{name}' from '{dir}': {e} — file ghosted? 👻"
        )))))),
    }
}

/// Fallback when compiled without `templates-std` filesystem template loading.
#[cfg(not(all(feature = "std", feature = "templates-std")))]
fn rizz_yoink(args: &[Value], span: Span) -> HrResult<Value> {
    let _dir = bridge::require_str(args, 0, span)?;
    let name = bridge::require_str(args, 1, span)?;
    Ok(Value::Result(Err(Box::new(Value::Str(format!(
        "💥 Loading '{name}' from disk requires enabling both `std` and `templates-std` features."
    ))))))
}

/// `rizz::blank()` — create an empty context.
/// Returns a handle to a new `Context`.
fn rizz_blank(_args: &[Value], _span: Span) -> HrResult<Value> {
    let ctx = Context::new();
    let id = bridge::store_object(Mutex::new(ctx));
    Ok(Value::NativeHandle(id))
}

/// `rizz::put_on(ctx_handle, key, value)` — set a key-value pair on a context.
///
/// Accepts string, int, and bool values, converting them into
/// `md_tmpl::Value` for the context.
fn rizz_put_on(args: &[Value], span: Span) -> HrResult<Value> {
    let ctx_handle = bridge::require_handle(args, 0, span)?;
    let key = bridge::require_str(args, 1, span)?;

    let val = args.get(2).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 rizz::put_on needs 3 args: handle, key, value! 📝",
            span,
        )]
    })?;

    let pt_val = hr_value_to_pt_value(val);

    let ctx_arc = bridge::get_object::<Mutex<Context>>(ctx_handle).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 Invalid context handle. Did you dump it too early? 🗑️",
            span,
        )]
    })?;

    ctx_arc
        .lock()
        .unwrap_or_else(|e| {
            eprintln!("💥 Context mutex poisoned in rizz::put_on: {e}");
            e.into_inner()
        })
        .set(&key, pt_val);

    Ok(Value::Void)
}

/// `rizz::flex(tmpl_handle, ctx_handle)` — render a template with a context.
/// Returns the rendered string or errors out.
fn rizz_flex(args: &[Value], span: Span) -> HrResult<Value> {
    let tmpl_handle = bridge::require_handle(args, 0, span)?;
    let ctx_handle = bridge::require_handle(args, 1, span)?;

    let tmpl = bridge::get_object::<Template>(tmpl_handle).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 Invalid template handle. Was it already dumped? 🚮",
            span,
        )]
    })?;

    let ctx_arc = bridge::get_object::<Mutex<Context>>(ctx_handle).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 Invalid context handle. Gone too soon? 💨",
            span,
        )]
    })?;

    let ctx_guard = ctx_arc.lock().unwrap_or_else(|e| {
        eprintln!("💥 Context mutex poisoned in rizz::flex: {e}");
        e.into_inner()
    });

    tmpl.render_ctx_allowing_extra(&ctx_guard)
        .map(Value::Str)
        .map_err(|e| {
            vec![bridge::hookup_err(
                format!("💥 Render failed: {e} — template not in the mood? 😤"),
                span,
            )]
        })
}

/// `rizz::flex_raw(tmpl_handle, ctx_handle)` — render allowing extra context keys.
/// Returns the rendered string or errors out.
fn rizz_flex_raw(args: &[Value], span: Span) -> HrResult<Value> {
    let tmpl_handle = bridge::require_handle(args, 0, span)?;
    let ctx_handle = bridge::require_handle(args, 1, span)?;

    let tmpl = bridge::get_object::<Template>(tmpl_handle).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 Invalid template handle. Ghosted already? 👻",
            span,
        )]
    })?;

    let ctx_arc = bridge::get_object::<Mutex<Context>>(ctx_handle).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 Invalid context handle. Evaporated? 💨",
            span,
        )]
    })?;

    let ctx_guard = ctx_arc.lock().unwrap_or_else(|e| {
        eprintln!("💥 Context mutex poisoned in rizz::flex_raw: {e}");
        e.into_inner()
    });

    // Clone the context to avoid mutating the original
    let mut local_ctx = ctx_guard.clone();

    // Pre-populate missing parameters that don't have defaults with dummy values
    for decl in tmpl.declarations() {
        if !local_ctx.contains_key(&decl.name) && decl.default_value().is_none() {
            let dummy = dummy_value_for_type(&decl.var_type);
            local_ctx.set(&decl.name, dummy);
        }
    }

    tmpl.render_ctx_allowing_extra(&local_ctx)
        .map(Value::Str)
        .map_err(|e| {
            vec![bridge::hookup_err(
                format!("💥 Raw render failed: {e} — full-send render failed! 🤯"),
                span,
            )]
        })
}

fn dummy_value_for_type(t: &md_tmpl::VarType) -> md_tmpl::Value {
    use md_tmpl::{Value, VarType};
    match t {
        VarType::Str => Value::Str(String::new()),
        VarType::Bool => Value::Bool(false),
        VarType::Int => Value::Int(0),
        VarType::IntRange(range) => Value::Int(range.min),
        VarType::IntEnum(values) => {
            const DEFAULT_INT_ENUM_VAL: i64 = 0;
            let first = match values.first().copied() {
                Some(v) => v,
                None => DEFAULT_INT_ENUM_VAL,
            };
            Value::Int(first)
        }
        VarType::Float => Value::Float(0.0),
        VarType::FloatRange(range) => Value::Float(range.min),
        VarType::Option(inner) => dummy_value_for_type(inner),
        VarType::List(_) => Value::List(std::sync::Arc::new(Vec::new())),
        VarType::Struct(fields) => {
            let mut dummy_ctx = md_tmpl::Context::new();
            for field in fields {
                dummy_ctx.set(&field.name, dummy_value_for_type(&field.var_type));
            }
            Value::from(dummy_ctx.into_inner())
        }
        VarType::Enum(variants) => {
            if let Some(var) = variants.first() {
                if var.fields.is_empty() {
                    Value::Str(var.name.clone())
                } else {
                    let mut dummy_ctx = md_tmpl::Context::new();
                    dummy_ctx.set(md_tmpl::consts::ENUM_TAG_KEY, Value::Str(var.name.clone()));
                    for field in &var.fields {
                        dummy_ctx.set(&field.name, dummy_value_for_type(&field.var_type));
                    }
                    Value::from(dummy_ctx.into_inner())
                }
            } else {
                Value::Str(String::new())
            }
        }
        VarType::Tmpl(_) => {
            let dummy_tmpl = md_tmpl::Template::from_source("").unwrap();
            Value::Tmpl(std::sync::Arc::new(dummy_tmpl))
        }
    }
}

/// `rizz::dump(handle)` — release a template or context handle.
fn rizz_dump(args: &[Value], span: Span) -> HrResult<Value> {
    let handle_id = bridge::require_handle(args, 0, span)?;
    if !bridge::remove_object(handle_id) {
        return Err(vec![bridge::hookup_err(
            "💥 Can't dump a handle that doesn't exist. Already ghosted! 👻",
            span,
        )]);
    }
    Ok(Value::Void)
}

/// `rizz::peek_at(tmpl_handle)` — get template metadata.
/// Returns a string description with parameter names and source info.
fn rizz_peek_at(args: &[Value], span: Span) -> HrResult<Value> {
    let tmpl_handle = bridge::require_handle(args, 0, span)?;

    let tmpl = bridge::get_object::<Template>(tmpl_handle).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 Invalid template handle for peek_at. Nothing to peep! 🔭",
            span,
        )]
    })?;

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

/// `rizz::blank_full(tmpl_handle)` — get a context pre-filled with template defaults.
/// Returns a context handle.
fn rizz_blank_full(args: &[Value], span: Span) -> HrResult<Value> {
    let tmpl_handle = bridge::require_handle(args, 0, span)?;

    let tmpl = bridge::get_object::<Template>(tmpl_handle).ok_or_else(|| {
        vec![bridge::hookup_err(
            "💥 Invalid template handle. Can't make defaults from nothing! 🫥",
            span,
        )]
    })?;

    let ctx = tmpl.defaults_context();
    let id = bridge::store_object(Mutex::new(ctx));
    Ok(Value::NativeHandle(id))
}

// ── Helpers ─────────────────────────────────────────────────────

/// Converts an HR-Lang `Value` to a `md_tmpl::Value`.
fn hr_value_to_pt_value(val: &Value) -> md_tmpl::Value {
    match val {
        Value::Str(s) => md_tmpl::Value::Str(s.clone()),
        Value::Int(n) => md_tmpl::Value::Int(*n),
        Value::Bool(b) => md_tmpl::Value::Bool(*b),
        Value::Float(f) => md_tmpl::Value::Str(f.to_string()),
        _ => md_tmpl::Value::Str(bridge::coerce_to_string(val)),
    }
}
