//! Runtime context, arena allocator, trap status codes, and `extern "C"` helpers
//! for the `cit` + Cranelift `0.138` MIR Tier-1 JIT backend.

use std::io::Write;

/// Initial element capacity when growing an empty MIR array in place.
const ARRAY_INIT_GROW_CAP: usize = 4;
/// Upper bound on array elements to avoid signed index/size overflow.
const MAX_ARRAY_ELEMS: usize = 16_777_216;
/// Initial chunk size (in `i64` words) for [`CitArena`] slab backing.
const ARENA_CHUNK_WORDS: usize = 4_096;
/// Maximum byte length for string literals / dynamic concatenations in a single run (`64 MiB`).
const MAX_STR_BYTES: usize = 64 * 1024 * 1024;
/// Word count of a 4-word [`CitStrHdr`] (`len`, `ptr`, `cap`, `slot_id`).
const STR_HDR_WORDS: usize = 4;
/// Byte threshold below which immutable strings are bump-allocated inline in [`CitArena::chunks`].
const INLINE_STR_MAX_BYTES: usize = 256;
/// Minimum initial byte capacity for a uniquely owned growable string buffer.
const GROWABLE_STR_MIN_CAP: usize = 64;
/// Two-digit ASCII decimal lookup table (`"00"`..=`"99"`) for allocation-free integer formatting.
const DEC_PAIRS: &[u8; 200] = b"\
0001020304050607080910111213141516171819\
2021222324252627282930313233343536373839\
4041424344454647484950515253545556575859\
6061626364656667686970717273747576777879\
8081828384858687888990919293949596979899";
/// Default recursion limit mirrored from the checked interpreter when `MirOverflowMode::Checked`.
pub const DEFAULT_CHECKED_CALL_DEPTH_LIMIT: u64 = 256;

/// Scalar-to-string conversion discriminant shared between Cranelift lowering and [`cit_rt_to_str`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum CitStrConvKind {
    SignedInt = 0,
    UnsignedInt = 1,
    Float = 2,
    Bool = 3,
    Char = 4,
}

/// Output formatting discriminant shared between Cranelift lowering and [`cit_rt_print`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum CitPrintKind {
    SignedInt = 0,
    UnsignedInt = 1,
    Float = 2,
    Bool = 3,
    Char = 4,
    Str = 5,
    IntArray = 6,
    StrArray = 7,
    BoolArray = 8,
}

/// Pure `f64` math intrinsic selector for [`cit_rt_math_f64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum CitMathOp {
    Sqrt = 0,
    Floor = 1,
    Ceil = 2,
    Abs = 3,
    Pow = 4,
}

/// Strongly-typed trap/error codes written into [`CitVmCtx::status`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u64)]
pub enum CitTrapStatus {
    Ok = 0,
    IntOverflowAdd = 1,
    IntOverflowSub = 2,
    IntOverflowMul = 3,
    IntOverflowDiv = 4,
    IntOverflowMod = 5,
    IntOverflowNeg = 6,
    DivByZero = 7,
    ModByZero = 8,
    ShiftOutOfRange = 9,
    PowNegativeExp = 10,
    PowExpTooLarge = 11,
    PowOverflow = 12,
    BoundsOutOfRange = 13,
    RecursionLimit = 14,
    SlobBudgetExceeded = 15,
    AssertFailed = 16,
    AllocationLimit = 17,
    NullIndirectCallee = 18,
}

impl CitTrapStatus {
    /// Decodes a raw `u64` status stored by JIT code.
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        match raw {
            0 => Self::Ok,
            1 => Self::IntOverflowAdd,
            2 => Self::IntOverflowSub,
            3 => Self::IntOverflowMul,
            4 => Self::IntOverflowDiv,
            5 => Self::IntOverflowMod,
            6 => Self::IntOverflowNeg,
            7 => Self::DivByZero,
            8 => Self::ModByZero,
            9 => Self::ShiftOutOfRange,
            10 => Self::PowNegativeExp,
            11 => Self::PowExpTooLarge,
            12 => Self::PowOverflow,
            13 => Self::BoundsOutOfRange,
            14 => Self::RecursionLimit,
            15 => Self::SlobBudgetExceeded,
            16 => Self::AssertFailed,
            17 => Self::AllocationLimit,
            _ => Self::NullIndirectCallee,
        }
    }

    /// Formats a diagnostic message matching HR-Lang interpreter error conventions.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::IntOverflowAdd => {
                "💥 Integer overflow during addition! HR is auditing your ambition. 📈"
            }
            Self::IntOverflowSub => {
                "💥 Integer overflow during subtraction! HR is auditing your ambition. 📈"
            }
            Self::IntOverflowMul => {
                "💥 Integer overflow during multiplication! HR is auditing your ambition. 📈"
            }
            Self::IntOverflowDiv => {
                "💥 Integer overflow during division! HR is auditing your ambition. 📈"
            }
            Self::IntOverflowMod => {
                "💥 Integer overflow during modulo! HR is auditing your ambition. 📈"
            }
            Self::IntOverflowNeg => {
                "💥 Integer overflow during negation! HR is auditing your ambition. 📈"
            }
            Self::DivByZero => "💥 Division by zero! 🚫",
            Self::ModByZero => "💥 Modulo by zero. 🚫",
            Self::ShiftOutOfRange => {
                "💥 Shift amount out of range (0..=63). Don't shift reality that hard! 🔢"
            }
            Self::PowNegativeExp => "💥 Negative integer exponent. ➖",
            Self::PowExpTooLarge => "💥 Exponent too large! 📈",
            Self::PowOverflow => "💥 Exponentiation overflow! HR is auditing your ambition. 📈",
            Self::BoundsOutOfRange => "💥 Array index out of bounds! Stay in your lane!",
            Self::RecursionLimit => {
                "💥 Recursion limit exceeded! You've had too many meetings about meetings. 📈"
            }
            Self::SlobBudgetExceeded => "💥 SLOB step budget exceeded!",
            Self::AssertFailed => "💥 Assertion failed (bet).",
            Self::AllocationLimit => "💥 JIT arena allocation limit exceeded.",
            Self::NullIndirectCallee => "💥 Invalid indirect closure/function target.",
        }
    }
}

