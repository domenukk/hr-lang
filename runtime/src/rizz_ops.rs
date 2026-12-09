//! `rizz` — FFI runtime for HR-Lang's template engine, backed by `md-tmpl` 0.10.7.
//!
//! Provides `extern "C"` functions for template parsing, typed context management,
//! and rendering (`| upper`, `| escape_xml`, control flow, etc.) matching the interpreter.

use std::{
    collections::HashMap,
    os::raw::c_char,
    path::{Component, Path},
    sync::{
        atomic::{AtomicI64, Ordering},
        Mutex, OnceLock,
    },
};

use crate::{from_c_str, to_c_string, HrResult};

#[cfg(not(feature = "md-tmpl"))]
#[derive(Debug, Clone)]
pub struct Template {
    pub(crate) params: Vec<ParamDef>,
    pub(crate) body: String,
}

#[cfg(not(feature = "md-tmpl"))]
#[derive(Debug, Clone)]
pub struct ParamDef {
    pub(crate) name: String,
    pub(crate) type_name: String,
    pub(crate) default: Option<String>,
}

#[cfg(not(feature = "md-tmpl"))]
pub(crate) type Context = HashMap<String, String>;

#[derive(Debug, Clone)]
enum RizzObject {
    #[cfg(feature = "md-tmpl")]
    Template(Box<md_tmpl::Template>),
    #[cfg(not(feature = "md-tmpl"))]
    Template(Template),
    #[cfg(feature = "md-tmpl")]
    Context(md_tmpl::Context),
    #[cfg(not(feature = "md-tmpl"))]
    Context(Context),
}

static NEXT_ID: AtomicI64 = AtomicI64::new(1);
static REGISTRY: OnceLock<Mutex<HashMap<i64, RizzObject>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<i64, RizzObject>> {
    REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn insert(obj: RizzObject) -> i64 {
    crate::handles::register_rizz_cleanup(cleanup_rizz);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    crate::lock_recover(registry()).insert(id, obj);
    id
}

fn get(id: i64) -> Option<RizzObject> {
    crate::lock_recover(registry()).get(&id).cloned()
}

pub(crate) fn remove(id: i64) {
    crate::lock_recover(registry()).remove(&id);
}

/// Drop all registered `rizz` templates and contexts.
pub fn cleanup_rizz() {
    if let Some(reg) = REGISTRY.get() {
        crate::lock_recover(reg).clear();
    }
    NEXT_ID.store(1, Ordering::Relaxed);
}

/// Fallback minimal parser used only when compiled with `--no-default-features`.
#[cfg(not(feature = "md-tmpl"))]
pub(crate) fn parse_template(source: &str) -> Result<Template, String> {
    let source = source.trim_start();
    if !source.starts_with("---") {
        return Err("Template must start with --- frontmatter delimiter".to_string());
    }
    let after_first = &source[3..];
    let closing = after_first
        .find("---")
        .ok_or_else(|| "Missing closing --- in frontmatter".to_string())?;
    let frontmatter = after_first[..closing].trim();
    let body = after_first[closing + 3..].trim_start_matches('\n');
    let params = parse_params(frontmatter)?;
    Ok(Template {
        params,
        body: body.to_string(),
    })
}

#[cfg(not(feature = "md-tmpl"))]
fn parse_params(frontmatter: &str) -> Result<Vec<ParamDef>, String> {
    let mut params = Vec::new();
    let mut in_params = false;
    for line in frontmatter.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("params:") {
            in_params = true;
            continue;
        }
        if trimmed.starts_with("types:") {
            in_params = false;
            continue;
        }
        if in_params && trimmed.starts_with("- ") {
            params.push(parse_single_param(&trimmed[2..])?);
        } else if in_params && !trimmed.is_empty() && !trimmed.starts_with('#') {
            in_params = false;
        }
    }
    Ok(params)
}

