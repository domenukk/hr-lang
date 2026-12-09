use std::{
    ffi::CString,
    sync::{atomic::Ordering, Arc, Mutex},
};

use crate::handles::{
    clone_boxed_elem_slice, get, is_retained_handle_tag, is_struct_handle_tag, lock_shard,
    lock_struct_shard, next_struct_handle_id, promote_struct_to_shared, register,
    register_boxed_int_vec, remove, with_object, NativeObject, OpaqueHandle, StructSlot,
    StructStorage, HOOKUP_NEXT_ID,
};

#[cfg(feature = "md-tmpl")]
struct TemplateOpaque(md_tmpl::Template);
#[cfg(not(feature = "md-tmpl"))]
struct TemplateOpaque(crate::rizz_ops::Template);

impl OpaqueHandle for TemplateOpaque {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_box(&self) -> Option<Box<dyn OpaqueHandle>> {
        Some(Box::new(Self(self.0.clone())))
    }
}

#[cfg(feature = "md-tmpl")]
struct TemplateContextOpaque(Mutex<md_tmpl::Context>);
#[cfg(not(feature = "md-tmpl"))]
struct TemplateContextOpaque(Mutex<crate::rizz_ops::Context>);

impl OpaqueHandle for TemplateContextOpaque {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn clone_box(&self) -> Option<Box<dyn OpaqueHandle>> {
        let guard = crate::lock_recover(&self.0);
        Some(Box::new(Self(Mutex::new(guard.clone()))))
    }
}

fn downcast_template(obj: &NativeObject) -> Option<&TemplateOpaque> {
    match obj {
        NativeObject::Opaque(b) => b.as_any().downcast_ref::<TemplateOpaque>(),
        _ => None,
    }
}

fn downcast_template_ctx(obj: &NativeObject) -> Option<&TemplateContextOpaque> {
    match obj {
        NativeObject::Opaque(b) => b.as_any().downcast_ref::<TemplateContextOpaque>(),
        _ => None,
    }
}

/// Parse an inline template string, returning a handle ID.
pub fn template_parse(source: &str) -> i64 {
    #[cfg(feature = "md-tmpl")]
    {
        match md_tmpl::Template::from_source(source) {
            Ok(tmpl) => register(NativeObject::Opaque(Box::new(TemplateOpaque(tmpl)))),
            Err(err) => {
                eprintln!("[HR-Runtime] template_parse error: {err}");
                0
            }
        }
    }
    #[cfg(not(feature = "md-tmpl"))]
    {
        match crate::rizz_ops::parse_template(source) {
            Ok(tmpl) => register(NativeObject::Opaque(Box::new(TemplateOpaque(tmpl)))),
            Err(err) => {
                eprintln!("[HR-Runtime] template_parse error: {err}");
                0
            }
        }
    }
}

/// Create a new blank or default-populated context for a template.
pub fn template_blank(handle: i64) -> i64 {
    #[cfg(feature = "md-tmpl")]
    {
        if let Some(obj) = get(handle) {
            if let Some(TemplateOpaque(ref tmpl)) = downcast_template(obj.as_ref()) {
                return register(NativeObject::Opaque(Box::new(TemplateContextOpaque(
                    Mutex::new(tmpl.defaults_context()),
                ))));
            }
        }
        register(NativeObject::Opaque(Box::new(TemplateContextOpaque(
            Mutex::new(md_tmpl::Context::new()),
        ))))
    }
    #[cfg(not(feature = "md-tmpl"))]
    {
        let mut ctx = crate::rizz_ops::Context::new();
        if let Some(obj) = get(handle) {
            if let Some(TemplateOpaque(ref tmpl)) = downcast_template(obj.as_ref()) {
                for param in &tmpl.params {
                    if let Some(ref default) = param.default {
                        ctx.insert(param.name.clone(), default.clone());
                    }
                }
            }
        }
        register(NativeObject::Opaque(Box::new(TemplateContextOpaque(
            Mutex::new(ctx),
        ))))
    }
}