/// 3-word MIR array header matching `src/mir/wasm64/array_helpers.rs` (`{len, cap, data_ptr}`).
#[repr(C)]
pub struct CitArrayHdr {
    pub len: i64,
    pub cap: i64,
    pub data_ptr: *mut i64,
}

impl CitArrayHdr {
    pub const LEN_OFFSET: i32 = core::mem::offset_of!(Self, len) as i32;
    pub const CAP_OFFSET: i32 = core::mem::offset_of!(Self, cap) as i32;
    pub const DATA_OFFSET: i32 = core::mem::offset_of!(Self, data_ptr) as i32;
}

/// 4-word MIR string header (`len` in bytes at offset `0` so `Len` shares offset `0` with arrays,
/// `ptr` at offset `8`, `cap` at offset `16` where `cap == 0` marks immutable/shared strings and
/// `cap > 0` marks a uniquely owned growable `Vec<u8>` buffer at `CitArena::growable_strs[slot_id]`).
#[repr(C)]
pub struct CitStrHdr {
    pub len: i64,
    pub ptr: *mut u8,
    pub cap: i64,
    pub slot_id: i64,
}

impl CitStrHdr {
    pub const LEN_OFFSET: i32 = core::mem::offset_of!(Self, len) as i32;
    pub const PTR_OFFSET: i32 = core::mem::offset_of!(Self, ptr) as i32;
    pub const CAP_OFFSET: i32 = core::mem::offset_of!(Self, cap) as i32;
    pub const SLOT_ID_OFFSET: i32 = core::mem::offset_of!(Self, slot_id) as i32;
}

const _: () = {
    assert!(core::mem::offset_of!(CitArrayHdr, len) == 0);
    assert!(core::mem::offset_of!(CitArrayHdr, cap) == 8);
    assert!(core::mem::offset_of!(CitArrayHdr, data_ptr) == 16);
    assert!(core::mem::offset_of!(CitStrHdr, len) == 0);
    assert!(core::mem::offset_of!(CitStrHdr, ptr) == 8);
    assert!(core::mem::offset_of!(CitStrHdr, cap) == 16);
    assert!(core::mem::offset_of!(CitStrHdr, slot_id) == 24);
    assert!(core::mem::size_of::<CitStrHdr>() == STR_HDR_WORDS * 8);
};

const SLOB_MAX_STRIKES: usize = 3;
const SLOB_GRADUATION_PASSES: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CitSlobEntry {
    Satisfactory,
    OnSlob {
        strikes: usize,
        limit_steps: u64,
        consecutive_passes: usize,
    },
    Fired,
}

/// Bump-allocated 8-byte aligned arena owning all aggregates, arrays, and dynamic strings
/// created during a single CIT JIT invocation, freed cleanly on drop.
#[derive(Default)]
pub struct CitArena {
    chunks: Vec<Box<[i64]>>,
    cursor: usize,
    extra_bytes: Vec<Box<[u8]>>,
    growable_strs: Vec<Vec<u8>>,
    slob_states: rustc_hash::FxHashMap<u32, CitSlobEntry>,
}

impl CitArena {
    /// Creates an empty arena.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets all arena allocations while leaving empty containers untouched (zero-cost no-op for
    /// pure-scalar runs that never allocate).
    #[inline]
    pub fn reset(&mut self) {
        if !self.chunks.is_empty() {
            self.chunks.clear();
            self.cursor = 0;
        }
        if !self.extra_bytes.is_empty() {
            self.extra_bytes.clear();
        }
        if !self.growable_strs.is_empty() {
            self.growable_strs.clear();
        }
        if !self.slob_states.is_empty() {
            self.slob_states.clear();
        }
    }

    /// Allocates `words` zeroed 8-byte words and returns a stable pointer for the arena's lifetime.
    pub fn alloc_words(&mut self, words: usize) -> Option<*mut i64> {
        let count = words.max(1);
        if count > MAX_ARRAY_ELEMS + 4 {
            return None;
        }
        if let Some(last) = self.chunks.last_mut() {
            if self.cursor.saturating_add(count) <= last.len() {
                let start = self.cursor;
                self.cursor += count;
                // SAFETY: `start < last.len()` and `start + count <= last.len()`.
                return Some(unsafe { last.as_mut_ptr().add(start) });
            }
        }
        let alloc_len = count.max(ARENA_CHUNK_WORDS);
        let mut chunk = vec![0i64; alloc_len].into_boxed_slice();
        let ptr = chunk.as_mut_ptr();
        self.chunks.push(chunk);
        self.cursor = count;
        Some(ptr)
    }

