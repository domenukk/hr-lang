//! Zero-lock thread-local generational slab for HR-Lang `[d-_-b]` integer arrays.
//!
//! Handle bit layout (63-bit positive `i64`, disjoint from negative closures, `HOOKUP_NEXT_ID`,
//! `NEXT_ID`, and user-space virtual addresses):
//! - Bit `63`: `0` (always non-negative)
//! - Bits `[62..55]` (`8` bits): `SLAB_TAG_BYTE` (`0x5A`)
//! - Bits `[54..40]` (`15` bits): `owner_tid` (`1..=MAX_OWNER_TID`)
//! - Bits `[39..20]` (`20` bits): monotonic `gen` (`1..=MAX_SLOT_GEN`; slots retire at `MAX_SLOT_GEN`)
//! - Bits `[19..0]` (`20` bits): `slot_idx` (`0..MAX_SLAB_SLOTS`)
//!
//! Thread-safety & reentrancy invariants:
//! - `RefCell` borrows are strictly leaf-scoped and NEVER held across `hr_oob_panic`,
//!   user closures (`array_map`/`array_filter`), I/O, or global `REGISTRY` locks.
//! - `hr_thread_will_spawn()` flushes all live TLS slots on the calling thread into the
//!   sharded global `REGISTRY` under their exact existing `i64` handle IDs and increments
//!   `ACTIVE_SPAWNED_THREADS` so concurrent `side_quest` / `thread::spawn` threads use the
//!   mutex-guarded global `REGISTRY` with zero data races.

use std::{
    cell::RefCell,
    ptr::NonNull,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

use crate::{
    handles::{
        clone_boxed_elem_slice, free_boxed_elem_slice, lock_shard, register,
        register_fast_slab_cleanup, ManagedIntArray, NativeObject,
    },
    HrIntSlice, HrTaggedResult,
};

const SLAB_SLOT_BITS: u32 = 20;
const SLAB_GEN_BITS: u32 = 20;
const SLAB_TID_BITS: u32 = 15;

const SLAB_GEN_SHIFT: u32 = SLAB_SLOT_BITS;
const SLAB_TID_SHIFT: u32 = SLAB_SLOT_BITS + SLAB_GEN_BITS;
const SLAB_TAG_SHIFT: u32 = SLAB_TID_SHIFT + SLAB_TID_BITS;

const SLAB_SLOT_MASK: u64 = (1u64 << SLAB_SLOT_BITS) - 1;
const SLAB_GEN_MASK: u64 = (1u64 << SLAB_GEN_BITS) - 1;
const SLAB_TID_MASK: u64 = (1u64 << SLAB_TID_BITS) - 1;

const SLAB_TAG_BYTE: u64 = 0x5A;
/// Masks sign bit 63 together with tag bits `[62..55]` in a single bitwise AND.
const SLAB_SIGN_AND_TAG_MASK: u64 = 0x1FFu64 << SLAB_TAG_SHIFT;
const SLAB_TAG_PATTERN: u64 = SLAB_TAG_BYTE << SLAB_TAG_SHIFT;

const MAX_SLAB_SLOTS: usize = 1usize << SLAB_SLOT_BITS;
const MAX_SLOT_GEN: u32 = SLAB_GEN_MASK as u32;
const MAX_OWNER_TID: usize = SLAB_TID_MASK as usize;

/// Recycled `Vec<i64>` buffer capacity bounds (inclusive).
const MIN_RECYCLE_CAP: usize = 16;
const MAX_RECYCLE_CAP: usize = 65_536;
const MAX_RECYCLED_BUFS: usize = 128;
const MAX_RECYCLED_ELEMS_TOTAL: usize = 524_288;

/// High bit of `ACTIVE_SPAWNED_THREADS` reserved as a sticky flag for detached `thread::spawn`.
const DETACHED_STICKY_BIT: usize = 1usize << (usize::BITS - 1);
const ACTIVE_COUNT_MASK: usize = !DETACHED_STICKY_BIT;
const COUNT_SATURATE_THRESHOLD: usize = ACTIVE_COUNT_MASK >> 1;

static NEXT_OWNER_TID: AtomicUsize = AtomicUsize::new(1);
static ACTIVE_SPAWNED_THREADS: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy)]
struct RecycledBuf {
    ptr: *mut i64,
    cap: usize,
}

/// A single generational slot in a thread's fast integer-array slab.
///
/// When `live` is `true`, `(ptr, len, cap)` holds the raw decomposition of a valid `Vec<i64>`
/// (`ptr` is always non-null — `NonNull::dangling()` when `cap == 0`).
/// `#[repr(C)]` fixes `(ptr, len, cap)` at offsets `(0, 8, 16)` on 64-bit targets for
/// loop-hoisted inline `yeet` fast paths (`hr_int_array_slot_ptr`).
#[repr(C)]
struct FastIntSlot {
    ptr: *mut i64,
    len: usize,
    cap: usize,
    gen: u32,
    boxed_elem_size: u32,
    live: bool,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    assert!(std::mem::offset_of!(FastIntSlot, ptr) == 0);
    assert!(std::mem::offset_of!(FastIntSlot, len) == 8);
    assert!(std::mem::offset_of!(FastIntSlot, cap) == 16);
};