/// Set a key-value pair in a template context handle.
pub fn template_context_put_on(ctx_handle: i64, key: &str, val: &str) {
    if let Some(obj) = get(ctx_handle) {
        if let Some(TemplateContextOpaque(ref mtx)) = downcast_template_ctx(obj.as_ref()) {
            let mut ctx = crate::lock_recover(mtx);
            #[cfg(feature = "md-tmpl")]
            ctx.set(key, md_tmpl::Value::Str(val.to_string()));
            #[cfg(not(feature = "md-tmpl"))]
            ctx.insert(key.to_string(), val.to_string());
        }
    }
}

/// Render a template with a context, allowing extra parameters.
pub fn template_flex(handle: i64, ctx_handle: i64) -> Option<String> {
    let tmpl_obj = get(handle)?;
    let ctx_obj = get(ctx_handle)?;
    if let (Some(TemplateOpaque(ref tmpl)), Some(TemplateContextOpaque(ref mtx))) = (
        downcast_template(tmpl_obj.as_ref()),
        downcast_template_ctx(ctx_obj.as_ref()),
    ) {
        let ctx = crate::lock_recover(mtx);
        #[cfg(feature = "md-tmpl")]
        {
            match tmpl.render_ctx_allowing_extra(&ctx) {
                Ok(rendered) => Some(rendered),
                Err(err) => {
                    eprintln!("[HR-Runtime] template_flex render error: {err}");
                    None
                }
            }
        }
        #[cfg(not(feature = "md-tmpl"))]
        {
            match crate::rizz_ops::render_template(tmpl, &ctx, false) {
                Ok(rendered) => Some(rendered),
                Err(err) => {
                    eprintln!("[HR-Runtime] template_flex render error: {err}");
                    None
                }
            }
        }
    } else {
        None
    }
}

/// Inspect template parameter metadata.
pub fn template_peek_at(handle: i64) -> Option<String> {
    let obj = get(handle)?;
    if let Some(TemplateOpaque(ref tmpl)) = downcast_template(obj.as_ref()) {
        #[cfg(feature = "md-tmpl")]
        {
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
            Some(lines.join("\n"))
        }
        #[cfg(not(feature = "md-tmpl"))]
        {
            let mut lines = Vec::new();
            lines.push("Template Info 📋".to_string());
            for d in &tmpl.params {
                let mut line = format!("  - {} = {}", d.name, d.type_name);
                if let Some(ref default) = d.default {
                    line.push_str(&format!(" := {default}"));
                }
                lines.push(line);
            }
            lines.push(format!("  Param count: {}", tmpl.params.len()));
            Some(lines.join("\n"))
        }
    } else {
        None
    }
}

// ── Struct helpers ──────────────────────────────────────────────

/// Create a new empty struct handle tagged with `0x5D`.
#[inline(always)]
pub fn struct_new() -> i64 {
    let id = next_struct_handle_id();
    lock_struct_shard(id).insert(id, StructSlot::Unique(StructStorage::default()));
    id
}

/// Set a field on a struct handle using raw bytes (no UTF-8 validation overhead).
#[inline(always)]
pub fn struct_set_field_bytes(handle: i64, field: &[u8], value: i64) {
    if is_struct_handle_tag(handle) {
        let shared = {
            let mut guard = lock_struct_shard(handle);
            match guard.get_mut(&handle) {
                Some(StructSlot::Unique(storage)) => {
                    storage.set_bytes(field, value);
                    return;
                }
                Some(StructSlot::Shared(arc)) => Some(Arc::clone(arc)),
                None => None,
            }
        };
        if let Some(arc) = shared {
            crate::lock_recover(&arc).set_bytes(field, value);
        }
        return;
    }
    if is_retained_handle_tag(handle) {
        if let Some(obj) = get(handle) {
            if let NativeObject::Struct(arc) = obj.as_ref() {
                crate::lock_recover(arc).set_bytes(field, value);
            }
        }
    }
}

#[inline(always)]
fn read_field_or_zero(storage: &StructStorage, field: &[u8]) -> i64 {
    if let Some(v) = storage.get_bytes(field) {
        return v;
    }
    0
}

