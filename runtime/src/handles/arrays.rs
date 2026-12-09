//! Array and tuple-snapshot handle helpers for the HR-Lang host runtime.

use std::{
    ffi::CString,
    io::{self, Write},
    os::raw::c_char,
    sync::{Arc, Mutex},
};

use super::{
    get, is_struct_handle_tag, lock_shard, register, with_object, with_object_or, NativeObject,
    MIN_HANDLE_ID,
};

/// Register an already-validated `Vec<CString>` as an immutable `StringArray` in a single pass.
#[inline]
pub fn register_cstrings(cstrings: Vec<CString>) -> i64 {
    register(NativeObject::StringArray(cstrings))
}

#[inline(always)]
fn index_to_usize(index: i64) -> Option<usize> {
    if index < 0 {
        return None;
    }
    match usize::try_from(index) {
        Ok(i) => Some(i),
        Err(err) => {
            debug_assert!(
                (index as u64) > (usize::MAX as u64),
                "unexpected usize conversion error for {index}: {err}"
            );
            None
        }
    }
}

/// Register a vector of strings as a `StringArray` handle (immutable).
pub fn register_string_array(strings: Vec<String>) -> i64 {
    let cstrings: Vec<CString> = strings
        .into_iter()
        .filter_map(|s| match CString::new(s) {
            Ok(cs) => Some(cs),
            Err(err) => {
                eprintln!(
                    "[HR-Runtime] register_string_array skipped string with NUL at {}",
                    err.nul_position()
                );
                None
            }
        })
        .collect();
    register_cstrings(cstrings)
}

/// Get the length of any array or map handle. Returns `0` if not found.
pub fn array_len(handle: i64) -> i64 {
    if let Some(len) = crate::fast_slab::try_len(handle) {
        return len;
    }
    if let Some(len) = crate::fast_map::with_tls_map(handle, |m| m.len() as i64) {
        return len;
    }
    with_object_or(handle, 0, |obj| match obj {
        NativeObject::StringArray(v) => v.len() as i64,
        NativeObject::MutableStringArray(mtx) => crate::lock_recover(mtx).len() as i64,
        NativeObject::IntArray(mtx) => crate::lock_recover(mtx).len() as i64,
        NativeObject::OwnedHandleArray(v) => v.len() as i64,
        NativeObject::EntryPair { .. } => 2,
        NativeObject::GenericHashMap(mtx) => crate::lock_recover(mtx).len() as i64,
        _ => 0,
    })
}

/// Get the string at `index` from a `StringArray` or `MutableStringArray` handle.
/// Clones into an owned `CString::into_raw()`, dropping locks before panicking on OOB.
pub fn array_get_str(handle: i64, index: i64) -> *mut c_char {
    let mut oob_len = None;
    let res = with_object_or(handle, std::ptr::null_mut(), |obj| match obj {
        NativeObject::StringArray(v) => {
            if let Some(cs) = index_to_usize(index).and_then(|i| v.get(i)) {
                cs.clone().into_raw()
            } else {
                oob_len = Some(v.len() as i64);
                std::ptr::null_mut()
            }
        }
        NativeObject::MutableStringArray(mtx) => {
            let v = crate::lock_recover(mtx);
            if let Some(cs) = index_to_usize(index).and_then(|i| v.get(i)) {
                cs.clone().into_raw()
            } else {
                oob_len = Some(v.len() as i64);
                std::ptr::null_mut()
            }
        }
        _ => std::ptr::null_mut(),
    });
    if let Some(len) = oob_len {
        crate::hr_oob_panic(index, len);
    }
    res
}

/// Get the integer/word at `index` from an `IntArray`, `OwnedHandleArray`, or `EntryPair` handle.
pub fn array_get_int(handle: i64, index: i64) -> i64 {
    match crate::fast_slab::try_get_int(handle, index) {
        crate::fast_slab::FastGetOutcome::Hit(val) => return val,
        crate::fast_slab::FastGetOutcome::OutOfBounds { len } => {
            crate::hr_oob_panic(index, len);
        }
        crate::fast_slab::FastGetOutcome::Miss => {}
    }
    let mut oob_len = None;
    let res = with_object_or(handle, 0, |obj| match obj {
        NativeObject::IntArray(mtx) => {
            let v = crate::lock_recover(mtx);
            match index_to_usize(index).and_then(|i| v.get(i)).copied() {
                Some(x) => x,
                None => {
                    oob_len = Some(v.len() as i64);
                    0
                }
            }
        }
        NativeObject::OwnedHandleArray(v) => {
            match index_to_usize(index).and_then(|i| v.get(i)).copied() {
                Some(x) => x,
                None => {
                    oob_len = Some(v.len() as i64);
                    0
                }
            }
        }
        NativeObject::EntryPair { key, val } => match index {
            0 => key.as_i64(),
            1 => val.as_i64(),
            _ => {
                oob_len = Some(2);
                0
            }
        },
        _ => 0,
    });
    if let Some(len) = oob_len {
        crate::hr_oob_panic(index, len);
    }
    res
}

