//! `md-tmpl` integration for HR-OS WASI runtime.
//!
//! Ships the `md-tmpl` crate as a no_std library inside the kernel,
//! enabling WASM binaries to parse and render typed `.tmpl.md` templates
//! through WASI host functions.
//!
//! Templates are parsed at compile time (frontmatter + segments) and rendered
//! with a context of key-value pairs. This module bridges the md-tmpl
//! API to WASI's linear-memory ABI.

use alloc::{string::String, sync::Arc};
use core::sync::atomic::{AtomicBool, Ordering};

use md_tmpl::{Context, Template, Value};

// ── Per-Context Isolated Template Handle Store ─────────────────────────────

/// Maximum concurrent template handles per store.
const MAX_TEMPLATES: usize = 64;
/// Maximum concurrent context handles per store.
const MAX_CONTEXTS: usize = 64;

struct TemplateSlot {
    template: Arc<Template>,
}

struct ContextSlot {
    context: Context,
}

/// Isolated per-WASI-instance template and render-context table cleared automatically on drop.
pub struct TmplStore {
    templates: [Option<TemplateSlot>; MAX_TEMPLATES],
    contexts: [Option<ContextSlot>; MAX_CONTEXTS],
}

impl Default for TmplStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TmplStore {
    pub const fn new() -> Self {
        const NONE_TMPL: Option<TemplateSlot> = None;
        const NONE_CTX: Option<ContextSlot> = None;
        Self {
            templates: [NONE_TMPL; MAX_TEMPLATES],
            contexts: [NONE_CTX; MAX_CONTEXTS],
        }
    }

    pub fn clear(&mut self) {
        for slot in &mut self.templates {
            *slot = None;
        }
        for slot in &mut self.contexts {
            *slot = None;
        }
    }

    fn parse_template(&mut self, source: &str) -> i32 {
        let owned;
        let parse_source = if source.trim_start().starts_with("---") {
            source
        } else {
            owned = alloc::format!("---\nparams: []\n---\n{source}");
            &owned
        };
        match Template::from_source(parse_source) {
            Ok(tmpl) => {
                for (i, slot) in self.templates.iter_mut().enumerate() {
                    if slot.is_none() {
                        *slot = Some(TemplateSlot {
                            template: Arc::new(tmpl),
                        });
                        return i as i32;
                    }
                }
                -1
            }
            Err(_e) => {
                crate::platform::debug(b"[tmpl] parse error\n");
                -1
            }
        }
    }

    fn new_context(&mut self) -> i32 {
        for (i, slot) in self.contexts.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(ContextSlot {
                    context: Context::new(),
                });
                return i as i32;
            }
        }
        -1
    }

    fn set_str(&mut self, ctx_handle: i32, key: &str, value: &str) -> i32 {
        if ctx_handle < 0 {
            return -1;
        }
        match self.contexts.get_mut(ctx_handle as usize) {
            Some(Some(slot)) => {
                slot.context.set(key, value);
                0
            }
            _ => -1,
        }
    }

    fn set_int(&mut self, ctx_handle: i32, key: &str, value: i64) -> i32 {
        if ctx_handle < 0 {
            return -1;
        }
        match self.contexts.get_mut(ctx_handle as usize) {
            Some(Some(slot)) => {
                slot.context.set(key, Value::Int(value));
                0
            }
            _ => -1,
        }
    }

    fn set_bool(&mut self, ctx_handle: i32, key: &str, value: bool) -> i32 {
        if ctx_handle < 0 {
            return -1;
        }
        match self.contexts.get_mut(ctx_handle as usize) {
            Some(Some(slot)) => {
                slot.context.set(key, Value::Bool(value));
                0
            }
            _ => -1,
        }
    }

    fn render(&self, tmpl_handle: i32, ctx_handle: i32) -> Result<String, String> {
        if tmpl_handle < 0 || ctx_handle < 0 {
            return Err(String::from("invalid handle"));
        }
        let tmpl = match self.templates.get(tmpl_handle as usize) {
            Some(Some(slot)) => &slot.template,
            _ => return Err(String::from("template handle not found")),
        };
        let ctx = match self.contexts.get(ctx_handle as usize) {
            Some(Some(slot)) => &slot.context,
            _ => return Err(String::from("context handle not found")),
        };
        tmpl.render_ctx(ctx)
            .map_err(|e| alloc::format!("render error: {e}"))
    }

    fn free_template(&mut self, handle: i32) {
        if handle >= 0 {
            if let Some(slot) = self.templates.get_mut(handle as usize) {
                *slot = None;
            }
        }
    }

    fn free_context(&mut self, handle: i32) {
        if handle >= 0 {
            if let Some(slot) = self.contexts.get_mut(handle as usize) {
                *slot = None;
            }
        }
    }

    fn param_count(&self, handle: i32) -> i32 {
        if handle < 0 {
            return -1;
        }
        match self.templates.get(handle as usize) {
            Some(Some(slot)) => slot.template.declarations().len() as i32,
            _ => -1,
        }
    }
}