/// Get a field from a struct handle using raw bytes. Returns the raw i64 value (0 if not found).
#[inline(always)]
pub fn struct_get_field_bytes(handle: i64, field: &[u8]) -> i64 {
    if is_struct_handle_tag(handle) {
        let shared = {
            let guard = lock_struct_shard(handle);
            match guard.get(&handle) {
                Some(StructSlot::Unique(storage)) => {
                    return read_field_or_zero(storage, field);
                }
                Some(StructSlot::Shared(arc)) => Some(Arc::clone(arc)),
                None => None,
            }
        };
        if let Some(arc) = shared {
            return read_field_or_zero(&crate::lock_recover(&arc), field);
        }
        return 0;
    }
    if is_retained_handle_tag(handle) {
        if let Some(obj) = get(handle) {
            if let NativeObject::Struct(arc) = obj.as_ref() {
                return read_field_or_zero(&crate::lock_recover(arc), field);
            }
        }
    }
    0
}

/// Register a plain string in the handle registry, returning the handle ID.
pub fn register_string(s: String) -> i64 {
    let id = HOOKUP_NEXT_ID.fetch_add(1, Ordering::Relaxed);
    lock_shard(id).insert(id, Arc::new(NativeObject::PlainString(s)));
    id
}

/// Get a plain string from the handle registry by handle ID.
pub fn get_string(id: i64) -> Option<String> {
    with_object(id, |obj| match obj {
        NativeObject::PlainString(s) => Some(s.clone()),
        _ => None,
    })?
}

type ThinClosureFn = unsafe extern "C-unwind" fn(i64) -> i64;
type FatClosureFn = unsafe extern "C-unwind" fn(*const std::os::raw::c_void, i64) -> i64;

#[derive(Clone, Copy)]
enum ClosureDispatcher {
    Thin(ThinClosureFn),
    Fat {
        func: FatClosureFn,
        env_ptr: *const std::os::raw::c_void,
    },
}

impl ClosureDispatcher {
    #[inline]
    unsafe fn from_tagged_i64(closure_ptr: i64) -> Option<Self> {
        if closure_ptr == 0 {
            return None;
        }
        if closure_ptr < 0 {
            let raw_addr = (closure_ptr & i64::MAX) as usize;
            if raw_addr == 0 {
                return None;
            }
            let fn_addr = unsafe { *(raw_addr as *const usize) };
            if fn_addr == 0 {
                return None;
            }
            Some(Self::Fat {
                func: unsafe { std::mem::transmute::<usize, FatClosureFn>(fn_addr) },
                env_ptr: raw_addr as *const std::os::raw::c_void,
            })
        } else {
            Some(Self::Thin(unsafe {
                std::mem::transmute::<usize, ThinClosureFn>(closure_ptr as usize)
            }))
        }
    }

    #[inline]
    unsafe fn call(self, elem: i64) -> i64 {
        match self {
            Self::Thin(f) => unsafe { f(elem) },
            Self::Fat { func, env_ptr } => unsafe { func(env_ptr, elem) },
        }
    }
}

unsafe fn map_string_snapshot(snapshot: &[CString], disp: ClosureDispatcher) -> Vec<CString> {
    let mut mapped = Vec::with_capacity(snapshot.len());
    for cs in snapshot {
        let in_ptr = cs.as_ptr();
        let res_ptr = unsafe { disp.call(in_ptr as i64) } as *mut std::os::raw::c_char;
        if res_ptr.is_null() {
            mapped.push(CString::default());
        } else if std::ptr::eq(res_ptr.cast_const(), in_ptr) {
            mapped.push(cs.clone());
        } else if crate::str_buf::try_growable_str_len(res_ptr.cast_const()).is_some() {
            // Growable string buffers store a `GrowableHeader` before `res_ptr`, so passing
            // `res_ptr` to `CString::from_raw` would free an interior pointer. Copy out and
            // release via `hr_str_free`.
            // SAFETY: `res_ptr` is a live, uniquely owned, NUL-terminated growable string.
            let copied = unsafe { std::ffi::CStr::from_ptr(res_ptr) }.to_owned();
            // SAFETY: `res_ptr` is uniquely owned and released via the growable-aware freer.
            unsafe { crate::hr_str_free(res_ptr) };
            mapped.push(copied);
        } else {
            // Compiled closures returning `$_$` yield an owned `CString::into_raw`
            // (duplicating borrowed/static strings via `hr_str_dup`), so reclaim directly.
            mapped.push(unsafe { CString::from_raw(res_ptr) });
        }
    }
    mapped
}