impl FastIntSlot {
    #[inline(always)]
    fn take_managed(&mut self) -> ManagedIntArray {
        let ptr = std::mem::replace(&mut self.ptr, NonNull::<i64>::dangling().as_ptr());
        let len = std::mem::replace(&mut self.len, 0);
        let cap = std::mem::replace(&mut self.cap, 0);
        let boxed_elem_size = std::mem::replace(&mut self.boxed_elem_size, 0);
        self.live = false;
        let elems = if cap == 0 {
            Vec::new()
        } else {
            // SAFETY: `(ptr, len, cap)` came directly from a valid `Vec<i64>` owned by this slot.
            unsafe { Vec::from_raw_parts(ptr, len, cap) }
        };
        ManagedIntArray::new_boxed(elems, boxed_elem_size)
    }

    #[inline(always)]
    fn set_from_vec(&mut self, v: Vec<i64>) {
        let mut md = std::mem::ManuallyDrop::new(v);
        self.ptr = md.as_mut_ptr();
        self.len = md.len();
        self.cap = md.capacity();
        self.live = true;
    }

    #[inline(never)]
    #[cold]
    fn push_slow(
        &mut self,
        value: i64,
        recycle_pool: &mut Vec<RecycledBuf>,
        cached_elems: &mut usize,
    ) {
        if self.cap == 0 {
            if let Some(buf) = recycle_pool.pop() {
                *cached_elems = cached_elems.saturating_sub(buf.cap);
                // SAFETY: `buf.cap >= MIN_RECYCLE_CAP >= 1` and `buf.ptr` is uniquely owned.
                unsafe {
                    *buf.ptr = value;
                }
                self.ptr = buf.ptr;
                self.len = 1;
                self.cap = buf.cap;
                return;
            }
            let mut v = Vec::with_capacity(MIN_RECYCLE_CAP);
            v.push(value);
            self.set_from_vec(v);
            return;
        }
        // SAFETY: `self.cap > 0` and `(ptr, len, cap)` came from a live `Vec<i64>`.
        let mut v = unsafe { Vec::from_raw_parts(self.ptr, self.len, self.cap) };
        let new_min_cap = self.cap.saturating_mul(2).max(MIN_RECYCLE_CAP);
        let additional = new_min_cap.saturating_sub(self.len).max(1);
        v.reserve(additional);
        v.push(value);
        self.set_from_vec(v);
    }
}

struct ThreadIntSlab {
    owner_tid: u16,
    slots: Vec<FastIntSlot>,
    free_slots: Vec<u32>,
    recycle_pool: Vec<RecycledBuf>,
    recycled_elems: usize,
}