    /// Interns `bytes` into the arena as an immutable string (`cap == 0`) and returns a pointer to
    /// its [`CitStrHdr`]. Short strings (`<= INLINE_STR_MAX_BYTES`) are bump-allocated inline with
    /// zero extra heap allocations.
    pub fn alloc_str(&mut self, bytes: &[u8]) -> Option<i64> {
        if bytes.len() > MAX_STR_BYTES {
            return None;
        }
        if bytes.len() <= INLINE_STR_MAX_BYTES {
            let data_words = bytes.len().div_ceil(8);
            let base = self.alloc_words(STR_HDR_WORDS + data_words)?;
            let hdr_ptr = base.cast::<CitStrHdr>();
            // SAFETY: `base` owns `STR_HDR_WORDS + data_words` 8-byte words in this arena.
            let data_ptr = unsafe { base.add(STR_HDR_WORDS).cast::<u8>() };
            if !bytes.is_empty() {
                // SAFETY: `data_ptr` has `data_words * 8 >= bytes.len()` non-overlapping bytes.
                unsafe {
                    core::ptr::copy_nonoverlapping(bytes.as_ptr(), data_ptr, bytes.len());
                }
            }
            // SAFETY: `hdr_ptr` points to 32 bytes freshly allocated in this arena.
            unsafe {
                (*hdr_ptr).len = bytes.len() as i64;
                (*hdr_ptr).ptr = if bytes.is_empty() {
                    core::ptr::null_mut()
                } else {
                    data_ptr
                };
                (*hdr_ptr).cap = 0;
                (*hdr_ptr).slot_id = -1;
            }
            return Some(hdr_ptr as usize as i64);
        }
        self.alloc_str_from_vec(bytes.to_vec())
    }

    /// Takes ownership of an already-sized `Vec<u8>` as an immutable arena string (`cap == 0`)
    /// with zero secondary copy.
    pub fn alloc_str_from_vec(&mut self, bytes: Vec<u8>) -> Option<i64> {
        if bytes.len() > MAX_STR_BYTES {
            return None;
        }
        let len = bytes.len();
        let boxed = bytes.into_boxed_slice();
        let data_ptr = boxed.as_ptr().cast_mut();
        self.extra_bytes.push(boxed);
        let hdr_ptr = self.alloc_words(STR_HDR_WORDS)?.cast::<CitStrHdr>();
        // SAFETY: `hdr_ptr` points to 32 bytes freshly allocated in this arena.
        unsafe {
            (*hdr_ptr).len = len as i64;
            (*hdr_ptr).ptr = data_ptr;
            (*hdr_ptr).cap = 0;
            (*hdr_ptr).slot_id = -1;
        }
        Some(hdr_ptr as usize as i64)
    }

    /// Allocates a uniquely owned growable string buffer (`cap > 0`) initialized with `a` + `b`.
    ///
    /// # Safety
    /// `a_ptr`/`a_len` and `b_ptr`/`b_len` must describe valid readable byte ranges whenever their
    /// respective length is non-zero.
    unsafe fn alloc_growable_str_parts(
        &mut self,
        a_ptr: *const u8,
        a_len: usize,
        b_ptr: *const u8,
        b_len: usize,
        total: usize,
    ) -> Option<i64> {
        if total > MAX_STR_BYTES {
            return None;
        }
        let init_cap = total
            .next_power_of_two()
            .clamp(GROWABLE_STR_MIN_CAP, MAX_STR_BYTES);
        let mut buf = Vec::with_capacity(init_cap);
        if a_len > 0 && !a_ptr.is_null() {
            buf.extend_from_slice(core::slice::from_raw_parts(a_ptr, a_len));
        }
        if b_len > 0 && !b_ptr.is_null() {
            buf.extend_from_slice(core::slice::from_raw_parts(b_ptr, b_len));
        }
        let data_ptr = buf.as_mut_ptr();
        let actual_cap = buf.capacity();
        let slot_id = self.growable_strs.len() as i64;
        self.growable_strs.push(buf);
        let hdr_ptr = self.alloc_words(STR_HDR_WORDS)?.cast::<CitStrHdr>();
        (*hdr_ptr).len = total as i64;
        (*hdr_ptr).ptr = data_ptr;
        (*hdr_ptr).cap = actual_cap as i64;
        (*hdr_ptr).slot_id = slot_id;
        Some(hdr_ptr as usize as i64)
    }
}

/// Optional stdout/stderr output sink (live stdio when `None`, captured lines when `Some`).
pub enum OutputSink {
    Stdio,
    Captured {
        stdout: Vec<String>,
        stderr: Vec<String>,
    },
}

/// Host execution context passed in `arg0` (`rdi`/`x0`) to every CIT-compiled MIR function.
#[repr(C)]
pub struct CitVmCtx {
    pub status: u64,
    pub call_depth: u64,
    pub max_call_depth: u64,
    pub globals_ptr: *mut i64,
    pub globals_len: u64,
    pub fn_table_ptr: *const usize,
    pub fn_table_len: u64,
    pub slob_steps: u64,
    pub slob_active: u64,
    arena_ptr: *mut CitArena,
    sink_ptr: *mut OutputSink,
    strings_ptr: *const i64,
    strings_len: u64,
}

