//! `filing` — HR-Lang's first-class serialization module.
//!
//! "Filing" is what HR calls serialization. Because all data must be properly
//! documented, filed, and stored in triplicate. 📋
//!
//! Formats:
//! - **gossip** (JSON) — structured rumours about your data
//! - **policy** (TOML) — configuration, a.k.a. company policy
//!
//! # Usage in HR-Lang
//! ```text
//! jk json ~> filing's to_gossip my_struct // >_<
//! jk data ~> filing's from_gossip json // >_<
//! jk pretty ~> filing's to_gossip_pretty my_struct // >_<
//! jk toml ~> filing's to_policy my_struct // >_<
//! jk parsed ~> filing's from_policy toml // >_<
//! ```

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};

use crate::{
    error::{ErrorKind, HrError, HrResult},
    interpreter::value::{FxHashMap as HashMap, Value},
    span::Span,
};

/// Maximum nesting depth permitted during JSON/TOML serialization and deserialization.
const MAX_SERDE_DEPTH: usize = 128;

// ── Public API (called from stdlib dispatcher) ──────────────────

/// Dispatches `filing::*` function calls.
pub fn call_filing(func: &str, args: &[Value], span: Span) -> HrResult<Value> {
    match func {
        "to_gossip" => {
            let val = require_arg(args, 0, span)?;
            let json = value_to_json(val).map_err(|e| filing_err(e.as_str(), span))?;
            Ok(Value::Str(json.to_string()))
        }
        "to_gossip_pretty" => {
            let val = require_arg(args, 0, span)?;
            let json = value_to_json(val).map_err(|e| filing_err(e.as_str(), span))?;
            let pretty = serde_json::to_string_pretty(&json)
                .map_err(|e| filing_err(&format!("Pretty-print failed: {e}"), span))?;
            Ok(Value::Str(pretty))
        }
        "from_gossip" => {
            let s = require_str(args, 0, span)?;
            let json: serde_json::Value = serde_json::from_str(&s)
                .map_err(|e| filing_err(
                    &format!("This gossip is malformed — did you get it from a third-party contractor? 🤨 ({e})"),
                    span,
                ))?;
            json_to_value_checked(&json).map_err(|e| filing_err(e.as_str(), span))
        }
        "to_policy" => {
            let val = require_arg(args, 0, span)?;
            let toml_val = value_to_toml(val).map_err(|e| filing_err(e.as_str(), span))?;
            let s = toml::to_string_pretty(&toml_val)
                .map_err(|e| filing_err(&format!("TOML policy generation failed: {e}"), span))?;
            Ok(Value::Str(s))
        }
        "from_policy" => {
            let s = require_str(args, 0, span)?;
            let toml_val = toml::from_str::<toml::Table>(&s)
                .map(toml::Value::Table)
                .map_err(|e| {
                    filing_err(
                        &format!(
                            "This policy document is invalid — was it drafted by an intern? 📝 ({e})"
                        ),
                        span,
                    )
                })?;
            toml_to_value_checked(&toml_val).map_err(|e| filing_err(e.as_str(), span))
        }
        "parse_gossip" => {
            // Alias for from_gossip — parses JSON into a Value
            let s = require_str(args, 0, span)?;
            let json: serde_json::Value = serde_json::from_str(&s)
                .map_err(|e| filing_err(&format!("Can't parse this gossip: {e}"), span))?;
            json_to_value_checked(&json).map_err(|e| filing_err(e.as_str(), span))
        }
        _ => Err(vec![HrError::new(
            ErrorKind::Runtime,
            format!("💥 Unknown filing function '{func}'. Have you checked the filing cabinet? 📋"),
            Some(span),
        )]),
    }
}

// ── Value → JSON ────────────────────────────────────────────────

/// Converts an HR-Lang Value to a serde_json::Value with recursion depth and cycle guards.
///
/// Functions and closures cannot be serialized — they'll get a helpful error about paperwork.
pub fn value_to_json(val: &Value) -> Result<serde_json::Value, String> {
    let mut visited = HashSet::new();
    value_to_json_inner(val, 0, &mut visited)
}