impl ThreadIntSlab {
    fn new() -> Self {
        let mut cur = NEXT_OWNER_TID.load(Ordering::Relaxed);
        let owner_tid = loop {
            if cur > MAX_OWNER_TID {
                break 0u16;
            }
            match NEXT_OWNER_TID.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break cur as u16,
                Err(actual) => cur = actual,
            }
        };
        register_fast_slab_cleanup(cleanup_current_thread);
        Self {
            owner_tid,
            slots: Vec::with_capacity(64),
            free_slots: Vec::with_capacity(64),
            recycle_pool: Vec::with_capacity(32),
            recycled_elems: 0,
        }
    }

    #[inline(always)]
    fn encode_handle(&self, slot_idx: u32, gen: u32) -> i64 {
        let bits = SLAB_TAG_PATTERN
            | ((self.owner_tid as u64) << SLAB_TID_SHIFT)
            | ((gen as u64) << SLAB_GEN_SHIFT)
            | (slot_idx as u64);
        bits as i64
    }

    #[inline(always)]
    fn get_live(&self, slot_idx: usize, gen: u32) -> Option<&FastIntSlot> {
        let slot = self.slots.get(slot_idx)?;
        if slot.live && slot.gen == gen {
            Some(slot)
        } else {
            None
        }
    }

    #[inline(always)]
    fn get_live_mut(&mut self, slot_idx: usize, gen: u32) -> Option<&mut FastIntSlot> {
        let slot = self.slots.get_mut(slot_idx)?;
        if slot.live && slot.gen == gen {
            Some(slot)
        } else {
            None
        }
    }

    #[inline(always)]
    fn alloc_raw(
        &mut self,
        ptr: *mut i64,
        len: usize,
        cap: usize,
        boxed_elem_size: u32,
    ) -> Option<i64> {
        if self.owner_tid == 0 {
            return None;
        }
        if let Some(slot_idx) = self.free_slots.pop() {
            let slot = &mut self.slots[slot_idx as usize];
            slot.ptr = ptr;
            slot.len = len;
            slot.cap = cap;
            slot.boxed_elem_size = boxed_elem_size;
            slot.live = true;
            let slot_gen = slot.gen;
            return Some(self.encode_handle(slot_idx, slot_gen));
        }
        let idx = self.slots.len();
        if idx >= MAX_SLAB_SLOTS {
            return None;
        }
        let init_gen = 1u32;
        self.slots.push(FastIntSlot {
            ptr,
            len,
            cap,
            gen: init_gen,
            boxed_elem_size,
            live: true,
        });
        Some(self.encode_handle(idx as u32, init_gen))
    }

    #[inline(always)]
    fn alloc_empty_with_box(&mut self, boxed_elem_size: u32) -> Option<i64> {
        if self.owner_tid == 0 {
            return None;
        }
        if let Some(buf) = self.recycle_pool.pop() {
            self.recycled_elems = self.recycled_elems.saturating_sub(buf.cap);
            if let Some(h) = self.alloc_raw(buf.ptr, 0, buf.cap, boxed_elem_size) {
                return Some(h);
            }
            // Slot table full: release popped buffer cleanly.
            // SAFETY: `buf` is a uniquely owned buffer with `len == 0` and capacity `buf.cap`.
            unsafe {
                drop(Vec::from_raw_parts(buf.ptr, 0, buf.cap));
            }
            return None;
        }
        self.alloc_raw(NonNull::<i64>::dangling().as_ptr(), 0, 0, boxed_elem_size)
    }

    #[inline]
    fn alloc_from_slice_with_box(&mut self, elems: &[i64], boxed_elem_size: u32) -> Option<i64> {
        if self.owner_tid == 0 {
            return None;
        }
        let n = elems.len();
        if n == 0 {
            return self.alloc_empty_with_box(boxed_elem_size);
        }
        if let Some(buf) = self.recycle_pool.pop_if(|last| last.cap >= n) {
            self.recycled_elems = self.recycled_elems.saturating_sub(buf.cap);
            // SAFETY: `buf.cap >= n`, `buf.ptr` is uniquely owned and non-overlapping with `elems`.
            unsafe {
                std::ptr::copy_nonoverlapping(elems.as_ptr(), buf.ptr, n);
            }
            if let Some(h) = self.alloc_raw(buf.ptr, n, buf.cap, boxed_elem_size) {
                return Some(h);
            }
            // SAFETY: `buf.ptr` came from a `Vec<i64>` of capacity `buf.cap`; `i64` is `Copy`.
            unsafe {
                drop(Vec::from_raw_parts(buf.ptr, 0, buf.cap));
            }
            return None;
        }
        let alloc_cap = n.max(MIN_RECYCLE_CAP);
        let mut v = Vec::with_capacity(alloc_cap);
        v.extend_from_slice(elems);
        let mut md = std::mem::ManuallyDrop::new(v);
        let ptr = md.as_mut_ptr();
        let len = md.len();
        let cap = md.capacity();
        if let Some(h) = self.alloc_raw(ptr, len, cap, boxed_elem_size) {
            Some(h)
        } else {
            // SAFETY: Reclaim `md` when slab is at `MAX_SLAB_SLOTS`.
            unsafe {
                drop(Vec::from_raw_parts(ptr, len, cap));
            }
            None
        }
    }

    #[inline]
    fn alloc_from_vec_with_box(
        &mut self,
        v: Vec<i64>,
        boxed_elem_size: u32,
    ) -> Result<i64, Vec<i64>> {
        if self.owner_tid == 0 || (self.free_slots.is_empty() && self.slots.len() >= MAX_SLAB_SLOTS)
        {
            return Err(v);
        }
        let mut md = std::mem::ManuallyDrop::new(v);
        let ptr = md.as_mut_ptr();
        let len = md.len();
        let cap = md.capacity();
        match self.alloc_raw(ptr, len, cap, boxed_elem_size) {
            Some(h) => Ok(h),
            None => {
                // SAFETY: Reconstruct untouched `Vec<i64>`.
                Err(unsafe { Vec::from_raw_parts(ptr, len, cap) })
            }
        }
    }

    /// Retires or recycles `slot_idx` after its buffer has been released or moved out.
    #[inline(always)]
    fn advance_gen_and_retire_or_reuse(&mut self, slot_idx: usize) {
        let slot = &mut self.slots[slot_idx];
        slot.ptr = NonNull::<i64>::dangling().as_ptr();
        slot.len = 0;
        slot.cap = 0;
        slot.boxed_elem_size = 0;
        slot.live = false;
        if slot.gen < MAX_SLOT_GEN {
            slot.gen += 1;
            self.free_slots.push(slot_idx as u32);
        }
        // At `MAX_SLOT_GEN`, `slot.live` stays permanently `false` and `slot_idx` is never
        // pushed to `free_slots`, eliminating generational ABA unconditionally.
    }

    #[inline(always)]
    fn release_buffer(&mut self, ptr: *mut i64, cap: usize) {
        if cap == 0 {
            return;
        }
        if (MIN_RECYCLE_CAP..=MAX_RECYCLE_CAP).contains(&cap)
            && self.recycle_pool.len() < MAX_RECYCLED_BUFS
            && self.recycled_elems.saturating_add(cap) <= MAX_RECYCLED_ELEMS_TOTAL
        {
            self.recycle_pool.push(RecycledBuf { ptr, cap });
            self.recycled_elems += cap;
        } else {
            // SAFETY: `(ptr, 0, cap)` was decomposed from a valid `Vec<i64>` (`i64` has no `Drop`).
            unsafe {
                drop(Vec::from_raw_parts(ptr, 0, cap));
            }
        }
    }

    #[inline(always)]
    fn free_slot(&mut self, slot_idx: usize, gen: u32) -> bool {
        let Some(slot) = self.slots.get(slot_idx) else {
            return false;
        };
        if !slot.live || slot.gen != gen {
            return false;
        }
        let ptr = slot.ptr;
        let len = slot.len;
        let cap = slot.cap;
        let boxed_sz = slot.boxed_elem_size;
        self.advance_gen_and_retire_or_reuse(slot_idx);
        if boxed_sz != 0 && len != 0 {
            // SAFETY: `ptr` is valid for `len` uniquely owned boxed pointers before recycling.
            let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
            free_boxed_elem_slice(slice);
        }
        self.release_buffer(ptr, cap);
        true
    }

    fn take_slot_managed(&mut self, slot_idx: usize, gen: u32) -> Option<ManagedIntArray> {
        let slot = self.slots.get_mut(slot_idx)?;
        if !slot.live || slot.gen != gen {
            return None;
        }
        let arr = slot.take_managed();
        self.advance_gen_and_retire_or_reuse(slot_idx);
        Some(arr)
    }

    fn drain_all_live(&mut self) -> Vec<(i64, ManagedIntArray)> {
        let mut drained = Vec::new();
        for idx in 0..self.slots.len() {
            if self.slots[idx].live {
                let gen = self.slots[idx].gen;
                let handle = self.encode_handle(idx as u32, gen);
                let arr = self.slots[idx].take_managed();
                self.advance_gen_and_retire_or_reuse(idx);
                drained.push((handle, arr));
            }
        }
        drained
    }

    fn clear_all_live(&mut self) {
        for idx in 0..self.slots.len() {
            if self.slots[idx].live {
                let ptr = self.slots[idx].ptr;
                let len = self.slots[idx].len;
                let cap = self.slots[idx].cap;
                let boxed_sz = self.slots[idx].boxed_elem_size;
                self.advance_gen_and_retire_or_reuse(idx);
                if boxed_sz != 0 && len != 0 {
                    // SAFETY: `ptr` is valid for `len` boxed pointers.
                    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
                    free_boxed_elem_slice(slice);
                }
                self.release_buffer(ptr, cap);
            }
        }
    }
}

