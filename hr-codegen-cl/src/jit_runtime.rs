//! Built-in `#![no_std]` + `alloc` C-ABI runtime helpers for Cranelift JIT execution
//! when no override symbol is registered in `SymbolTable`.

use alloc::{alloc::Layout, collections::BTreeMap, ffi::CString, string::String, vec::Vec};
use core::{
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicBool, Ordering},
};

/// `#![no_std]` RAII test-and-test-and-set spinlock wrapping shared JIT runtime/ABI state.
pub(crate) struct SpinLock<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

// SAFETY: Exclusive mutable access to `data` is serialized by Acquire/Release on `locked`.
unsafe impl<T: Send> Sync for SpinLock<T> {}
// SAFETY: Sending `SpinLock<T>` transfers ownership of `T: Send`.
unsafe impl<T: Send> Send for SpinLock<T> {}

pub(crate) struct SpinLockGuard<'a, T> {
    lock: &'a SpinLock<T>,
}

impl<T> SpinLock<T> {
    pub(crate) const fn new(value: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(value),
        }
    }

    #[inline]
    pub(crate) fn lock(&self) -> SpinLockGuard<'_, T> {
        loop {
            match self.locked.compare_exchange_weak(
                false,
                true,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(was_locked) => {
                    debug_assert!(!was_locked);
                    return SpinLockGuard { lock: self };
                }
                Err(observed) => {
                    if observed {
                        while self.locked.load(Ordering::Relaxed) {
                            core::hint::spin_loop();
                        }
                    }
                }
            }
        }
    }
}

impl<T> Deref for SpinLockGuard<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &Self::Target {
        // SAFETY: `self` holds exclusive ownership of `self.lock`.
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> DerefMut for SpinLockGuard<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: `self` holds exclusive ownership of `self.lock`.
        unsafe { &mut *self.lock.data.get() }
    }
}

impl<T> Drop for SpinLockGuard<'_, T> {
    #[inline]
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
    }
}

#[derive(PartialEq, Eq)]
enum JitMapKey {
    Str(String),
    Int(i64),
}

enum JitMapVal {
    Str(CString),
    Word(i64),
}

struct JitArray {
    elems: Vec<i64>,
    is_str: bool,
}

static STATIC_EMPTY_CSTR: [u8; 1] = [0];

struct JitRuntimeState {
    next_handle: i64,
    arrays: BTreeMap<i64, JitArray>,
    hashmaps: BTreeMap<i64, Vec<(JitMapKey, JitMapVal)>>,
    heap_strings: BTreeMap<usize, usize>,
}

static RUNTIME_STATE: SpinLock<Option<JitRuntimeState>> = SpinLock::new(None);

fn with_state<R>(f: impl FnOnce(&mut JitRuntimeState) -> R) -> R {
    let mut guard = RUNTIME_STATE.lock();
    let state = guard.get_or_insert_with(|| JitRuntimeState {
        next_handle: 1,
        arrays: BTreeMap::new(),
        hashmaps: BTreeMap::new(),
        heap_strings: BTreeMap::new(),
    });
    f(state)
}