unsafe fn filter_string_snapshot(snapshot: &[CString], disp: ClosureDispatcher) -> Vec<CString> {
    let mut filtered = Vec::with_capacity(snapshot.len());
    for cs in snapshot {
        let ptr = cs.as_ptr() as i64;
        if (unsafe { disp.call(ptr) } & 1) != 0 {
            filtered.push(cs.clone());
        }
    }
    filtered
}

/// Run a closure mapping over an array handle, producing a new array handle.
///
/// # Safety
/// `closure_ptr` must be `0`, a valid function pointer with ABI `extern "C" fn(i64) -> i64`
/// (`closure_ptr > 0`), or a bit-63 tagged heap closure record (`closure_ptr < 0`) whose first
/// pointer-sized word holds `extern "C" fn(*const c_void, i64) -> i64`.
/// For string arrays, any non-null pointer returned by `closure_ptr` (other than the input
/// element pointer itself) must be an owned `CString::into_raw` or `hr_str_append_owned` allocation.
pub unsafe fn array_map(handle: i64, closure_ptr: i64) -> i64 {
    if let Some(snapshot) = crate::fast_slab::try_snapshot(handle) {
        let Some(disp) = (unsafe { ClosureDispatcher::from_tagged_i64(closure_ptr) }) else {
            return crate::handles::array_new_int();
        };
        let mapped: Vec<i64> = snapshot
            .into_iter()
            .map(|x| unsafe { disp.call(x) })
            .collect();
        return crate::handles::register_int_vec(mapped);
    }
    let Some(obj) = get(handle) else {
        return crate::handles::array_new_int();
    };
    let Some(disp) = (unsafe { ClosureDispatcher::from_tagged_i64(closure_ptr) }) else {
        return match obj.as_ref() {
            NativeObject::MutableStringArray(_) | NativeObject::StringArray(_) => {
                register(NativeObject::MutableStringArray(Mutex::new(Vec::new())))
            }
            _ => crate::handles::array_new_int(),
        };
    };
    match obj.as_ref() {
        NativeObject::IntArray(mtx) => {
            let snapshot = {
                let guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
                guard.elems.clone()
            };
            let mapped: Vec<i64> = snapshot
                .into_iter()
                .map(|x| unsafe { disp.call(x) })
                .collect();
            crate::handles::register_int_vec(mapped)
        }
        NativeObject::MutableStringArray(mtx) => {
            let snapshot = {
                let guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
                guard.clone()
            };
            let mapped = unsafe { map_string_snapshot(&snapshot, disp) };
            register(NativeObject::MutableStringArray(Mutex::new(mapped)))
        }
        NativeObject::StringArray(v) => {
            let snapshot = v.clone();
            let mapped = unsafe { map_string_snapshot(&snapshot, disp) };
            register(NativeObject::MutableStringArray(Mutex::new(mapped)))
        }
        _ => crate::handles::array_new_int(),
    }
}

/// Run a closure filtering over an array handle, producing a new array handle.
///
/// # Safety
/// `closure_ptr` must be `0`, a valid function pointer with ABI `extern "C" fn(i64) -> i64`
/// (`closure_ptr > 0`), or a bit-63 tagged heap closure record (`closure_ptr < 0`) whose first
/// pointer-sized word holds `extern "C" fn(*const c_void, i64) -> i64`.
pub unsafe fn array_filter(handle: i64, closure_ptr: i64) -> i64 {
    if let Some((snapshot, boxed_sz)) = crate::fast_slab::try_snapshot_with_box_size(handle) {
        let Some(disp) = (unsafe { ClosureDispatcher::from_tagged_i64(closure_ptr) }) else {
            return crate::handles::array_new_int();
        };
        let filtered: Vec<i64> = snapshot
            .into_iter()
            .filter(|&x| (unsafe { disp.call(x) } & 1) != 0)
            .collect();
        if boxed_sz != 0 {
            let cloned = clone_boxed_elem_slice(&filtered, boxed_sz);
            return register_boxed_int_vec(cloned, boxed_sz);
        }
        return crate::handles::register_int_vec(filtered);
    }
    let Some(obj) = get(handle) else {
        return crate::handles::array_new_int();
    };
    let Some(disp) = (unsafe { ClosureDispatcher::from_tagged_i64(closure_ptr) }) else {
        return match obj.as_ref() {
            NativeObject::MutableStringArray(_) | NativeObject::StringArray(_) => {
                register(NativeObject::MutableStringArray(Mutex::new(Vec::new())))
            }
            _ => crate::handles::array_new_int(),
        };
    };
    match obj.as_ref() {
        NativeObject::IntArray(mtx) => {
            let (snapshot, boxed_sz) = {
                let guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
                (guard.elems.clone(), guard.boxed_elem_size)
            };
            let filtered: Vec<i64> = snapshot
                .into_iter()
                .filter(|&x| (unsafe { disp.call(x) } & 1) != 0)
                .collect();
            if boxed_sz != 0 {
                let cloned = clone_boxed_elem_slice(&filtered, boxed_sz);
                register_boxed_int_vec(cloned, boxed_sz)
            } else {
                crate::handles::register_int_vec(filtered)
            }
        }
        NativeObject::MutableStringArray(mtx) => {
            let snapshot = {
                let guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
                guard.clone()
            };
            let filtered = unsafe { filter_string_snapshot(&snapshot, disp) };
            register(NativeObject::MutableStringArray(Mutex::new(filtered)))
        }
        NativeObject::StringArray(v) => {
            let snapshot = v.clone();
            let filtered = unsafe { filter_string_snapshot(&snapshot, disp) };
            register(NativeObject::MutableStringArray(Mutex::new(filtered)))
        }
        _ => crate::handles::array_new_int(),
    }
}

