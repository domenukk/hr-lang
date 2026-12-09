//! Thread-safe global registry for native OS objects (sockets, arrays, maps, etc.).
//!
//! Provides handle-based access to heavyweight resources that can't cross
//! the C ABI boundary directly.

mod arrays;
mod net_http;

use std::{
    ffi::CString,
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex, OnceLock,
    },
};

pub use arrays::*;
pub use net_http::*;
use rustc_hash::FxHashMap;

pub use crate::{handles_ext::*, hashmap_ops::*};

/// Number of lock shards in the handle registry (power of two for fast bitmasking).
const REGISTRY_SHARDS: usize = 64;

/// Handle tag byte for `hr_handle_retain`-produced handles (`0x5C` in bits `[62..55]`,
/// disjoint from `0x5A` TLS int-array slab, `0x5B` TLS map slab, `0x5D` struct handles,
/// negative closures, `HOOKUP_NEXT_ID`, and `NEXT_ID`).
const RETAINED_TAG_SHIFT: u32 = 55;
const RETAINED_TAG_BYTE: u64 = 0x5C;
const RETAINED_SIGN_AND_TAG_MASK: u64 = 0x1FFu64 << RETAINED_TAG_SHIFT;
const RETAINED_TAG_PATTERN: u64 = RETAINED_TAG_BYTE << RETAINED_TAG_SHIFT;
const RETAINED_SEQ_MASK: u64 = (1u64 << RETAINED_TAG_SHIFT) - 1;

static NEXT_RETAINED_SEQ: AtomicI64 = AtomicI64::new(1);

/// Handle tag byte for `STRUCT_REGISTRY` handles (`0x5D` in bits `[62..55]`,
/// disjoint from `0x5A`..`0x5C`, negative closures, `HOOKUP_NEXT_ID`, and `NEXT_ID`).
const STRUCT_TAG_SHIFT: u32 = 55;
const STRUCT_TAG_BYTE: u64 = 0x5D;
const STRUCT_SIGN_AND_TAG_MASK: u64 = 0x1FFu64 << STRUCT_TAG_SHIFT;
const STRUCT_TAG_PATTERN: u64 = STRUCT_TAG_BYTE << STRUCT_TAG_SHIFT;
const STRUCT_SEQ_MASK: u64 = (1u64 << STRUCT_TAG_SHIFT) - 1;

static NEXT_STRUCT_SEQ: AtomicI64 = AtomicI64::new(1);

/// Lowest numeric ID ever assigned to any runtime handle (`HOOKUP_NEXT_ID` starts at `1_000_000`,
/// `NEXT_ID` starts at `10_000_000`, and tagged slab/retained/struct handles have bit 55..62 set).
pub(crate) const MIN_HANDLE_ID: i64 = 1_000_000;

/// Zero-allocation struct field key for names <= 15 bytes, with heap `Arc<[u8]>` fallback.
#[derive(Clone)]
pub(crate) enum FieldKey {
    Inline { len: u8, bytes: [u8; 15] },
    Heap(Arc<[u8]>),
}

impl Default for FieldKey {
    #[inline(always)]
    fn default() -> Self {
        Self::Inline {
            len: 0,
            bytes: [0u8; 15],
        }
    }
}

impl FieldKey {
    #[inline(always)]
    pub fn from_bytes(b: &[u8]) -> Self {
        if b.len() <= 15 {
            let mut bytes = [0u8; 15];
            bytes[..b.len()].copy_from_slice(b);
            Self::Inline {
                len: b.len() as u8,
                bytes,
            }
        } else {
            Self::Heap(Arc::from(b))
        }
    }

    #[inline(always)]
    pub fn eq_bytes(&self, b: &[u8]) -> bool {
        match self {
            Self::Inline { len, bytes } => (*len as usize) == b.len() && &bytes[..b.len()] == b,
            Self::Heap(arc) => arc.as_ref() == b,
        }
    }
}

/// Inline-first struct field storage: up to 2 fields stored inline (48B) with zero heap allocation.
#[derive(Clone, Default)]
pub struct StructStorage {
    inline: [(FieldKey, i64); 2],
    inline_len: usize,
    overflow: Vec<(FieldKey, i64)>,
}