fn value_to_json_inner(
    val: &Value,
    depth: usize,
    visited: &mut HashSet<usize>,
) -> Result<serde_json::Value, String> {
    if depth > MAX_SERDE_DEPTH {
        return Err(format!(
            "Can't gossip past nesting depth {MAX_SERDE_DEPTH} — too many layers of bureaucracy! 📋"
        ));
    }
    match val {
        Value::Int(n) => Ok(serde_json::Value::Number((*n).into())),
        Value::SizedInt { bits, kind } => {
            if kind.is_signed() {
                Ok(serde_json::Value::Number((*bits as i64).into()))
            } else {
                Ok(serde_json::Value::Number((*bits).into()))
            }
        }
        Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(serde_json::Value::Number)
            .ok_or_else(|| format!("Can't file {f} — NaN and Infinity aren't valid gossip!")),
        Value::Bool(b) => Ok(serde_json::Value::Bool(*b)),
        Value::Str(s) => Ok(serde_json::Value::String(s.clone())),
        Value::Char(c) => Ok(serde_json::Value::String(c.to_string())),
        Value::Void => Ok(serde_json::Value::Null),
        Value::Array(arr) => {
            let ptr = Arc::as_ptr(arr) as usize;
            if !visited.insert(ptr) {
                return Err(
                    "Can't gossip about a cyclic array reference — infinite recursion detected! 🔄"
                        .to_string(),
                );
            }
            let result = match arr.lock() {
                Ok(guard) => {
                    let mut items = Vec::with_capacity(guard.len());
                    let mut err = None;
                    for elem in guard.iter() {
                        match value_to_json_inner(elem, depth + 1, visited) {
                            Ok(v) => items.push(v),
                            Err(e) => {
                                err = Some(e);
                                break;
                            }
                        }
                    }
                    match err {
                        Some(e) => Err(e),
                        None => Ok(serde_json::Value::Array(items)),
                    }
                }
                Err(err) => Err(format!("Can't gossip about poisoned array mutex: {err}! 🔒")),
            };
            visited.remove(&ptr);
            result
        }
        Value::Tuple(elems) => {
            let mut items = Vec::with_capacity(elems.len());
            for elem in elems {
                items.push(value_to_json_inner(elem, depth + 1, visited)?);
            }
            Ok(serde_json::Value::Array(items))
        }
        Value::HashMap(map) => {
            let ptr = Arc::as_ptr(map) as usize;
            if !visited.insert(ptr) {
                return Err(
                    "Can't gossip about a cyclic HashMap reference — infinite recursion detected! 🔄"
                        .to_string(),
                );
            }
            let result = match map.lock() {
                Ok(guard) => {
                    let mut obj = serde_json::Map::new();
                    let mut err = None;
                    for (k, v) in guard.iter() {
                        match value_to_json_inner(v, depth + 1, visited) {
                            Ok(jv) => {
                                obj.insert(k.clone(), jv);
                            }
                            Err(e) => {
                                err = Some(e);
                                break;
                            }
                        }
                    }
                    match err {
                        Some(e) => Err(e),
                        None => Ok(serde_json::Value::Object(obj)),
                    }
                }
                Err(err) => Err(format!(
                    "Can't gossip about poisoned HashMap mutex: {err}! 🔒"
                )),
            };
            visited.remove(&ptr);
            result
        }
        Value::Option(opt) => match opt {
            Some(v) => value_to_json_inner(v, depth + 1, visited),
            None => Ok(serde_json::Value::Null),
        },
        Value::Result(res) => {
            let mut obj = serde_json::Map::new();
            match res {
                Ok(v) => {
                    obj.insert(
                        "status".to_string(),
                        serde_json::Value::String("nice".to_string()),
                    );
                    obj.insert(
                        "value".to_string(),
                        value_to_json_inner(v, depth + 1, visited)?,
                    );
                }
                Err(e) => {
                    obj.insert(
                        "status".to_string(),
                        serde_json::Value::String("dang".to_string()),
                    );
                    obj.insert(
                        "error".to_string(),
                        value_to_json_inner(e, depth + 1, visited)?,
                    );
                }
            }
            Ok(serde_json::Value::Object(obj))
        }
        Value::Struct { name, fields } => {
            let mut obj = serde_json::Map::new();
            // Include the struct type as metadata
            obj.insert("_type".to_string(), serde_json::Value::String(name.clone()));
            for (k, v) in fields {
                obj.insert(k.clone(), value_to_json_inner(v, depth + 1, visited)?);
            }
            Ok(serde_json::Value::Object(obj))
        }
        Value::Enum(ev) => {
            let mut obj = serde_json::Map::new();
            obj.insert(
                "_type".to_string(),
                serde_json::Value::String(ev.name.clone()),
            );
            obj.insert(
                "variant".to_string(),
                serde_json::Value::String(ev.variant.clone()),
            );
            if !ev.data.is_empty() {
                let mut items = Vec::with_capacity(ev.data.len());
                for elem in &ev.data {
                    items.push(value_to_json_inner(elem, depth + 1, visited)?);
                }
                obj.insert("data".to_string(), serde_json::Value::Array(items));
            }
            Ok(serde_json::Value::Object(obj))
        }
        Value::Function(_) | Value::Closure(_) => Err(
            "Can't gossip about functions — they're not documented! Functions are classified information. 🔒"
                .to_string(),
        ),
        Value::NativeHandle(_) => Err(
            "Can't gossip about native handles — they're internal company assets! 🔒".to_string(),
        ),
        Value::Channel { .. } => Err(
            "Can't gossip about pipelines — they are classified internal communication channels! 🔒"
                .to_string(),
        ),
        Value::Ref(inner) | Value::RefMut(inner) => {
            let ptr = inner.as_cell().map(|c| Arc::as_ptr(c) as usize);
            if let Some(addr) = ptr {
                if !visited.insert(addr) {
                    return Err(
                        "Can't gossip about a cyclic reference — infinite recursion detected! 🔄"
                            .to_string(),
                    );
                }
            }
            // Serialize through refs transparently
            let result = match inner.lock() {
                Ok(guard) => value_to_json_inner(&guard, depth + 1, visited),
                Err(err) => Err(format!(
                    "Can't gossip about poisoned place reference: {err}! 🔒"
                )),
            };
            if let Some(addr) = ptr {
                visited.remove(&addr);
            }
            result
        }
        Value::Template(_) | Value::TemplateContext(_) => Err(
            "Can't gossip about templates — they're living documents, not data! 📄".to_string(),
        ),
    }
}

