//! Growable owned C-string buffer (`hr_str_append_owned`) and numeric string parsing helpers.
//!
//! Preserves 100% C-string ABI compatibility (`*mut c_char` pointing directly to NUL-terminated
//! UTF-8 bytes) and 100% Miri/ASan-clean deallocation in [`crate::hr_str_free`] without ever
//! reading before ordinary [`std::ffi::CString::into_raw`] allocations.

use std::{
    alloc::{alloc, dealloc, realloc, Layout},
    cell::{Cell, RefCell},
    ffi::CStr,
    os::raw::c_char,
    ptr,
    sync::{
        atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering},
        Mutex, OnceLock,
    },
};

use rustc_hash::{FxHashMap, FxHashSet};

use crate::{from_c_str, hr_str_dup};

const MIN_GROWABLE_CAP: usize = 64;
const GROWABLE_SHARDS: usize = 64;
const HEADER_ALIGN: usize = std::mem::align_of::<GrowableHeader>();
const HEADER_SIZE: usize = std::mem::size_of::<GrowableHeader>();
const BLOOM_BUCKETS: usize = 2048;
const BLOOM_MASK: usize = BLOOM_BUCKETS - 1;
const BLOOM_MIX_A: u64 = 0x9E37_79B9_7F4A_7C15;
const BLOOM_MIX_B: u64 = 0xBF58_476D_1CE4_E5B9;
const BLOOM_SHIFT: u32 = 48;

#[repr(C)]
struct GrowableHeader {
    len: usize,
    cap: usize,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::size_of::<GrowableHeader>() == 16);
    assert!(std::mem::offset_of!(GrowableHeader, len) == 0);
    assert!(std::mem::offset_of!(GrowableHeader, cap) == 8);
};

/// Returns `1` iff `ptr` points to the payload of a live registered `GrowableHeader`-prefixed
/// buffer (allowing codegen to inline `len + rhs_len < cap` appends without TLS lookups).
#[no_mangle]
pub extern "C" fn hr_str_is_growable(ptr: *const c_char) -> i64 {
    i64::from(!ptr.is_null() && is_registered_growable(ptr as usize))
}

/// Number of currently live growable string buffers across the process.
static LIVE_GROWABLE_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Monotonic epoch incremented when a growable buffer is freed or transferred across threads,
/// invalidating thread-local MRU caches so address reuse across threads can never alias.
static CROSS_THREAD_FREE_EPOCH: AtomicU64 = AtomicU64::new(0);

/// Monotonic thread ID allocator for fast owner-thread checks.
static NEXT_STR_TID: AtomicU64 = AtomicU64::new(1);

struct ShardedGrowableRegistry {
    shards: [Mutex<FxHashMap<usize, u64>>; GROWABLE_SHARDS],
}

/// 64-shard active growable string registry mapping data addresses to their allocating thread ID.
static GROWABLE_REGISTRY: OnceLock<ShardedGrowableRegistry> = OnceLock::new();

/// Lock-free counting Bloom filter over live growable string data addresses so ordinary
/// non-growable `CString` frees and length queries skip the sharded mutex even under
/// multi-threaded execution.
static GROWABLE_BLOOM: [AtomicU32; BLOOM_BUCKETS] = [const { AtomicU32::new(0) }; BLOOM_BUCKETS];

#[derive(Clone, Copy)]
struct BloomPair {
    first: usize,
    second: usize,
}

#[derive(Clone, Copy)]
struct HotGrowableSlot {
    data_addr: usize,
    epoch: u64,
}