impl StructStorage {
    #[inline(always)]
    pub fn get_bytes(&self, field: &[u8]) -> Option<i64> {
        for (k, v) in &self.inline[..self.inline_len] {
            if k.eq_bytes(field) {
                return Some(*v);
            }
        }
        for (k, v) in &self.overflow {
            if k.eq_bytes(field) {
                return Some(*v);
            }
        }
        None
    }

    #[inline(always)]
    pub fn set_bytes(&mut self, field: &[u8], value: i64) {
        for (k, v) in &mut self.inline[..self.inline_len] {
            if k.eq_bytes(field) {
                *v = value;
                return;
            }
        }
        if self.inline_len < 2 {
            self.inline[self.inline_len] = (FieldKey::from_bytes(field), value);
            self.inline_len += 1;
            return;
        }
        for (k, v) in &mut self.overflow {
            if k.eq_bytes(field) {
                *v = value;
                return;
            }
        }
        self.overflow.push((FieldKey::from_bytes(field), value));
    }
}

/// Slot entry inside `STRUCT_REGISTRY`: inline unshared storage on the common path,
/// promoted in-place to `Arc<Mutex<StructStorage>>` only when retained into a container.
pub(crate) enum StructSlot {
    Unique(StructStorage),
    Shared(Arc<Mutex<StructStorage>>),
}

struct ShardedStructRegistry {
    shards: [Mutex<FxHashMap<i64, StructSlot>>; REGISTRY_SHARDS],
}

static STRUCT_REGISTRY: OnceLock<ShardedStructRegistry> = OnceLock::new();

#[inline(always)]
pub(crate) fn struct_shard_for(id: i64) -> &'static Mutex<FxHashMap<i64, StructSlot>> {
    let reg = STRUCT_REGISTRY.get_or_init(|| {
        STRUCT_CLEANUP_HOOK.get_or_init(|| clear_struct_registry);
        ShardedStructRegistry {
            shards: std::array::from_fn(|_| Mutex::new(FxHashMap::default())),
        }
    });
    &reg.shards[(id as usize) & (REGISTRY_SHARDS - 1)]
}

/// Returns `true` when `handle` carries the `hr_handle_retain` tag byte (`0x5C`).
#[inline(always)]
pub(crate) fn is_retained_handle_tag(handle: i64) -> bool {
    ((handle as u64) & RETAINED_SIGN_AND_TAG_MASK) == RETAINED_TAG_PATTERN
}

/// Returns `true` when `handle` carries the `STRUCT_REGISTRY` tag byte (`0x5D`).
#[inline(always)]
pub(crate) fn is_struct_handle_tag(handle: i64) -> bool {
    ((handle as u64) & STRUCT_SIGN_AND_TAG_MASK) == STRUCT_TAG_PATTERN
}

/// Allocates a fresh `0x5D`-tagged struct handle ID.
#[inline(always)]
pub(crate) fn next_struct_handle_id() -> i64 {
    let seq = (NEXT_STRUCT_SEQ.fetch_add(1, Ordering::Relaxed) as u64) & STRUCT_SEQ_MASK;
    (STRUCT_TAG_PATTERN | seq) as i64
}

/// Promotes a `0x5D` struct slot to shared `Arc<Mutex<StructStorage>>` for `hr_handle_retain`.
pub(crate) fn promote_struct_to_shared(id: i64) -> Option<Arc<Mutex<StructStorage>>> {
    if !is_struct_handle_tag(id) {
        return None;
    }
    let mut guard = lock_struct_shard(id);
    let slot = guard.get_mut(&id)?;
    match slot {
        StructSlot::Shared(arc) => Some(Arc::clone(arc)),
        StructSlot::Unique(storage) => {
            let owned = std::mem::take(storage);
            let arc = Arc::new(Mutex::new(owned));
            *slot = StructSlot::Shared(Arc::clone(&arc));
            Some(arc)
        }
    }
}