impl Drop for ThreadIntSlab {
    fn drop(&mut self) {
        for slot in &mut self.slots {
            if slot.live {
                if slot.boxed_elem_size != 0 && slot.len != 0 {
                    // SAFETY: `slot.ptr` holds `slot.len` live boxed pointers.
                    let slice = unsafe { std::slice::from_raw_parts(slot.ptr, slot.len) };
                    free_boxed_elem_slice(slice);
                }
                if slot.cap > 0 {
                    // SAFETY: Reclaim live `Vec<i64>` allocation on thread exit.
                    unsafe {
                        drop(Vec::from_raw_parts(slot.ptr, 0, slot.cap));
                    }
                }
                slot.live = false;
                slot.len = 0;
                slot.cap = 0;
                slot.boxed_elem_size = 0;
            }
        }
        for buf in self.recycle_pool.drain(..) {
            // SAFETY: Reclaim cached `Vec<i64>` buffer on thread exit.
            unsafe {
                drop(Vec::from_raw_parts(buf.ptr, 0, buf.cap));
            }
        }
        self.recycled_elems = 0;
    }
}

thread_local! {
    static TLS_INT_SLAB: RefCell<ThreadIntSlab> = RefCell::new(ThreadIntSlab::new());
}

#[derive(Clone, Copy)]
struct DecodedSlabHandle {
    owner_tid: u16,
    gen: u32,
    slot_idx: usize,
}

#[inline(always)]
fn decode_slab_handle(handle: i64) -> Option<DecodedSlabHandle> {
    let raw = handle as u64;
    if (raw & SLAB_SIGN_AND_TAG_MASK) != SLAB_TAG_PATTERN {
        return None;
    }
    Some(DecodedSlabHandle {
        owner_tid: ((raw >> SLAB_TID_SHIFT) & SLAB_TID_MASK) as u16,
        gen: ((raw >> SLAB_GEN_SHIFT) & SLAB_GEN_MASK) as u32,
        slot_idx: (raw & SLAB_SLOT_MASK) as usize,
    })
}

/// Returns `true` when no spawned OS threads are concurrently active in the runtime.
#[inline(always)]
pub(crate) fn tls_alloc_enabled() -> bool {
    ACTIVE_SPAWNED_THREADS.load(Ordering::Relaxed) == 0
}