impl CitVmCtx {
    pub const STATUS_OFFSET: i32 = core::mem::offset_of!(Self, status) as i32;
    pub const CALL_DEPTH_OFFSET: i32 = core::mem::offset_of!(Self, call_depth) as i32;
    pub const MAX_CALL_DEPTH_OFFSET: i32 = core::mem::offset_of!(Self, max_call_depth) as i32;
    pub const GLOBALS_PTR_OFFSET: i32 = core::mem::offset_of!(Self, globals_ptr) as i32;
    pub const FN_TABLE_PTR_OFFSET: i32 = core::mem::offset_of!(Self, fn_table_ptr) as i32;
    pub const FN_TABLE_LEN_OFFSET: i32 = core::mem::offset_of!(Self, fn_table_len) as i32;
    pub const SLOB_STEPS_OFFSET: i32 = core::mem::offset_of!(Self, slob_steps) as i32;
    pub const SLOB_ACTIVE_OFFSET: i32 = core::mem::offset_of!(Self, slob_active) as i32;
    pub const STRINGS_PTR_OFFSET: i32 = core::mem::offset_of!(Self, strings_ptr) as i32;

    /// Constructs a scoped [`CitVmCtx`] backed by caller-owned slices and arena.
    pub fn new(
        max_call_depth: u64,
        globals: &mut [i64],
        fn_table: &[usize],
        strings: &[i64],
        arena: &mut CitArena,
        sink: &mut OutputSink,
    ) -> Self {
        Self {
            status: CitTrapStatus::Ok as u64,
            call_depth: 0,
            max_call_depth,
            globals_ptr: globals.as_mut_ptr(),
            globals_len: globals.len() as u64,
            fn_table_ptr: fn_table.as_ptr(),
            fn_table_len: fn_table.len() as u64,
            slob_steps: 0,
            slob_active: 0,
            arena_ptr: core::ptr::from_mut(arena),
            sink_ptr: core::ptr::from_mut(sink),
            strings_ptr: strings.as_ptr(),
            strings_len: strings.len() as u64,
        }
    }

    /// Reads the typed trap status recorded during execution.
    #[must_use]
    pub const fn trap_status(&self) -> CitTrapStatus {
        CitTrapStatus::from_raw(self.status)
    }

    #[inline]
    unsafe fn set_trap(&mut self, status: CitTrapStatus) -> i64 {
        if self.status == CitTrapStatus::Ok as u64 {
            self.status = status as u64;
        }
        0
    }

    #[inline]
    unsafe fn write_line(&mut self, text: &str, is_stderr: bool) {
        if self.sink_ptr.is_null() {
            return;
        }
        match &mut *self.sink_ptr {
            OutputSink::Stdio => {
                if is_stderr {
                    let mut err = std::io::stderr().lock();
                    if let Err(io_err) = writeln!(err, "{text}") {
                        eprintln!("cit stderr write error: {io_err}");
                    }
                } else {
                    let mut out = std::io::stdout().lock();
                    if let Err(io_err) = writeln!(out, "{text}") {
                        if io_err.kind() != std::io::ErrorKind::BrokenPipe {
                            eprintln!("cit stdout write error: {io_err}");
                        }
                    }
                }
            }
            OutputSink::Captured { stdout, stderr } => {
                if is_stderr {
                    stderr.push(text.to_string());
                } else {
                    stdout.push(text.to_string());
                }
            }
        }
    }
}

/// Reads a raw `(ptr, len)` pair from a [`CitStrHdr`] word produced inside `CitArena`.
///
/// # Safety
/// `raw` must be `0` or a valid pointer to an initialized [`CitStrHdr`] alive for the call.
#[inline]
unsafe fn read_str_raw(raw: i64) -> (*const u8, usize) {
    if raw == 0 {
        return (core::ptr::null(), 0);
    }
    let hdr = &*(raw as usize as *const CitStrHdr);
    if hdr.len <= 0 || hdr.ptr.is_null() {
        return (core::ptr::null(), 0);
    }
    (hdr.ptr.cast_const(), hdr.len as usize)
}

/// Reads a UTF-8 slice from a [`CitStrHdr`] word produced inside `CitArena`.
///
/// # Safety
/// `raw` must be `0` or a valid pointer to an initialized [`CitStrHdr`] alive for the call.
unsafe fn read_str_slice<'a>(raw: i64) -> &'a [u8] {
    let (ptr, len) = read_str_raw(raw);
    if len == 0 || ptr.is_null() {
        return &[];
    }
    core::slice::from_raw_parts(ptr, len)
}

/// Formats an unsigned `u64` into a 24-byte stack buffer using [`DEC_PAIRS`] with zero heap allocs.
#[inline]
fn format_u64_dec(mut n: u64, buf: &mut [u8; 24]) -> &[u8] {
    let mut pos = buf.len();
    while n >= 100 {
        let rem = ((n % 100) as usize) * 2;
        n /= 100;
        pos -= 2;
        buf[pos] = DEC_PAIRS[rem];
        buf[pos + 1] = DEC_PAIRS[rem + 1];
    }
    if n >= 10 {
        let rem = (n as usize) * 2;
        pos -= 2;
        buf[pos] = DEC_PAIRS[rem];
        buf[pos + 1] = DEC_PAIRS[rem + 1];
    } else {
        pos -= 1;
        buf[pos] = b'0' + (n as u8);
    }
    &buf[pos..]
}