#[cfg(not(feature = "md-tmpl"))]
fn parse_single_param(def: &str) -> Result<ParamDef, String> {
    let (main_part, default) = if let Some(idx) = def.find(":=") {
        (
            &def[..idx],
            Some(
                def[idx + 2..]
                    .trim()
                    .trim_matches('\'')
                    .trim_matches('"')
                    .to_string(),
            ),
        )
    } else {
        (def, None)
    };
    let parts: Vec<&str> = main_part.splitn(2, '=').collect();
    if parts.len() < 2 {
        return Err(format!(
            "Invalid param definition: '{def}'. Expected 'name = type'."
        ));
    }
    let name = parts[0].trim().to_string();
    let type_name = parts[1].trim().to_string();
    if name.is_empty() {
        return Err(format!("Empty param name in definition: '{def}'"));
    }
    Ok(ParamDef {
        name,
        type_name,
        default,
    })
}

#[cfg(not(feature = "md-tmpl"))]
pub(crate) fn render_template(
    tmpl: &Template,
    ctx: &Context,
    strict: bool,
) -> Result<String, String> {
    if strict {
        for param in &tmpl.params {
            if !ctx.contains_key(&param.name) && param.default.is_none() {
                return Err(format!(
                    "Missing required param '{}' in template context",
                    param.name
                ));
            }
        }
    }
    let mut result = String::with_capacity(tmpl.body.len() + 32);
    let mut rest = tmpl.body.as_str();
    while let Some(open_idx) = rest.find("{{") {
        result.push_str(&rest[..open_idx]);
        let after_open = &rest[open_idx + 2..];
        let Some(close_idx) = after_open.find("}}") else {
            result.push_str(&rest[open_idx..]);
            rest = "";
            break;
        };
        let raw_inner = &after_open[..close_idx];
        let key = raw_inner.trim();
        if let Some(val) = ctx.get(key).map(String::as_str).or_else(|| {
            tmpl.params
                .iter()
                .find(|p| p.name == key)
                .and_then(|p| p.default.as_deref())
        }) {
            result.push_str(val);
        } else {
            result.push_str("{{");
            result.push_str(raw_inner);
            result.push_str("}}");
        }
        rest = &after_open[close_idx + 2..];
    }
    result.push_str(rest);
    Ok(result)
}

/// Validates that a template name is a safe relative name without `..`, NUL, or root prefixes.
pub fn is_safe_template_name(name: &str) -> bool {
    if name.is_empty()
        || name.contains('\0')
        || name.starts_with('/')
        || name.starts_with('\\')
        || name.contains("..")
        || name.contains('\\')
    {
        return false;
    }
    Path::new(name)
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
}

// ── Public FFI API ──────────────────────────────────────────────

/// `rizz::ayo(source)` — parse a template string via `md_tmpl::Template::from_source`.
///
/// # Safety
/// `source` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_rizz_ayo(source: *const c_char) -> HrResult {
    let src = unsafe { from_c_str(source) };
    #[cfg(feature = "md-tmpl")]
    {
        if !src.trim_start().starts_with("---") {
            return HrResult::err("Template must start with --- frontmatter delimiter");
        }
        match md_tmpl::Template::from_source(src) {
            Ok(tmpl) => HrResult::ok_int(insert(RizzObject::Template(Box::new(tmpl)))),
            Err(e) => HrResult::err(&e.to_string()),
        }
    }
    #[cfg(not(feature = "md-tmpl"))]
    match parse_template(src) {
        Ok(tmpl) => HrResult::ok_int(insert(RizzObject::Template(tmpl))),
        Err(e) => HrResult::err(&e),
    }
}

/// `rizz::blank()` — create an empty context, return handle.
#[no_mangle]
pub extern "C" fn hr_rizz_blank() -> i64 {
    #[cfg(feature = "md-tmpl")]
    {
        insert(RizzObject::Context(md_tmpl::Context::new()))
    }
    #[cfg(not(feature = "md-tmpl"))]
    {
        insert(RizzObject::Context(HashMap::new()))
    }
}