/// Strongly-typed value for user-created HR-Lang `HashMap<K, V>` instances.
#[derive(Debug)]
pub enum MapVal {
    /// Owned NUL-terminated string (`$_$`).
    Str(CString),
    /// Lossless 64-bit word (`d-_-b`, `bool`, `char`, IEEE-754 `f64` bits, pointer, or unretained handle ID).
    Word(i64),
    /// Retained registry handle produced by `hr_handle_retain`; released on overwrite, remove,
    /// clear, or drop of the owning [`SplitHashMap`].
    RetainedHandle(i64),
}

impl MapVal {
    #[inline(always)]
    pub(crate) fn as_word(&self) -> Option<i64> {
        match self {
            Self::Word(w) | Self::RetainedHandle(w) => Some(*w),
            Self::Str(_) => None,
        }
    }

    #[inline(always)]
    pub(crate) fn retained_handle(&self) -> Option<i64> {
        match self {
            Self::RetainedHandle(h) => Some(*h),
            Self::Str(_) | Self::Word(_) => None,
        }
    }
}

/// Lock-free intermediate clone snapshot for [`SplitHashMap`] so retained child handles
/// are never re-retained while holding a shard lock or TLS `RefCell` borrow.
pub(crate) struct SplitHashMapCloneDraft {
    str_entries: Vec<(Box<str>, RawCloneVal)>,
    int_entries: Vec<(i64, RawCloneVal)>,
}

enum RawCloneVal {
    Str(CString),
    Word(i64),
    RetainedHandle(i64),
}

impl SplitHashMapCloneDraft {
    pub(crate) fn materialize(self) -> SplitHashMap {
        let mut str_map =
            FxHashMap::with_capacity_and_hasher(self.str_entries.len(), Default::default());
        for (k, v) in self.str_entries {
            let mv = match v {
                RawCloneVal::Str(cs) => MapVal::Str(cs),
                RawCloneVal::Word(w) => MapVal::Word(w),
                RawCloneVal::RetainedHandle(h) => {
                    let retained = crate::handles_ext::hr_handle_retain(h);
                    if is_retained_handle_tag(retained) {
                        MapVal::RetainedHandle(retained)
                    } else {
                        MapVal::Word(retained)
                    }
                }
            };
            str_map.insert(k, mv);
        }
        let mut int_map =
            FxHashMap::with_capacity_and_hasher(self.int_entries.len(), Default::default());
        for (k, v) in self.int_entries {
            let mv = match v {
                RawCloneVal::Str(cs) => MapVal::Str(cs),
                RawCloneVal::Word(w) => MapVal::Word(w),
                RawCloneVal::RetainedHandle(h) => {
                    let retained = crate::handles_ext::hr_handle_retain(h);
                    if is_retained_handle_tag(retained) {
                        MapVal::RetainedHandle(retained)
                    } else {
                        MapVal::Word(retained)
                    }
                }
            };
            int_map.insert(k, mv);
        }
        SplitHashMap { str_map, int_map }
    }
}

/// Split dual-table storage for user-created HR-Lang `HashMap<K, V>` instances:
/// zero-allocation `&str` lookups via `Box<str>` and direct unboxed `i64` FxHash probing.
#[derive(Debug, Default)]
pub struct SplitHashMap {
    pub str_map: FxHashMap<Box<str>, MapVal>,
    pub int_map: FxHashMap<i64, MapVal>,
}

impl SplitHashMap {
    #[inline(always)]
    pub fn len(&self) -> usize {
        self.str_map.len() + self.int_map.len()
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.str_map.is_empty() && self.int_map.is_empty()
    }

    /// Clears both maps and returns all retained child handles to release outside locks.
    #[inline]
    pub fn take_clear_retained(&mut self) -> Vec<i64> {
        let mut released = Vec::new();
        for (_, v) in self.str_map.drain() {
            if let Some(h) = v.retained_handle() {
                released.push(h);
            }
        }
        for (_, v) in self.int_map.drain() {
            if let Some(h) = v.retained_handle() {
                released.push(h);
            }
        }
        released
    }

    /// Inserts under a string key, returning any evicted retained handle to release outside locks.
    #[inline]
    pub fn insert_str(&mut self, key: &str, value: MapVal) -> Option<i64> {
        let incoming = value.retained_handle();
        let prev = if let Some(slot) = self.str_map.get_mut(key) {
            Some(std::mem::replace(slot, value))
        } else {
            self.str_map.insert(Box::from(key), value)
        };
        prev.and_then(|old| old.retained_handle())
            .filter(|&old_h| Some(old_h) != incoming)
    }