struct TlsGrowableCache {
    epoch: u64,
    addrs: FxHashSet<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TlsLookupOutcome {
    DefiniteHit,
    DefiniteMiss,
    Unknown,
}

thread_local! {
    static STR_OWNER_TID: u64 = NEXT_STR_TID.fetch_add(1, Ordering::Relaxed);
    static HOT_GROWABLE: Cell<HotGrowableSlot> = const {
        Cell::new(HotGrowableSlot {
            data_addr: 0,
            epoch: u64::MAX,
        })
    };
    static TLS_GROWABLE: RefCell<TlsGrowableCache> = RefCell::new(TlsGrowableCache {
        epoch: 0,
        addrs: FxHashSet::default(),
    });
}

#[inline(always)]
fn bloom_indices(addr: usize) -> BloomPair {
    let raw = addr as u64;
    BloomPair {
        first: ((raw.wrapping_mul(BLOOM_MIX_A) >> BLOOM_SHIFT) as usize) & BLOOM_MASK,
        second: ((raw.wrapping_mul(BLOOM_MIX_B) >> BLOOM_SHIFT) as usize) & BLOOM_MASK,
    }
}

#[inline(always)]
fn bloom_insert(addr: usize) {
    let pair = bloom_indices(addr);
    GROWABLE_BLOOM[pair.first].fetch_add(1, Ordering::Release);
    GROWABLE_BLOOM[pair.second].fetch_add(1, Ordering::Release);
}

#[inline(always)]
fn bloom_remove(addr: usize) {
    let pair = bloom_indices(addr);
    GROWABLE_BLOOM[pair.first].fetch_sub(1, Ordering::Release);
    GROWABLE_BLOOM[pair.second].fetch_sub(1, Ordering::Release);
}

#[inline(always)]
fn bloom_might_contain(addr: usize) -> bool {
    let pair = bloom_indices(addr);
    GROWABLE_BLOOM[pair.first].load(Ordering::Acquire) != 0
        && GROWABLE_BLOOM[pair.second].load(Ordering::Acquire) != 0
}

#[inline(always)]
fn shard_index(addr: usize) -> usize {
    ((addr >> 4) ^ (addr >> 12)) & (GROWABLE_SHARDS - 1)
}

#[inline(always)]
fn shard_for(addr: usize) -> &'static Mutex<FxHashMap<usize, u64>> {
    let reg = GROWABLE_REGISTRY.get_or_init(|| ShardedGrowableRegistry {
        shards: std::array::from_fn(|_| Mutex::new(FxHashMap::default())),
    });
    &reg.shards[shard_index(addr)]
}

#[inline]
fn current_tid() -> u64 {
    match STR_OWNER_TID.try_with(|id| *id) {
        Ok(id) => id,
        Err(access_err) => {
            debug_assert!(!access_err.to_string().is_empty());
            0
        }
    }
}

#[inline]
fn buffer_layout(cap: usize) -> Option<Layout> {
    let total = HEADER_SIZE.checked_add(cap)?;
    match Layout::from_size_align(total, HEADER_ALIGN) {
        Ok(layout) => Some(layout),
        Err(err) => {
            eprintln!("[HR-Runtime] invalid growable string layout (cap={cap}): {err}");
            None
        }
    }
}

#[inline(always)]
fn is_hot_growable(addr: usize) -> bool {
    if addr == 0 {
        return false;
    }
    let cur_epoch = CROSS_THREAD_FREE_EPOCH.load(Ordering::Acquire);
    match HOT_GROWABLE.try_with(|slot| {
        let s = slot.get();
        s.data_addr == addr && s.epoch == cur_epoch
    }) {
        Ok(hit) => hit,
        Err(access_err) => {
            debug_assert!(!access_err.to_string().is_empty());
            false
        }
    }
}

#[inline(always)]
fn set_hot_growable(addr: usize) {
    let cur_epoch = CROSS_THREAD_FREE_EPOCH.load(Ordering::Acquire);
    if let Err(access_err) = HOT_GROWABLE.try_with(|slot| {
        slot.set(HotGrowableSlot {
            data_addr: addr,
            epoch: cur_epoch,
        });
    }) {
        debug_assert!(!access_err.to_string().is_empty());
    }
}

#[inline(always)]
fn clear_hot_if_matches(addr: usize) {
    if let Err(access_err) = HOT_GROWABLE.try_with(|slot| {
        if slot.get().data_addr == addr {
            slot.set(HotGrowableSlot {
                data_addr: 0,
                epoch: u64::MAX,
            });
        }
    }) {
        debug_assert!(!access_err.to_string().is_empty());
    }
}

#[inline]
fn tls_insert_growable(addr: usize) {
    let cur_epoch = CROSS_THREAD_FREE_EPOCH.load(Ordering::Acquire);
    if let Err(access_err) = TLS_GROWABLE.try_with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.epoch != cur_epoch {
            cache.addrs.clear();
            cache.epoch = cur_epoch;
        }
        cache.addrs.insert(addr);
    }) {
        debug_assert!(!access_err.to_string().is_empty());
    }
}

#[inline]
fn tls_remove_growable(addr: usize) {
    if let Err(access_err) = TLS_GROWABLE.try_with(|cell| {
        cell.borrow_mut().addrs.remove(&addr);
    }) {
        debug_assert!(!access_err.to_string().is_empty());
    }
}