/// Outcome of a fast TLS indexed load (returned after dropping all `RefCell` borrows).
pub(crate) enum FastGetOutcome {
    Hit(i64),
    OutOfBounds { len: i64 },
    Miss,
}

/// Outcome of a fast TLS indexed store (returned after dropping all `RefCell` borrows).
pub(crate) enum FastSetOutcome {
    Done,
    OutOfBounds { len: i64 },
    Miss,
}

/// Outcome of inspecting a TLS integer array for empty-to-string promotion.
pub(crate) enum EmptyTakeOutcome {
    /// Handle was an empty live TLS `IntArray`; it has been removed from TLS so the caller can
    /// insert a `MutableStringArray` under the exact same `handle` ID.
    TakenEmpty,
    /// Handle is a non-empty live TLS `IntArray`; string mutation is a no-op.
    LiveNonEmpty,
    /// Handle is not in the calling thread's TLS slab; check global `REGISTRY`.
    Miss,
}

#[inline(always)]
fn with_tls_slab<R>(f: impl FnOnce(&RefCell<ThreadIntSlab>) -> R) -> Option<R> {
    match TLS_INT_SLAB.try_with(f) {
        Ok(val) => Some(val),
        Err(access_err) => {
            debug_assert!(!access_err.to_string().is_empty());
            None
        }
    }
}

/// Allocates a new empty integer array (in TLS slab when single-threaded, else `REGISTRY`).
#[inline]
pub(crate) fn alloc_empty_int_array() -> i64 {
    alloc_empty_boxed_array(0)
}

/// Allocates a new empty integer/boxed array (`boxed_elem_size == 0` for plain scalars).
#[inline]
pub(crate) fn alloc_empty_boxed_array(boxed_elem_size: u32) -> i64 {
    if tls_alloc_enabled() {
        if let Some(Some(h)) =
            with_tls_slab(|cell| cell.borrow_mut().alloc_empty_with_box(boxed_elem_size))
        {
            return h;
        }
    }
    register(NativeObject::IntArray(Mutex::new(
        ManagedIntArray::new_boxed(Vec::new(), boxed_elem_size),
    )))
}

/// Allocates a new integer array initialized from `elems`.
#[inline]
pub(crate) fn alloc_int_array_from_slice(elems: &[i64]) -> i64 {
    alloc_boxed_array_from_slice(elems, 0)
}

/// Allocates a new integer/boxed array initialized from `elems`.
#[inline]
pub(crate) fn alloc_boxed_array_from_slice(elems: &[i64], boxed_elem_size: u32) -> i64 {
    if tls_alloc_enabled() {
        if let Some(Some(h)) = with_tls_slab(|cell| {
            cell.borrow_mut()
                .alloc_from_slice_with_box(elems, boxed_elem_size)
        }) {
            return h;
        }
    }
    register(NativeObject::IntArray(Mutex::new(
        ManagedIntArray::new_boxed(elems.to_vec(), boxed_elem_size),
    )))
}

/// Allocates a new integer array taking ownership of an existing `Vec<i64>`.
#[inline]
pub(crate) fn alloc_int_array_from_vec(vec: Vec<i64>) -> i64 {
    alloc_boxed_array_from_vec(vec, 0)
}

/// Allocates a new integer/boxed array taking ownership of an existing `Vec<i64>`.
#[inline]
pub(crate) fn alloc_boxed_array_from_vec(vec: Vec<i64>, boxed_elem_size: u32) -> i64 {
    if !tls_alloc_enabled() {
        return register(NativeObject::IntArray(Mutex::new(
            ManagedIntArray::new_boxed(vec, boxed_elem_size),
        )));
    }
    let mut holder = Some(vec);
    if let Some(Some(h)) = with_tls_slab(|cell| {
        let v = holder.take().expect("vec present");
        match cell
            .borrow_mut()
            .alloc_from_vec_with_box(v, boxed_elem_size)
        {
            Ok(h) => Some(h),
            Err(returned) => {
                holder = Some(returned);
                None
            }
        }
    }) {
        return h;
    }
    register(NativeObject::IntArray(Mutex::new(
        ManagedIntArray::new_boxed(holder.expect("vec restored on fallback"), boxed_elem_size),
    )))
}

/// Returns a direct `{ ptr, len }` view for a live TLS `IntArray` owned by the current thread,
/// or `{ null, 0 }` for shared, promoted, foreign-thread, non-int, or invalid handles.
#[inline]
pub(crate) fn try_int_array_slice(handle: i64) -> HrIntSlice {
    let empty = HrIntSlice {
        ptr: std::ptr::null_mut(),
        len: 0,
    };
    let Some(dec) = decode_slab_handle(handle) else {
        return empty;
    };
    let Some(slice) = with_tls_slab(|cell| {
        let slab = cell.borrow();
        if slab.owner_tid != dec.owner_tid {
            return HrIntSlice {
                ptr: std::ptr::null_mut(),
                len: 0,
            };
        }
        match slab.get_live(dec.slot_idx, dec.gen) {
            Some(slot) => HrIntSlice {
                ptr: slot.ptr,
                len: slot.len as i64,
            },
            None => HrIntSlice {
                ptr: std::ptr::null_mut(),
                len: 0,
            },
        }
    }) else {
        return empty;
    };
    slice
}