/// Formats a signed `i64` (including `i64::MIN`) into a 24-byte stack buffer with zero heap allocs.
#[inline]
fn format_i64_dec(val: i64, buf: &mut [u8; 24]) -> &[u8] {
    let mut n = val.unsigned_abs();
    let mut pos = buf.len();
    while n >= 100 {
        let rem = ((n % 100) as usize) * 2;
        n /= 100;
        pos -= 2;
        buf[pos] = DEC_PAIRS[rem];
        buf[pos + 1] = DEC_PAIRS[rem + 1];
    }
    if n >= 10 {
        let rem = (n as usize) * 2;
        pos -= 2;
        buf[pos] = DEC_PAIRS[rem];
        buf[pos + 1] = DEC_PAIRS[rem + 1];
    } else {
        pos -= 1;
        buf[pos] = b'0' + (n as u8);
    }
    if val < 0 {
        pos -= 1;
        buf[pos] = b'-';
    }
    &buf[pos..]
}

/// Formats an `f64` consistently with HR-Lang's interpreter / Rust display rules.
fn format_hr_f64(val: f64) -> String {
    if val == 0.0 && val.is_sign_negative() {
        String::from("-0")
    } else {
        format!("{val}")
    }
}

/// Allocates `words` zeroed 8-byte words from `ctx`'s arena.
///
/// # Safety
/// `ctx` must be a valid pointer to a live [`CitVmCtx`].
pub unsafe extern "C" fn cit_rt_alloc_words(ctx: *mut CitVmCtx, words: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if words < 0 || ctx_ref.arena_ptr.is_null() {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    let arena = &mut *ctx_ref.arena_ptr;
    match arena.alloc_words(words as usize) {
        Some(ptr) => ptr as usize as i64,
        None => ctx_ref.set_trap(CitTrapStatus::AllocationLimit),
    }
}

/// Appends `value` in place onto an array header allocated in `ctx`'s arena.
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`] and `hdr_raw` a valid [`CitArrayHdr`] pointer.
pub unsafe extern "C" fn cit_rt_array_push(ctx: *mut CitVmCtx, hdr_raw: i64, value: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if hdr_raw == 0 || ctx_ref.arena_ptr.is_null() {
        return ctx_ref.set_trap(CitTrapStatus::BoundsOutOfRange);
    }
    let hdr = &mut *(hdr_raw as usize as *mut CitArrayHdr);
    let len = hdr.len.max(0) as usize;
    let cap = hdr.cap.max(0) as usize;
    if len >= cap {
        let new_cap = if cap == 0 {
            ARRAY_INIT_GROW_CAP
        } else {
            cap.saturating_mul(2)
        };
        if new_cap > MAX_ARRAY_ELEMS {
            return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
        }
        let arena = &mut *ctx_ref.arena_ptr;
        let Some(new_data) = arena.alloc_words(new_cap) else {
            return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
        };
        if len > 0 && !hdr.data_ptr.is_null() {
            core::ptr::copy_nonoverlapping(hdr.data_ptr, new_data, len);
        }
        hdr.data_ptr = new_data;
        hdr.cap = new_cap as i64;
    }
    *hdr.data_ptr.add(len) = value;
    hdr.len = (len + 1) as i64;
    hdr_raw
}

/// Pops the trailing element from an array header (returning `0` when empty; MIR checks `len > 0`).
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`] and `hdr_raw` a valid [`CitArrayHdr`] pointer.
pub unsafe extern "C" fn cit_rt_array_pop(ctx: *mut CitVmCtx, hdr_raw: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if hdr_raw == 0 {
        return ctx_ref.set_trap(CitTrapStatus::BoundsOutOfRange);
    }
    let hdr = &mut *(hdr_raw as usize as *mut CitArrayHdr);
    if hdr.len <= 0 || hdr.data_ptr.is_null() {
        return 0;
    }
    let next_len = (hdr.len - 1) as usize;
    hdr.len = next_len as i64;
    *hdr.data_ptr.add(next_len)
}