unsafe fn c_str_bytes<'a>(ptr: *const u8) -> &'a [u8] {
    if ptr.is_null() {
        return &[];
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    core::slice::from_raw_parts(ptr, len)
}

unsafe fn alloc_c_string_tracked(
    heap_strings: &mut BTreeMap<usize, usize>,
    bytes: &[u8],
) -> *mut u8 {
    let total = bytes.len() + 1;
    let Ok(layout) = Layout::from_size_align(total, 1) else {
        return core::ptr::null_mut();
    };
    // SAFETY: `total >= 1` and alignment is `1`, so `layout` is valid and non-zero.
    let out = alloc::alloc::alloc(layout);
    if out.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: `out` is a fresh allocation of `bytes.len() + 1` bytes that cannot alias `bytes`.
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
    *out.add(bytes.len()) = 0;
    heap_strings.insert(out as usize, total);
    out
}

unsafe fn alloc_c_string(bytes: &[u8]) -> *mut u8 {
    let total = bytes.len() + 1;
    let Ok(layout) = Layout::from_size_align(total, 1) else {
        return core::ptr::null_mut();
    };
    let out = alloc::alloc::alloc(layout);
    if out.is_null() {
        return core::ptr::null_mut();
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len());
    *out.add(bytes.len()) = 0;
    with_state(|st| {
        st.heap_strings.insert(out as usize, total);
    });
    out
}

fn format_i64_stack(val: i64, buf: &mut [u8; 32]) -> &[u8] {
    if val == 0 {
        buf[0] = b'0';
        return &buf[..1];
    }
    let neg = val < 0;
    let mut mag = if neg {
        (val as u64).wrapping_neg()
    } else {
        val as u64
    };
    let mut pos = buf.len();
    while mag > 0 {
        pos -= 1;
        buf[pos] = b'0' + (mag % 10) as u8;
        mag /= 10;
    }
    if neg {
        pos -= 1;
        buf[pos] = b'-';
    }
    &buf[pos..]
}

fn write_stderr_bytes(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    unsafe {
        let mut _ret: isize;
        core::arch::asm!(
            "syscall",
            in("rax") 1usize,
            in("rdi") 2usize,
            in("rsi") bytes.as_ptr(),
            in("rdx") bytes.len(),
            lateout("rax") _ret,
            out("rcx") _,
            out("r11") _,
            options(nostack, preserves_flags),
        );
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    unsafe {
        let mut _ret: isize;
        core::arch::asm!(
            "svc #0",
            in("x8") 64usize,
            inlateout("x0") 2isize => _ret,
            in("x1") bytes.as_ptr(),
            in("x2") bytes.len(),
            options(nostack, preserves_flags),
        );
    }
    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )))]
    {
        crate::jit_abi::serial_debug(bytes);
    }
}

pub(crate) unsafe extern "C" fn jit_alloc_zeroed(size: i64) -> *mut u8 {
    let bytes = size.max(8) as usize;
    let Ok(layout) = Layout::from_size_align(bytes, 8) else {
        return core::ptr::null_mut();
    };
    alloc::alloc::alloc_zeroed(layout)
}

pub(crate) unsafe extern "C" fn jit_str_len(s: *const u8) -> i64 {
    c_str_bytes(s).len() as i64
}

pub(crate) unsafe extern "C" fn jit_str_dup(s: *const u8) -> *mut u8 {
    alloc_c_string(c_str_bytes(s))
}

unsafe fn dealloc_tracked_cstr(ptr: *mut u8, total: usize) {
    match Layout::from_size_align(total, 1) {
        Ok(layout) => alloc::alloc::dealloc(ptr, layout),
        Err(err) => {
            let msg = alloc::format!("hr_codegen_cl: invalid C-string layout ({total}): {err}\n");
            write_stderr_bytes(msg.as_bytes());
        }
    }
}

pub(crate) unsafe extern "C" fn jit_str_free(s: *mut u8) {
    if s.is_null() {
        return;
    }
    let maybe_len = with_state(|st| st.heap_strings.remove(&(s as usize)));
    if let Some(total) = maybe_len {
        dealloc_tracked_cstr(s, total);
    }
}

pub(crate) unsafe extern "C" fn jit_str_eq(a: *const u8, b: *const u8) -> i64 {
    i64::from(c_str_bytes(a) == c_str_bytes(b))
}

pub(crate) unsafe extern "C" fn jit_str_concat(a: *const u8, b: *const u8) -> *mut u8 {
    let ba = c_str_bytes(a);
    let bb = c_str_bytes(b);
    let mut combined = Vec::with_capacity(ba.len() + bb.len());
    combined.extend_from_slice(ba);
    combined.extend_from_slice(bb);
    alloc_c_string(&combined)
}

pub(crate) unsafe extern "C" fn jit_int_to_str(val: i64) -> *mut u8 {
    let mut buf = [0u8; 32];
    let digits = format_i64_stack(val, &mut buf);
    alloc_c_string(digits)
}

pub(crate) unsafe extern "C" fn jit_bool_to_str(val: i64) -> *mut u8 {
    if val != 0 {
        alloc_c_string(b"love")
    } else {
        alloc_c_string(b"nah")
    }
}

pub(crate) unsafe extern "C" fn jit_print_err_str(s: *const u8) {
    write_stderr_bytes(c_str_bytes(s));
    write_stderr_bytes(b"\n");
}