/// `rizz::blank_full(tmpl_handle)` — create context pre-filled with defaults.
#[no_mangle]
pub extern "C" fn hr_rizz_blank_full(tmpl_handle: i64) -> i64 {
    match get(tmpl_handle) {
        Some(RizzObject::Template(tmpl)) => {
            #[cfg(feature = "md-tmpl")]
            {
                insert(RizzObject::Context(tmpl.defaults_context()))
            }
            #[cfg(not(feature = "md-tmpl"))]
            {
                let mut ctx = HashMap::new();
                for param in &tmpl.params {
                    if let Some(default) = &param.default {
                        ctx.insert(param.name.clone(), default.clone());
                    }
                }
                insert(RizzObject::Context(ctx))
            }
        }
        _ => {
            eprintln!("💥 rizz::blank_full: invalid template handle {tmpl_handle}");
            -1
        }
    }
}

/// Typed C-ABI setter for string context values (`rizz::put_on(ctx, key, str_val)`).
///
/// # Safety
/// `key` and `val` must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rizz_put_on_str(
    ctx_handle: i64,
    key: *const c_char,
    val: *const c_char,
) -> i64 {
    let k = unsafe { from_c_str(key) };
    let v = unsafe { from_c_str(val) }.to_string();
    let mut map = crate::lock_recover(registry());
    if let Some(RizzObject::Context(ctx)) = map.get_mut(&ctx_handle) {
        #[cfg(feature = "md-tmpl")]
        ctx.set(k, md_tmpl::Value::Str(v));
        #[cfg(not(feature = "md-tmpl"))]
        ctx.insert(k.to_string(), v);
        return 0;
    }
    eprintln!("💥 rizz::put_on_str: invalid context handle {ctx_handle}");
    0
}

/// Typed C-ABI setter for integer context values (`rizz::put_on(ctx, key, int_val)`).
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_rizz_put_on_int(ctx_handle: i64, key: *const c_char, val: i64) -> i64 {
    let k = unsafe { from_c_str(key) };
    let mut map = crate::lock_recover(registry());
    if let Some(RizzObject::Context(ctx)) = map.get_mut(&ctx_handle) {
        #[cfg(feature = "md-tmpl")]
        ctx.set(k, md_tmpl::Value::Int(val));
        #[cfg(not(feature = "md-tmpl"))]
        ctx.insert(k.to_string(), val.to_string());
        return 0;
    }
    eprintln!("💥 rizz::put_on_int: invalid context handle {ctx_handle}");
    0
}

/// Typed C-ABI setter for boolean context values (`rizz::put_on(ctx, key, bool_val)`).
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_rizz_put_on_bool(ctx_handle: i64, key: *const c_char, val: i64) -> i64 {
    let k = unsafe { from_c_str(key) };
    let b = val != 0;
    let mut map = crate::lock_recover(registry());
    if let Some(RizzObject::Context(ctx)) = map.get_mut(&ctx_handle) {
        #[cfg(feature = "md-tmpl")]
        ctx.set(k, md_tmpl::Value::Bool(b));
        #[cfg(not(feature = "md-tmpl"))]
        ctx.insert(
            k.to_string(),
            if b {
                "true".to_string()
            } else {
                "false".to_string()
            },
        );
        return 0;
    }
    eprintln!("💥 rizz::put_on_bool: invalid context handle {ctx_handle}");
    0
}

/// Legacy untyped `hr_rizz_put_on(ctx, key, val)` — safely treats `val` strictly as an `i64`
/// integer without ever dereferencing arbitrary integers as raw pointers.
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_rizz_put_on(ctx_handle: i64, key: *const c_char, val: i64) -> i64 {
    unsafe { hr_rizz_put_on_int(ctx_handle, key, val) }
}