    /// Inserts under an integer key, returning any evicted retained handle to release outside locks.
    #[inline(always)]
    pub fn insert_int(&mut self, key: i64, value: MapVal) -> Option<i64> {
        let incoming = value.retained_handle();
        self.int_map
            .insert(key, value)
            .and_then(|old| old.retained_handle())
            .filter(|&old_h| Some(old_h) != incoming)
    }

    /// Removes a string key, returning any evicted retained handle to release outside locks.
    #[inline]
    pub fn remove_str(&mut self, key: &str) -> Option<i64> {
        self.str_map
            .remove(key)
            .and_then(|old| old.retained_handle())
    }

    /// Removes an integer key, returning any evicted retained handle to release outside locks.
    #[inline(always)]
    pub fn remove_int(&mut self, key: i64) -> Option<i64> {
        self.int_map
            .remove(&key)
            .and_then(|old| old.retained_handle())
    }

    pub(crate) fn snapshot_for_clone(&self) -> SplitHashMapCloneDraft {
        let mut str_entries = Vec::with_capacity(self.str_map.len());
        for (k, v) in &self.str_map {
            let rv = match v {
                MapVal::Str(cs) => RawCloneVal::Str(cs.clone()),
                MapVal::Word(w) => RawCloneVal::Word(*w),
                MapVal::RetainedHandle(h) => RawCloneVal::RetainedHandle(*h),
            };
            str_entries.push((k.clone(), rv));
        }
        let mut int_entries = Vec::with_capacity(self.int_map.len());
        for (&k, v) in &self.int_map {
            let rv = match v {
                MapVal::Str(cs) => RawCloneVal::Str(cs.clone()),
                MapVal::Word(w) => RawCloneVal::Word(*w),
                MapVal::RetainedHandle(h) => RawCloneVal::RetainedHandle(*h),
            };
            int_entries.push((k, rv));
        }
        SplitHashMapCloneDraft {
            str_entries,
            int_entries,
        }
    }
}

impl Drop for SplitHashMap {
    fn drop(&mut self) {
        let released = self.take_clear_retained();
        for h in released {
            remove(h);
        }
    }
}

/// Owned key/value entry slot stored inside [`NativeObject::EntryPair`].
#[derive(Clone)]
pub enum EntryWord {
    Str(CString),
    Word(i64),
}

impl EntryWord {
    #[inline(always)]
    pub fn as_i64(&self) -> i64 {
        match self {
            Self::Str(cs) => cs.as_ptr() as usize as i64,
            Self::Word(w) => *w,
        }
    }
}

/// Type-erased handle payload used to keep heavyweight optional crates (such as `md_tmpl`)
/// decoupled from [`NativeObject`]'s drop glue so `--gc-sections` strips unused template code.
pub trait OpaqueHandle: std::any::Any + Send + Sync {
    fn as_any(&self) -> &dyn std::any::Any;
    fn clone_box(&self) -> Option<Box<dyn OpaqueHandle>>;
}

/// Frees every non-null `libc::malloc`-allocated aggregate box stored as an `i64` pointer word.
#[inline]
pub(crate) fn free_boxed_elem_slice(words: &[i64]) {
    extern "C" {
        fn free(ptr: *mut std::ffi::c_void);
    }
    for &w in words {
        if w != 0 {
            // SAFETY: Every non-zero element of a boxed array (`boxed_elem_size > 0`) is a
            // uniquely owned heap block allocated via `malloc(boxed_elem_size)`.
            unsafe { free(w as usize as *mut std::ffi::c_void) };
        }
    }
}