// ── JSON → Value ────────────────────────────────────────────────

/// Converts a `serde_json::Value` back to an HR-Lang `Value`, enforcing `MAX_SERDE_DEPTH`.
///
/// Note on typed markers: objects carrying `"_type"` / `"variant"` / `"status"` keys are
/// reconstructed as `Value::Struct`, `Value::Enum`, or `Value::Result` to preserve lossless
/// typed roundtrips (covered by `test_json_roundtrip_struct` and `test_json_roundtrip_enum`).
/// Callers parsing untrusted JSON should validate the expected runtime value variant.
pub fn json_to_value_checked(json: &serde_json::Value) -> Result<Value, String> {
    json_to_value_inner(json, 0)
}

fn json_to_value_inner(json: &serde_json::Value, depth: usize) -> Result<Value, String> {
    if depth > MAX_SERDE_DEPTH {
        return Err(format!(
            "Gossip nesting depth exceeds maximum of {MAX_SERDE_DEPTH} — stack protection triggered! 📋"
        ));
    }
    match json {
        serde_json::Value::Null => Ok(Value::Option(None)),
        serde_json::Value::Bool(b) => Ok(Value::Bool(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Value::Int(i))
            } else if let Some(f) = n.as_f64() {
                Ok(Value::Float(f))
            } else {
                Ok(Value::Float(0.0))
            }
        }
        serde_json::Value::String(s) => Ok(Value::Str(s.clone())),
        serde_json::Value::Array(arr) => {
            let mut items = Vec::with_capacity(arr.len());
            for elem in arr {
                items.push(json_to_value_inner(elem, depth + 1)?);
            }
            Ok(Value::Array(Arc::new(Mutex::new(items))))
        }
        serde_json::Value::Object(obj) => {
            // Reconstruct typed Struct/Enum markers from trusted roundtrip payloads.
            if let Some(serde_json::Value::String(type_name)) = obj.get("_type") {
                if let Some(serde_json::Value::String(variant)) = obj.get("variant") {
                    let mut data = Vec::new();
                    if let Some(arr) = obj.get("data").and_then(|d| d.as_array()) {
                        data.reserve(arr.len());
                        for elem in arr {
                            data.push(json_to_value_inner(elem, depth + 1)?);
                        }
                    }
                    return Ok(Value::new_enum(type_name.clone(), variant.clone(), data));
                }
                let mut fields = HashMap::default();
                for (k, v) in obj {
                    if k != "_type" {
                        fields.insert(k.clone(), json_to_value_inner(v, depth + 1)?);
                    }
                }
                return Ok(Value::Struct {
                    name: type_name.clone(),
                    fields,
                });
            }
            // Check for Result shape
            if let Some(serde_json::Value::String(status)) = obj.get("status") {
                match status.as_str() {
                    "nice" => {
                        if let Some(v) = obj.get("value") {
                            return Ok(Value::Result(Ok(Box::new(json_to_value_inner(
                                v,
                                depth + 1,
                            )?))));
                        }
                    }
                    "dang" => {
                        if let Some(e) = obj.get("error") {
                            return Ok(Value::Result(Err(Box::new(json_to_value_inner(
                                e,
                                depth + 1,
                            )?))));
                        }
                    }
                    _ => {}
                }
            }
            // Plain HashMap
            let mut map = HashMap::default();
            for (k, v) in obj {
                map.insert(k.clone(), json_to_value_inner(v, depth + 1)?);
            }
            Ok(Value::HashMap(Arc::new(Mutex::new(map))))
        }
    }
}