/// Deep-copies an array header and its live `len` words.
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`] and `hdr_raw` a valid [`CitArrayHdr`] pointer.
pub unsafe extern "C" fn cit_rt_array_clone(ctx: *mut CitVmCtx, hdr_raw: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if hdr_raw == 0 || ctx_ref.arena_ptr.is_null() {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    let src = &*(hdr_raw as usize as *const CitArrayHdr);
    let len = src.len.max(0) as usize;
    let arena = &mut *ctx_ref.arena_ptr;
    let Some(dst_words) = arena.alloc_words(3 + len) else {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    };
    let dst_hdr = dst_words.cast::<CitArrayHdr>();
    let dst_data = dst_words.add(3);
    if len > 0 && !src.data_ptr.is_null() {
        core::ptr::copy_nonoverlapping(src.data_ptr, dst_data, len);
    }
    (*dst_hdr).len = len as i64;
    (*dst_hdr).cap = len as i64;
    (*dst_hdr).data_ptr = dst_data;
    dst_hdr as usize as i64
}

/// Concatenates two [`CitStrHdr`] strings into a fresh immutable string in `ctx`'s arena
/// with a single allocation and single byte copy.
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`], and `a`/`b` valid [`CitStrHdr`] pointers or `0`.
pub unsafe extern "C" fn cit_rt_str_concat(ctx: *mut CitVmCtx, a: i64, b: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if ctx_ref.arena_ptr.is_null() {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    let (a_ptr, a_len) = read_str_raw(a);
    let (b_ptr, b_len) = read_str_raw(b);
    let Some(total) = a_len.checked_add(b_len) else {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    };
    if total > MAX_STR_BYTES {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    let arena = &mut *ctx_ref.arena_ptr;
    if total <= INLINE_STR_MAX_BYTES {
        let data_words = total.div_ceil(8);
        let Some(base) = arena.alloc_words(STR_HDR_WORDS + data_words) else {
            return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
        };
        let hdr_ptr = base.cast::<CitStrHdr>();
        let dst = base.add(STR_HDR_WORDS).cast::<u8>();
        if a_len > 0 && !a_ptr.is_null() {
            core::ptr::copy_nonoverlapping(a_ptr, dst, a_len);
        }
        if b_len > 0 && !b_ptr.is_null() {
            core::ptr::copy_nonoverlapping(b_ptr, dst.add(a_len), b_len);
        }
        (*hdr_ptr).len = total as i64;
        (*hdr_ptr).ptr = if total == 0 {
            core::ptr::null_mut()
        } else {
            dst
        };
        (*hdr_ptr).cap = 0;
        (*hdr_ptr).slot_id = -1;
        return hdr_ptr as usize as i64;
    }
    let mut combined = Vec::with_capacity(total);
    if a_len > 0 && !a_ptr.is_null() {
        combined.extend_from_slice(core::slice::from_raw_parts(a_ptr, a_len));
    }
    if b_len > 0 && !b_ptr.is_null() {
        combined.extend_from_slice(core::slice::from_raw_parts(b_ptr, b_len));
    }
    match arena.alloc_str_from_vec(combined) {
        Some(ptr) => ptr,
        None => ctx_ref.set_trap(CitTrapStatus::AllocationLimit),
    }
}

/// Appends `rhs_raw` onto `lhs_raw` in amortized O(1) time when `lhs_raw` is a uniquely owned
/// growable buffer (`cap > 0`), or promotes an immutable/frozen `lhs_raw` (`cap == 0`) into a
/// fresh growable buffer (`cap = total.next_power_of_two().max(64)`) so subsequent loop appends
/// run in-place. Safely handles self-append (`s ~> s o_o s`).
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`], and `lhs_raw`/`rhs_raw` valid [`CitStrHdr`] pointers or `0`.
pub unsafe extern "C" fn cit_rt_str_append(ctx: *mut CitVmCtx, lhs_raw: i64, rhs_raw: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if ctx_ref.arena_ptr.is_null() {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    let (rhs_ptr, rhs_len) = read_str_raw(rhs_raw);
    let arena = &mut *ctx_ref.arena_ptr;

    if lhs_raw != 0 {
        let lhs_hdr = &mut *(lhs_raw as usize as *mut CitStrHdr);
        if lhs_hdr.cap > 0 && lhs_hdr.slot_id >= 0 {
            if let Some(buf) = arena.growable_strs.get_mut(lhs_hdr.slot_id as usize) {
                if rhs_len == 0 {
                    return lhs_raw;
                }
                let cur_len = buf.len();
                let Some(total) = cur_len.checked_add(rhs_len) else {
                    return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
                };
                if total > MAX_STR_BYTES {
                    return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
                }
                if lhs_raw == rhs_raw || rhs_ptr == buf.as_ptr() {
                    let copy_len = rhs_len.min(cur_len);
                    buf.reserve(copy_len);
                    buf.extend_from_within(..copy_len);
                } else {
                    buf.reserve(rhs_len);
                    buf.extend_from_slice(core::slice::from_raw_parts(rhs_ptr, rhs_len));
                }
                lhs_hdr.len = buf.len() as i64;
                lhs_hdr.ptr = buf.as_mut_ptr();
                lhs_hdr.cap = buf.capacity() as i64;
                return lhs_raw;
            }
        }
    }

    let (lhs_ptr, lhs_len) = read_str_raw(lhs_raw);
    let Some(total) = lhs_len.checked_add(rhs_len) else {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    };
    if total > MAX_STR_BYTES {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    match arena.alloc_growable_str_parts(lhs_ptr, lhs_len, rhs_ptr, rhs_len, total) {
        Some(ptr) => ptr,
        None => ctx_ref.set_trap(CitTrapStatus::AllocationLimit),
    }
}

/// Compares two [`CitStrHdr`] strings for byte equality (`1` if equal, `0` otherwise).
///
/// # Safety
/// `a` and `b` must be valid [`CitStrHdr`] pointers or `0`.
pub unsafe extern "C" fn cit_rt_str_eq(a: i64, b: i64) -> i64 {
    i64::from(read_str_slice(a) == read_str_slice(b))
}

/// Returns byte length of a [`CitStrHdr`] string.
///
/// # Safety
/// `s` must be a valid [`CitStrHdr`] pointer or `0`.
pub unsafe extern "C" fn cit_rt_str_len(s: i64) -> i64 {
    read_str_slice(s).len() as i64
}

/// Converts a scalar value to a [`CitStrHdr`] string (`kind`: 0=i64, 1=u64, 2=f64, 3=bool, 4=char).
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`].
pub unsafe extern "C" fn cit_rt_to_str(ctx: *mut CitVmCtx, raw: i64, kind: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if ctx_ref.arena_ptr.is_null() {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    let arena = &mut *ctx_ref.arena_ptr;
    let allocated = match kind {
        k if k == CitStrConvKind::SignedInt as i64 => {
            let mut buf = [0u8; 24];
            arena.alloc_str(format_i64_dec(raw, &mut buf))
        }
        k if k == CitStrConvKind::UnsignedInt as i64 => {
            let mut buf = [0u8; 24];
            arena.alloc_str(format_u64_dec(raw as u64, &mut buf))
        }
        k if k == CitStrConvKind::Float as i64 => {
            let text = format_hr_f64(f64::from_bits(raw as u64));
            arena.alloc_str(text.as_bytes())
        }
        k if k == CitStrConvKind::Bool as i64 => {
            arena.alloc_str(if raw != 0 { b"love" } else { b"nah" })
        }
        k if k == CitStrConvKind::Char as i64 => {
            let mut buf = [0u8; 4];
            let bytes = if let Some(ch) = char::from_u32(raw as u32) {
                ch.encode_utf8(&mut buf).as_bytes()
            } else {
                b"\0"
            };
            arena.alloc_str(bytes)
        }
        _ => {
            let mut buf = [0u8; 24];
            arena.alloc_str(format_i64_dec(raw, &mut buf))
        }
    };
    match allocated {
        Some(ptr) => ptr,
        None => ctx_ref.set_trap(CitTrapStatus::AllocationLimit),
    }
}

/// Reads one line from stdin (trimmed of trailing `\r\n`) into a [`CitStrHdr`].
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`].
pub unsafe extern "C" fn cit_rt_read_line(ctx: *mut CitVmCtx) -> i64 {
    let ctx_ref = &mut *ctx;
    if ctx_ref.arena_ptr.is_null() {
        return ctx_ref.set_trap(CitTrapStatus::AllocationLimit);
    }
    let mut line = String::new();
    if let Err(err) = std::io::stdin().read_line(&mut line) {
        eprintln!("cit stdin read error: {err}");
    }
    let trimmed = line.trim_end_matches(['\r', '\n']);
    let arena = &mut *ctx_ref.arena_ptr;
    match arena.alloc_str(trimmed.as_bytes()) {
        Some(ptr) => ptr,
        None => ctx_ref.set_trap(CitTrapStatus::AllocationLimit),
    }
}

/// Prints a formatted value (`kind`: 0=i64, 1=u64, 2=f64, 3=bool, 4=char, 5=str, 6=int_array,
/// 7=str_array, 8=bool_array).
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`], and `raw` must match `kind`.
pub unsafe extern "C" fn cit_rt_print(
    ctx: *mut CitVmCtx,
    raw: i64,
    kind: i64,
    is_stderr: i64,
) -> i64 {
    let ctx_ref = &mut *ctx;
    let err_flag = is_stderr != 0;
    let formatted = match kind {
        k if k == CitPrintKind::SignedInt as i64 => format!("{raw}"),
        k if k == CitPrintKind::UnsignedInt as i64 => format!("{}", raw as u64),
        k if k == CitPrintKind::Float as i64 => format_hr_f64(f64::from_bits(raw as u64)),
        k if k == CitPrintKind::Bool as i64 => String::from(if raw != 0 { "love" } else { "nah" }),
        k if k == CitPrintKind::Char as i64 => match char::from_u32(raw as u32) {
            Some(ch) => ch.to_string(),
            None => String::from("\0"),
        },
        k if k == CitPrintKind::Str as i64 => {
            String::from_utf8_lossy(read_str_slice(raw)).into_owned()
        }
        k if k == CitPrintKind::IntArray as i64
            || k == CitPrintKind::StrArray as i64
            || k == CitPrintKind::BoolArray as i64 =>
        {
            if raw == 0 {
                String::from("[]")
            } else {
                let hdr = &*(raw as usize as *const CitArrayHdr);
                let len = hdr.len.max(0) as usize;
                let mut out = String::from("[");
                if len > 0 && !hdr.data_ptr.is_null() {
                    let elems = core::slice::from_raw_parts(hdr.data_ptr, len);
                    for (idx, &elem) in elems.iter().enumerate() {
                        if idx > 0 {
                            out.push_str(", ");
                        }
                        if k == CitPrintKind::IntArray as i64 {
                            out.push_str(&format!("{elem}"));
                        } else if k == CitPrintKind::StrArray as i64 {
                            out.push_str(&String::from_utf8_lossy(read_str_slice(elem)));
                        } else {
                            out.push_str(if elem != 0 { "love" } else { "nah" });
                        }
                    }
                }
                out.push(']');
                out
            }
        }
        _ => format!("{raw}"),
    };
    ctx_ref.write_line(&formatted, err_flag);
    0
}

/// Parses a CIT MIR string to signed `i64` (matching `hr_runtime::hr_str_to_int` semantics).
///
/// # Safety
/// `raw` must be `0` or a valid pointer to a [`CitStrHdr`].
pub unsafe extern "C" fn cit_rt_str_to_int(raw: i64) -> i64 {
    let bytes = read_str_slice(raw);
    let text = String::from_utf8_lossy(bytes);
    match text.trim().parse::<i64>() {
        Ok(v) => v,
        Err(err) => {
            eprintln!("[HR-Runtime] cit_rt_str_to_int parse error for '{text}': {err}");
            0
        }
    }
}

/// Parses a CIT MIR string to `f64` bits stored in `i64` (matching `hr_runtime::hr_str_to_float`).
///
/// # Safety
/// `raw` must be `0` or a valid pointer to a [`CitStrHdr`].
pub unsafe extern "C" fn cit_rt_str_to_float(raw: i64) -> i64 {
    let bytes = read_str_slice(raw);
    let text = String::from_utf8_lossy(bytes);
    let val = match text.trim().parse::<f64>() {
        Ok(v) => v,
        Err(err) => {
            eprintln!("[HR-Runtime] cit_rt_str_to_float parse error for '{text}': {err}");
            0.0
        }
    };
    val.to_bits() as i64
}

/// Checks whether `fn_id` was fired under the 3-strike `slob(N)` state machine and returns the
/// caller's current `slob_steps` snapshot.
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`].
pub unsafe extern "C" fn cit_rt_slob_enter(ctx: *mut CitVmCtx, fn_id: i64) -> i64 {
    let ctx_ref = &mut *ctx;
    if !ctx_ref.arena_ptr.is_null() {
        let arena = &mut *ctx_ref.arena_ptr;
        if arena.slob_states.get(&(fn_id as u32)) == Some(&CitSlobEntry::Fired) {
            return ctx_ref.set_trap(CitTrapStatus::SlobBudgetExceeded);
        }
    }
    ctx_ref.slob_steps as i64
}

/// Evaluates elapsed `slob(N)` steps at function exit using the native 3-strike / 2-pass
/// graduation policy matching `hr_runtime::slob`.
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`].
pub unsafe extern "C" fn cit_rt_slob_exit(
    ctx: *mut CitVmCtx,
    fn_id: i64,
    limit_steps: i64,
    start_steps: i64,
) -> i64 {
    let ctx_ref = &mut *ctx;
    if ctx_ref.status != CitTrapStatus::Ok as u64 || ctx_ref.arena_ptr.is_null() {
        return 0;
    }
    let limit = limit_steps.max(0) as u64;
    let elapsed = ctx_ref.slob_steps.saturating_sub(start_steps.max(0) as u64);
    let arena = &mut *ctx_ref.arena_ptr;
    let key = fn_id as u32;
    let cur = match arena.slob_states.get(&key).copied() {
        Some(entry) => entry,
        None => CitSlobEntry::Satisfactory,
    };
    let next = match cur {
        CitSlobEntry::Satisfactory if elapsed > limit => CitSlobEntry::OnSlob {
            strikes: 1,
            limit_steps: limit,
            consecutive_passes: 0,
        },
        CitSlobEntry::Satisfactory => CitSlobEntry::Satisfactory,
        CitSlobEntry::OnSlob {
            mut strikes,
            limit_steps: stored_limit,
            mut consecutive_passes,
        } => {
            if elapsed > stored_limit {
                strikes += 1;
                consecutive_passes = 0;
                if strikes >= SLOB_MAX_STRIKES {
                    CitSlobEntry::Fired
                } else {
                    CitSlobEntry::OnSlob {
                        strikes,
                        limit_steps: stored_limit,
                        consecutive_passes,
                    }
                }
            } else {
                consecutive_passes += 1;
                if consecutive_passes >= SLOB_GRADUATION_PASSES {
                    CitSlobEntry::Satisfactory
                } else {
                    CitSlobEntry::OnSlob {
                        strikes,
                        limit_steps: stored_limit,
                        consecutive_passes,
                    }
                }
            }
        }
        CitSlobEntry::Fired => CitSlobEntry::Fired,
    };
    arena.slob_states.insert(key, next);
    0
}