/// Deep-clones a slice of `libc::malloc`-boxed aggregate pointers of size `elem_size` bytes each.
pub(crate) fn clone_boxed_elem_slice(words: &[i64], elem_size: u32) -> Vec<i64> {
    extern "C" {
        fn malloc(size: usize) -> *mut std::ffi::c_void;
    }
    if elem_size == 0 || words.is_empty() {
        return words.to_vec();
    }
    let sz = elem_size as usize;
    let mut out = Vec::with_capacity(words.len());
    for &w in words {
        if w == 0 {
            out.push(0);
            continue;
        }
        // SAFETY: `w` points to a live initialized `sz`-byte heap allocation.
        let copy_ptr = unsafe {
            let dst = malloc(sz);
            if dst.is_null() {
                free_boxed_elem_slice(&out);
                std::process::abort();
            }
            std::ptr::copy_nonoverlapping(w as usize as *const u8, dst.cast::<u8>(), sz);
            dst
        };
        out.push(copy_ptr as usize as i64);
    }
    out
}

/// Heap-managed integer/word array with optional `malloc`-boxed element ownership.
pub struct ManagedIntArray {
    pub elems: Vec<i64>,
    pub boxed_elem_size: u32,
}

impl ManagedIntArray {
    #[inline]
    pub const fn new_plain(elems: Vec<i64>) -> Self {
        Self {
            elems,
            boxed_elem_size: 0,
        }
    }

    #[inline]
    pub const fn new_boxed(elems: Vec<i64>, boxed_elem_size: u32) -> Self {
        Self {
            elems,
            boxed_elem_size,
        }
    }

    #[inline]
    pub fn clear_managed(&mut self) {
        if self.boxed_elem_size != 0 {
            free_boxed_elem_slice(&self.elems);
        }
        self.elems.clear();
    }

    #[inline]
    pub fn replace_at(&mut self, index: usize, value: i64) -> bool {
        let Some(slot) = self.elems.get_mut(index) else {
            return false;
        };
        let old = *slot;
        *slot = value;
        if self.boxed_elem_size != 0 && old != 0 && old != value {
            free_boxed_elem_slice(&[old]);
        }
        true
    }

    pub fn deep_clone(&self) -> Self {
        let cloned = clone_boxed_elem_slice(&self.elems, self.boxed_elem_size);
        Self {
            elems: cloned,
            boxed_elem_size: self.boxed_elem_size,
        }
    }
}

impl std::ops::Deref for ManagedIntArray {
    type Target = Vec<i64>;

    #[inline(always)]
    fn deref(&self) -> &Self::Target {
        &self.elems
    }
}

impl std::ops::DerefMut for ManagedIntArray {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.elems
    }
}

impl Drop for ManagedIntArray {
    fn drop(&mut self) {
        if self.boxed_elem_size != 0 && !self.elems.is_empty() {
            free_boxed_elem_slice(&self.elems);
        }
    }
}

/// All native objects the runtime manages.
pub enum NativeObject {
    TcpListener(TcpListener),
    /// `Mutex` allows concurrent read/write from different handles.
    TcpStream(Mutex<TcpStream>),
    /// A string array, used for functions returning `Array<Str>` (immutable).
    StringArray(Vec<CString>),
    /// A mutable string array, used for user-created `[$_$]` arrays with push/pop.
    MutableStringArray(Mutex<Vec<CString>>),
    /// A mutable integer/word array (with optional boxed-element drop when `boxed_elem_size > 0`).
    IntArray(Mutex<ManagedIntArray>),
    /// An immutable array of owned child handles (e.g., `EntryPair` handles from `hr_hashmap_entries`);
    /// dropping removes every child handle cleanly.
    OwnedHandleArray(Vec<i64>),
    /// A `(key, value)` entry snapshot pair whose `CString` payloads drop automatically.
    EntryPair {
        key: EntryWord,
        val: EntryWord,
    },
    /// A parsed HTTP request, with named fields.
    HttpRequest(HttpRequest),
    /// A (stream_handle, addr) pair from accept().
    AcceptPair {
        stream_handle: i64,
        addr: CString,
    },
    /// A user-created typed hashmap supporting zero-alloc `&str` keys and fast `i64` keys.
    GenericHashMap(Mutex<SplitHashMap>),
    /// A plain string stored in the handle registry.
    PlainString(String),
    /// An advisory file lock held via flock(2). Dropping releases the lock.
    FlockHandle(std::fs::File),
    /// A shared/retained struct instance promoted via `hr_handle_retain`.
    Struct(Arc<Mutex<StructStorage>>),
    /// Type-erased subsystem object (e.g. compiled template or template context).
    Opaque(Box<dyn OpaqueHandle>),
}