/// Converts a `serde_json::Value` back to an HR-Lang `Value` (capped at `MAX_SERDE_DEPTH`).
///
/// Objects become either Structs/Enums/Results (when typed roundtrip markers are present)
/// or plain `HashMap`s. Prefer [`json_to_value_checked`] to surface nesting-depth errors.
pub fn json_to_value(json: &serde_json::Value) -> Value {
    match json_to_value_checked(json) {
        Ok(val) => val,
        Err(err) => {
            eprintln!("[HR-Filing] {err}");
            Value::Option(None)
        }
    }
}

// ── Value → TOML ────────────────────────────────────────────────

/// Converts an HR-Lang Value to a TOML Value with recursion depth and cycle guards.
pub fn value_to_toml(val: &Value) -> Result<toml::Value, String> {
    let mut visited = HashSet::new();
    value_to_toml_inner(val, 0, &mut visited)
}

fn value_to_toml_inner(
    val: &Value,
    depth: usize,
    visited: &mut HashSet<usize>,
) -> Result<toml::Value, String> {
    if depth > MAX_SERDE_DEPTH {
        return Err(format!(
            "Can't file policy past nesting depth {MAX_SERDE_DEPTH} — too many subsections! 📋"
        ));
    }
    match val {
        Value::Int(n) => Ok(toml::Value::Integer(*n)),
        Value::SizedInt { bits, kind } => {
            if kind.is_signed() {
                Ok(toml::Value::Integer(*bits as i64))
            } else {
                let signed = i64::try_from(*bits).map_err(|_ovf| {
                    format!("TOML integers are signed 64-bit; {bits} overflows i64")
                })?;
                Ok(toml::Value::Integer(signed))
            }
        }
        Value::Float(f) => Ok(toml::Value::Float(*f)),
        Value::Bool(b) => Ok(toml::Value::Boolean(*b)),
        Value::Str(s) => Ok(toml::Value::String(s.clone())),
        Value::Char(c) => Ok(toml::Value::String(c.to_string())),
        Value::Void => Ok(toml::Value::String("(_!_)".to_string())),
        Value::Array(arr) => {
            let ptr = Arc::as_ptr(arr) as usize;
            if !visited.insert(ptr) {
                return Err(
                    "Can't file a cyclic array reference as policy — infinite recursion detected! 🔄"
                        .to_string(),
                );
            }
            let result = match arr.lock() {
                Ok(guard) => {
                    let mut items = Vec::with_capacity(guard.len());
                    let mut err = None;
                    for elem in guard.iter() {
                        match value_to_toml_inner(elem, depth + 1, visited) {
                            Ok(tv) => items.push(tv),
                            Err(e) => {
                                err = Some(e);
                                break;
                            }
                        }
                    }
                    match err {
                        Some(e) => Err(e),
                        None => Ok(toml::Value::Array(items)),
                    }
                }
                Err(err) => Err(format!(
                    "Can't file poisoned array mutex as policy: {err}! 🔒"
                )),
            };
            visited.remove(&ptr);
            result
        }
        Value::Tuple(elems) => {
            let mut items = Vec::with_capacity(elems.len());
            for elem in elems {
                items.push(value_to_toml_inner(elem, depth + 1, visited)?);
            }
            Ok(toml::Value::Array(items))
        }
        Value::HashMap(map) => {
            let ptr = Arc::as_ptr(map) as usize;
            if !visited.insert(ptr) {
                return Err(
                    "Can't file a cyclic HashMap reference as policy — infinite recursion detected! 🔄"
                        .to_string(),
                );
            }
            let result = match map.lock() {
                Ok(guard) => {
                    let mut table = toml::map::Map::new();
                    let mut err = None;
                    for (k, v) in guard.iter() {
                        match value_to_toml_inner(v, depth + 1, visited) {
                            Ok(tv) => {
                                table.insert(k.clone(), tv);
                            }
                            Err(e) => {
                                err = Some(e);
                                break;
                            }
                        }
                    }
                    match err {
                        Some(e) => Err(e),
                        None => Ok(toml::Value::Table(table)),
                    }
                }
                Err(err) => Err(format!(
                    "Can't file poisoned HashMap mutex as policy: {err}! 🔒"
                )),
            };
            visited.remove(&ptr);
            result
        }
        Value::Option(opt) => match opt {
            Some(v) => value_to_toml_inner(v, depth + 1, visited),
            None => Ok(toml::Value::String("nope".to_string())),
        },
        Value::Struct { fields, .. } => {
            let mut table = toml::map::Map::new();
            for (k, v) in fields {
                table.insert(k.clone(), value_to_toml_inner(v, depth + 1, visited)?);
            }
            Ok(toml::Value::Table(table))
        }
        Value::Result(_) | Value::Enum(_) => Err(
            "TOML doesn't support complex types like Results or Enums — use gossip (JSON) instead! 📋"
                .to_string(),
        ),
        Value::Function(_) | Value::Closure(_) => {
            Err("Can't file functions as policy — they're classified! 🔒".to_string())
        }
        Value::NativeHandle(_) => Err(
            "Can't file native handles as policy — they're internal company assets! 🔒".to_string(),
        ),
        Value::Channel { .. } => Err(
            "Can't file pipelines as policy — they're internal communication channels! 🔒"
                .to_string(),
        ),
        Value::Ref(inner) | Value::RefMut(inner) => {
            let ptr = inner.as_cell().map(|c| Arc::as_ptr(c) as usize);
            if let Some(addr) = ptr {
                if !visited.insert(addr) {
                    return Err(
                        "Can't file a cyclic reference as policy — infinite recursion detected! 🔄"
                            .to_string(),
                    );
                }
            }
            let result = match inner.lock() {
                Ok(guard) => value_to_toml_inner(&guard, depth + 1, visited),
                Err(err) => Err(format!(
                    "Can't file poisoned place reference as policy: {err}! 📄"
                )),
            };
            if let Some(addr) = ptr {
                visited.remove(&addr);
            }
            result
        }
        Value::Template(_) | Value::TemplateContext(_) => {
            Err("Can't file templates as policy — they're dynamic assets! 📄".to_string())
        }
    }
}