// ── File lock helpers ───────────────────────────────────────────

/// Register a file lock handle (stores the open File to keep the lock alive).
pub fn register_flock(file: std::fs::File) -> i64 {
    register(NativeObject::FlockHandle(file))
}

/// Release a file lock by removing it from the registry.
/// The Drop impl on File will close the fd, which releases the flock.
/// Returns true on success, false if handle not found or not a FlockHandle.
pub fn release_flock(handle: i64) -> bool {
    match remove(handle) {
        Some(obj) => {
            #[cfg(unix)]
            if let NativeObject::FlockHandle(ref file) = *obj {
                use std::os::unix::io::AsRawFd;
                unsafe {
                    crate::sync_ops::flock(file.as_raw_fd(), crate::sync_ops::LOCK_UN);
                }
            }
            true
        }
        None => false,
    }
}

// ── Typed HashMap C-ABI extensions (word values & integer/word keys) ──

/// Retains a shared reference to a registry handle under a new handle ID so storing a local
/// collection variable into a `HashMap` keeps the collection alive after the local drops.
#[no_mangle]
pub extern "C" fn hr_handle_retain(handle: i64) -> i64 {
    if let Some(promoted) = crate::fast_slab::promote_handle_to_registry(handle) {
        return crate::handles::register_retained_arc(promoted);
    }
    if let Some(promoted_map) = crate::fast_map::promote_map_to_registry(handle) {
        return crate::handles::register_retained_arc(promoted_map);
    }
    if let Some(shared_struct) = promote_struct_to_shared(handle) {
        return crate::handles::register_retained_arc(Arc::new(NativeObject::Struct(
            shared_struct,
        )));
    }
    match get(handle) {
        Some(obj) => crate::handles::register_retained_arc(obj),
        None => handle,
    }
}

/// Insert a raw 64-bit word value (`Int`/`Float` bits/`Bool`/`Char`/handle) under a string key.
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_insert_word(
    handle: i64,
    key: *const std::os::raw::c_char,
    value: i64,
) {
    let k = unsafe { crate::from_c_str(key) };
    let val = crate::handles::map_val_from_word(value);
    crate::handles::hashmap_insert_str_val(handle, k, val);
}

/// Get a raw 64-bit word value stored under a string key (returns `0` if absent).
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_get_word(handle: i64, key: *const std::os::raw::c_char) -> i64 {
    let k = unsafe { crate::from_c_str(key) };
    let Some(val) = crate::handles::hashmap_get_str_word(handle, k) else {
        return 0;
    };
    val
}

/// Get an `Option<Word>` (`{tag: 1, payload: word}` for `Some`, `{tag: 0, payload: 0}` for `None`)
/// under a string key, distinguishing `Some(0)` from missing keys unambiguously.
///
/// # Safety
/// `key` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_get_option_word(
    handle: i64,
    key: *const std::os::raw::c_char,
) -> crate::HrOptionResult {
    let k = unsafe { crate::from_c_str(key) };
    match crate::handles::hashmap_get_str_word(handle, k) {
        Some(word) => crate::HrOptionResult {
            tag: 1,
            payload: word,
        },
        None => crate::HrOptionResult { tag: 0, payload: 0 },
    }
}