#[inline]
fn tls_lookup_growable(addr: usize, live: usize) -> TlsLookupOutcome {
    let epoch_before = CROSS_THREAD_FREE_EPOCH.load(Ordering::Acquire);
    let outcome = match TLS_GROWABLE.try_with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.epoch != epoch_before {
            cache.addrs.clear();
            cache.epoch = epoch_before;
            return TlsLookupOutcome::Unknown;
        }
        if cache.addrs.contains(&addr) {
            TlsLookupOutcome::DefiniteHit
        } else if cache.addrs.len() == live {
            TlsLookupOutcome::DefiniteMiss
        } else {
            TlsLookupOutcome::Unknown
        }
    }) {
        Ok(res) => res,
        Err(access_err) => {
            debug_assert!(!access_err.to_string().is_empty());
            TlsLookupOutcome::Unknown
        }
    };
    if outcome == TlsLookupOutcome::Unknown {
        return TlsLookupOutcome::Unknown;
    }
    if CROSS_THREAD_FREE_EPOCH.load(Ordering::Acquire) == epoch_before {
        outcome
    } else {
        TlsLookupOutcome::Unknown
    }
}

/// Clears calling-thread growable caches prior to spawning a child thread.
/// All live growable buffers are already registered in `GROWABLE_REGISTRY` and `GROWABLE_BLOOM`.
pub(crate) fn on_thread_will_spawn() {
    if let Err(access_err) = HOT_GROWABLE.try_with(|slot| {
        slot.set(HotGrowableSlot {
            data_addr: 0,
            epoch: u64::MAX,
        });
    }) {
        debug_assert!(!access_err.to_string().is_empty());
    }
    if let Err(access_err) = TLS_GROWABLE.try_with(|cell| {
        let mut cache = cell.borrow_mut();
        cache.addrs.clear();
        cache.epoch = CROSS_THREAD_FREE_EPOCH.load(Ordering::Acquire);
    }) {
        debug_assert!(!access_err.to_string().is_empty());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RegisteredGrowable {
    NotRegistered,
    Hot,
    TlsOwned,
    CrossThread,
}

#[inline(always)]
fn lookup_registered_growable(addr: usize) -> RegisteredGrowable {
    if is_hot_growable(addr) {
        return RegisteredGrowable::Hot;
    }
    let live = LIVE_GROWABLE_COUNT.load(Ordering::Acquire);
    if live == 0 {
        return RegisteredGrowable::NotRegistered;
    }
    match tls_lookup_growable(addr, live) {
        TlsLookupOutcome::DefiniteHit => return RegisteredGrowable::TlsOwned,
        TlsLookupOutcome::DefiniteMiss => return RegisteredGrowable::NotRegistered,
        TlsLookupOutcome::Unknown => {}
    }
    if !bloom_might_contain(addr) {
        return RegisteredGrowable::NotRegistered;
    }
    let guard = crate::lock_recover(shard_for(addr));
    if guard.contains_key(&addr) {
        RegisteredGrowable::CrossThread
    } else {
        RegisteredGrowable::NotRegistered
    }
}

#[inline(always)]
fn is_registered_growable(addr: usize) -> bool {
    lookup_registered_growable(addr) != RegisteredGrowable::NotRegistered
}

/// Returns `Some(byte_len)` in `O(1)` when `ptr` is a live growable string buffer.
#[inline]
pub(crate) fn try_growable_str_len(ptr: *const c_char) -> Option<usize> {
    if ptr.is_null() {
        return None;
    }
    let addr = ptr as usize;
    if !is_registered_growable(addr) {
        return None;
    }
    // SAFETY: `addr` is registered as a live growable string whose `GrowableHeader` precedes `ptr`.
    let hdr = unsafe { &*ptr.cast::<u8>().sub(HEADER_SIZE).cast::<GrowableHeader>() };
    Some(hdr.len)
}

/// Releases `ptr` if it was allocated by [`hr_str_append_owned`], returning `true`.
/// Returns `false` for standard [`std::ffi::CString::into_raw`] allocations without dereferencing
/// any prefix bytes or locking the global registry on the fast negative path.
#[inline]
pub(crate) unsafe fn try_free_growable_str(ptr: *mut c_char) -> bool {
    let live = LIVE_GROWABLE_COUNT.load(Ordering::Acquire);
    if live == 0 {
        return false;
    }
    let addr = ptr as usize;
    if tls_lookup_growable(addr, live) == TlsLookupOutcome::DefiniteMiss {
        return false;
    }
    if !bloom_might_contain(addr) {
        return false;
    }
    let removed_tid = {
        let mut guard = shard_for(addr).lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&addr)
    };
    let Some(owner_tid) = removed_tid else {
        return false;
    };
    let tid = current_tid();
    if tid == owner_tid {
        clear_hot_if_matches(addr);
        tls_remove_growable(addr);
    } else {
        // Invalidate owner thread's TLS cache BEFORE updating counters or deallocating `ptr`.
        CROSS_THREAD_FREE_EPOCH.fetch_add(1, Ordering::AcqRel);
    }
    bloom_remove(addr);
    LIVE_GROWABLE_COUNT.fetch_sub(1, Ordering::Release);
    // SAFETY: `addr` was just removed once from `GROWABLE_REGISTRY`, so this thread uniquely owns
    // the allocation starting at `ptr - HEADER_SIZE` with capacity `hdr.cap`.
    unsafe {
        let base = ptr.cast::<u8>().sub(HEADER_SIZE);
        let cap = (*base.cast::<GrowableHeader>()).cap;
        if let Some(layout) = buffer_layout(cap) {
            dealloc(base, layout);
        }
    }
    true
}

/// Appends `rhs` onto `acc` in amortized `O(|rhs|)` time using geometric capacity growth.
///
/// - When `is_owned == 0` (e.g. `acc` points into `.rodata` or a borrowed parameter) or `acc` is
///   null, `acc` is never freed or mutated; a new growable buffer containing `acc + rhs` is returned.
/// - When `is_owned != 0`, ownership of `acc` (whether a standard `CString` or an existing
///   growable buffer) is consumed and the returned pointer is always an owned string releasable by
///   [`crate::hr_str_free`].
/// - Self-append (`rhs == acc`, e.g. `s ~> s o_o s`) is handled safely without dangling reads.
///
/// # Safety
/// `acc` and `rhs` must each be null or point to valid NUL-terminated C strings. If `is_owned != 0`
/// and `acc` is non-null, `acc` must be uniquely owned and allocated by `hr-runtime`.
#[no_mangle]
pub unsafe extern "C" fn hr_str_append_owned(
    acc: *mut c_char,
    is_owned: i64,
    rhs: *const c_char,
) -> *mut c_char {
    let acc_addr = acc as usize;
    let is_self_append = !acc.is_null() && ptr::eq(rhs, acc.cast_const());

    // Fast path: `acc` is already an owned growable string buffer (`O(1)` length & in-place write).
    let acc_status = if is_owned != 0 && !acc.is_null() {
        lookup_registered_growable(acc_addr)
    } else {
        RegisteredGrowable::NotRegistered
    };
    if acc_status != RegisteredGrowable::NotRegistered {
        // SAFETY: `acc` is a uniquely owned live growable string buffer.
        unsafe {
            let mut base = acc.cast::<u8>().sub(HEADER_SIZE);
            let old_len = (*base.cast::<GrowableHeader>()).len;
            let old_cap = (*base.cast::<GrowableHeader>()).cap;
            let rhs_len = if is_self_append {
                old_len
            } else if rhs.is_null() {
                0
            } else {
                CStr::from_ptr(rhs).to_bytes().len()
            };
            if rhs_len == 0 {
                return acc;
            }
            let Some(new_len) = old_len.checked_add(rhs_len) else {
                eprintln!("[HR-Runtime] hr_str_append_owned length overflow");
                return acc;
            };
            let Some(needed) = new_len.checked_add(1) else {
                eprintln!("[HR-Runtime] hr_str_append_owned NUL length overflow");
                return acc;
            };
            let mut data = acc.cast::<u8>();
            if needed > old_cap {
                let new_cap = needed.max(old_cap.saturating_mul(2)).max(MIN_GROWABLE_CAP);
                let (Some(old_layout), Some(new_layout)) =
                    (buffer_layout(old_cap), buffer_layout(new_cap))
                else {
                    eprintln!(
                        "[HR-Runtime] hr_str_append_owned invalid growth layout (cap={new_cap})"
                    );
                    return acc;
                };
                // Remove old address BEFORE `realloc` so another thread reusing `acc_addr`
                // cannot race with our post-realloc removal.
                let tid = current_tid();
                let prev_owner = {
                    let mut guard = shard_for(acc_addr)
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    guard.remove(&acc_addr)
                };
                if prev_owner == Some(tid) {
                    clear_hot_if_matches(acc_addr);
                    tls_remove_growable(acc_addr);
                } else {
                    CROSS_THREAD_FREE_EPOCH.fetch_add(1, Ordering::AcqRel);
                }
                let grown = realloc(base, old_layout, new_layout.size());
                if grown.is_null() {
                    if let Some(owner) = prev_owner {
                        let mut guard = shard_for(acc_addr)
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        guard.insert(acc_addr, owner);
                        if owner == tid {
                            tls_insert_growable(acc_addr);
                        }
                    }
                    eprintln!(
                        "[HR-Runtime] hr_str_append_owned OOM growing buffer to {} bytes",
                        new_layout.size()
                    );
                    return acc;
                }
                base = grown;
                (*base.cast::<GrowableHeader>()).cap = new_cap;
                data = base.add(HEADER_SIZE);
                let new_addr = data as usize;
                {
                    let mut guard = shard_for(new_addr)
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    guard.insert(new_addr, tid);
                }
                if new_addr != acc_addr {
                    bloom_insert(new_addr);
                    bloom_remove(acc_addr);
                }
                tls_insert_growable(new_addr);
                set_hot_growable(new_addr);
            } else {
                match acc_status {
                    RegisteredGrowable::Hot => {}
                    RegisteredGrowable::TlsOwned => {
                        set_hot_growable(acc_addr);
                    }
                    RegisteredGrowable::CrossThread => {
                        let tid = current_tid();
                        let prev_owner = {
                            let mut guard = crate::lock_recover(shard_for(acc_addr));
                            guard.insert(acc_addr, tid)
                        };
                        if prev_owner != Some(tid) {
                            CROSS_THREAD_FREE_EPOCH.fetch_add(1, Ordering::AcqRel);
                        }
                        tls_insert_growable(acc_addr);
                        set_hot_growable(acc_addr);
                    }
                    RegisteredGrowable::NotRegistered => unreachable!(),
                }
            }
            let src = if is_self_append {
                data as *const u8
            } else {
                rhs.cast::<u8>()
            };
            ptr::copy_nonoverlapping(src, data.add(old_len), rhs_len);
            *data.add(new_len) = 0;
            (*base.cast::<GrowableHeader>()).len = new_len;
            return data.cast::<c_char>();
        }
    }

    // Initial promotion path: `acc` is null, borrowed `.rodata`, or a first-time `CString`.
    let acc_bytes: &[u8] = if acc.is_null() {
        &[]
    } else {
        // SAFETY: Caller guarantees `acc` is a valid NUL-terminated C string.
        unsafe { CStr::from_ptr(acc) }.to_bytes()
    };
    let rhs_bytes: &[u8] = if is_self_append {
        acc_bytes
    } else if rhs.is_null() {
        &[]
    } else {
        // SAFETY: Caller guarantees `rhs` is a valid NUL-terminated C string.
        unsafe { CStr::from_ptr(rhs) }.to_bytes()
    };

    if rhs_bytes.is_empty() {
        if is_owned != 0 && !acc.is_null() {
            return acc;
        }
        if acc.is_null() {
            // SAFETY: Empty slice contains no NUL bytes.
            return unsafe { crate::bytes_to_c_string_unchecked(b"") };
        }
        // SAFETY: `acc` is non-null and valid.
        return unsafe { hr_str_dup(acc) };
    }

    let Some(new_len) = acc_bytes.len().checked_add(rhs_bytes.len()) else {
        eprintln!("[HR-Runtime] hr_str_append_owned initial length overflow");
        return fallback_owned_acc(acc, is_owned);
    };
    let Some(needed) = new_len.checked_add(1) else {
        eprintln!("[HR-Runtime] hr_str_append_owned initial NUL length overflow");
        return fallback_owned_acc(acc, is_owned);
    };
    let cap = match needed.checked_next_power_of_two() {
        Some(pow2) => pow2,
        None => needed,
    }
    .max(MIN_GROWABLE_CAP);
    let Some(layout) = buffer_layout(cap) else {
        return fallback_owned_acc(acc, is_owned);
    };

    // SAFETY: `layout` has non-zero size (`>= HEADER_SIZE + 64`) and valid alignment.
    let base = unsafe { alloc(layout) };
    if base.is_null() {
        eprintln!(
            "[HR-Runtime] hr_str_append_owned OOM allocating {} bytes",
            layout.size()
        );
        return fallback_owned_acc(acc, is_owned);
    }
    let data = unsafe {
        *base.cast::<GrowableHeader>() = GrowableHeader { len: new_len, cap };
        let dst = base.add(HEADER_SIZE);
        if !acc_bytes.is_empty() {
            ptr::copy_nonoverlapping(acc_bytes.as_ptr(), dst, acc_bytes.len());
        }
        ptr::copy_nonoverlapping(
            rhs_bytes.as_ptr(),
            dst.add(acc_bytes.len()),
            rhs_bytes.len(),
        );
        *dst.add(new_len) = 0;
        dst
    };

    if is_owned != 0 && !acc.is_null() {
        // SAFETY: `acc` was an owned `CString` (not in `GROWABLE_REGISTRY`) and both slices have
        // already been copied into `data`.
        unsafe { drop(std::ffi::CString::from_raw(acc)) };
    }

    let new_addr = data as usize;
    let tid = current_tid();
    {
        let mut guard = shard_for(new_addr)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.insert(new_addr, tid);
    }
    bloom_insert(new_addr);
    LIVE_GROWABLE_COUNT.fetch_add(1, Ordering::Release);
    tls_insert_growable(new_addr);
    set_hot_growable(new_addr);
    data.cast::<c_char>()
}

#[cold]
unsafe fn fallback_owned_acc(acc: *mut c_char, is_owned: i64) -> *mut c_char {
    if is_owned != 0 && !acc.is_null() {
        return acc;
    }
    if acc.is_null() {
        return std::ptr::null_mut();
    }
    unsafe { hr_str_dup(acc) }
}

/// Convert a string representation to a 64-bit IEEE-754 float (returning `0.0` on invalid input).
///
/// # Safety
/// `s` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_str_to_float(s: *const c_char) -> f64 {
    if s.is_null() {
        return 0.0;
    }
    let text = unsafe { from_c_str(s) };
    match text.trim().parse::<f64>() {
        Ok(v) => v,
        Err(err) => {
            eprintln!("[HR-Runtime] hr_str_to_float parse error for '{text}': {err}");
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CString;

    use super::*;
    use crate::{hr_str_free, hr_str_len, hr_str_to_int};

    #[test]
    fn test_growable_append_rodata_self_and_50k_loop() {
        let seed = c"seed:";
        let chunk = c"ab";
        unsafe {
            // Borrowed `.rodata` seed (`is_owned = 0`) is never freed.
            let mut acc = hr_str_append_owned(seed.as_ptr().cast_mut(), 0, chunk.as_ptr());
            for _ in 1..50_000 {
                acc = hr_str_append_owned(acc, 1, chunk.as_ptr());
            }
            assert_eq!(hr_str_len(acc), 100_005);
            assert_eq!(hr_str_is_growable(acc), 1);
            // Ordinary CStrings skip the global mutex while growable strings are live.
            let plain = CString::new("ordinary-cstr").expect("cstr").into_raw();
            assert_eq!(hr_str_is_growable(plain), 0);
            assert_eq!(hr_str_len(plain), 13);
            hr_str_free(plain);
            let s = from_c_str(acc);
            assert!(s.starts_with("seed:abab"));
            assert!(s.ends_with("abab"));
            hr_str_free(acc);
            assert_eq!(hr_str_is_growable(acc), 0);

            // Self-append across multiple reallocations (`s ~> s o_o s`).
            let init = CString::new("xyz").expect("cstr").into_raw();
            let mut doubled = init;
            for _ in 0..8 {
                doubled = hr_str_append_owned(doubled, 1, doubled);
            }
            assert_eq!(hr_str_len(doubled), 3 * 256);
            assert_eq!(from_c_str(doubled), "xyz".repeat(256));

            // Cross-thread free works cleanly.
            let addr = doubled as usize;
            std::thread::spawn(move || {
                hr_str_free(addr as *mut c_char);
            })
            .join()
            .expect("join free thread");

            // Numeric parsing helpers.
            assert_eq!(hr_str_to_int(c" -42 ".as_ptr()), -42);
            assert_eq!(hr_str_to_int(c"not_num".as_ptr()), 0);
            assert!((hr_str_to_float(c" 3.25 ".as_ptr()) - 3.25).abs() < 1e-12);
            assert!((hr_str_to_float(c"-0.5".as_ptr()) + 0.5).abs() < 1e-12);
            assert_eq!(hr_str_to_float(c"bogus".as_ptr()), 0.0);
        }
    }
}
