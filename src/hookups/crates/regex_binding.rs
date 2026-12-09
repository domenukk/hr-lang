//! Regex crate binding for HR-Lang — exposed as the `rx` module.
//!
//! Functions accept either a pre-compiled regex handle OR a raw pattern
//! string as the first argument, with bounded thread-safe DFA caching so
//! repeated pattern strings are compiled at most once.

use std::sync::{Arc, Mutex, OnceLock};

use regex::Regex;
use rustc_hash::FxHashMap;

use super::super::{bridge, HookupRegistry};
use crate::{error::HrResult, interpreter::value::Value, span::Span};

/// Module name this binding registers under.
const MODULE: &str = "rx";

/// Maximum number of compiled `Regex` instances retained in the process-wide cache.
const MAX_REGEX_CACHE_ENTRIES: usize = 256;

static REGEX_CACHE: OnceLock<Mutex<FxHashMap<String, Arc<Regex>>>> = OnceLock::new();

fn regex_cache() -> &'static Mutex<FxHashMap<String, Arc<Regex>>> {
    REGEX_CACHE
        .get_or_init(|| Mutex::new(FxHashMap::with_capacity_and_hasher(64, Default::default())))
}

/// Looks up a compiled `Regex` in the bounded thread-safe cache, compiling and
/// inserting it on a cache miss.
fn get_or_compile_regex(pattern: &str) -> Result<Arc<Regex>, regex::Error> {
    {
        let guard = regex_cache().lock().unwrap_or_else(|err| {
            eprintln!("warning: regex cache mutex poisoned during lookup: {err}");
            err.into_inner()
        });
        if let Some(cached) = guard.get(pattern) {
            return Ok(Arc::clone(cached));
        }
    }

    let compiled = Arc::new(Regex::new(pattern)?);
    let mut guard = regex_cache().lock().unwrap_or_else(|err| {
        eprintln!("warning: regex cache mutex poisoned during insert: {err}");
        err.into_inner()
    });
    if let Some(existing) = guard.get(pattern) {
        return Ok(Arc::clone(existing));
    }
    if guard.len() >= MAX_REGEX_CACHE_ENTRIES {
        guard.clear();
    }
    guard.insert(pattern.to_string(), Arc::clone(&compiled));
    Ok(compiled)
}

/// Registers all regex functions under their HR-Lang names.
pub fn register(registry: &mut HookupRegistry) {
    let fns: &[(&str, BridgeFn)] = &[
        ("ayo", rx_ayo),
        ("vibes_with", rx_vibes_with),
        ("sus", rx_sus),
        ("mega_sus", rx_mega_sus),
        ("makeover", rx_makeover),
        ("full_makeover", rx_full_makeover),
        ("break_up", rx_break_up),
        ("busted", rx_busted),
        ("ghost", rx_ghost),
    ];

    for (name, func) in fns {
        registry.register_fn(MODULE, name, *func);
    }
}

type BridgeFn = fn(&[Value], Span) -> HrResult<Value>;

// ── Internal helpers ────────────────────────────────────────────

/// Resolves the first argument to a compiled `Regex`.
///
/// Accepts either:
/// - `Value::NativeHandle(id)` — looks up a pre-compiled regex
/// - `Value::Str(pattern)` — fetches or compiles via `REGEX_CACHE`
fn resolve_regex(args: &[Value], span: Span) -> HrResult<Arc<Regex>> {
    match args.first() {
        Some(Value::NativeHandle(id)) => bridge::get_object::<Regex>(*id).ok_or_else(|| {
            vec![bridge::hookup_err(
                "💥 Invalid regex handle. Did it get ghosted? 👻",
                span,
            )]
        }),
        Some(Value::Str(pattern)) => get_or_compile_regex(pattern).map_err(|e| {
            vec![bridge::hookup_err(
                format!("💥 Bad regex pattern '{pattern}': {e} 🔍"),
                span,
            )]
        }),
        _ => Err(vec![bridge::hookup_err(
            "💥 First arg must be a regex handle or pattern $_$. 🔌",
            span,
        )]),
    }
}

// ── Bridge functions ────────────────────────────────────────────

/// `rx::ayo(pattern)` — compile a regex pattern.
/// Returns `nice(handle)` or `dang(error_string)`.
fn rx_ayo(args: &[Value], span: Span) -> HrResult<Value> {
    let pattern = bridge::require_str(args, 0, span)?;
    match get_or_compile_regex(&pattern) {
        Ok(re) => {
            let id = bridge::store_object((*re).clone());
            Ok(Value::Result(Ok(Box::new(Value::NativeHandle(id)))))
        }
        Err(e) => Ok(Value::Result(Err(Box::new(Value::Str(format!(
            "💥 Bad pattern '{pattern}': {e}"
        )))))),
    }
}