// ── TOML → Value ────────────────────────────────────────────────

/// Converts a TOML Value to an HR-Lang Value, enforcing `MAX_SERDE_DEPTH`.
pub fn toml_to_value_checked(toml_val: &toml::Value) -> Result<Value, String> {
    toml_to_value_inner(toml_val, 0)
}

fn toml_to_value_inner(toml_val: &toml::Value, depth: usize) -> Result<Value, String> {
    if depth > MAX_SERDE_DEPTH {
        return Err(format!(
            "Policy nesting depth exceeds maximum of {MAX_SERDE_DEPTH} — stack protection triggered! 📋"
        ));
    }
    match toml_val {
        toml::Value::String(s) => Ok(Value::Str(s.clone())),
        toml::Value::Integer(n) => Ok(Value::Int(*n)),
        toml::Value::Float(f) => Ok(Value::Float(*f)),
        toml::Value::Boolean(b) => Ok(Value::Bool(*b)),
        toml::Value::Array(arr) => {
            let mut items = Vec::with_capacity(arr.len());
            for elem in arr {
                items.push(toml_to_value_inner(elem, depth + 1)?);
            }
            Ok(Value::Array(Arc::new(Mutex::new(items))))
        }
        toml::Value::Table(table) => {
            let mut map = HashMap::default();
            for (k, v) in table {
                map.insert(k.clone(), toml_to_value_inner(v, depth + 1)?);
            }
            Ok(Value::HashMap(Arc::new(Mutex::new(map))))
        }
        toml::Value::Datetime(dt) => Ok(Value::Str(dt.to_string())),
    }
}