/// `rizz::flex(tmpl, ctx)` — render a template in strict mode via `md_tmpl`.
#[no_mangle]
pub extern "C" fn hr_rizz_flex(tmpl_handle: i64, ctx_handle: i64) -> *mut c_char {
    let tmpl = match get(tmpl_handle) {
        Some(RizzObject::Template(t)) => t,
        _ => {
            eprintln!("💥 rizz::ngl: invalid template handle {tmpl_handle}");
            return to_c_string("");
        }
    };
    let ctx = match get(ctx_handle) {
        Some(RizzObject::Context(c)) => c,
        _ => {
            eprintln!("💥 rizz::ngl: invalid context handle {ctx_handle}");
            return to_c_string("");
        }
    };

    #[cfg(feature = "md-tmpl")]
    let res = tmpl.render_ctx(&ctx).map_err(|e| e.to_string());
    #[cfg(not(feature = "md-tmpl"))]
    let res = render_template(&tmpl, &ctx, true);

    match res {
        Ok(rendered) => to_c_string(&rendered),
        Err(e) => {
            eprintln!("💥 rizz::ngl render failed: {e}");
            to_c_string("")
        }
    }
}

/// `rizz::flex_raw(tmpl, ctx)` — render allowing extra context keys via `md_tmpl`.
#[no_mangle]
pub extern "C" fn hr_rizz_flex_raw(tmpl_handle: i64, ctx_handle: i64) -> *mut c_char {
    let tmpl = match get(tmpl_handle) {
        Some(RizzObject::Template(t)) => t,
        _ => {
            eprintln!("💥 rizz::flex_raw: invalid template handle {tmpl_handle}");
            return to_c_string("");
        }
    };
    let ctx = match get(ctx_handle) {
        Some(RizzObject::Context(c)) => c,
        _ => {
            eprintln!("💥 rizz::flex_raw: invalid context handle {ctx_handle}");
            return to_c_string("");
        }
    };

    #[cfg(feature = "md-tmpl")]
    let res = tmpl
        .render_ctx_allowing_extra(&ctx)
        .map_err(|e| e.to_string());
    #[cfg(not(feature = "md-tmpl"))]
    let res = render_template(&tmpl, &ctx, false);

    match res {
        Ok(rendered) => to_c_string(&rendered),
        Err(e) => {
            eprintln!("💥 rizz::flex_raw render failed: {e}");
            to_c_string("")
        }
    }
}

/// `rizz::dump(handle)` — free a template or context handle.
#[no_mangle]
pub extern "C" fn hr_rizz_dump(handle: i64) {
    remove(handle);
}

/// `rizz::peek_at(handle)` — return metadata string about a handle.
#[no_mangle]
pub extern "C" fn hr_rizz_peek_at(handle: i64) -> *mut c_char {
    match get(handle) {
        Some(RizzObject::Template(tmpl)) => {
            let mut lines = Vec::new();
            lines.push("Template Info 📋".to_string());
            #[cfg(feature = "md-tmpl")]
            {
                let decls = tmpl.declarations();
                for p in decls {
                    let mut line = format!("  - {} = {}", p.name, p.var_type);
                    if let Some(d) = &p.default_value {
                        line.push_str(&format!(" := {d}"));
                    }
                    lines.push(line);
                }
                lines.push(format!("  Param count: {}", decls.len()));
            }
            #[cfg(not(feature = "md-tmpl"))]
            {
                for p in &tmpl.params {
                    let mut line = format!("  - {} = {}", p.name, p.type_name);
                    if let Some(d) = &p.default {
                        line.push_str(&format!(" := {d}"));
                    }
                    lines.push(line);
                }
                lines.push(format!("  Param count: {}", tmpl.params.len()));
            }
            to_c_string(&lines.join("\n"))
        }
        Some(RizzObject::Context(_ctx)) => to_c_string("Template Context 📋"),
        None => {
            eprintln!("💥 rizz::peek_at: handle {handle} not found");
            to_c_string("")
        }
    }
}