/// `rx::vibes_with(regex_or_pattern, text)` — test if text matches.
fn rx_vibes_with(args: &[Value], span: Span) -> HrResult<Value> {
    let re = resolve_regex(args, span)?;
    let text = bridge::require_str(args, 1, span)?;
    Ok(Value::Bool(re.is_match(&text)))
}

/// `rx::sus(regex_or_pattern, text)` — find first match.
fn rx_sus(args: &[Value], span: Span) -> HrResult<Value> {
    let re = resolve_regex(args, span)?;
    let text = bridge::require_str(args, 1, span)?;
    match re.find(&text) {
        Some(m) => Ok(Value::Option(Some(Box::new(Value::Str(
            m.as_str().to_string(),
        ))))),
        None => Ok(Value::Option(None)),
    }
}

/// `rx::mega_sus(regex_or_pattern, text)` — find all matches.
fn rx_mega_sus(args: &[Value], span: Span) -> HrResult<Value> {
    let re = resolve_regex(args, span)?;
    let text = bridge::require_str(args, 1, span)?;
    let matches: Vec<Value> = re
        .find_iter(&text)
        .map(|m| Value::Str(m.as_str().to_string()))
        .collect();
    Ok(Value::Array(Arc::new(Mutex::new(matches))))
}

/// `rx::makeover(regex_or_pattern, text, replacement)` — replace first match.
fn rx_makeover(args: &[Value], span: Span) -> HrResult<Value> {
    let re = resolve_regex(args, span)?;
    let text = bridge::require_str(args, 1, span)?;
    let replacement = bridge::require_str(args, 2, span)?;
    Ok(Value::Str(
        re.replace(&text, replacement.as_str()).into_owned(),
    ))
}

/// `rx::full_makeover(regex_or_pattern, text, replacement)` — replace all matches.
fn rx_full_makeover(args: &[Value], span: Span) -> HrResult<Value> {
    let re = resolve_regex(args, span)?;
    let text = bridge::require_str(args, 1, span)?;
    let replacement = bridge::require_str(args, 2, span)?;
    Ok(Value::Str(
        re.replace_all(&text, replacement.as_str()).into_owned(),
    ))
}

/// `rx::break_up(regex_or_pattern, text)` — split text by pattern.
fn rx_break_up(args: &[Value], span: Span) -> HrResult<Value> {
    let re = resolve_regex(args, span)?;
    let text = bridge::require_str(args, 1, span)?;
    let parts: Vec<Value> = re.split(&text).map(|s| Value::Str(s.to_string())).collect();
    Ok(Value::Array(Arc::new(Mutex::new(parts))))
}

/// `rx::busted(regex_or_pattern, text)` — capture groups from first match.
fn rx_busted(args: &[Value], span: Span) -> HrResult<Value> {
    let re = resolve_regex(args, span)?;
    let text = bridge::require_str(args, 1, span)?;
    match re.captures(&text) {
        Some(caps) => {
            let groups: Vec<Value> = caps
                .iter()
                .map(|m| Value::Str(m.map_or_else(String::new, |g| g.as_str().to_string())))
                .collect();
            Ok(Value::Option(Some(Box::new(Value::Array(Arc::new(
                Mutex::new(groups),
            ))))))
        }
        None => Ok(Value::Option(None)),
    }
}

/// `rx::ghost(handle)` — release a compiled regex handle.
fn rx_ghost(args: &[Value], span: Span) -> HrResult<Value> {
    let handle_id = bridge::require_handle(args, 0, span)?;
    if !bridge::remove_object(handle_id) {
        return Err(vec![bridge::hookup_err(
            "💥 Can't ghost a handle that doesn't exist. Already gone! 👻",
            span,
        )]);
    }
    Ok(Value::Void)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_regex_cache_reuses_compiled_arc_and_bounds_size() {
        let r1 = get_or_compile_regex(r"^\d{3}-\w+$").expect("valid regex");
        let r2 = get_or_compile_regex(r"^\d{3}-\w+$").expect("cached regex");
        assert!(
            Arc::ptr_eq(&r1, &r2),
            "Repeated pattern lookup must return cached Arc<Regex> without recompiling"
        );

        assert!(get_or_compile_regex("[unclosed").is_err());

        for i in 0..(MAX_REGEX_CACHE_ENTRIES + 16) {
            let pat = format!("^tok_{i}$");
            let re = get_or_compile_regex(&pat).unwrap();
            assert!(re.is_match(&format!("tok_{i}")));
        }
        let len = regex_cache().lock().unwrap().len();
        assert!(len <= MAX_REGEX_CACHE_ENTRIES);
    }
}