/// Converts a TOML Value to an HR-Lang Value (capped at `MAX_SERDE_DEPTH`).
pub fn toml_to_value(toml_val: &toml::Value) -> Value {
    match toml_to_value_checked(toml_val) {
        Ok(val) => val,
        Err(err) => {
            eprintln!("[HR-Filing] {err}");
            Value::Option(None)
        }
    }
}

// ── Built-in method support ─────────────────────────────────────

/// Called by the interpreter when a value has `.to_gossip()` called on it.
/// This is a built-in method available on all serializable values.
pub fn builtin_to_gossip(val: &Value) -> Result<Value, String> {
    let json = value_to_json(val)?;
    Ok(Value::Str(json.to_string()))
}

/// Called by the interpreter when a value has `.to_gossip_pretty()` called on it.
pub fn builtin_to_gossip_pretty(val: &Value) -> Result<Value, String> {
    let json = value_to_json(val)?;
    serde_json::to_string_pretty(&json)
        .map(Value::Str)
        .map_err(|e| format!("Pretty-print failed: {e}"))
}

/// Called by the interpreter when a value has `.to_policy()` called on it.
pub fn builtin_to_policy(val: &Value) -> Result<Value, String> {
    let toml_val = value_to_toml(val)?;
    toml::to_string_pretty(&toml_val)
        .map(Value::Str)
        .map_err(|e| format!("Policy generation failed: {e}"))
}

// ── Helpers ─────────────────────────────────────────────────────

fn require_arg(args: &[Value], idx: usize, span: Span) -> HrResult<&Value> {
    args.get(idx).ok_or_else(|| {
        vec![HrError::new(
            ErrorKind::Runtime,
            format!("💥 Missing argument at position {idx}. Filing requires all forms to be complete! 📋"),
            Some(span),
        )]
    })
}

fn require_str(args: &[Value], idx: usize, span: Span) -> HrResult<String> {
    let v = require_arg(args, idx, span)?;
    match v {
        Value::Str(s) => Ok(s.clone()),
        _ => Err(filing_err(
            &format!(
                "Expected a string at position {idx} but got {}. Wrong form! 📋",
                v.type_name()
            ),
            span,
        )),
    }
}

fn filing_err(msg: &str, span: Span) -> Vec<HrError> {
    vec![HrError::new(
        ErrorKind::Runtime,
        format!("💥 Filing Error: {msg}"),
        Some(span),
    )]
}

