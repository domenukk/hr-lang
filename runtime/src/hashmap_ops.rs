//! Zero-lock TLS + sharded-fallback split-table `HashMap<K, V>` runtime helpers.

use std::os::raw::c_char;

use crate::{
    fast_map::{alloc_map, with_tls_map, with_tls_map_mut},
    handles::{
        http_req_field, http_req_header, register, register_int_vec, register_string_array, remove,
        with_object, with_object_or, EntryWord, MapVal, NativeObject, SplitHashMap,
    },
};

#[cold]
#[inline(never)]
fn read_map_slow<R>(handle: i64, f: impl FnOnce(&SplitHashMap) -> R) -> Option<R> {
    with_object(handle, |obj| {
        if let NativeObject::GenericHashMap(mtx) = obj {
            let map = crate::lock_recover(mtx);
            return Some(f(&map));
        }
        None
    })
    .flatten()
}

#[cold]
#[inline(never)]
fn write_map_slow<R>(handle: i64, f: impl FnOnce(&mut SplitHashMap) -> R) -> Option<R> {
    with_object(handle, |obj| {
        if let NativeObject::GenericHashMap(mtx) = obj {
            let mut map = crate::lock_recover(mtx);
            return Some(f(&mut map));
        }
        None
    })
    .flatten()
}

#[inline(always)]
fn read_map<R>(handle: i64, f: impl FnOnce(&SplitHashMap) -> R) -> Option<R> {
    let mut cb = Some(f);
    if let Some(res) = with_tls_map(handle, |m| (cb.take().expect("cb"))(m)) {
        return Some(res);
    }
    read_map_slow(handle, cb.expect("cb"))
}

#[inline(always)]
fn write_map<R>(handle: i64, f: impl FnOnce(&mut SplitHashMap) -> R) -> Option<R> {
    let mut cb = Some(f);
    if let Some(res) = with_tls_map_mut(handle, |m| (cb.take().expect("cb"))(m)) {
        return Some(res);
    }
    write_map_slow(handle, cb.expect("cb"))
}

/// Create a new empty `GenericHashMap` and return its handle ID.
#[inline]
pub fn hashmap_new() -> i64 {
    alloc_map(SplitHashMap::default())
}

/// Insert a string key-value pair into a `GenericHashMap` handle.
#[inline]
pub fn hashmap_insert(handle: i64, key: &str, value: &str) {
    hashmap_insert_str_val(handle, key, MapVal::Str(crate::cstring_from_str(value)));
}

/// Insert a string key with a typed `MapVal` without allocating `key` when already present.
#[inline]
pub fn hashmap_insert_str_val(handle: i64, key: &str, value: MapVal) {
    if let Some(Some(evicted)) = write_map(handle, |map| map.insert_str(key, value)) {
        remove(evicted);
    }
}

/// Insert an integer/word key with a typed `MapVal`.
#[inline(always)]
pub fn hashmap_insert_int_val(handle: i64, key: i64, value: MapVal) {
    if let Some(Some(evicted)) = write_map(handle, |map| map.insert_int(key, value)) {
        remove(evicted);
    }
}

/// Get a string value from a `GenericHashMap` under `&str` key with zero lookup allocation.
#[inline]
pub fn hashmap_get_option(handle: i64, key: &str) -> (i64, *mut c_char) {
    if let Some(res) = with_tls_map(handle, |map| match map.str_map.get(key) {
        Some(MapVal::Str(cs)) => (2, cs.clone().into_raw()),
        Some(MapVal::Word(w) | MapVal::RetainedHandle(w)) => (2, crate::hr_int_to_str(*w)),
        None => (0, std::ptr::null_mut()),
    }) {
        return res;
    }
    let mut is_http = false;
    let map_res = with_object(handle, |obj| match obj {
        NativeObject::GenericHashMap(mtx) => {
            let map = crate::lock_recover(mtx);
            if let Some(val) = map.str_map.get(key) {
                return match val {
                    MapVal::Str(cs) => (2, cs.clone().into_raw()),
                    MapVal::Word(w) | MapVal::RetainedHandle(w) => (2, crate::hr_int_to_str(*w)),
                };
            }
            (0, std::ptr::null_mut())
        }
        NativeObject::HttpRequest(_) => {
            is_http = true;
            (0, std::ptr::null_mut())
        }
        _ => (0, std::ptr::null_mut()),
    });
    if is_http {
        let result = http_req_field(handle, key);
        if !result.is_null() {
            return (2, result);
        }
        let header_result = http_req_header(handle, key);
        if !header_result.is_null() {
            return (2, header_result);
        }
        return (0, std::ptr::null_mut());
    }
    let Some(res) = map_res else {
        return (0, std::ptr::null_mut());
    };
    res
}