/// Spinlock-protected fallback store used only by direct Rust API calls outside any `WasiCtx`.
static STANDALONE_TMPL_LOCK: AtomicBool = AtomicBool::new(false);
static mut STANDALONE_TMPL_STORE: TmplStore = TmplStore::new();

struct StandaloneLockGuard;

impl StandaloneLockGuard {
    #[inline]
    fn acquire() -> Self {
        loop {
            match STANDALONE_TMPL_LOCK.compare_exchange_weak(
                false,
                true,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(was_locked) => {
                    debug_assert!(!was_locked);
                    return Self;
                }
                Err(observed) => {
                    if observed {
                        core::hint::spin_loop();
                    }
                }
            }
        }
    }
}

impl Drop for StandaloneLockGuard {
    #[inline]
    fn drop(&mut self) {
        STANDALONE_TMPL_LOCK.store(false, Ordering::Release);
    }
}

fn with_active_tmpl_store<R>(f: impl FnOnce(&mut TmplStore) -> R) -> R {
    match crate::wasi::with_active_ctx_tmpl_store(f) {
        Ok(res) => res,
        Err(f_unused) => {
            let _guard = StandaloneLockGuard::acquire();
            unsafe { f_unused(&mut *core::ptr::addr_of_mut!(STANDALONE_TMPL_STORE)) }
        }
    }
}

/// Allocate a new template handle by parsing source text in the active instance's isolated store.
pub fn template_parse(source: &str) -> i32 {
    with_active_tmpl_store(|s| s.parse_template(source))
}

/// Allocate a new empty rendering context in the active instance's isolated store.
pub fn context_new() -> i32 {
    with_active_tmpl_store(TmplStore::new_context)
}

/// Set a string variable in a context.
pub fn context_set_str(ctx_handle: i32, key: &str, value: &str) -> i32 {
    with_active_tmpl_store(|s| s.set_str(ctx_handle, key, value))
}

/// Set an integer variable in a context.
pub fn context_set_int(ctx_handle: i32, key: &str, value: i64) -> i32 {
    with_active_tmpl_store(|s| s.set_int(ctx_handle, key, value))
}

/// Set a boolean variable in a context.
pub fn context_set_bool(ctx_handle: i32, key: &str, value: bool) -> i32 {
    with_active_tmpl_store(|s| s.set_bool(ctx_handle, key, value))
}

/// Render a template with a context inside the active instance's isolated store.
pub fn template_render(tmpl_handle: i32, ctx_handle: i32) -> Result<String, String> {
    with_active_tmpl_store(|s| s.render(tmpl_handle, ctx_handle))
}

/// Free a template handle.
pub fn template_free(handle: i32) {
    with_active_tmpl_store(|s| s.free_template(handle));
}

/// Free a context handle.
pub fn context_free(handle: i32) {
    with_active_tmpl_store(|s| s.free_context(handle));
}

/// Get the number of declared parameters in a template.
pub fn template_param_count(handle: i32) -> i32 {
    with_active_tmpl_store(|s| s.param_count(handle))
}

/// Reset all template and context tables in both active and standalone stores.
pub fn reset_tables() {
    match crate::wasi::with_active_ctx_tmpl_store(TmplStore::clear) {
        Ok(()) => {
            let _guard = StandaloneLockGuard::acquire();
            unsafe {
                (*core::ptr::addr_of_mut!(STANDALONE_TMPL_STORE)).clear();
            }
        }
        Err(clear_fn) => {
            let _guard = StandaloneLockGuard::acquire();
            unsafe {
                clear_fn(&mut *core::ptr::addr_of_mut!(STANDALONE_TMPL_STORE));
            }
        }
    }
}