pub(crate) unsafe extern "C" fn jit_print_err_i64(val: i64) {
    let mut buf = [0u8; 32];
    let digits = format_i64_stack(val, &mut buf);
    write_stderr_bytes(digits);
    write_stderr_bytes(b"\n");
}

pub(crate) unsafe extern "C" fn jit_str_contains(hay: *const u8, needle: *const u8) -> i64 {
    let h = c_str_bytes(hay);
    let n = c_str_bytes(needle);
    if n.is_empty() {
        return 1;
    }
    if n.len() > h.len() {
        return 0;
    }
    i64::from(h.windows(n.len()).any(|w| w == n))
}

unsafe fn reclaim_heap_string_in_state(st: &mut JitRuntimeState, ptr_word: i64) {
    let ptr = ptr_word as usize as *mut u8;
    if ptr.is_null() {
        return;
    }
    if let Some(total) = st.heap_strings.remove(&(ptr as usize)) {
        dealloc_tracked_cstr(ptr, total);
    }
}

fn alloc_array(is_str: bool) -> i64 {
    with_state(|st| {
        let h = st.next_handle;
        st.next_handle += 1;
        st.arrays.insert(
            h,
            JitArray {
                elems: Vec::new(),
                is_str,
            },
        );
        h
    })
}

pub(crate) extern "C" fn jit_array_new_int() -> i64 {
    alloc_array(false)
}

pub(crate) extern "C" fn jit_array_new_str() -> i64 {
    alloc_array(true)
}

pub(crate) extern "C" fn jit_array_len(handle: i64) -> i64 {
    with_state(|st| st.arrays.get(&handle).map_or(0, |a| a.elems.len() as i64))
}

pub(crate) unsafe extern "C" fn jit_array_clear(handle: i64) {
    with_state(|st| {
        let drained = st.arrays.get_mut(&handle).and_then(|arr| {
            let old: Vec<i64> = core::mem::take(&mut arr.elems);
            arr.is_str.then_some(old)
        });
        if let Some(ptrs) = drained {
            for p in ptrs {
                reclaim_heap_string_in_state(st, p);
            }
        }
    });
}

pub(crate) extern "C" fn jit_array_contains_int(handle: i64, needle: i64) -> i64 {
    with_state(|st| {
        i64::from(
            st.arrays
                .get(&handle)
                .is_some_and(|arr| arr.elems.contains(&needle)),
        )
    })
}

pub(crate) unsafe extern "C" fn jit_array_contains_str(handle: i64, needle: *const u8) -> i64 {
    let target = c_str_bytes(needle);
    with_state(|st| {
        i64::from(st.arrays.get(&handle).is_some_and(|arr| {
            arr.elems
                .iter()
                .any(|&raw| c_str_bytes(raw as *const u8) == target)
        }))
    })
}

pub(crate) extern "C" fn jit_array_push_i64(handle: i64, val: i64) {
    with_state(|st| {
        if let Some(arr) = st.arrays.get_mut(&handle) {
            arr.elems.push(val);
        }
    });
}

pub(crate) unsafe extern "C" fn jit_array_push_str(handle: i64, val: *const u8) {
    let dup = jit_str_dup(val);
    with_state(|st| {
        if let Some(arr) = st.arrays.get_mut(&handle) {
            if !arr.is_str && arr.elems.is_empty() {
                arr.is_str = true;
            }
            arr.elems.push(dup as i64);
        } else {
            reclaim_heap_string_in_state(st, dup as i64);
        }
    });
}

pub(crate) extern "C" fn jit_array_get_i64(handle: i64, idx: i64) -> i64 {
    if idx < 0 {
        return 0;
    }
    with_state(|st| {
        st.arrays
            .get(&handle)
            .and_then(|arr| arr.elems.get(idx as usize))
            .map_or(0, |&v| v)
    })
}

pub(crate) unsafe extern "C" fn jit_array_get_str(handle: i64, idx: i64) -> *mut u8 {
    let raw = jit_array_get_i64(handle, idx) as *const u8;
    jit_str_dup(raw)
}