/// Zero-allocation raw 64-bit word lookup under a `&str` key.
#[inline]
pub fn hashmap_get_str_word(handle: i64, key: &str) -> Option<i64> {
    read_map(handle, |map| map.str_map.get(key).and_then(MapVal::as_word)).flatten()
}

/// Fast unboxed raw 64-bit word lookup under an `i64` key.
#[inline(always)]
pub fn hashmap_get_int_word_opt(handle: i64, key: i64) -> Option<i64> {
    if let Some(res) = with_tls_map(handle, |map| {
        map.int_map.get(&key).and_then(MapVal::as_word)
    }) {
        return res;
    }
    read_map_slow(handle, |map| {
        map.int_map.get(&key).and_then(MapVal::as_word)
    })
    .flatten()
}

/// Zero-allocation owned `CString` lookup under a `&str` key.
#[inline]
pub fn hashmap_get_str_str(handle: i64, key: &str) -> Option<*mut c_char> {
    read_map(handle, |map| match map.str_map.get(key) {
        Some(MapVal::Str(cs)) => Some(cs.clone().into_raw()),
        _ => None,
    })
    .flatten()
}

/// Fast unboxed owned `CString` lookup under an `i64` key.
#[inline]
pub fn hashmap_get_int_str_opt(handle: i64, key: i64) -> Option<*mut c_char> {
    read_map(handle, |map| match map.int_map.get(&key) {
        Some(MapVal::Str(cs)) => Some(cs.clone().into_raw()),
        _ => None,
    })
    .flatten()
}

/// Check whether a string key exists in a `GenericHashMap` (zero key allocation).
#[inline]
pub fn hashmap_contains(handle: i64, key: &str) -> bool {
    read_map(handle, |map| map.str_map.contains_key(key)).is_some_and(|found| found)
}

/// Check whether an integer/word key exists in a `HashMap`.
#[inline(always)]
pub fn hashmap_contains_int_key(handle: i64, key: i64) -> bool {
    if let Some(found) = with_tls_map(handle, |map| map.int_map.contains_key(&key)) {
        return found;
    }
    read_map_slow(handle, |map| map.int_map.contains_key(&key)).is_some_and(|found| found)
}

/// Remove a string key from a `GenericHashMap` (zero key allocation).
#[inline]
pub fn hashmap_remove_str(handle: i64, key: &str) {
    if let Some(Some(evicted)) = write_map(handle, |map| map.remove_str(key)) {
        remove(evicted);
    }
}

/// Remove an integer/word key from a `GenericHashMap`.
#[inline(always)]
pub fn hashmap_remove_int_key(handle: i64, key: i64) {
    if let Some(Some(evicted)) = write_map(handle, |map| map.remove_int(key)) {
        remove(evicted);
    }
}

/// Remove all entries from a `GenericHashMap` or mutable Array handle.
pub fn hashmap_clear(handle: i64) {
    if crate::fast_slab::try_clear(handle) {
        return;
    }
    if let Some(released) = with_tls_map_mut(handle, SplitHashMap::take_clear_retained) {
        for child_h in released {
            remove(child_h);
        }
        return;
    }
    let released = with_object(handle, |obj| match obj {
        NativeObject::GenericHashMap(mtx) => crate::lock_recover(mtx).take_clear_retained(),
        NativeObject::IntArray(mtx) => {
            crate::lock_recover(mtx).clear_managed();
            Vec::new()
        }
        NativeObject::MutableStringArray(mtx) => {
            crate::lock_recover(mtx).clear();
            Vec::new()
        }
        _ => Vec::new(),
    });
    if let Some(handles_to_free) = released {
        for child_h in handles_to_free {
            remove(child_h);
        }
    }
}