/// Create a new empty mutable string array and return its handle.
pub fn array_new_str() -> i64 {
    register(NativeObject::MutableStringArray(Mutex::new(Vec::new())))
}

/// Create a new empty integer array and return its handle.
#[inline]
pub fn array_new_int() -> i64 {
    crate::fast_slab::alloc_empty_int_array()
}

/// Create a new empty array whose elements are uniquely owned `malloc(elem_size)` boxes.
#[inline]
pub fn array_new_boxed(elem_size: u32) -> i64 {
    crate::fast_slab::alloc_empty_boxed_array(elem_size)
}

/// Register an owned `Vec<i64>` as an integer array handle.
#[inline]
pub fn register_int_vec(values: Vec<i64>) -> i64 {
    crate::fast_slab::alloc_int_array_from_vec(values)
}

/// Register an owned `Vec<i64>` of `malloc(elem_size)` boxes as a boxed array handle.
#[inline]
pub fn register_boxed_int_vec(values: Vec<i64>, elem_size: u32) -> i64 {
    crate::fast_slab::alloc_boxed_array_from_vec(values, elem_size)
}

/// Create an integer array populated from a raw slice in a single call.
#[inline]
pub fn array_from_int_slice(values: &[i64]) -> i64 {
    crate::fast_slab::alloc_int_array_from_slice(values)
}

/// Create a boxed-element array populated from a raw slice of `malloc(elem_size)` pointers.
#[inline]
pub fn array_from_boxed_slice(values: &[i64], elem_size: u32) -> i64 {
    crate::fast_slab::alloc_boxed_array_from_slice(values, elem_size)
}

/// Push a string onto a `MutableStringArray` (promoting an empty `IntArray` defensively).
pub fn array_push_str(handle: i64, value: &str) {
    let Ok(cs) = CString::new(value) else {
        return;
    };
    match crate::fast_slab::try_take_if_empty(handle) {
        crate::fast_slab::EmptyTakeOutcome::TakenEmpty => {
            lock_shard(handle).insert(
                handle,
                Arc::new(NativeObject::MutableStringArray(Mutex::new(vec![cs]))),
            );
            return;
        }
        crate::fast_slab::EmptyTakeOutcome::LiveNonEmpty => return,
        crate::fast_slab::EmptyTakeOutcome::Miss => {}
    }
    let mut guard = lock_shard(handle);
    let Some(obj) = guard.get(&handle) else {
        return;
    };
    match obj.as_ref() {
        NativeObject::MutableStringArray(mtx) => {
            crate::lock_recover(mtx).push(cs);
        }
        NativeObject::IntArray(mtx) => {
            let is_empty = crate::lock_recover(mtx).is_empty();
            if is_empty {
                guard.insert(
                    handle,
                    Arc::new(NativeObject::MutableStringArray(Mutex::new(vec![cs]))),
                );
            }
        }
        _ => {}
    }
}

/// Push an integer onto an `IntArray`.
#[inline]
pub fn array_push_int(handle: i64, value: i64) {
    if crate::fast_slab::try_push_int(handle, value) {
        return;
    }
    with_object(handle, |obj| {
        if let NativeObject::IntArray(mtx) = obj {
            crate::lock_recover(mtx).push(value);
        }
    });
}

/// Set the integer at `index` in an `IntArray` handle.
#[inline]
pub fn array_set_int(handle: i64, index: i64, value: i64) {
    match crate::fast_slab::try_set_int(handle, index, value) {
        crate::fast_slab::FastSetOutcome::Done => return,
        crate::fast_slab::FastSetOutcome::OutOfBounds { len } => {
            crate::hr_oob_panic(index, len);
        }
        crate::fast_slab::FastSetOutcome::Miss => {}
    }
    let mut oob_len = None;
    with_object(handle, |obj| {
        if let NativeObject::IntArray(mtx) = obj {
            let mut v = crate::lock_recover(mtx);
            let ok = index_to_usize(index).is_some_and(|i| v.replace_at(i, value));
            if !ok {
                oob_len = Some(v.len() as i64);
            }
        }
    });
    if let Some(len) = oob_len {
        crate::hr_oob_panic(index, len);
    }
}