pub(crate) extern "C" fn jit_array_set_i64(handle: i64, idx: i64, val: i64) {
    if idx < 0 {
        return;
    }
    with_state(|st| {
        if let Some(arr) = st.arrays.get_mut(&handle) {
            if let Some(slot) = arr.elems.get_mut(idx as usize) {
                *slot = val;
            }
        }
    });
}

pub(crate) unsafe extern "C" fn jit_array_set_str(handle: i64, idx: i64, val: *const u8) {
    if idx < 0 {
        return;
    }
    let dup = jit_str_dup(val);
    with_state(|st| {
        let mut prev_str_ptr = None;
        let mut stored = false;
        if let Some(arr) = st.arrays.get_mut(&handle) {
            if !arr.is_str && arr.elems.is_empty() {
                arr.is_str = true;
            }
            if let Some(slot) = arr.elems.get_mut(idx as usize) {
                if arr.is_str {
                    prev_str_ptr = Some(*slot);
                }
                *slot = dup as i64;
                stored = true;
            }
        }
        if !stored {
            reclaim_heap_string_in_state(st, dup as i64);
        } else if let Some(old) = prev_str_ptr {
            reclaim_heap_string_in_state(st, old);
        }
    });
}

pub(crate) extern "C" fn jit_hashmap_new() -> i64 {
    with_state(|st| {
        let h = st.next_handle;
        st.next_handle += 1;
        st.hashmaps.insert(h, Vec::new());
        h
    })
}

fn sanitize_c_bytes_to_cstring(bytes: &[u8]) -> CString {
    match CString::new(bytes) {
        Ok(cs) => cs,
        Err(nul_err) => {
            let nul_pos = nul_err.nul_position();
            let mut vec = nul_err.into_vec();
            vec.truncate(nul_pos);
            match CString::new(vec) {
                Ok(cs) => cs,
                Err(retry_err) => {
                    let msg = alloc::format!(
                        "hr_codegen_cl: unexpected NUL byte at {} after truncation\n",
                        retry_err.nul_position()
                    );
                    write_stderr_bytes(msg.as_bytes());
                    CString::default()
                }
            }
        }
    }
}

fn hashmap_upsert(handle: i64, key: JitMapKey, val: JitMapVal) {
    with_state(|st| {
        if let Some(entries) = st.hashmaps.get_mut(&handle) {
            for (k, v) in entries.iter_mut() {
                if *k == key {
                    // RAII `Drop` on `JitMapVal::Str(CString)` frees the overwritten string.
                    *v = val;
                    return;
                }
            }
            entries.push((key, val));
        }
    });
}

fn hashmap_lookup_word(handle: i64, key: &JitMapKey) -> i64 {
    with_state(|st| {
        let Some(entries) = st.hashmaps.get(&handle) else {
            return 0;
        };
        match entries.iter().find(|(k, _)| k == key) {
            Some((_, JitMapVal::Word(w))) => *w,
            Some((_, JitMapVal::Str(cs))) => {
                // SAFETY: `cs.as_bytes()` is a valid NUL-free byte slice; returning a tracked
                // copy in `st.heap_strings` prevents UAF if the entry is later overwritten/removed.
                let ptr = unsafe { alloc_c_string_tracked(&mut st.heap_strings, cs.as_bytes()) };
                ptr as i64
            }
            None => 0,
        }
    })
}

fn hashmap_lookup_str(handle: i64, key: &JitMapKey) -> *const u8 {
    with_state(|st| {
        let Some(entries) = st.hashmaps.get(&handle) else {
            return STATIC_EMPTY_CSTR.as_ptr();
        };
        match entries.iter().find(|(k, _)| k == key) {
            Some((_, JitMapVal::Str(cs))) => {
                // SAFETY: `cs.as_bytes()` is a valid NUL-free byte slice; returning a tracked
                // copy in `st.heap_strings` keeps the pointer valid across map upserts/removals.
                let ptr = unsafe { alloc_c_string_tracked(&mut st.heap_strings, cs.as_bytes()) };
                if ptr.is_null() {
                    STATIC_EMPTY_CSTR.as_ptr()
                } else {
                    ptr.cast_const()
                }
            }
            _ => STATIC_EMPTY_CSTR.as_ptr(),
        }
    })
}

