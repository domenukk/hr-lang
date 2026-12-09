//! Per-namespace O(1) memoization cache for function and global-variable resolution across `tax`
//! module imports, shared across LLVM and GCC codegen backends.

use std::cell::RefCell;

use rustc_hash::FxHashMap as HashMap;

use crate::ast::ImportDecl;

#[derive(Debug, Default)]
struct NamespaceCacheInner {
    active_namespace: Vec<String>,
    ns_prefix: String,
    fn_cache: HashMap<String, Option<String>>,
    global_var_cache: HashMap<String, Option<String>>,
}

impl NamespaceCacheInner {
    fn sync_namespace(&mut self, current_mod: &[String]) {
        if self.active_namespace.as_slice() != current_mod {
            self.active_namespace.clear();
            self.active_namespace.extend_from_slice(current_mod);
            self.ns_prefix.clear();
            if !current_mod.is_empty() {
                self.ns_prefix.push_str("hr_");
                for seg in current_mod {
                    self.ns_prefix.push_str(seg);
                    self.ns_prefix.push('_');
                }
            }
            self.fn_cache.clear();
            self.global_var_cache.clear();
        }
    }
}

/// Interior-mutable per-namespace resolution cache cleared automatically on namespace switch.
#[derive(Debug, Default)]
pub struct NamespaceLookupCache {
    inner: RefCell<NamespaceCacheInner>,
}

impl NamespaceLookupCache {
    /// Clears cached resolution entries (called when new functions, globals, or imports are added).
    pub fn invalidate(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.fn_cache.clear();
        inner.global_var_cache.clear();
    }

    /// Formats `hr_<ns>_<name>` using the cached namespace prefix, or returns `None` at top level.
    pub fn mangled_in_namespace(&self, current_mod: &[String], name: &str) -> Option<String> {
        if current_mod.is_empty() {
            return None;
        }
        let mut inner = self.inner.borrow_mut();
        inner.sync_namespace(current_mod);
        let mut out = String::with_capacity(inner.ns_prefix.len() + name.len());
        out.push_str(&inner.ns_prefix);
        out.push_str(name);
        Some(out)
    }

    /// Resolves a short function name in `current_mod` with O(1) per-namespace memoization.
    pub fn resolve_function<F>(
        &self,
        name: &str,
        current_mod: &[String],
        module_imports: &HashMap<String, Vec<ImportDecl>>,
        has_function: F,
    ) -> Option<String>
    where
        F: Fn(&str) -> bool,
    {
        let mut inner = self.inner.borrow_mut();
        inner.sync_namespace(current_mod);
        if let Some(cached) = inner.fn_cache.get(name) {
            return cached.clone();
        }
        let resolved = resolve_function_uncached(
            name,
            current_mod,
            &inner.ns_prefix,
            module_imports,
            has_function,
        );
        inner.fn_cache.insert(name.to_string(), resolved.clone());
        resolved
    }

    /// Resolves a global variable or constant in `current_mod` with O(1) per-namespace memoization.
    ///
    /// Local variables must be checked by the caller before invoking this helper so dynamic
    /// block-local shadowing is never masked by cached global hits.
    pub fn resolve_global_var<F>(
        &self,
        name: &str,
        current_mod: &[String],
        module_imports: &HashMap<String, Vec<ImportDecl>>,
        search_imports: bool,
        has_global: F,
    ) -> Option<String>
    where
        F: Fn(&str) -> bool,
    {
        let mut inner = self.inner.borrow_mut();
        inner.sync_namespace(current_mod);
        if let Some(cached) = inner.global_var_cache.get(name) {
            return cached.clone();
        }
        let resolved = resolve_global_var_uncached(
            name,
            current_mod,
            &inner.ns_prefix,
            module_imports,
            search_imports,
            has_global,
        );
        inner
            .global_var_cache
            .insert(name.to_string(), resolved.clone());
        resolved
    }
}

fn push_mangled_segments(buf: &mut String, segments: &[String], tail: Option<&str>) {
    buf.clear();
    buf.push_str("hr_");
    for (idx, seg) in segments.iter().enumerate() {
        if idx > 0 {
            buf.push('_');
        }
        buf.push_str(seg);
    }
    if let Some(suffix) = tail {
        if !segments.is_empty() {
            buf.push('_');
        }
        buf.push_str(suffix);
    }
}

fn join_module_key(buf: &mut String, path: &[String]) {
    buf.clear();
    for (idx, seg) in path.iter().enumerate() {
        if idx > 0 {
            buf.push_str("::");
        }
        buf.push_str(seg);
    }
}

fn resolve_function_uncached<F>(
    name: &str,
    current_mod: &[String],
    ns_prefix: &str,
    module_imports: &HashMap<String, Vec<ImportDecl>>,
    has_function: F,
) -> Option<String>
where
    F: Fn(&str) -> bool,
{
    let mut cand_buf = String::with_capacity(ns_prefix.len() + name.len() + 16);
    if !ns_prefix.is_empty() {
        cand_buf.push_str(ns_prefix);
        cand_buf.push_str(name);
        if has_function(&cand_buf) {
            return Some(cand_buf);
        }
    }
    if has_function(name) {
        return Some(name.to_string());
    }
    let mut key_buf = String::new();
    for prefix_len in (0..=current_mod.len()).rev() {
        join_module_key(&mut key_buf, &current_mod[..prefix_len]);
        if let Some(imports) = module_imports.get(key_buf.as_str()) {
            for imp in imports {
                if imp.path.last().is_some_and(|last| last == name) {
                    push_mangled_segments(&mut cand_buf, &imp.path, None);
                    if has_function(&cand_buf) {
                        return Some(cand_buf);
                    }
                }
                push_mangled_segments(&mut cand_buf, &imp.path, Some(name));
                if has_function(&cand_buf) {
                    return Some(cand_buf);
                }
            }
        }
    }
    None
}

fn resolve_global_var_uncached<F>(
    name: &str,
    current_mod: &[String],
    ns_prefix: &str,
    module_imports: &HashMap<String, Vec<ImportDecl>>,
    search_imports: bool,
    has_global: F,
) -> Option<String>
where
    F: Fn(&str) -> bool,
{
    let mut cand_buf = String::with_capacity(ns_prefix.len() + name.len() + 16);
    if !ns_prefix.is_empty() {
        cand_buf.push_str(ns_prefix);
        cand_buf.push_str(name);
        if has_global(&cand_buf) {
            return Some(cand_buf);
        }
    }
    if has_global(name) {
        return Some(name.to_string());
    }
    if !search_imports {
        return None;
    }
    let mut key_buf = String::new();
    for prefix_len in (0..=current_mod.len()).rev() {
        join_module_key(&mut key_buf, &current_mod[..prefix_len]);
        if let Some(imports) = module_imports.get(key_buf.as_str()) {
            for imp in imports {
                push_mangled_segments(&mut cand_buf, &imp.path, Some(name));
                if has_global(&cand_buf) {
                    return Some(cand_buf);
                }
            }
        }
    }
    None
}