/// Parsed HTTP request stored in the handle registry.
pub struct HttpRequest {
    pub method: CString,
    pub path: CString,
    pub version: CString,
    pub body: CString,
    pub raw_headers: String,
    pub headers_cache: Mutex<FxHashMap<String, CString>>,
}

impl Clone for HttpRequest {
    fn clone(&self) -> Self {
        let cache = crate::lock_recover(&self.headers_cache).clone();
        HttpRequest {
            method: self.method.clone(),
            path: self.path.clone(),
            version: self.version.clone(),
            body: self.body.clone(),
            raw_headers: self.raw_headers.clone(),
            headers_cache: Mutex::new(cache),
        }
    }
}

/// Monotonically increasing handle counter for internal runtime collections.
pub(crate) static NEXT_ID: AtomicI64 = AtomicI64::new(10_000_000);

/// Monotonically increasing handle counter for hookup objects (starting at 1_000_000
/// to match `hookups::bridge::store_object` across interpreted and JIT modes).
pub(crate) static HOOKUP_NEXT_ID: AtomicI64 = AtomicI64::new(1_000_000);

struct ShardedRegistry {
    shards: [Mutex<FxHashMap<i64, Arc<NativeObject>>>; REGISTRY_SHARDS],
}

/// The global sharded registry, lazily initialised on first access.
static REGISTRY: OnceLock<ShardedRegistry> = OnceLock::new();

static FAST_SLAB_CLEANUP_HOOK: OnceLock<fn()> = OnceLock::new();
static FAST_MAP_CLEANUP_HOOK: OnceLock<fn()> = OnceLock::new();
static REGISTRY_CLEANUP_HOOK: OnceLock<fn()> = OnceLock::new();
static STRUCT_CLEANUP_HOOK: OnceLock<fn()> = OnceLock::new();
static RIZZ_CLEANUP_HOOK: OnceLock<fn()> = OnceLock::new();

#[inline]
pub(crate) fn register_fast_slab_cleanup(hook: fn()) {
    FAST_SLAB_CLEANUP_HOOK.get_or_init(|| hook);
}

#[inline]
pub(crate) fn register_fast_map_cleanup(hook: fn()) {
    FAST_MAP_CLEANUP_HOOK.get_or_init(|| hook);
}

#[inline]
pub(crate) fn register_rizz_cleanup(hook: fn()) {
    RIZZ_CLEANUP_HOOK.get_or_init(|| hook);
}

fn clear_global_registry() {
    if let Some(reg) = REGISTRY.get() {
        // Drain into a local Vec and drop AFTER releasing all shard locks so `NativeObject::drop`
        // (e.g. `OwnedHandleArray` / `SplitHashMap`) never deadlocks re-entering `remove()`.
        let mut drained = Vec::new();
        for shard in &reg.shards {
            let mut guard = shard.lock().unwrap_or_else(|e| e.into_inner());
            drained.extend(guard.drain().map(|(_, obj)| obj));
        }
        drop(drained);
    }
}

fn clear_struct_registry() {
    if let Some(sreg) = STRUCT_REGISTRY.get() {
        for shard in &sreg.shards {
            shard.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }
}

#[inline(always)]
fn registry() -> &'static ShardedRegistry {
    REGISTRY.get_or_init(|| {
        REGISTRY_CLEANUP_HOOK.get_or_init(|| clear_global_registry);
        ShardedRegistry {
            shards: std::array::from_fn(|_| Mutex::new(FxHashMap::default())),
        }
    })
}

#[inline(always)]
pub(crate) fn shard_for(id: i64) -> &'static Mutex<FxHashMap<i64, Arc<NativeObject>>> {
    &registry().shards[(id as usize) & (REGISTRY_SHARDS - 1)]
}

#[inline(always)]
pub(crate) fn lock_shard(
    id: i64,
) -> std::sync::MutexGuard<'static, FxHashMap<i64, Arc<NativeObject>>> {
    shard_for(id).lock().unwrap_or_else(|e| e.into_inner())
}

#[inline(always)]
pub(crate) fn lock_struct_shard(
    id: i64,
) -> std::sync::MutexGuard<'static, FxHashMap<i64, StructSlot>> {
    struct_shard_for(id)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// Executes a closure directly against a handle's `NativeObject` inside its shard lock,