pub(crate) unsafe extern "C" fn jit_hashmap_insert_word(handle: i64, key: *const u8, val: i64) {
    let key_str = String::from_utf8_lossy(c_str_bytes(key)).into_owned();
    hashmap_upsert(handle, JitMapKey::Str(key_str), JitMapVal::Word(val));
}

pub(crate) unsafe extern "C" fn jit_hashmap_insert_str(
    handle: i64,
    key: *const u8,
    val: *const u8,
) {
    let key_str = String::from_utf8_lossy(c_str_bytes(key)).into_owned();
    let val_cstr = sanitize_c_bytes_to_cstring(c_str_bytes(val));
    hashmap_upsert(handle, JitMapKey::Str(key_str), JitMapVal::Str(val_cstr));
}

pub(crate) unsafe extern "C" fn jit_hashmap_insert_int_str(handle: i64, key: i64, val: *const u8) {
    let val_cstr = sanitize_c_bytes_to_cstring(c_str_bytes(val));
    hashmap_upsert(handle, JitMapKey::Int(key), JitMapVal::Str(val_cstr));
}

pub(crate) extern "C" fn jit_hashmap_insert_int_word(handle: i64, key: i64, val: i64) {
    hashmap_upsert(handle, JitMapKey::Int(key), JitMapVal::Word(val));
}

pub(crate) unsafe extern "C" fn jit_hashmap_get_str(handle: i64, key: *const u8) -> *const u8 {
    let key_str = String::from_utf8_lossy(c_str_bytes(key)).into_owned();
    hashmap_lookup_str(handle, &JitMapKey::Str(key_str))
}

pub(crate) unsafe extern "C" fn jit_hashmap_get_word(handle: i64, key: *const u8) -> i64 {
    let key_str = String::from_utf8_lossy(c_str_bytes(key)).into_owned();
    hashmap_lookup_word(handle, &JitMapKey::Str(key_str))
}

pub(crate) extern "C" fn jit_hashmap_get_int_str(handle: i64, key: i64) -> *const u8 {
    hashmap_lookup_str(handle, &JitMapKey::Int(key))
}

pub(crate) extern "C" fn jit_hashmap_get_int_word(handle: i64, key: i64) -> i64 {
    hashmap_lookup_word(handle, &JitMapKey::Int(key))
}

pub(crate) unsafe extern "C" fn jit_hashmap_contains(handle: i64, key: *const u8) -> i64 {
    let key_str = String::from_utf8_lossy(c_str_bytes(key)).into_owned();
    let target = JitMapKey::Str(key_str);
    with_state(|st| {
        i64::from(
            st.hashmaps
                .get(&handle)
                .is_some_and(|entries| entries.iter().any(|(k, _)| *k == target)),
        )
    })
}

pub(crate) extern "C" fn jit_hashmap_contains_int(handle: i64, key: i64) -> i64 {
    let target = JitMapKey::Int(key);
    with_state(|st| {
        i64::from(
            st.hashmaps
                .get(&handle)
                .is_some_and(|entries| entries.iter().any(|(k, _)| *k == target)),
        )
    })
}

pub(crate) unsafe extern "C" fn jit_hashmap_remove(handle: i64, key: *const u8) {
    let key_str = String::from_utf8_lossy(c_str_bytes(key)).into_owned();
    let target = JitMapKey::Str(key_str);
    with_state(|st| {
        if let Some(entries) = st.hashmaps.get_mut(&handle) {
            entries.retain(|(k, _)| *k != target);
        }
    });
}

pub(crate) extern "C" fn jit_hashmap_remove_int(handle: i64, key: i64) {
    let target = JitMapKey::Int(key);
    with_state(|st| {
        if let Some(entries) = st.hashmaps.get_mut(&handle) {
            entries.retain(|(k, _)| *k != target);
        }
    });
}

pub(crate) unsafe extern "C" fn jit_hashmap_clear(handle: i64) {
    with_state(|st| {
        if let Some(entries) = st.hashmaps.get_mut(&handle) {
            entries.clear();
            return;
        }
        let drained = st.arrays.get_mut(&handle).and_then(|arr| {
            let old: Vec<i64> = core::mem::take(&mut arr.elems);
            arr.is_str.then_some(old)
        });
        if let Some(ptrs) = drained {
            for p in ptrs {
                reclaim_heap_string_in_state(st, p);
            }
        }
    });
}