/// Set the string at `index` in a `MutableStringArray` handle (promoting an empty `IntArray` first).
pub fn array_set_str(handle: i64, index: i64, value: &str) {
    match crate::fast_slab::try_take_if_empty(handle) {
        crate::fast_slab::EmptyTakeOutcome::TakenEmpty => {
            lock_shard(handle).insert(
                handle,
                Arc::new(NativeObject::MutableStringArray(Mutex::new(Vec::new()))),
            );
            crate::hr_oob_panic(index, 0);
        }
        crate::fast_slab::EmptyTakeOutcome::LiveNonEmpty => return,
        crate::fast_slab::EmptyTakeOutcome::Miss => {}
    }
    let oob_len = {
        let mut guard = lock_shard(handle);
        let Some(obj) = guard.get(&handle) else {
            return;
        };
        match obj.as_ref() {
            NativeObject::MutableStringArray(mtx) => {
                let mut v = crate::lock_recover(mtx);
                if let Some(slot) = index_to_usize(index).and_then(|i| v.get_mut(i)) {
                    match CString::new(value) {
                        Ok(cs) => *slot = cs,
                        Err(err) => {
                            eprintln!(
                                "[HR-Runtime] array_set_str skipped value with interior NUL at {}",
                                err.nul_position()
                            );
                        }
                    }
                    None
                } else {
                    Some(v.len() as i64)
                }
            }
            NativeObject::IntArray(mtx) => {
                let is_empty = crate::lock_recover(mtx).is_empty();
                if is_empty {
                    guard.insert(
                        handle,
                        Arc::new(NativeObject::MutableStringArray(Mutex::new(Vec::new()))),
                    );
                    Some(0)
                } else {
                    None
                }
            }
            _ => None,
        }
    };
    if let Some(len) = oob_len {
        crate::hr_oob_panic(index, len);
    }
}

/// Pop the last element from an `IntArray`. Returns `0` if empty.
#[inline]
pub fn array_pop_int(handle: i64) -> i64 {
    if let Some(val) = crate::fast_slab::try_pop_int(handle) {
        return val;
    }
    with_object_or(handle, 0, |obj| {
        if let NativeObject::IntArray(mtx) = obj {
            if let Some(val) = crate::lock_recover(mtx).pop() {
                return val;
            }
        }
        0
    })
}

/// Atomically try-pop the last element from an `IntArray` (`{1, val}` if non-empty, `{0, 0}` if empty).
#[inline]
pub fn array_try_pop_int(handle: i64) -> crate::HrTaggedResult {
    if let Some(res) = crate::fast_slab::try_pop_int_tagged(handle) {
        return res;
    }
    with_object_or(
        handle,
        crate::HrTaggedResult { tag: 0, payload: 0 },
        |obj| {
            if let NativeObject::IntArray(mtx) = obj {
                if let Some(val) = crate::lock_recover(mtx).pop() {
                    return crate::HrTaggedResult {
                        tag: 1,
                        payload: val,
                    };
                }
            }
            crate::HrTaggedResult { tag: 0, payload: 0 }
        },
    )
}

/// Pop the last element from a `MutableStringArray`. Returns null if empty.
pub fn array_pop_str(handle: i64) -> *mut c_char {
    with_object_or(handle, std::ptr::null_mut(), |obj| {
        if let NativeObject::MutableStringArray(mtx) = obj {
            if let Some(cs) = crate::lock_recover(mtx).pop() {
                return cs.into_raw();
            }
        }
        std::ptr::null_mut()
    })
}

/// Check if a handle is an `IntArray` or `OwnedHandleArray` (word-indexed array).
#[inline]
pub fn is_int_array(handle: i64) -> bool {
    if crate::fast_slab::is_live_tls_int_array(handle) {
        return true;
    }
    with_object_or(handle, false, |obj| {
        matches!(
            obj,
            NativeObject::IntArray(_) | NativeObject::OwnedHandleArray(_)
        )
    })
}

/// Check if a handle is any kind of array (`IntArray`, `OwnedHandleArray`, `StringArray`, or `MutableStringArray`).
#[inline]
pub fn is_any_array(handle: i64) -> bool {
    if crate::fast_slab::is_live_tls_int_array(handle) {
        return true;
    }
    with_object_or(handle, false, |obj| {
        matches!(
            obj,
            NativeObject::IntArray(_)
                | NativeObject::OwnedHandleArray(_)
                | NativeObject::StringArray(_)
                | NativeObject::MutableStringArray(_)
        )
    })
}

/// Check if a handle is an `AcceptPair` or `EntryPair` (tuple-like indexed access).
pub fn is_accept_pair(handle: i64) -> bool {
    with_object_or(handle, false, |obj| {
        matches!(
            obj,
            NativeObject::AcceptPair { .. } | NativeObject::EntryPair { .. }
        )
    })
}