/// Return a raw mutable pointer to the `#[repr(C)]` `(ptr, len, cap)` prefix of a live unboxed
/// TLS integer-array slot, or null when the handle is promoted, boxed, cross-thread, or invalid.
///
/// The caller must NOT hold the returned pointer across any operation that can allocate a new TLS
/// slab slot or spawn threads, and must flush `len` before invoking `hr_array_push_int` on growth.
pub(crate) fn try_int_array_slot_ptr(handle: i64) -> *mut u8 {
    let Some(dec) = decode_slab_handle(handle) else {
        return std::ptr::null_mut();
    };
    let Some(ptr) = with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return std::ptr::null_mut();
        }
        match slab.slots.get_mut(dec.slot_idx) {
            Some(slot) if slot.live && slot.gen == dec.gen && slot.boxed_elem_size == 0 => {
                std::ptr::from_mut(slot).cast::<u8>()
            }
            _ => std::ptr::null_mut(),
        }
    }) else {
        return std::ptr::null_mut();
    };
    ptr
}

#[inline]
pub(crate) fn try_len(handle: i64) -> Option<i64> {
    let dec = decode_slab_handle(handle)?;
    with_tls_slab(|cell| {
        let slab = cell.borrow();
        if slab.owner_tid != dec.owner_tid {
            return None;
        }
        slab.get_live(dec.slot_idx, dec.gen).map(|s| s.len as i64)
    })
    .flatten()
}

#[inline]
pub(crate) fn is_live_tls_int_array(handle: i64) -> bool {
    try_len(handle).is_some()
}

#[inline]
pub(crate) fn try_get_int(handle: i64, index: i64) -> FastGetOutcome {
    let Some(dec) = decode_slab_handle(handle) else {
        return FastGetOutcome::Miss;
    };
    let Some(outcome) = with_tls_slab(|cell| {
        let slab = cell.borrow();
        if slab.owner_tid != dec.owner_tid {
            return FastGetOutcome::Miss;
        }
        let Some(slot) = slab.get_live(dec.slot_idx, dec.gen) else {
            return FastGetOutcome::Miss;
        };
        let idx_u = index as usize;
        if index >= 0 && idx_u < slot.len {
            // SAFETY: `0 <= idx_u < slot.len <= slot.cap`.
            FastGetOutcome::Hit(unsafe { *slot.ptr.add(idx_u) })
        } else {
            FastGetOutcome::OutOfBounds {
                len: slot.len as i64,
            }
        }
    }) else {
        return FastGetOutcome::Miss;
    };
    outcome
}

#[inline]
pub(crate) fn try_set_int(handle: i64, index: i64, value: i64) -> FastSetOutcome {
    let Some(dec) = decode_slab_handle(handle) else {
        return FastSetOutcome::Miss;
    };
    let Some(outcome) = with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return FastSetOutcome::Miss;
        }
        let Some(slot) = slab.get_live_mut(dec.slot_idx, dec.gen) else {
            return FastSetOutcome::Miss;
        };
        let idx_u = index as usize;
        if index >= 0 && idx_u < slot.len {
            // SAFETY: `0 <= idx_u < slot.len <= slot.cap`.
            let old = unsafe {
                let p = slot.ptr.add(idx_u);
                let prev = *p;
                *p = value;
                prev
            };
            if slot.boxed_elem_size != 0 && old != 0 && old != value {
                free_boxed_elem_slice(&[old]);
            }
            FastSetOutcome::Done
        } else {
            FastSetOutcome::OutOfBounds {
                len: slot.len as i64,
            }
        }
    }) else {
        return FastSetOutcome::Miss;
    };
    outcome
}

#[inline]
pub(crate) fn try_push_int(handle: i64, value: i64) -> bool {
    let Some(dec) = decode_slab_handle(handle) else {
        return false;
    };
    with_tls_slab(|cell| {
        let slab = &mut *cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return false;
        }
        let Some(slot) = slab.slots.get_mut(dec.slot_idx) else {
            return false;
        };
        if !slot.live || slot.gen != dec.gen {
            return false;
        }
        if slot.len < slot.cap {
            // SAFETY: `slot.len < slot.cap` and `slot.ptr` points to uniquely owned buffer.
            unsafe {
                *slot.ptr.add(slot.len) = value;
            }
            slot.len += 1;
        } else {
            slot.push_slow(value, &mut slab.recycle_pool, &mut slab.recycled_elems);
        }
        true
    })
    .is_some_and(|pushed| pushed)
}