// ── Tests ───────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_int_to_json() {
        let val = Value::Int(42);
        let json = value_to_json(&val).unwrap();
        assert_eq!(json, serde_json::json!(42));
    }

    #[test]
    fn test_float_to_json() {
        let val = Value::Float(3.125);
        let json = value_to_json(&val).unwrap();
        assert_eq!(json, serde_json::json!(3.125));
    }

    #[test]
    fn test_bool_to_json() {
        assert_eq!(
            value_to_json(&Value::Bool(true)).unwrap(),
            serde_json::json!(true)
        );
        assert_eq!(
            value_to_json(&Value::Bool(false)).unwrap(),
            serde_json::json!(false)
        );
    }

    #[test]
    fn test_string_to_json() {
        let val = Value::Str("hello".to_string());
        assert_eq!(value_to_json(&val).unwrap(), serde_json::json!("hello"));
    }

    #[test]
    fn test_void_to_json() {
        assert_eq!(
            value_to_json(&Value::Void).unwrap(),
            serde_json::Value::Null
        );
    }

    #[test]
    fn test_array_to_json() {
        let arr = Value::Array(Arc::new(Mutex::new(vec![
            Value::Int(1),
            Value::Int(2),
            Value::Int(3),
        ])));
        assert_eq!(value_to_json(&arr).unwrap(), serde_json::json!([1, 2, 3]));
    }

    #[test]
    fn test_hashmap_to_json() {
        let mut map = HashMap::default();
        map.insert("name".to_string(), Value::Str("Chad".to_string()));
        map.insert("age".to_string(), Value::Int(28));
        let val = Value::HashMap(Arc::new(Mutex::new(map)));
        let json = value_to_json(&val).unwrap();
        assert_eq!(json["name"], serde_json::json!("Chad"));
        assert_eq!(json["age"], serde_json::json!(28));
    }

    #[test]
    fn test_struct_to_json() {
        let mut fields = HashMap::default();
        fields.insert("name".to_string(), Value::Str("Alice".to_string()));
        fields.insert("active".to_string(), Value::Bool(true));
        let val = Value::Struct {
            name: "User".to_string(),
            fields,
        };
        let json = value_to_json(&val).unwrap();
        assert_eq!(json["_type"], serde_json::json!("User"));
        assert_eq!(json["name"], serde_json::json!("Alice"));
        assert_eq!(json["active"], serde_json::json!(true));
    }

    #[test]
    fn test_option_some_to_json() {
        let val = Value::Option(Some(Box::new(Value::Int(42))));
        assert_eq!(value_to_json(&val).unwrap(), serde_json::json!(42));
    }

    #[test]
    fn test_option_none_to_json() {
        let val = Value::Option(None);
        assert_eq!(value_to_json(&val).unwrap(), serde_json::Value::Null);
    }

    #[test]
    fn test_result_ok_to_json() {
        let val = Value::Result(Ok(Box::new(Value::Str("yay".to_string()))));
        let json = value_to_json(&val).unwrap();
        assert_eq!(json["status"], serde_json::json!("nice"));
        assert_eq!(json["value"], serde_json::json!("yay"));
    }

    #[test]
    fn test_result_err_to_json() {
        let val = Value::Result(Err(Box::new(Value::Str("oops".to_string()))));
        let json = value_to_json(&val).unwrap();
        assert_eq!(json["status"], serde_json::json!("dang"));
        assert_eq!(json["error"], serde_json::json!("oops"));
    }

    #[test]
    fn test_enum_to_json() {
        let val = Value::new_enum(
            "Color".to_string(),
            "Red".to_string(),
            vec![Value::Int(255)],
        );
        let json = value_to_json(&val).unwrap();
        assert_eq!(json["_type"], serde_json::json!("Color"));
        assert_eq!(json["variant"], serde_json::json!("Red"));
        assert_eq!(json["data"], serde_json::json!([255]));
    }

    #[test]
    fn test_function_to_json_fails() {
        let val = Value::Function(std::sync::Arc::new(
            crate::interpreter::value::FunctionValue::new(
                "test",
                &[],
                &[],
                None,
                false,
                false,
                true,
            ),
        ));
        assert!(value_to_json(&val).is_err());
        assert!(value_to_json(&val).unwrap_err().contains("classified"));
    }

    #[test]
    fn test_json_roundtrip_struct() {
        let mut fields = HashMap::default();
        fields.insert("x".to_string(), Value::Int(10));
        fields.insert("y".to_string(), Value::Str("hello".to_string()));
        let original = Value::Struct {
            name: "Point".to_string(),
            fields,
        };
        let json = value_to_json(&original).unwrap();
        let roundtripped = json_to_value(&json);
        match roundtripped {
            Value::Struct { name, fields } => {
                assert_eq!(name, "Point");
                assert!(matches!(fields.get("x"), Some(Value::Int(10))));
                assert!(matches!(fields.get("y"), Some(Value::Str(s)) if s == "hello"));
            }
            other => unreachable!("Expected Struct, got: {other:?}"),
        }
    }

    #[test]
    fn test_json_roundtrip_enum() {
        let original = Value::new_enum(
            "Status".to_string(),
            "Active".to_string(),
            vec![Value::Int(42)],
        );
        let json = value_to_json(&original).unwrap();
        let roundtripped = json_to_value(&json);
        match roundtripped {
            Value::Enum(ev) => {
                assert_eq!(ev.name, "Status");
                assert_eq!(ev.variant, "Active");
                assert_eq!(ev.data.len(), 1);
                assert!(matches!(&ev.data[0], Value::Int(42)));
            }
            other => unreachable!("Expected Enum, got: {other:?}"),
        }
    }

    #[test]
    fn test_from_gossip_string() {
        let json_str = r#"{"name":"Bob","age":30}"#;
        let json: serde_json::Value = serde_json::from_str(json_str).unwrap();
        let val = json_to_value(&json);
        match val {
            Value::HashMap(map) => {
                let m = map.lock().unwrap();
                assert!(matches!(m.get("name"), Some(Value::Str(s)) if s == "Bob"));
                assert!(matches!(m.get("age"), Some(Value::Int(30))));
            }
            other => unreachable!("Expected HashMap, got: {other:?}"),
        }
    }

    #[test]
    fn test_nested_array_of_structs() {
        let make_user = |name: &str, age: i64| {
            let mut fields = HashMap::default();
            fields.insert("name".to_string(), Value::Str(name.to_string()));
            fields.insert("age".to_string(), Value::Int(age));
            Value::Struct {
                name: "User".to_string(),
                fields,
            }
        };
        let arr = Value::Array(Arc::new(Mutex::new(vec![
            make_user("Alice", 30),
            make_user("Bob", 25),
        ])));
        let json = value_to_json(&arr).unwrap();
        let json_str = json.to_string();
        assert!(json_str.contains("Alice"));
        assert!(json_str.contains("Bob"));
        // Roundtrip
        let roundtripped = json_to_value(&json);
        match roundtripped {
            Value::Array(arr) => {
                assert_eq!(arr.lock().unwrap().len(), 2);
            }
            other => unreachable!("Expected Array, got: {other:?}"),
        }
    }

    #[test]
    fn test_nan_to_json_fails() {
        let val = Value::Float(f64::NAN);
        assert!(value_to_json(&val).is_err());
    }

    #[test]
    fn test_toml_roundtrip() {
        let mut fields = HashMap::default();
        fields.insert("host".to_string(), Value::Str("localhost".to_string()));
        fields.insert("port".to_string(), Value::Int(8080));
        let val = Value::Struct {
            name: "Config".to_string(),
            fields,
        };
        let toml_val = value_to_toml(&val).unwrap();
        let toml_str = toml::to_string_pretty(&toml_val).unwrap();
        assert!(toml_str.contains("localhost"));
        assert!(toml_str.contains("8080"));
        // Parse back
        let parsed = toml::Value::Table(toml::from_str(&toml_str).unwrap());
        let roundtripped = toml_to_value(&parsed);
        match roundtripped {
            Value::HashMap(map) => {
                let m = map.lock().unwrap();
                assert!(matches!(m.get("host"), Some(Value::Str(s)) if s == "localhost"));
                assert!(matches!(m.get("port"), Some(Value::Int(8080))));
            }
            other => unreachable!("Expected HashMap, got: {other:?}"),
        }
    }

    #[test]
    fn test_builtin_to_gossip() {
        let val = Value::Int(42);
        let result = builtin_to_gossip(&val).unwrap();
        match result {
            Value::Str(s) => assert_eq!(s, "42"),
            other => unreachable!("Expected Str, got: {other:?}"),
        }
    }

    #[test]
    fn test_builtin_to_gossip_pretty_struct() {
        let mut fields = HashMap::default();
        fields.insert("a".to_string(), Value::Int(1));
        let val = Value::Struct {
            name: "Test".to_string(),
            fields,
        };
        let result = builtin_to_gossip_pretty(&val).unwrap();
        match result {
            Value::Str(s) => {
                assert!(s.contains('\n'), "Pretty output should have newlines");
                assert!(s.contains("\"a\""));
            }
            other => unreachable!("Expected Str, got: {other:?}"),
        }
    }

    #[test]
    fn test_cyclic_array_and_hashmap_fail_without_deadlock() {
        let arr = Arc::new(Mutex::new(Vec::new()));
        arr.lock()
            .expect("lock test array")
            .push(Value::Array(Arc::clone(&arr)));
        let cyclic_arr = Value::Array(Arc::clone(&arr));
        assert!(value_to_json(&cyclic_arr).is_err());
        assert!(value_to_toml(&cyclic_arr).is_err());
        // Break cycle before drop to avoid leaking the test Arc.
        arr.lock().expect("unlock test array").clear();

        let map = Arc::new(Mutex::new(HashMap::default()));
        map.lock()
            .expect("lock test map")
            .insert("self".to_string(), Value::HashMap(Arc::clone(&map)));
        let cyclic_map = Value::HashMap(Arc::clone(&map));
        assert!(value_to_json(&cyclic_map).is_err());
        assert!(value_to_toml(&cyclic_map).is_err());
        map.lock().expect("unlock test map").clear();
    }

    #[test]
    fn test_excessive_serde_depth_rejected() {
        let mut json = serde_json::Value::Number(1.into());
        for _ in 0..=(MAX_SERDE_DEPTH + 1) {
            json = serde_json::Value::Array(vec![json]);
        }
        assert!(json_to_value_checked(&json).is_err());

        let mut val = Value::Int(1);
        for _ in 0..=(MAX_SERDE_DEPTH + 1) {
            val = Value::Tuple(vec![val]);
        }
        assert!(value_to_json(&val).is_err());
        assert!(value_to_toml(&val).is_err());
    }
}