const INT_DIGITS_BUF_LEN: usize = 24;
const ESTIMATED_INT_DISPLAY_BYTES: usize = 8;

fn write_stdout_line(bytes: &[u8]) {
    let mut out = io::stdout().lock();
    if let Err(err) = out.write_all(bytes) {
        eprintln!("[HR-Runtime] stdout write error: {err}");
    }
}

fn print_int_slice(slice: &[i64]) {
    let est = slice
        .len()
        .saturating_mul(ESTIMATED_INT_DISPLAY_BYTES)
        .saturating_add(3);
    let mut buf = Vec::with_capacity(est);
    buf.push(b'[');
    let mut num_buf = [0u8; INT_DIGITS_BUF_LEN];
    for (i, &val) in slice.iter().enumerate() {
        if i > 0 {
            buf.extend_from_slice(b", ");
        }
        if val == 0 {
            buf.push(b'0');
        } else {
            let mut cursor =
                crate::write_u64_rev(&mut num_buf, INT_DIGITS_BUF_LEN, val.unsigned_abs());
            if val < 0 {
                cursor -= 1;
                num_buf[cursor] = b'-';
            }
            buf.extend_from_slice(&num_buf[cursor..]);
        }
    }
    buf.extend_from_slice(b"]\n");
    write_stdout_line(&buf);
}

fn print_cstring_slice(slice: &[CString]) {
    let est: usize = slice
        .iter()
        .map(|cs| cs.as_bytes().len())
        .sum::<usize>()
        .saturating_add(slice.len().saturating_mul(2))
        .saturating_add(3);
    let mut buf = Vec::with_capacity(est);
    buf.push(b'[');
    for (i, cs) in slice.iter().enumerate() {
        if i > 0 {
            buf.extend_from_slice(b", ");
        }
        buf.extend_from_slice(cs.to_string_lossy().as_bytes());
    }
    buf.extend_from_slice(b"]\n");
    write_stdout_line(&buf);
}

/// Print an array handle in `[elem1, elem2, ...]` format followed by a newline.
/// Always snapshots mutex-backed arrays before acquiring stdout to avoid holding locks across I/O.
pub fn print_array(handle: i64) {
    if let Some(snapshot) = crate::fast_slab::try_snapshot(handle) {
        print_int_slice(&snapshot);
        return;
    }
    match get(handle) {
        Some(obj) => match obj.as_ref() {
            NativeObject::IntArray(mtx) => {
                let snapshot = crate::lock_recover(mtx).elems.clone();
                print_int_slice(&snapshot);
            }
            NativeObject::OwnedHandleArray(v) => {
                print_int_slice(v);
            }
            NativeObject::StringArray(v) => {
                print_cstring_slice(v);
            }
            NativeObject::MutableStringArray(mtx) => {
                let snapshot = crate::lock_recover(mtx).clone();
                print_cstring_slice(&snapshot);
            }
            _ => println!("{handle}"),
        },
        None => println!("{handle}"),
    }
}

/// Smart print for an `i64` that may be a plain integer or a live runtime handle.
/// Short-circuits plain integers below `MIN_HANDLE_ID` without locking and dispatches
/// global `REGISTRY` variants in a single shard lookup.
pub fn print_i64_smart(val: i64) {
    if val < MIN_HANDLE_ID {
        println!("{val}");
        return;
    }
    if let Some(snapshot) = crate::fast_slab::try_snapshot(val) {
        print_int_slice(&snapshot);
        return;
    }
    if let Some(rendered) =
        crate::fast_map::with_tls_map(val, crate::hashmap_ops::format_split_hashmap)
    {
        println!("{rendered}");
        return;
    }
    if is_struct_handle_tag(val) {
        println!("{val}");
        return;
    }
    match get(val) {
        Some(obj) => match obj.as_ref() {
            NativeObject::GenericHashMap(mtx) => {
                let rendered = crate::hashmap_ops::format_split_hashmap(&crate::lock_recover(mtx));
                println!("{rendered}");
            }
            NativeObject::PlainString(s) => {
                println!("{s}");
            }
            NativeObject::IntArray(mtx) => {
                let snapshot = crate::lock_recover(mtx).elems.clone();
                print_int_slice(&snapshot);
            }
            NativeObject::OwnedHandleArray(v) => {
                print_int_slice(v);
            }
            NativeObject::StringArray(v) => {
                print_cstring_slice(v);
            }
            NativeObject::MutableStringArray(mtx) => {
                let snapshot = crate::lock_recover(mtx).clone();
                print_cstring_slice(&snapshot);
            }
            _ => println!("{val}"),
        },
        None => println!("{val}"),
    }
}