/// avoiding atomic `Arc` refcount increments/decrements on leaf operations.
#[inline(always)]
pub(crate) fn with_object<R>(id: i64, f: impl FnOnce(&NativeObject) -> R) -> Option<R> {
    let guard = lock_shard(id);
    let obj = guard.get(&id)?;
    Some(f(obj.as_ref()))
}

#[inline(always)]
pub(crate) fn with_object_or<R>(id: i64, fallback: R, f: impl FnOnce(&NativeObject) -> R) -> R {
    let guard = lock_shard(id);
    let Some(obj) = guard.get(&id) else {
        return fallback;
    };
    f(obj.as_ref())
}

/// Inserts `obj` into the registry and returns its unique handle ID.
pub(crate) fn register(obj: NativeObject) -> i64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    lock_shard(id).insert(id, Arc::new(obj));
    id
}

/// Retrieves a reference-counted handle without removing it.
pub(crate) fn get(id: i64) -> Option<Arc<NativeObject>> {
    lock_shard(id).get(&id).cloned()
}

/// Returns `true` when `id` currently refers to a live handle in the TLS slabs, struct registry,
/// or global registry.
pub fn is_live_handle(id: i64) -> bool {
    if crate::fast_slab::is_live_tls_int_array(id)
        || crate::fast_map::with_tls_map(id, |_| ()).is_some()
    {
        return true;
    }
    if is_struct_handle_tag(id) {
        return lock_struct_shard(id).contains_key(&id);
    }
    lock_shard(id).contains_key(&id)
}

/// Converts a raw 64-bit word into `MapVal::RetainedHandle` when `w` is a live `hr_handle_retain`
/// handle, or `MapVal::Word(w)` otherwise. Must be called outside map/shard locks.
#[inline(always)]
pub(crate) fn map_val_from_word(w: i64) -> MapVal {
    if is_retained_handle_tag(w) && lock_shard(w).contains_key(&w) {
        MapVal::RetainedHandle(w)
    } else {
        MapVal::Word(w)
    }
}

/// Removes and returns the object, effectively closing it.
pub(crate) fn remove(id: i64) -> Option<Arc<NativeObject>> {
    if crate::fast_slab::try_free(id) || crate::fast_map::try_free_map(id) {
        return None;
    }
    if is_struct_handle_tag(id) {
        let removed = lock_struct_shard(id).remove(&id);
        drop(removed);
        return None;
    }
    lock_shard(id).remove(&id)
}

impl NativeObject {
    pub fn deep_clone(&self) -> Option<Self> {
        match self {
            NativeObject::StringArray(v) => Some(NativeObject::StringArray(v.clone())),
            NativeObject::MutableStringArray(v) => {
                let guard = crate::lock_recover(v);
                Some(NativeObject::MutableStringArray(Mutex::new(guard.clone())))
            }
            NativeObject::IntArray(v) => {
                let guard = crate::lock_recover(v);
                Some(NativeObject::IntArray(Mutex::new(guard.deep_clone())))
            }
            NativeObject::OwnedHandleArray(children) => {
                let cloned_children = children.iter().map(|&h| clone_handle(h)).collect();
                Some(NativeObject::OwnedHandleArray(cloned_children))
            }
            NativeObject::EntryPair { key, val } => Some(NativeObject::EntryPair {
                key: key.clone(),
                val: val.clone(),
            }),
            NativeObject::GenericHashMap(v) => {
                let draft = {
                    let guard = crate::lock_recover(v);
                    guard.snapshot_for_clone()
                };
                Some(NativeObject::GenericHashMap(Mutex::new(
                    draft.materialize(),
                )))
            }
            NativeObject::HttpRequest(r) => Some(NativeObject::HttpRequest(r.clone())),
            NativeObject::AcceptPair {
                stream_handle,
                addr,
            } => Some(NativeObject::AcceptPair {
                stream_handle: *stream_handle,
                addr: addr.clone(),
            }),
            NativeObject::Struct(arc) => {
                let cloned = crate::lock_recover(arc).clone();
                Some(NativeObject::Struct(Arc::new(Mutex::new(cloned))))
            }
            NativeObject::Opaque(b) => b.clone_box().map(NativeObject::Opaque),
            _ => None,
        }
    }
}