pub(crate) extern "C" fn jit_hashmap_len(handle: i64) -> i64 {
    with_state(|st| st.hashmaps.get(&handle).map_or(0, |e| e.len() as i64))
}

pub(crate) unsafe extern "C" fn jit_hashmap_keys(handle: i64) -> i64 {
    let keys: Vec<CString> = with_state(|st| {
        st.hashmaps.get(&handle).map_or_else(Vec::new, |entries| {
            entries
                .iter()
                .filter_map(|(k, _)| match k {
                    JitMapKey::Str(s) => match CString::new(s.as_bytes()) {
                        Ok(cs) => Some(cs),
                        Err(nul_err) => {
                            let msg = alloc::format!(
                                "hr_codegen_cl: hashmap key contains interior NUL at {}\n",
                                nul_err.nul_position()
                            );
                            write_stderr_bytes(msg.as_bytes());
                            None
                        }
                    },
                    JitMapKey::Int(_) => None,
                })
                .collect()
        })
    });
    let arr = jit_array_new_str();
    for cs in keys {
        jit_array_push_str(arr, cs.as_ptr().cast::<u8>());
    }
    arr
}

pub(crate) extern "C" fn jit_hashmap_keys_word(handle: i64) -> i64 {
    let keys: Vec<i64> = with_state(|st| {
        st.hashmaps.get(&handle).map_or_else(Vec::new, |entries| {
            entries
                .iter()
                .filter_map(|(k, _)| match k {
                    JitMapKey::Int(n) => Some(*n),
                    JitMapKey::Str(_) => None,
                })
                .collect()
        })
    });
    let arr = jit_array_new_int();
    for k in keys {
        jit_array_push_i64(arr, k);
    }
    arr
}

pub(crate) unsafe extern "C" fn jit_hashmap_values(handle: i64) -> i64 {
    let vals: Vec<CString> = with_state(|st| {
        st.hashmaps.get(&handle).map_or_else(Vec::new, |entries| {
            entries
                .iter()
                .filter_map(|(_, v)| match v {
                    JitMapVal::Str(cs) => Some(cs.clone()),
                    JitMapVal::Word(_) => None,
                })
                .collect()
        })
    });
    let arr = jit_array_new_str();
    for cs in vals {
        jit_array_push_str(arr, cs.as_ptr().cast::<u8>());
    }
    arr
}

pub(crate) extern "C" fn jit_hashmap_values_word(handle: i64) -> i64 {
    let vals: Vec<i64> = with_state(|st| {
        st.hashmaps.get(&handle).map_or_else(Vec::new, |entries| {
            entries
                .iter()
                .filter_map(|(_, v)| match v {
                    JitMapVal::Word(w) => Some(*w),
                    JitMapVal::Str(_) => None,
                })
                .collect()
        })
    });
    let arr = jit_array_new_int();
    for v in vals {
        jit_array_push_i64(arr, v);
    }
    arr
}

#[cfg(all(test, target_arch = "x86_64", unix))]
pub(crate) fn debug_hashmap_entry_count_and_heap_strings(handle: i64) -> (usize, usize) {
    with_state(|st| {
        let entries = st.hashmaps.get(&handle).map_or(0, Vec::len);
        (entries, st.heap_strings.len())
    })
}

#[cfg(all(test, target_arch = "x86_64", unix))]
pub(crate) fn debug_array_slot_state(handle: i64, idx: usize) -> (bool, Option<usize>) {
    with_state(|st| {
        let Some(arr) = st.arrays.get(&handle) else {
            return (false, None);
        };
        (arr.is_str, arr.elems.get(idx).map(|&w| w as usize))
    })
}

#[cfg(all(test, target_arch = "x86_64", unix))]
pub(crate) fn debug_is_heap_string_live(ptr: usize) -> bool {
    with_state(|st| st.heap_strings.contains_key(&ptr))
}