#[inline]
pub(crate) fn try_pop_int(handle: i64) -> Option<i64> {
    let dec = decode_slab_handle(handle)?;
    with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return None;
        }
        let slot = slab.get_live_mut(dec.slot_idx, dec.gen)?;
        if slot.len == 0 {
            Some(0)
        } else {
            slot.len -= 1;
            // SAFETY: `slot.len` was `>= 1` and `< slot.cap`.
            Some(unsafe { *slot.ptr.add(slot.len) })
        }
    })
    .flatten()
}

#[inline]
pub(crate) fn try_pop_int_tagged(handle: i64) -> Option<HrTaggedResult> {
    let dec = decode_slab_handle(handle)?;
    with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return None;
        }
        let slot = slab.get_live_mut(dec.slot_idx, dec.gen)?;
        if slot.len == 0 {
            Some(HrTaggedResult { tag: 0, payload: 0 })
        } else {
            slot.len -= 1;
            // SAFETY: `slot.len` was `>= 1` and `< slot.cap`.
            let val = unsafe { *slot.ptr.add(slot.len) };
            Some(HrTaggedResult {
                tag: 1,
                payload: val,
            })
        }
    })
    .flatten()
}

#[inline]
pub(crate) fn try_free(handle: i64) -> bool {
    let Some(dec) = decode_slab_handle(handle) else {
        return false;
    };
    with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return false;
        }
        slab.free_slot(dec.slot_idx, dec.gen)
    })
    .is_some_and(|freed| freed)
}

#[inline]
pub(crate) fn try_clear(handle: i64) -> bool {
    let Some(dec) = decode_slab_handle(handle) else {
        return false;
    };
    with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return false;
        }
        let Some(slot) = slab.get_live_mut(dec.slot_idx, dec.gen) else {
            return false;
        };
        if slot.boxed_elem_size != 0 && slot.len != 0 {
            // SAFETY: `slot.ptr` is valid for `slot.len` boxed pointers.
            let slice = unsafe { std::slice::from_raw_parts(slot.ptr, slot.len) };
            free_boxed_elem_slice(slice);
        }
        slot.len = 0;
        true
    })
    .is_some_and(|cleared| cleared)
}

#[inline]
pub(crate) fn try_reverse(handle: i64) -> bool {
    let Some(dec) = decode_slab_handle(handle) else {
        return false;
    };
    with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return false;
        }
        let Some(slot) = slab.get_live_mut(dec.slot_idx, dec.gen) else {
            return false;
        };
        // SAFETY: `slot.ptr` is valid & non-null for `slot.len` mutable `i64` elements.
        let slice = unsafe { std::slice::from_raw_parts_mut(slot.ptr, slot.len) };
        slice.reverse();
        true
    })
    .is_some_and(|reversed| reversed)
}

#[inline]
pub(crate) fn try_contains(handle: i64, target: i64) -> Option<bool> {
    let dec = decode_slab_handle(handle)?;
    with_tls_slab(|cell| {
        let slab = cell.borrow();
        if slab.owner_tid != dec.owner_tid {
            return None;
        }
        let slot = slab.get_live(dec.slot_idx, dec.gen)?;
        // SAFETY: `slot.ptr` is valid & non-null for `slot.len` `i64` elements.
        let slice = unsafe { std::slice::from_raw_parts(slot.ptr, slot.len) };
        Some(slice.contains(&target))
    })
    .flatten()
}

/// Copies a live TLS `IntArray` into an owned `Vec<i64>` and releases the `RefCell` borrow
/// before returning (safe across panics, stdout I/O, and reentrant user closures).
pub(crate) fn try_snapshot(handle: i64) -> Option<Vec<i64>> {
    try_snapshot_with_box_size(handle).map(|(v, _)| v)
}

/// Copies a live TLS `IntArray` along with its `boxed_elem_size` metadata.
pub(crate) fn try_snapshot_with_box_size(handle: i64) -> Option<(Vec<i64>, u32)> {
    let dec = decode_slab_handle(handle)?;
    with_tls_slab(|cell| {
        let slab = cell.borrow();
        if slab.owner_tid != dec.owner_tid {
            return None;
        }
        let slot = slab.get_live(dec.slot_idx, dec.gen)?;
        // SAFETY: `slot.ptr` is valid & non-null for `slot.len` `i64` elements.
        let slice = unsafe { std::slice::from_raw_parts(slot.ptr, slot.len) };
        Some((slice.to_vec(), slot.boxed_elem_size))
    })
    .flatten()
}