/// Registers an existing `Arc<NativeObject>` under a new handle ID.
pub fn register_arc(obj: Arc<NativeObject>) -> i64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    lock_shard(id).insert(id, obj);
    id
}

/// Registers an existing `Arc<NativeObject>` under a `0x5C`-tagged retained handle ID so
/// [`SplitHashMap`] can release it accurately without colliding with ordinary integer values.
pub fn register_retained_arc(obj: Arc<NativeObject>) -> i64 {
    let seq = (NEXT_RETAINED_SEQ.fetch_add(1, Ordering::Relaxed) as u64) & RETAINED_SEQ_MASK;
    let id = (RETAINED_TAG_PATTERN | seq) as i64;
    lock_shard(id).insert(id, obj);
    id
}

/// Clones the object associated with the handle `id` and returns a new handle.
/// If the object is not cloneable (or handle is invalid), returns `id`.
pub fn clone_handle(id: i64) -> i64 {
    if let Some(fast_cloned) = crate::fast_slab::try_clone(id) {
        return fast_cloned;
    }
    if let Some(map_cloned) = crate::fast_map::try_clone_map(id) {
        return map_cloned;
    }
    if is_struct_handle_tag(id) {
        let storage = {
            let guard = lock_struct_shard(id);
            match guard.get(&id) {
                Some(StructSlot::Unique(s)) => Ok(s.clone()),
                Some(StructSlot::Shared(arc)) => Err(Arc::clone(arc)),
                None => return id,
            }
        };
        let cloned = match storage {
            Ok(s) => s,
            Err(arc) => crate::lock_recover(&arc).clone(),
        };
        let new_id = next_struct_handle_id();
        lock_struct_shard(new_id).insert(new_id, StructSlot::Unique(cloned));
        return new_id;
    }

    // Clone the `Arc` and drop the shard lock BEFORE running `deep_clone()` so cloning
    // nested `SplitHashMap` / `OwnedHandleArray` values can never deadlock on the same shard.
    let obj = {
        let guard = lock_shard(id);
        match guard.get(&id) {
            Some(arc) => Arc::clone(arc),
            None => return id,
        }
    };
    if let NativeObject::Struct(arc) = obj.as_ref() {
        let cloned = crate::lock_recover(arc).clone();
        let new_id = next_struct_handle_id();
        lock_struct_shard(new_id).insert(new_id, StructSlot::Unique(cloned));
        return new_id;
    }
    match obj.deep_clone() {
        Some(cloned_obj) => register(cloned_obj),
        None => register_arc(obj),
    }
}

/// Drop all live runtime handles via lazily registered subsystem hooks so binaries that never
/// instantiate arrays, maps, structs, or `md_tmpl` templates allow `--gc-sections` to drop them.
pub fn cleanup() {
    for hook in [
        &FAST_SLAB_CLEANUP_HOOK,
        &FAST_MAP_CLEANUP_HOOK,
        &REGISTRY_CLEANUP_HOOK,
        &STRUCT_CLEANUP_HOOK,
        &RIZZ_CLEANUP_HOOK,
    ] {
        if let Some(clean_fn) = hook.get() {
            clean_fn();
        }
    }
}

impl Drop for NativeObject {
    fn drop(&mut self) {
        match self {
            NativeObject::OwnedHandleArray(children) => {
                for &child_id in children.iter() {
                    remove(child_id);
                }
            }
            NativeObject::TcpStream(mtx) => {
                let stream = match mtx.get_mut() {
                    Ok(s) => s,
                    Err(poisoned) => poisoned.into_inner(),
                };
                if let Err(err) = stream.shutdown(std::net::Shutdown::Both) {
                    if !matches!(
                        err.kind(),
                        std::io::ErrorKind::NotConnected
                            | std::io::ErrorKind::BrokenPipe
                            | std::io::ErrorKind::ConnectionReset
                    ) {
                        eprintln!("[HR-Runtime] TcpStream shutdown error on drop: {err}");
                    }
                }
            }
            _ => {}
        }
    }
}