/// Integer exponentiation with checked (`checked != 0`) or wrapping (`checked == 0`) overflow.
///
/// # Safety
/// `ctx` must be a valid [`CitVmCtx`].
pub unsafe extern "C" fn cit_rt_pow_i64(
    ctx: *mut CitVmCtx,
    base: i64,
    exp: i64,
    checked: i64,
) -> i64 {
    let ctx_ref = &mut *ctx;
    if exp < 0 {
        return if checked != 0 {
            ctx_ref.set_trap(CitTrapStatus::PowNegativeExp)
        } else {
            0
        };
    }
    if checked != 0 {
        let Ok(e_u32) = u32::try_from(exp) else {
            return ctx_ref.set_trap(CitTrapStatus::PowExpTooLarge);
        };
        match base.checked_pow(e_u32) {
            Some(v) => v,
            None => ctx_ref.set_trap(CitTrapStatus::PowOverflow),
        }
    } else {
        let mut res: i64 = 1;
        let mut b = base;
        let mut e = exp as u64;
        while e > 0 {
            if (e & 1) != 0 {
                res = res.wrapping_mul(b);
            }
            b = b.wrapping_mul(b);
            e >>= 1;
        }
        res
    }
}

/// Pure `f64` math helper (`op`: 0=sqrt, 1=floor, 2=ceil, 3=abs, 4=pow).
pub extern "C" fn cit_rt_math_f64(op: i64, a_bits: i64, b_bits: i64) -> i64 {
    let a = f64::from_bits(a_bits as u64);
    let b = f64::from_bits(b_bits as u64);
    let r = match op {
        k if k == CitMathOp::Sqrt as i64 => a.sqrt(),
        k if k == CitMathOp::Floor as i64 => a.floor(),
        k if k == CitMathOp::Ceil as i64 => a.ceil(),
        k if k == CitMathOp::Abs as i64 => a.abs(),
        k if k == CitMathOp::Pow as i64 => a.powf(b),
        _ => f64::NAN,
    };
    r.to_bits() as i64
}
