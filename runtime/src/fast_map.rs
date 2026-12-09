//! Zero-lock thread-local generational slab for HR-Lang `SplitHashMap` instances.
//!
//! Uses tag byte `0x5B` in bits `[62..55]` (disjoint from `0x5A` integer-array slab handles,
//! negative closure pointers, `HOOKUP_NEXT_ID`, and `NEXT_ID`), monotonically incremented 20-bit
//! generations (retiring slots at max generation for zero ABA), and automatic flush to global
//! `REGISTRY` in `hr_thread_will_spawn()` and `hr_handle_retain()`.

use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

use crate::{
    fast_slab::tls_alloc_enabled,
    handles::{lock_shard, register, NativeObject, SplitHashMap},
};

const MAP_SLOT_BITS: u32 = 20;
const MAP_GEN_BITS: u32 = 20;
const MAP_TID_BITS: u32 = 15;
const MAP_GEN_SHIFT: u32 = MAP_SLOT_BITS;
const MAP_TID_SHIFT: u32 = MAP_SLOT_BITS + MAP_GEN_BITS;
const MAP_TAG_SHIFT: u32 = MAP_TID_SHIFT + MAP_TID_BITS;

const MAP_SLOT_MASK: u64 = (1u64 << MAP_SLOT_BITS) - 1;
const MAP_GEN_MASK: u64 = (1u64 << MAP_GEN_BITS) - 1;
const MAP_TID_MASK: u64 = (1u64 << MAP_TID_BITS) - 1;

const MAP_TAG_BYTE: u64 = 0x5B;
const MAP_SIGN_AND_TAG_MASK: u64 = 0x1FFu64 << MAP_TAG_SHIFT;
const MAP_TAG_PATTERN: u64 = MAP_TAG_BYTE << MAP_TAG_SHIFT;

const MAX_MAP_SLOTS: usize = 1usize << MAP_SLOT_BITS;
const MAX_MAP_GEN: u32 = MAP_GEN_MASK as u32;
const MAX_MAP_TID: usize = MAP_TID_MASK as usize;

static NEXT_MAP_TID: AtomicUsize = AtomicUsize::new(1);

struct FastMapSlot {
    map: Option<SplitHashMap>,
    generation: u32,
}

struct ThreadMapSlab {
    owner_tid: u16,
    slots: Vec<FastMapSlot>,
    free_slots: Vec<u32>,
}

impl ThreadMapSlab {
    fn new() -> Self {
        let mut cur = NEXT_MAP_TID.load(Ordering::Relaxed);
        let owner_tid = loop {
            if cur > MAX_MAP_TID {
                break 0u16;
            }
            match NEXT_MAP_TID.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break cur as u16,
                Err(actual) => cur = actual,
            }
        };
        crate::handles::register_fast_map_cleanup(cleanup_current_thread_maps);
        Self {
            owner_tid,
            slots: Vec::with_capacity(16),
            free_slots: Vec::with_capacity(16),
        }
    }

    #[inline(always)]
    fn encode(&self, slot_idx: u32, generation: u32) -> i64 {
        (MAP_TAG_PATTERN
            | ((self.owner_tid as u64) << MAP_TID_SHIFT)
            | ((generation as u64) << MAP_GEN_SHIFT)
            | (slot_idx as u64)) as i64
    }

    #[inline]
    fn alloc(&mut self, map: SplitHashMap) -> Result<i64, SplitHashMap> {
        if self.owner_tid == 0 {
            return Err(map);
        }
        if let Some(idx) = self.free_slots.pop() {
            let slot = &mut self.slots[idx as usize];
            slot.map = Some(map);
            let gen = slot.generation;
            return Ok(self.encode(idx, gen));
        }
        let idx = self.slots.len();
        if idx >= MAX_MAP_SLOTS {
            return Err(map);
        }
        self.slots.push(FastMapSlot {
            map: Some(map),
            generation: 1,
        });
        Ok(self.encode(idx as u32, 1))
    }

    #[inline]
    fn take(&mut self, slot_idx: usize, generation: u32) -> Option<SplitHashMap> {
        let slot = self.slots.get_mut(slot_idx)?;
        if slot.generation != generation {
            return None;
        }
        let taken = slot.map.take()?;
        if slot.generation < MAX_MAP_GEN {
            slot.generation += 1;
            self.free_slots.push(slot_idx as u32);
        }
        Some(taken)
    }
}

thread_local! {
    static TLS_MAP_SLAB: RefCell<ThreadMapSlab> = RefCell::new(ThreadMapSlab::new());
}

#[inline(always)]
fn decode(handle: i64) -> Option<(u16, u32, usize)> {
    let raw = handle as u64;
    if (raw & MAP_SIGN_AND_TAG_MASK) != MAP_TAG_PATTERN {
        return None;
    }
    Some((
        ((raw >> MAP_TID_SHIFT) & MAP_TID_MASK) as u16,
        ((raw >> MAP_GEN_SHIFT) & MAP_GEN_MASK) as u32,
        (raw & MAP_SLOT_MASK) as usize,
    ))
}