extern "C" fn jit_str_to_int(s: *const u8) -> i64 {
    // SAFETY: `s` is null or a NUL-terminated C string produced by the JIT runtime.
    let bytes = unsafe { c_str_bytes(s) };
    match core::str::from_utf8(bytes) {
        Ok(txt) => match txt.trim().parse::<i64>() {
            Ok(val) => val,
            Err(err) => {
                let msg = alloc::format!("hr_codegen_cl: jit_str_to_int parse error: {err}\n");
                write_stderr_bytes(msg.as_bytes());
                0
            }
        },
        Err(err) => {
            let msg = alloc::format!("hr_codegen_cl: jit_str_to_int utf8 error: {err}\n");
            write_stderr_bytes(msg.as_bytes());
            0
        }
    }
}

pub(crate) fn builtin_jit_symbol_addr(name: &str) -> Option<u64> {
    let ptr: *const () = match name {
        "hr_jit_alloc" | "hr_malloc" => jit_alloc_zeroed as *const (),
        "hr_str_len" => jit_str_len as *const (),
        "hr_str_to_int" => jit_str_to_int as *const (),
        "hr_str_dup" => jit_str_dup as *const (),
        "hr_str_free" => jit_str_free as *const (),
        "hr_str_eq" => jit_str_eq as *const (),
        "hr_str_concat" => jit_str_concat as *const (),
        "hr_str_contains" => jit_str_contains as *const (),
        "hr_int_to_str" => jit_int_to_str as *const (),
        "hr_bool_to_str" => jit_bool_to_str as *const (),
        "hr_print_err_str" | "hr_eprint_str" => jit_print_err_str as *const (),
        "hr_print_err_i64" | "hr_print_err_int" | "hr_eprint_int" => jit_print_err_i64 as *const (),
        "hr_array_new_int" | "hr_array_new_i64" => jit_array_new_int as *const (),
        "hr_array_new_str" => jit_array_new_str as *const (),
        "hr_array_len" => jit_array_len as *const (),
        "hr_array_clear" => jit_array_clear as *const (),
        "hr_array_contains_int" => jit_array_contains_int as *const (),
        "hr_array_contains_str" => jit_array_contains_str as *const (),
        "hr_array_push_int" | "hr_array_push_i64" => jit_array_push_i64 as *const (),
        "hr_array_push_str" => jit_array_push_str as *const (),
        "hr_array_get_i64" | "hr_array_get_int" => jit_array_get_i64 as *const (),
        "hr_array_get_str" => jit_array_get_str as *const (),
        "hr_array_set_i64" | "hr_array_set_int" => jit_array_set_i64 as *const (),
        "hr_array_set_str" => jit_array_set_str as *const (),
        "hr_hashmap_new" => jit_hashmap_new as *const (),
        "hr_hashmap_insert" => jit_hashmap_insert_str as *const (),
        "hr_hashmap_insert_word" => jit_hashmap_insert_word as *const (),
        "hr_hashmap_insert_int_str" => jit_hashmap_insert_int_str as *const (),
        "hr_hashmap_insert_int_word" => jit_hashmap_insert_int_word as *const (),
        "hr_hashmap_get" => jit_hashmap_get_str as *const (),
        "hr_hashmap_get_word" => jit_hashmap_get_word as *const (),
        "hr_hashmap_get_int_str" => jit_hashmap_get_int_str as *const (),
        "hr_hashmap_get_int_word" => jit_hashmap_get_int_word as *const (),
        "hr_hashmap_contains" => jit_hashmap_contains as *const (),
        "hr_hashmap_contains_int" => jit_hashmap_contains_int as *const (),
        "hr_hashmap_remove" => jit_hashmap_remove as *const (),
        "hr_hashmap_remove_int" => jit_hashmap_remove_int as *const (),
        "hr_hashmap_clear" => jit_hashmap_clear as *const (),
        "hr_hashmap_len" => jit_hashmap_len as *const (),
        "hr_hashmap_keys" => jit_hashmap_keys as *const (),
        "hr_hashmap_keys_word" => jit_hashmap_keys_word as *const (),
        "hr_hashmap_values" => jit_hashmap_values as *const (),
        "hr_hashmap_values_word" => jit_hashmap_values_word as *const (),
        _ => return None,
    };
    Some(ptr as u64)
}