// ── Tests ──────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    // NOTE: Tests do NOT call reset_tables() because it drops all Context/Template
    // objects which contain HashMaps. Under `panic = "abort"`, any panic during
    // drop aborts the process. Instead, each test allocates/frees its own handles.
    // We use TEST_LOCK because cargo test runs unit tests on multiple threads concurrently,
    // which would otherwise cause data races on the static TEMPLATE_TABLE / CONTEXT_TABLE.

    #[test]
    fn test_template_parse_valid() {
        let _guard = TEST_LOCK.lock().unwrap();
        let handle = template_parse("---\nparams:\n  - name = str\n---\nHello {{ name }}!");
        assert!(handle >= 0, "expected valid handle, got {handle}");
        template_free(handle);
    }

    #[test]
    fn test_template_parse_no_frontmatter() {
        let _guard = TEST_LOCK.lock().unwrap();
        let handle = template_parse("Hello world!");
        assert!(handle >= 0, "plain text template should parse");
        template_free(handle);
    }

    #[test]
    fn test_context_new_and_set() {
        let _guard = TEST_LOCK.lock().unwrap();
        let ctx = context_new();
        assert!(ctx >= 0);
        assert_eq!(context_set_str(ctx, "greeting", "hi"), 0);
        assert_eq!(context_set_int(ctx, "count", 42), 0);
        assert_eq!(context_set_bool(ctx, "flag", true), 0);
        context_free(ctx);
    }

    #[test]
    fn test_context_set_invalid_handle() {
        let _guard = TEST_LOCK.lock().unwrap();
        // Handles way beyond MAX_CONTEXTS should fail gracefully
        assert_eq!(context_set_str(999, "x", "y"), -1);
        assert_eq!(context_set_bool(999, "x", true), -1);
    }

    #[test]
    fn test_template_render_simple() {
        let _guard = TEST_LOCK.lock().unwrap();
        let tmpl = template_parse("---\nparams:\n  - name = str\n---\nHello {{ name }}!");
        assert!(tmpl >= 0);
        let ctx = context_new();
        assert!(ctx >= 0);
        assert_eq!(context_set_str(ctx, "name", "HR-OS"), 0);

        let result = template_render(tmpl, ctx);
        assert!(result.is_ok(), "render failed: {:?}", result);
        assert_eq!(result.unwrap(), "Hello HR-OS!");

        template_free(tmpl);
        context_free(ctx);
    }

    #[test]
    fn test_template_render_with_int() {
        let _guard = TEST_LOCK.lock().unwrap();
        let tmpl = template_parse("---\nparams:\n  - count = int\n---\nItems: {{ count }}");
        assert!(tmpl >= 0);
        let ctx = context_new();
        assert!(ctx >= 0);
        assert_eq!(context_set_int(ctx, "count", 7), 0);

        let result = template_render(tmpl, ctx);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "Items: 7");

        template_free(tmpl);
        context_free(ctx);
    }

    #[test]
    fn test_template_render_invalid_handles() {
        let _guard = TEST_LOCK.lock().unwrap();
        let result = template_render(999, 0);
        assert!(result.is_err());

        let tmpl = template_parse("Hello");
        assert!(tmpl >= 0);
        let result = template_render(tmpl, 999);
        assert!(result.is_err());
        template_free(tmpl);
    }

    #[test]
    fn test_template_param_count() {
        let _guard = TEST_LOCK.lock().unwrap();
        let tmpl = template_parse("---\nparams:\n  - x = str\n  - y = int\n---\n{{ x }} {{ y }}");
        assert!(tmpl >= 0);
        assert_eq!(template_param_count(tmpl), 2);
        template_free(tmpl);
    }

    #[test]
    fn test_template_param_count_none() {
        let _guard = TEST_LOCK.lock().unwrap();
        let tmpl = template_parse("No params here");
        assert!(tmpl >= 0);
        assert_eq!(template_param_count(tmpl), 0);
        template_free(tmpl);
    }

    #[test]
    fn test_template_free_and_reuse_single() {
        let _guard = TEST_LOCK.lock().unwrap();
        // Allocate, free, re-allocate — should get a slot back
        let h1 = template_parse("First");
        assert!(h1 >= 0);
        template_free(h1);

        let h2 = template_parse("Second");
        assert!(h2 >= 0); // May or may not be == h1 depending on test ordering
        template_free(h2);
    }

    #[test]
    fn test_context_free_and_reuse_single() {
        let _guard = TEST_LOCK.lock().unwrap();
        let c1 = context_new();
        assert!(c1 >= 0);
        context_free(c1);

        let c2 = context_new();
        assert!(c2 >= 0);
        context_free(c2);
    }

    #[test]
    fn test_template_render_with_bool() {
        let _guard = TEST_LOCK.lock().unwrap();
        let tmpl = template_parse("---\nparams:\n  - enabled = bool\n---\nStatus: {{ enabled }}");
        assert!(tmpl >= 0, "template parse failed for bool param");
        let ctx = context_new();
        assert_eq!(context_set_bool(ctx, "enabled", true), 0);

        let result = template_render(tmpl, ctx);
        assert!(result.is_ok(), "render failed: {:?}", result);
        assert_eq!(result.unwrap(), "Status: true");

        template_free(tmpl);
        context_free(ctx);
    }

    #[test]
    fn test_template_render_plain_text() {
        let _guard = TEST_LOCK.lock().unwrap();
        let tmpl = template_parse("Static content, no variables.");
        assert!(tmpl >= 0);
        let ctx = context_new();
        assert!(ctx >= 0);

        let result = template_render(tmpl, ctx);
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "Static content, no variables.");

        template_free(tmpl);
        context_free(ctx);
    }

    #[test]
    fn test_template_param_count_invalid_handle() {
        let _guard = TEST_LOCK.lock().unwrap();
        assert_eq!(template_param_count(999), -1);
    }
}