/// Deep-clones a live TLS `IntArray` into a fresh handle without touching global `REGISTRY`.
pub(crate) fn try_clone(handle: i64) -> Option<i64> {
    let dec = decode_slab_handle(handle)?;
    if tls_alloc_enabled() {
        let fast = with_tls_slab(|cell| {
            let mut slab = cell.borrow_mut();
            if slab.owner_tid != dec.owner_tid {
                return None;
            }
            let slot = slab.get_live(dec.slot_idx, dec.gen)?;
            let boxed_sz = slot.boxed_elem_size;
            // SAFETY: Copy (and deep-clone any boxed elements) before mutating `slab`.
            let slice = unsafe { std::slice::from_raw_parts(slot.ptr, slot.len) };
            let copy = clone_boxed_elem_slice(slice, boxed_sz);
            match slab.alloc_from_vec_with_box(copy, boxed_sz) {
                Ok(h) => Some(h),
                Err(v) => Some(register(NativeObject::IntArray(Mutex::new(
                    ManagedIntArray::new_boxed(v, boxed_sz),
                )))),
            }
        })
        .flatten();
        if fast.is_some() {
            return fast;
        }
    }
    let (snapshot, boxed_sz) = try_snapshot_with_box_size(handle)?;
    let cloned = clone_boxed_elem_slice(&snapshot, boxed_sz);
    Some(register(NativeObject::IntArray(Mutex::new(
        ManagedIntArray::new_boxed(cloned, boxed_sz),
    ))))
}

/// Removes an empty live TLS `IntArray` so `push_str` / `set_str` can promote `handle` in-place
/// to a `MutableStringArray` in the global `REGISTRY`.
pub(crate) fn try_take_if_empty(handle: i64) -> EmptyTakeOutcome {
    let Some(dec) = decode_slab_handle(handle) else {
        return EmptyTakeOutcome::Miss;
    };
    let Some(outcome) = with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return EmptyTakeOutcome::Miss;
        }
        let Some(slot) = slab.get_live(dec.slot_idx, dec.gen) else {
            return EmptyTakeOutcome::Miss;
        };
        if slot.len != 0 {
            return EmptyTakeOutcome::LiveNonEmpty;
        }
        let ptr = slot.ptr;
        let cap = slot.cap;
        slab.advance_gen_and_retire_or_reuse(dec.slot_idx);
        slab.release_buffer(ptr, cap);
        EmptyTakeOutcome::TakenEmpty
    }) else {
        return EmptyTakeOutcome::Miss;
    };
    outcome
}

/// Promotes a single live TLS `IntArray` into global `REGISTRY` under its exact `handle` ID
/// (used by `hr_handle_retain` when storing an array handle into a shared container).
pub(crate) fn promote_handle_to_registry(handle: i64) -> Option<Arc<NativeObject>> {
    let dec = decode_slab_handle(handle)?;
    let arr = with_tls_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != dec.owner_tid {
            return None;
        }
        slab.take_slot_managed(dec.slot_idx, dec.gen)
    })
    .flatten()?;
    let arc = Arc::new(NativeObject::IntArray(Mutex::new(arr)));
    lock_shard(handle).insert(handle, Arc::clone(&arc));
    Some(arc)
}

/// Flushes every live TLS `IntArray` on the calling thread into global `REGISTRY` under its
/// exact existing `i64` handle ID (with no `RefCell` borrow held while acquiring shard locks).
pub(crate) fn flush_current_thread_to_registry() {
    let Some(drained) = with_tls_slab(|cell| cell.borrow_mut().drain_all_live()) else {
        return;
    };
    for (handle, arr) in drained {
        lock_shard(handle).insert(handle, Arc::new(NativeObject::IntArray(Mutex::new(arr))));
    }
}

/// Clears all live TLS `IntArray` slots on the calling thread during `handles::cleanup()`.
pub(crate) fn cleanup_current_thread() {
    if with_tls_slab(|cell| {
        cell.borrow_mut().clear_all_live();
    })
    .is_none()
    {
        // Calling thread is in TLS teardown; `Drop for ThreadIntSlab` already reclaimed buffers.
    }
}

/// Called immediately before spawning a joinable `side_quest` or detached `thread::spawn` thread.
pub(crate) fn notify_thread_will_spawn() {
    let mut cur = ACTIVE_SPAWNED_THREADS.load(Ordering::Relaxed);
    loop {
        let sticky = cur & DETACHED_STICKY_BIT;
        let count = cur & ACTIVE_COUNT_MASK;
        let next = if count >= COUNT_SATURATE_THRESHOLD {
            DETACHED_STICKY_BIT | count
        } else {
            sticky | (count + 1)
        };
        match ACTIVE_SPAWNED_THREADS.compare_exchange_weak(
            cur,
            next,
            Ordering::AcqRel,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => cur = actual,
        }
    }
    flush_current_thread_to_registry();
    crate::fast_map::flush_current_thread_maps();
    crate::str_buf::on_thread_will_spawn();
}

/// Decrements the active joinable thread counter after `pthread_join` completes, preserving any
/// sticky or unjoined detached-thread count.
pub(crate) fn notify_thread_joined() {
    let mut cur = ACTIVE_SPAWNED_THREADS.load(Ordering::Relaxed);
    loop {
        let sticky = cur & DETACHED_STICKY_BIT;
        let count = cur & ACTIVE_COUNT_MASK;
        if count == 0 {
            break;
        }
        let next = sticky | (count - 1);
        match ACTIVE_SPAWNED_THREADS.compare_exchange_weak(
            cur,
            next,
            Ordering::AcqRel,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => cur = actual,
        }
    }
}