/// Return all word values of a `HashMap` as an `IntArray` handle.
#[no_mangle]
pub extern "C" fn hr_hashmap_values_word(handle: i64) -> i64 {
    crate::handles::hashmap_values_word(handle)
}

/// Insert a string value under an integer/word key (`d-_-b` / `bool` / `char`).
///
/// # Safety
/// `value` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_hashmap_insert_int_str(
    handle: i64,
    key: i64,
    value: *const std::os::raw::c_char,
) {
    let v = unsafe { crate::from_c_str(value) };
    crate::handles::hashmap_insert_int_val(
        handle,
        key,
        crate::handles::MapVal::Str(crate::cstring_from_str(v)),
    );
}

/// Insert a raw 64-bit word value under an integer/word key.
#[no_mangle]
pub extern "C" fn hr_hashmap_insert_int_word(handle: i64, key: i64, value: i64) {
    let val = crate::handles::map_val_from_word(value);
    crate::handles::hashmap_insert_int_val(handle, key, val);
}

/// Get an owned duplicated string value under an integer/word key (null if absent).
#[no_mangle]
pub extern "C" fn hr_hashmap_get_int_str(handle: i64, key: i64) -> *mut std::os::raw::c_char {
    let Some(ptr) = crate::handles::hashmap_get_int_str_opt(handle, key) else {
        return std::ptr::null_mut();
    };
    ptr
}

/// Get a raw 64-bit word value under an integer/word key (`0` if absent).
#[no_mangle]
pub extern "C" fn hr_hashmap_get_int_word(handle: i64, key: i64) -> i64 {
    let Some(val) = crate::handles::hashmap_get_int_word_opt(handle, key) else {
        return 0;
    };
    val
}

/// Get an `Option<Str>` under an integer/word key.
#[no_mangle]
pub extern "C" fn hr_hashmap_get_option_int_str(handle: i64, key: i64) -> crate::HrOptionResult {
    match crate::handles::hashmap_get_int_str_opt(handle, key) {
        Some(ptr) => crate::HrOptionResult {
            tag: 2,
            payload: ptr as usize as i64,
        },
        None => crate::HrOptionResult { tag: 0, payload: 0 },
    }
}

/// Get an `Option<Word>` under an integer/word key, distinguishing `Some(0)` from `None`.
#[no_mangle]
pub extern "C" fn hr_hashmap_get_option_int_word(handle: i64, key: i64) -> crate::HrOptionResult {
    match crate::handles::hashmap_get_int_word_opt(handle, key) {
        Some(word) => crate::HrOptionResult {
            tag: 1,
            payload: word,
        },
        None => crate::HrOptionResult { tag: 0, payload: 0 },
    }
}

/// Check whether an integer/word key exists in a `HashMap` (`1` or `0`).
#[no_mangle]
pub extern "C" fn hr_hashmap_contains_int(handle: i64, key: i64) -> i64 {
    i64::from(crate::handles::hashmap_contains_int_key(handle, key))
}

/// Remove an integer/word key from a `HashMap`.
#[no_mangle]
pub extern "C" fn hr_hashmap_remove_int(handle: i64, key: i64) {
    crate::handles::hashmap_remove_int_key(handle, key);
}

/// Remove all entries from a `HashMap`.
#[no_mangle]
pub extern "C" fn hr_hashmap_clear(handle: i64) {
    crate::handles::hashmap_clear(handle);
}

/// Return all integer/word keys of a `HashMap` as an `IntArray` handle.
#[no_mangle]
pub extern "C" fn hr_hashmap_keys_word(handle: i64) -> i64 {
    crate::handles::hashmap_keys_word(handle)
}

/// Snapshot all `(key, value)` entries of a `HashMap` as an `IntArray` of 2-element tuple handles
/// for `grind kv in hm` iteration.
#[no_mangle]
pub extern "C" fn hr_hashmap_entries(handle: i64) -> i64 {
    crate::handles::hashmap_entries_snapshot(handle)
}