#[inline(always)]
fn with_tls_map_slab<R>(f: impl FnOnce(&RefCell<ThreadMapSlab>) -> R) -> Option<R> {
    match TLS_MAP_SLAB.try_with(f) {
        Ok(val) => Some(val),
        Err(access_err) => {
            debug_assert!(!access_err.to_string().is_empty());
            None
        }
    }
}

#[inline]
pub(crate) fn alloc_map(map: SplitHashMap) -> i64 {
    if !tls_alloc_enabled() {
        return register(NativeObject::GenericHashMap(Mutex::new(map)));
    }
    let mut holder = Some(map);
    if let Some(Some(h)) = with_tls_map_slab(|cell| {
        let m = holder.take().expect("map present");
        match cell.borrow_mut().alloc(m) {
            Ok(h) => Some(h),
            Err(back) => {
                holder = Some(back);
                None
            }
        }
    }) {
        return h;
    }
    register(NativeObject::GenericHashMap(Mutex::new(
        holder.expect("map restored on fallback"),
    )))
}

#[inline(always)]
pub(crate) fn with_tls_map<R>(handle: i64, f: impl FnOnce(&SplitHashMap) -> R) -> Option<R> {
    let (tid, gen, idx) = decode(handle)?;
    with_tls_map_slab(|cell| {
        let slab = cell.borrow();
        if slab.owner_tid != tid {
            return None;
        }
        let slot = slab.slots.get(idx)?;
        if slot.generation != gen {
            return None;
        }
        slot.map.as_ref().map(f)
    })
    .flatten()
}

#[inline(always)]
pub(crate) fn with_tls_map_mut<R>(
    handle: i64,
    f: impl FnOnce(&mut SplitHashMap) -> R,
) -> Option<R> {
    let (tid, gen, idx) = decode(handle)?;
    with_tls_map_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != tid {
            return None;
        }
        let slot = slab.slots.get_mut(idx)?;
        if slot.generation != gen {
            return None;
        }
        slot.map.as_mut().map(f)
    })
    .flatten()
}

#[inline]
pub(crate) fn try_free_map(handle: i64) -> bool {
    let Some((tid, gen, idx)) = decode(handle) else {
        return false;
    };
    // Extract the `SplitHashMap` out of TLS and drop it AFTER releasing the `RefCell` borrow
    // so `SplitHashMap::drop` releasing retained child handles can never re-entrantly panic.
    let taken = with_tls_map_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != tid {
            return None;
        }
        slab.take(idx, gen)
    })
    .flatten();
    let freed = taken.is_some();
    drop(taken);
    freed
}

pub(crate) fn try_clone_map(handle: i64) -> Option<i64> {
    let draft = with_tls_map(handle, SplitHashMap::snapshot_for_clone)?;
    let cloned = draft.materialize();
    Some(alloc_map(cloned))
}

pub(crate) fn promote_map_to_registry(handle: i64) -> Option<Arc<NativeObject>> {
    let (tid, gen, idx) = decode(handle)?;
    let map = with_tls_map_slab(|cell| {
        let mut slab = cell.borrow_mut();
        if slab.owner_tid != tid {
            return None;
        }
        slab.take(idx, gen)
    })
    .flatten()?;
    let arc = Arc::new(NativeObject::GenericHashMap(Mutex::new(map)));
    lock_shard(handle).insert(handle, Arc::clone(&arc));
    Some(arc)
}

pub(crate) fn flush_current_thread_maps() {
    let Some(drained) = with_tls_map_slab(|cell| {
        let mut slab = cell.borrow_mut();
        let mut out = Vec::new();
        for idx in 0..slab.slots.len() {
            if slab.slots[idx].map.is_some() {
                let gen = slab.slots[idx].generation;
                let handle = slab.encode(idx as u32, gen);
                if let Some(m) = slab.take(idx, gen) {
                    out.push((handle, m));
                }
            }
        }
        out
    }) else {
        return;
    };
    for (handle, map) in drained {
        lock_shard(handle).insert(
            handle,
            Arc::new(NativeObject::GenericHashMap(Mutex::new(map))),
        );
    }
}

pub(crate) fn cleanup_current_thread_maps() {
    let drained = with_tls_map_slab(|cell| {
        let mut slab = cell.borrow_mut();
        let mut out = Vec::new();
        for idx in 0..slab.slots.len() {
            if slab.slots[idx].map.is_some() {
                let gen = slab.slots[idx].generation;
                if let Some(map) = slab.take(idx, gen) {
                    out.push(map);
                }
            }
        }
        out
    });
    // Drop drained maps after the TLS `RefCell` borrow has ended.
    drop(drained);
}