/// Remove all elements from an `IntArray` or `MutableStringArray` handle.
#[inline]
pub fn array_clear(handle: i64) {
    hashmap_clear(handle);
}

/// Get the number of entries in a `GenericHashMap`.
#[inline]
pub fn hashmap_len(handle: i64) -> i64 {
    let Some(len) = read_map(handle, |map| map.len() as i64) else {
        return 0;
    };
    len
}

/// Get all keys of a `GenericHashMap` as a `StringArray` handle.
pub fn hashmap_keys(handle: i64) -> i64 {
    let Some(keys) = read_map(handle, |map| {
        let mut out = Vec::with_capacity(map.len());
        out.extend(map.str_map.keys().map(|s| s.to_string()));
        out.extend(map.int_map.keys().map(i64::to_string));
        out
    }) else {
        return register_string_array(Vec::new());
    };
    register_string_array(keys)
}

/// Get all integer/word keys of a `GenericHashMap` as an `IntArray` handle.
pub fn hashmap_keys_word(handle: i64) -> i64 {
    let Some(keys) = read_map(handle, |map| {
        map.int_map.keys().copied().collect::<Vec<i64>>()
    }) else {
        return register_int_vec(Vec::new());
    };
    register_int_vec(keys)
}

/// Get all word values of a `GenericHashMap` as an `IntArray` handle.
pub fn hashmap_values_word(handle: i64) -> i64 {
    let Some(vals) = read_map(handle, |map| {
        map.str_map
            .values()
            .chain(map.int_map.values())
            .filter_map(MapVal::as_word)
            .collect::<Vec<i64>>()
    }) else {
        return register_int_vec(Vec::new());
    };
    register_int_vec(vals)
}

/// Get all values of a `GenericHashMap` formatted as a `StringArray` handle.
pub fn hashmap_values_str(handle: i64) -> i64 {
    let Some(vals) = read_map(handle, |map| {
        map.str_map
            .values()
            .chain(map.int_map.values())
            .map(|v| match v {
                MapVal::Str(cs) => cs.to_string_lossy().into_owned(),
                MapVal::Word(w) | MapVal::RetainedHandle(w) => w.to_string(),
            })
            .collect::<Vec<String>>()
    }) else {
        return register_string_array(Vec::new());
    };
    register_string_array(vals)
}

/// Snapshot all `(key, value)` entries of a `GenericHashMap` as an `OwnedHandleArray` of
/// `EntryPair` handles for `grind kv <-- hm` iteration. Dropping the outer handle releases
/// all child `EntryPair` handles and their owned `CString` payloads with zero leaks.
pub fn hashmap_entries_snapshot(handle: i64) -> i64 {
    let Some(owned_pairs) = read_map(handle, |map| {
        let mut pairs = Vec::with_capacity(map.len());
        for (k, v) in &map.str_map {
            let kw = EntryWord::Str(crate::cstring_from_str(k.as_ref()));
            let vw = match v {
                MapVal::Str(cs) => EntryWord::Str(cs.clone()),
                MapVal::Word(w) | MapVal::RetainedHandle(w) => EntryWord::Word(*w),
            };
            pairs.push((kw, vw));
        }
        for (&k, v) in &map.int_map {
            let vw = match v {
                MapVal::Str(cs) => EntryWord::Str(cs.clone()),
                MapVal::Word(w) | MapVal::RetainedHandle(w) => EntryWord::Word(*w),
            };
            pairs.push((EntryWord::Word(k), vw));
        }
        pairs
    }) else {
        return register(NativeObject::OwnedHandleArray(Vec::new()));
    };

    let mut pair_handles = Vec::with_capacity(owned_pairs.len());
    for (key, val) in owned_pairs {
        pair_handles.push(register(NativeObject::EntryPair { key, val }));
    }
    register(NativeObject::OwnedHandleArray(pair_handles))
}