/// `rizz::yoink(dir, name)` — load template from file, rejecting `..` and absolute traversal.
///
/// # Safety
/// Both pointers must be null or point to valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn hr_rizz_yoink(dir: *const c_char, name: *const c_char) -> HrResult {
    let d = unsafe { from_c_str(dir) };
    let n = unsafe { from_c_str(name) };

    if !is_safe_template_name(n) {
        return HrResult::err(&format!(
            "Unsafe template path '{n}': directory traversal and absolute paths are forbidden"
        ));
    }

    let base_dir = Path::new(d);
    let extensions = [".tmpl.md", ".tmpl", ".hr.tmpl", ".md"];
    let mut found_path = None;
    for ext in &extensions {
        let candidate = base_dir.join(format!("{n}{ext}"));
        if candidate.exists() {
            found_path = Some(candidate);
            break;
        }
    }

    let path = match found_path {
        Some(p) => p,
        None => return HrResult::err(&format!("Template '{n}' not found in '{d}'")),
    };

    if let (Ok(canon_base), Ok(canon_file)) = (
        std::fs::canonicalize(base_dir),
        std::fs::canonicalize(&path),
    ) {
        if !canon_file.starts_with(&canon_base) {
            return HrResult::err(&format!("Template '{n}' escapes base directory '{d}'"));
        }
    }

    match std::fs::read_to_string(&path) {
        Ok(content) => {
            let Ok(cs) = std::ffi::CString::new(content) else {
                return HrResult::err("Template file contains NUL byte");
            };
            unsafe { hr_rizz_ayo(cs.as_ptr()) }
        }
        Err(e) => HrResult::err(&format!("Failed to read template file: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;

    fn c(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    static RIZZ_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[cfg(feature = "md-tmpl")]
    #[test]
    fn test_parse_and_render_with_filters_and_control_flow() {
        let _guard = RIZZ_TEST_LOCK.lock().unwrap();
        let src = c(
            "---\nparams:\n  - name = str\n  - count = int\n  - active = bool\n---\n> {% if active %}{{ name | upper }}={{ count }}{% else %}off{% /if %}",
        );
        let ayo = unsafe { hr_rizz_ayo(src.as_ptr()) };
        assert_eq!(ayo.tag, 1);
        let ctx = hr_rizz_blank();
        unsafe {
            hr_rizz_put_on_str(ctx, c("name").as_ptr(), c("alice").as_ptr());
            hr_rizz_put_on_int(ctx, c("count").as_ptr(), 0x2000_0001);
            hr_rizz_put_on_bool(ctx, c("active").as_ptr(), 1);
        }
        let out_ptr = hr_rizz_flex(ayo.payload, ctx);
        assert_eq!(unsafe { from_c_str(out_ptr) }, "ALICE=536870913");
        unsafe { crate::hr_str_free(out_ptr) };
        hr_rizz_dump(ctx);
        hr_rizz_dump(ayo.payload);
    }

    #[test]
    fn test_yoink_rejects_traversal_and_absolute_paths() {
        let _guard = RIZZ_TEST_LOCK.lock().unwrap();
        let dir = c("/tmp");
        for bad in ["../secret", "sub/../../etc/passwd", "/etc/passwd", "\\evil"] {
            let name = c(bad);
            let res = unsafe { hr_rizz_yoink(dir.as_ptr(), name.as_ptr()) };
            assert_eq!(res.tag, 0, "expected traversal rejection for {bad}");
        }
    }

    #[test]
    fn test_ayo_error_and_cleanup() {
        let _guard = RIZZ_TEST_LOCK.lock().unwrap();
        let bad = c("no frontmatter here");
        let res = unsafe { hr_rizz_ayo(bad.as_ptr()) };
        assert_eq!(res.tag, 0);
        cleanup_rizz();
        let next = hr_rizz_blank();
        assert_eq!(next, 1);
        hr_rizz_dump(next);
    }
}