/// Get a plain string value from a `GenericHashMap` as an owned `CString::into_raw()`.
#[inline]
pub fn hashmap_get_plain(handle: i64, key: &str) -> *mut c_char {
    let Some(ptr) = hashmap_get_str_str(handle, key) else {
        return std::ptr::null_mut();
    };
    ptr
}

/// Check whether a handle points to a `GenericHashMap`.
pub fn is_hashmap(handle: i64) -> bool {
    if crate::fast_slab::is_live_tls_int_array(handle) {
        return false;
    }
    if with_tls_map(handle, |_| ()).is_some() {
        return true;
    }
    with_object_or(handle, false, |obj| {
        matches!(obj, NativeObject::GenericHashMap(_))
    })
}

pub(crate) fn format_split_hashmap(map: &SplitHashMap) -> String {
    let mut out = String::from("{");
    let mut first = true;
    for (k, v) in &map.str_map {
        if !first {
            out.push_str(", ");
        }
        first = false;
        out.push_str(k);
        out.push_str(": ");
        match v {
            MapVal::Str(cs) => out.push_str(&cs.to_string_lossy()),
            MapVal::Word(w) | MapVal::RetainedHandle(w) => out.push_str(&w.to_string()),
        }
    }
    for (k, v) in &map.int_map {
        if !first {
            out.push_str(", ");
        }
        first = false;
        out.push_str(&k.to_string());
        out.push_str(": ");
        match v {
            MapVal::Str(cs) => out.push_str(&cs.to_string_lossy()),
            MapVal::Word(w) | MapVal::RetainedHandle(w) => out.push_str(&w.to_string()),
        }
    }
    out.push('}');
    out
}

/// Print the contents of a `GenericHashMap` formatted as `{key: val, ...}`.
pub fn print_hashmap(handle: i64) {
    if let Some(rendered) = read_map(handle, format_split_hashmap) {
        println!("{rendered}");
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use crate::{
        hr_array_clear, hr_array_contains_int, hr_array_filter, hr_array_free, hr_array_from_ints,
        hr_array_get_int, hr_array_get_str, hr_array_len, hr_array_map, hr_array_new_int,
        hr_array_push_int, hr_array_push_str, hr_array_reverse, hr_array_set_int,
        hr_array_try_pop_int, hr_clone, hr_handle_retain, hr_hashmap_contains,
        hr_hashmap_contains_int, hr_hashmap_get_option, hr_hashmap_get_option_int_word,
        hr_hashmap_get_option_word, hr_hashmap_insert, hr_hashmap_insert_int_word,
        hr_hashmap_insert_word, hr_hashmap_len, hr_hashmap_new, hr_hashmap_remove,
        hr_hashmap_remove_int, hr_int_array_slice, hr_str_eq, hr_str_free, hr_thread_join_take,
        hr_thread_register, hr_thread_will_spawn,
    };

    extern "C" fn triple_plus_one(x: i64) -> i64 {
        let tmp = hr_array_new_int();
        hr_array_push_int(tmp, x);
        let popped = hr_array_try_pop_int(tmp);
        hr_array_free(tmp);
        assert_eq!(popped.tag, 1);
        popped.payload * 3 + 1
    }

    extern "C" fn is_even_i64(x: i64) -> i64 {
        i64::from(x % 2 == 0)
    }

    #[test]
    fn test_fast_slab_bulk_slice_pop_and_generational_aba() {
        let seed = [10_i64, 20, 30, 40];
        let h1 = unsafe { hr_array_from_ints(seed.as_ptr(), seed.len() as i64) };
        assert!(h1 > 0);
        assert_eq!(hr_array_len(h1), 4);

        let sl = hr_int_array_slice(h1);
        assert!(!sl.ptr.is_null());
        assert_eq!(sl.len, 4);
        assert_eq!(unsafe { *sl.ptr.add(2) }, 30);

        hr_array_set_int(h1, 1, 25);
        assert_eq!(hr_array_get_int(h1, 1), 25);
        assert_eq!(hr_array_contains_int(h1, 25), 1);
        hr_array_reverse(h1);
        assert_eq!(hr_array_get_int(h1, 0), 40);

        let popped = hr_array_try_pop_int(h1);
        assert_eq!(popped.tag, 1);
        assert_eq!(popped.payload, 10);

        let cloned = hr_clone(h1);
        assert_ne!(cloned, h1);
        assert_eq!(hr_array_len(cloned), 3);
        let mapped = unsafe { hr_array_map(cloned, triple_plus_one as *const () as usize as i64) };
        assert_eq!(hr_array_get_int(mapped, 0), 121);
        let evens = unsafe { hr_array_filter(mapped, is_even_i64 as *const () as usize as i64) };
        assert_eq!(hr_array_len(evens), 1);
        assert_eq!(hr_array_get_int(evens, 0), 76);

        hr_array_clear(evens);
        assert_eq!(hr_array_try_pop_int(evens).tag, 0);
        hr_array_free(evens);
        hr_array_free(mapped);
        hr_array_free(cloned);
        hr_array_free(h1);

        assert!(hr_int_array_slice(h1).ptr.is_null());
        assert_eq!(hr_array_len(h1), 0);
        let h2 = hr_array_new_int();
        assert_ne!(h1, h2, "reused slot must carry incremented generation");
        assert_eq!(hr_array_len(h1), 0, "stale handle must never alias h2");
        hr_array_free(h2);
    }

    #[test]
    fn test_fast_slab_oob_unwind_leaves_tls_unborrowed() {
        let h = unsafe { hr_array_from_ints([7_i64, 8].as_ptr(), 2) };
        let caught = std::panic::catch_unwind(|| hr_array_get_int(h, 5));
        assert!(caught.is_err());
        assert_eq!(hr_array_get_int(h, 1), 8);
        hr_array_push_int(h, 9);
        assert_eq!(hr_array_len(h), 3);
        hr_array_free(h);
    }

    #[test]
    fn test_fast_slab_empty_str_promotion_retain_and_thread_flush() {
        let empty = hr_array_new_int();
        let hello = CString::new("hello").expect("cstr");
        unsafe { hr_array_push_str(empty, hello.as_ptr()) };
        assert!(hr_int_array_slice(empty).ptr.is_null());
        assert_eq!(hr_array_len(empty), 1);
        let got = unsafe { hr_array_get_str(empty, 0) };
        assert!(!got.is_null());
        unsafe { hr_str_free(got) };
        hr_array_free(empty);

        let arr = unsafe { hr_array_from_ints([11_i64, 22].as_ptr(), 2) };
        let retained = hr_handle_retain(arr);
        assert!(hr_int_array_slice(arr).ptr.is_null());
        hr_array_push_int(arr, 33);
        hr_array_free(arr);
        assert_eq!(hr_array_len(retained), 3);
        assert_eq!(hr_array_get_int(retained, 2), 33);
        hr_array_free(retained);

        let shared = unsafe { hr_array_from_ints([100_i64, 200].as_ptr(), 2) };
        let shared_map = hr_hashmap_new();
        hr_hashmap_insert_int_word(shared_map, 7, 70);
        hr_thread_will_spawn();
        assert!(hr_int_array_slice(shared).ptr.is_null());
        let sum = std::thread::spawn(move || {
            hr_array_push_int(shared, 300);
            hr_hashmap_insert_int_word(shared_map, 8, 80);
            hr_array_get_int(shared, 0)
                + hr_array_get_int(shared, 1)
                + hr_array_get_int(shared, 2)
                + hr_hashmap_get_option_int_word(shared_map, 7).payload
        })
        .join()
        .expect("worker join");
        crate::fast_slab::notify_thread_joined();
        assert_eq!(sum, 670);
        assert_eq!(hr_array_len(shared), 3);
        assert_eq!(hr_hashmap_get_option_int_word(shared_map, 8).payload, 80);
        hr_array_free(shared);
        hr_array_free(shared_map);
        let mut ok = 0_i64;
        assert!(unsafe { hr_thread_join_take(hr_thread_register(0), &mut ok) }.is_null());
    }

    #[test]
    fn test_split_hashmap_and_str_eq_fast_path() {
        let hm = hr_hashmap_new();
        let k_str = CString::new("alpha").expect("cstr");
        let k_zero = CString::new("zero").expect("cstr");
        let v_str = CString::new("beta").expect("cstr");
        unsafe {
            hr_hashmap_insert(hm, k_str.as_ptr(), v_str.as_ptr());
            hr_hashmap_insert_word(hm, k_zero.as_ptr(), 0);
        }
        hr_hashmap_insert_int_word(hm, -42, 0);
        hr_hashmap_insert_int_word(hm, 99, 777);
        assert_eq!(hr_hashmap_len(hm), 4);
        assert_eq!(unsafe { hr_hashmap_contains(hm, k_str.as_ptr()) }, 1);
        assert_eq!(hr_hashmap_contains_int(hm, -42), 1);

        let opt_s = unsafe { hr_hashmap_get_option(hm, k_str.as_ptr()) };
        assert_eq!(opt_s.tag, 2);
        assert_eq!(
            unsafe { hr_str_eq(opt_s.payload as *const _, v_str.as_ptr()) },
            1
        );
        assert_eq!(
            unsafe { hr_str_eq(opt_s.payload as *const _, k_str.as_ptr()) },
            0
        );
        unsafe { hr_str_free(opt_s.payload as *mut _) };

        let opt_z = unsafe { hr_hashmap_get_option_word(hm, k_zero.as_ptr()) };
        assert_eq!((opt_z.tag, opt_z.payload), (1, 0));
        let opt_iz = hr_hashmap_get_option_int_word(hm, -42);
        assert_eq!((opt_iz.tag, opt_iz.payload), (1, 0));
        assert_eq!(hr_hashmap_get_option_int_word(hm, 12345).tag, 0);

        unsafe { hr_hashmap_remove(hm, k_str.as_ptr()) };
        hr_hashmap_remove_int(hm, 99);
        assert_eq!(hr_hashmap_len(hm), 2);
        hr_array_free(hm);

        let empty = CString::new("").expect("cstr");
        assert_eq!(unsafe { hr_str_eq(std::ptr::null(), empty.as_ptr()) }, 1);
        assert_eq!(unsafe { hr_str_eq(empty.as_ptr(), std::ptr::null()) }, 1);
        assert_eq!(unsafe { hr_str_eq(std::ptr::null(), k_str.as_ptr()) }, 0);
    }

    #[test]
    fn test_struct_handle_tagged_remove_retain_and_clone() {
        use crate::{
            handles::is_live_handle, hr_struct_get_field, hr_struct_new, hr_struct_set_field,
        };
        let field_x = CString::new("x").expect("cstr");
        let s = hr_struct_new();
        assert!(s > 0);
        assert!(is_live_handle(s));
        unsafe { hr_struct_set_field(s, field_x.as_ptr(), 42) };
        assert_eq!(unsafe { hr_struct_get_field(s, field_x.as_ptr()) }, 42);

        // Retaining promotes to shared Arc under 0x5C tag; mutations stay visible across both.
        let retained = hr_handle_retain(s);
        assert_ne!(retained, s);
        assert!(is_live_handle(retained));
        unsafe { hr_struct_set_field(s, field_x.as_ptr(), 99) };
        assert_eq!(
            unsafe { hr_struct_get_field(retained, field_x.as_ptr()) },
            99
        );

        // Cloning a retained struct yields a fresh independent 0x5D handle.
        let cloned = hr_clone(retained);
        assert_ne!(cloned, retained);
        assert!(is_live_handle(cloned));
        unsafe { hr_struct_set_field(cloned, field_x.as_ptr(), 123) };
        assert_eq!(
            unsafe { hr_struct_get_field(retained, field_x.as_ptr()) },
            99
        );
        hr_array_free(cloned);
        assert!(!is_live_handle(cloned));

        // Dropping original struct removes its 0x5D entry without breaking the retained handle.
        hr_array_free(s);
        assert!(!is_live_handle(s));
        assert!(is_live_handle(retained));
        assert_eq!(
            unsafe { hr_struct_get_field(retained, field_x.as_ptr()) },
            99
        );

        // Storing retained struct in a HashMap releases it automatically when the map is freed.
        let hm = hr_hashmap_new();
        hr_hashmap_insert_int_word(hm, 1, retained);
        hr_array_free(hm);
        assert!(!is_live_handle(retained));
    }
}
