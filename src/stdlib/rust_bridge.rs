//! 🌉 Rust Bridge — Register Rust functions callable from HR-Lang.
//!
//! This module provides a registry for external Rust functions that can be
//! called directly from HR-Lang code via the `jailbreak` extern system or
//! as direct function calls.
//!
//! ## Usage from Rust
//!
//! ```no_run
//! use hr_lang::{interpreter::value::Value, stdlib::rust_bridge};
//!
//! rust_bridge::register("rust_add", |args| {
//!     // ...
//!     Ok(Value::Int(42))
//! });
//! ```
//!
//! ## Usage from HR-Lang
//!
//! ```text
//! jailbreak {{rust}} {uwu}
//!     cook rust_add |d-_-b a, d-_-b b| ~> d-_-b >_<
//! {owo}
//! ngl (rust_add 10 / 32 //) >_<
//! ```

use std::{
    collections::HashMap,
    sync::{OnceLock, RwLock},
};

use crate::interpreter::value::Value;

/// Type alias for bridge function closures.
type BridgeFn = Box<dyn Fn(Vec<Value>) -> Result<Value, String> + Send + Sync>;

/// Global registry of Rust functions callable from HR-Lang.
///
/// Thread-safe via `RwLock`. Uses `OnceLock` for lazy initialization.
/// RwLock allows concurrent reads for function calls while only
/// serializing writes (registration).
struct RustBridgeInner {
    functions: HashMap<String, BridgeFn>,
}

/// The global bridge singleton.
static BRIDGE: OnceLock<RwLock<RustBridgeInner>> = OnceLock::new();

fn bridge() -> &'static RwLock<RustBridgeInner> {
    BRIDGE.get_or_init(|| {
        let mut inner = RustBridgeInner {
            functions: HashMap::new(),
        };
        register_builtins(&mut inner);
        RwLock::new(inner)
    })
}

/// Registers a Rust function that can be called from HR-Lang code.
///
/// The function receives a `Vec<Value>` of evaluated arguments and must
/// return `Ok(Value)` on success or `Err(String)` with an HR-themed
/// error message on failure.
pub fn register<F>(name: &str, func: F)
where
    F: Fn(Vec<Value>) -> Result<Value, String> + Send + Sync + 'static,
{
    let mut guard = bridge().write().unwrap_or_else(|e| {
        eprintln!("💥 Rust bridge lock poisoned during register: {e}");
        e.into_inner()
    });
    guard.functions.insert(name.to_string(), Box::new(func));
}

/// Shared per-engine bridge callback type used for thread-scoped JIT dispatch.
pub type SharedBridgeFn = std::sync::Arc<dyn Fn(Vec<Value>) -> Result<Value, String> + Send + Sync>;

thread_local! {
    static SCOPED_BRIDGE: std::cell::RefCell<HashMap<String, SharedBridgeFn>> =
        std::cell::RefCell::new(HashMap::new());
}

struct ScopedBridgeGuard {
    prev: HashMap<String, SharedBridgeFn>,
}

impl Drop for ScopedBridgeGuard {
    fn drop(&mut self) {
        let prev = std::mem::take(&mut self.prev);
        SCOPED_BRIDGE.with(|cell| {
            *cell.borrow_mut() = prev;
        });
    }
}

/// Executes `action` with `scoped_fns` bound as thread-local bridge overrides (checked before
/// the global registry without mutating global state), restoring any prior scope on drop.
pub fn with_scoped_fns<R>(
    scoped_fns: &[(String, SharedBridgeFn)],
    action: impl FnOnce() -> R,
) -> R {
    let next: HashMap<String, SharedBridgeFn> = scoped_fns.iter().cloned().collect();
    let prev = SCOPED_BRIDGE.with(|cell| std::mem::replace(&mut *cell.borrow_mut(), next));
    let _guard = ScopedBridgeGuard { prev };
    action()
}

/// Calls a registered Rust bridge function by name.
///
/// Returns `Some(Ok(Value))` on success, `Some(Err(String))` on bridge
/// function error, or `None` if no function with that name is registered.
pub fn call(name: &str, args: Vec<Value>) -> Option<Result<Value, String>> {
    if let Some(scoped_fn) = SCOPED_BRIDGE.with(|cell| cell.borrow().get(name).cloned()) {
        return Some(scoped_fn(args));
    }
    let guard = bridge().read().unwrap_or_else(|e| {
        eprintln!("💥 Rust bridge lock poisoned during call: {e}");
        e.into_inner()
    });
    let func = guard.functions.get(name)?;
    Some(func(args))
}

/// Returns `true` if a function with the given name is registered.
pub fn is_registered(name: &str) -> bool {
    if SCOPED_BRIDGE.with(|cell| cell.borrow().contains_key(name)) {
        return true;
    }
    let guard = bridge().read().unwrap_or_else(|e| {
        eprintln!("💥 Rust bridge lock poisoned during lookup: {e}");
        e.into_inner()
    });
    guard.functions.contains_key(name)
}

/// Returns a sorted list of all registered bridge function names.
pub fn list_functions() -> Vec<String> {
    let guard = bridge().read().unwrap_or_else(|e| {
        eprintln!("💥 Rust bridge lock poisoned during list: {e}");
        e.into_inner()
    });
    let mut names: Vec<String> = guard.functions.keys().cloned().collect();
    names.sort();
    names
}

// ── Simulated flat memory for interpreter builtins ────────────────
//
// All `hr_memory_read/write_u{8,16,32,64}` builtins store data in a
// global byte-addressable HashMap.  This allows kernel HR-Lang code
// (IPC, ExFAT, networking) to run in the interpreter without real
// hardware access.

static SIM_MEMORY: std::sync::LazyLock<RwLock<HashMap<i64, u8>>> =
    std::sync::LazyLock::new(|| RwLock::new(HashMap::new()));

static SIM_FS_BASE: std::sync::LazyLock<RwLock<i64>> = std::sync::LazyLock::new(|| RwLock::new(0));
static SIM_USER_FS_BASE: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static SIM_GS_BASE: std::sync::LazyLock<RwLock<i64>> = std::sync::LazyLock::new(|| RwLock::new(0));
static SIM_CURRENT_PID: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static SIM_TSS_RSP0: std::sync::LazyLock<RwLock<i64>> = std::sync::LazyLock::new(|| RwLock::new(0));
static SIM_CR3: std::sync::LazyLock<RwLock<i64>> = std::sync::LazyLock::new(|| RwLock::new(0));
static SIM_TICKS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
static SIM_ENTROPY_CTR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static SIM_EXT_FRAME_REFS: std::sync::LazyLock<RwLock<HashMap<i64, u32>>> =
    std::sync::LazyLock::new(|| RwLock::new(HashMap::new()));

const SIM_ERR_EFAULT: i64 = -14;
const SIM_ERR_EINVAL: i64 = -22;
const SIM_PAGE_SIZE: i64 = 4_096;
const SIM_USER_ADDR_MAX: i64 = 0x0000_7FFF_FFFF_FFFF;
const SIM_CANONICAL_USER_LIMIT: u64 = 0x0000_8000_0000_0000;
const SIM_KERNEL_WINDOW_LO: i64 = 8_388_608;
const SIM_KERNEL_WINDOW_HI: i64 = 27_262_976;
const SIM_PHYS_RSVD_LO: i64 = 0x7000_0000;
const SIM_PHYS_RSVD_HI: i64 = 0x1_0000_0000;
const SIM_CPU_LOCAL_BASE: i64 = 12_058_624;
const SIM_GS_PID_OFFSET: i64 = 16;
pub const SIM_REFCOUNT_BASE: i64 = 13_107_200;
pub const SIM_REFCOUNT_MIN_PHYS: i64 = 1_879_048_192;
pub const SIM_REFCOUNT_MAX_PHYS: i64 = 2_415_919_104;
const SIM_CPU_SECURITY_ALL: i64 = 0x3FF;
const SIM_MAX_RING3_BLOB_LEN: i64 = 65_536;
const SIM_MAX_MEMSET_LEN: i64 = 16 * 1024 * 1024;

static SIM_IO_PORTS: std::sync::LazyLock<RwLock<HashMap<i64, u8>>> =
    std::sync::LazyLock::new(|| RwLock::new(HashMap::new()));

static NEXT_STR_ADDR: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(7_000_000);

/// Clears the simulated memory.  Call between interpreter runs in
/// tests to avoid leaking state.
pub fn clear_simulated_memory() {
    SIM_MEMORY.write().unwrap().clear();
    SIM_IO_PORTS.write().unwrap().clear();
    SIM_EXT_FRAME_REFS.write().unwrap().clear();
    *SIM_FS_BASE.write().unwrap() = 0;
    SIM_USER_FS_BASE.store(0, std::sync::atomic::Ordering::SeqCst);
    *SIM_GS_BASE.write().unwrap() = 0;
    SIM_CURRENT_PID.store(0, std::sync::atomic::Ordering::SeqCst);
    *SIM_TSS_RSP0.write().unwrap() = 0;
    *SIM_CR3.write().unwrap() = 0;
    SIM_TICKS.store(0, std::sync::atomic::Ordering::SeqCst);
    NEXT_STR_ADDR.store(7_000_000, std::sync::atomic::Ordering::SeqCst);
}

/// Stores a string in simulated memory and returns its address.
pub fn intern_string_in_simulated_memory(s: &str) -> i64 {
    let bytes = s.as_bytes();
    let addr = NEXT_STR_ADDR.fetch_add(
        (bytes.len() + 16) as i64,
        std::sync::atomic::Ordering::SeqCst,
    );
    let mut mem = SIM_MEMORY.write().unwrap_or_else(|err| {
        eprintln!("warning: SIM_MEMORY poisoned during intern: {err}");
        err.into_inner()
    });
    for (i, b) in bytes.iter().enumerate() {
        mem.insert(addr + i as i64, *b);
    }
    mem.insert(addr + bytes.len() as i64, 0);
    addr
}

// ── Built-in bridge functions ──────────────────────────────────────

/// Registers the default set of Rust bridge functions.
fn register_builtins(inner: &mut RustBridgeInner) {
    // I/O port stubs (serial/PS2 — no storage needed in interpreter)
    inner.functions.insert(
        "hr_io_write_u8".to_string(),
        Box::new(builtin_hr_io_write_u8),
    );
    inner
        .functions
        .insert("hr_io_read_u8".to_string(), Box::new(builtin_hr_io_read_u8));

    // Memory builtins — real storage via SIM_MEMORY
    for (name, func) in [
        (
            "hr_memory_write_u8",
            builtin_hr_memory_write_u8 as fn(Vec<Value>) -> Result<Value, String>,
        ),
        ("hr_memory_read_u8", builtin_hr_memory_read_u8),
        ("hr_memory_write_u16", builtin_hr_memory_write_u16),
        ("hr_memory_read_u16", builtin_hr_memory_read_u16),
        ("hr_memory_write_u32", builtin_hr_memory_write_u32),
        ("hr_memory_read_u32", builtin_hr_memory_read_u32),
        ("hr_memory_write_u64", builtin_hr_memory_write_u64),
        ("hr_memory_read_u64", builtin_hr_memory_read_u64),
        ("hr_memcpy", builtin_hr_memcpy),
        ("hr_memset", builtin_hr_memset),
        ("hr_avx2_stream_copy", builtin_hr_avx2_stream_copy),
        ("hr_atomic_cas", builtin_hr_atomic_cas),
        ("hr_atomic_add", builtin_hr_atomic_add),
        ("hr_atomic_load", builtin_hr_atomic_load),
        ("hr_atomic_store", builtin_hr_atomic_store),
        ("hr_set_gs_base", builtin_hr_set_gs_base),
        ("hr_set_fs_base", builtin_hr_set_fs_base),
        ("hr_get_fs_base", builtin_hr_get_fs_base),
        ("hr_get_gs_base", builtin_hr_get_gs_base),
        ("hr_read_gs_offset_u64", builtin_hr_read_gs_offset_u64),
        ("hr_write_gs_offset_u64", builtin_hr_write_gs_offset_u64),
        ("hr_set_tss_rsp0", builtin_hr_set_tss_rsp0),
        ("hr_get_tss_rsp0", builtin_hr_get_tss_rsp0),
        ("hr_get_ticks", builtin_hr_get_ticks),
        ("hr_switch_cr3", builtin_hr_switch_cr3),
        ("hr_read_cr3", builtin_hr_read_cr3),
        ("hr_hw_fence", builtin_hr_hw_fence),
        ("hr_hw_entropy_u64", builtin_hr_hw_entropy_u64),
        ("hr_frame_ref_inc", builtin_hr_frame_ref_inc),
        ("hr_frame_ref_dec", builtin_hr_frame_ref_dec),
        ("hr_copy_from_user", builtin_hr_copy_from_user),
        ("hr_copy_to_user", builtin_hr_copy_to_user),
        ("hr_cpu_security_flags", builtin_hr_cpu_security_flags),
        ("hr_get_current_pid", builtin_hr_get_current_pid),
        ("hr_set_current_pid", builtin_hr_set_current_pid),
        ("hr_get_user_fs_base", builtin_hr_get_user_fs_base),
        ("hr_set_user_fs_base", builtin_hr_set_user_fs_base),
        ("hr_ring3_run_blob", builtin_hr_ring3_run_blob),
    ] {
        inner.functions.insert(name.to_string(), Box::new(func));
    }

    // Hardware stubs — no-ops in the interpreter (CLI/test environment)
    let noop_zero = |_args: Vec<Value>| -> Result<Value, String> { Ok(Value::Int(0)) };
    for name in [
        "hr_disable_interrupts",
        "hr_enable_interrupts",
        "hr_halt",
        "hr_cpu_pause",
        "hr_pit_init",
        "hr_fxsave",
        "hr_fxrstor",
        "hr_enter_ring3",
        "hr_pml4_destroy",
        "hr_page_map",
        "hr_page_get_pte",
        "hr_page_unmap",
        "hr_guard_page_set",
        "hr_tlb_flush_range",
        "hr_broadcast_tlb_flush",
        "hr_buddy_alloc",
        "hr_buddy_free",
        "hr_buddy_init",
        "hr_acpi_find_rsdp",
        "hr_acpi_parse_madt",
        "hr_lapic_enable",
        "hr_lapic_read_id",
        "hr_lapic_send_init",
        "hr_lapic_send_sipi",
        "hr_reset_stack_and_jmp",
        "hr_arch_id",
        "hr_io_write_u32",
        "hr_io_read_u32",
        "hr_alloc_used",
        "hr_alloc_total",
        "hr_alloc_cleanup",
        "hr_print_str",
        "hr_print_int",
        "hr_free",
        "hr_pml4_create",
        "hr_save_cli",
        "hr_restore_flags",
    ] {
        inner
            .functions
            .insert(name.to_string(), Box::new(noop_zero));
    }

    for (name, val) in [
        ("hr_ap_trampoline_addr", 0x8000i64),
        ("hr_ap_trampoline_size", 4096),
        ("hr_ap_trampoline_data_offset", 0),
        ("hr_ap_entry_addr", 0x8000),
        ("hr_ap_trampoline_set_exec", 0),
        ("hr_aarch64_smp_boot_aps", 1),
        ("hr_smp_online_cpu_count", 1),
        ("hr_gui_mem_base", 12582912),
    ] {
        inner
            .functions
            .insert(name.to_string(), Box::new(move |_| Ok(Value::Int(val))));
    }
    inner.functions.insert(
        "hr_malloc".to_string(),
        Box::new(|args| {
            let size = match args.first() {
                Some(Value::Int(s)) => *s,
                _ => 4096,
            };
            let addr = NEXT_STR_ADDR.fetch_add(size + 16, std::sync::atomic::Ordering::SeqCst);
            Ok(Value::Int(addr))
        }),
    );

    // Utility bridge functions
    inner
        .functions
        .insert("rust_add".to_string(), Box::new(builtin_rust_add));
    inner
        .functions
        .insert("rust_upper".to_string(), Box::new(builtin_rust_upper));
    inner.functions.insert(
        "rust_is_positive".to_string(),
        Box::new(builtin_rust_is_positive),
    );
}

/// Adds two numbers: `rust_add(a, b) -> a + b`
///
/// Supports both integers (`d-_-b`) and floats (`d-__-b`).
fn builtin_rust_add(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 2 {
        return Err(format!(
            "💥 rust_add needs exactly 2 contractors, got {}. \
             HR requires proper headcount! 📋",
            args.len()
        ));
    }
    match (&args[0], &args[1]) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(a + b)),
        (Value::Float(a), Value::Float(b)) => Ok(Value::Float(a + b)),
        _ => Err(format!(
            "💥 rust_add needs matching number types, got {} and {}. \
             These contractors aren't compatible! 🚫",
            args[0].type_name(),
            args[1].type_name()
        )),
    }
}

/// Converts a string to uppercase: `rust_upper(s) -> s.to_uppercase()`
fn builtin_rust_upper(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 1 {
        return Err(format!(
            "💥 rust_upper needs exactly 1 contractor, got {}. \
             One employee per task! 👔",
            args.len()
        ));
    }
    match &args[0] {
        Value::Str(s) => Ok(Value::Str(s.to_uppercase())),
        _ => Err(format!(
            "💥 rust_upper needs a $_$ (string), got {}. \
             This contractor doesn't handle text! 📝",
            args[0].type_name()
        )),
    }
}

/// Checks if a number is positive: `rust_is_positive(n) -> n > 0`
fn builtin_rust_is_positive(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 1 {
        return Err(format!(
            "💥 rust_is_positive needs exactly 1 contractor, got {}. \
             This is a solo evaluation! 📊",
            args.len()
        ));
    }
    match &args[0] {
        Value::Int(n) => Ok(Value::Bool(*n > 0)),
        Value::Float(f) => Ok(Value::Bool(*f > 0.0)),
        _ => Err(format!(
            "💥 rust_is_positive needs a number, got {}. \
             Can't evaluate the positivity of a non-number! 🤔",
            args[0].type_name()
        )),
    }
}

/// FFI bridge function called from LLVM JIT code to route calls to the Rust bridge.
///
/// # Safety
/// This is unsafe as it does raw pointer operations to retrieve name and arguments.
#[no_mangle]
pub unsafe extern "C" fn hr_rust_bridge_call(
    name_ptr: *const std::os::raw::c_char,
    args_ptr: *const i64,
    types_ptr: *const i64,
    count: i64,
) -> i64 {
    if name_ptr.is_null() {
        return 0;
    }
    let name = unsafe { std::ffi::CStr::from_ptr(name_ptr) }.to_string_lossy();

    let mut arg_vals = Vec::new();
    if count > 0 && !args_ptr.is_null() && !types_ptr.is_null() {
        for i in 0..count {
            let arg_raw = unsafe { *args_ptr.add(i as usize) };
            let type_tag = unsafe { *types_ptr.add(i as usize) };

            let val = match type_tag {
                0 => Value::Int(arg_raw),
                1 => Value::Float(f64::from_bits(arg_raw as u64)),
                2 => {
                    let ptr = arg_raw as *const std::os::raw::c_char;
                    if ptr.is_null() {
                        Value::Str(String::new())
                    } else {
                        let s = unsafe { std::ffi::CStr::from_ptr(ptr) }
                            .to_string_lossy()
                            .into_owned();
                        Value::Str(s)
                    }
                }
                3 => Value::Bool(arg_raw != 0),
                _ => Value::Int(arg_raw),
            };
            arg_vals.push(val);
        }
    }

    match call(&name, arg_vals) {
        Some(Ok(v)) => match v {
            Value::Int(n) => n,
            Value::Float(f) => f.to_bits() as i64,
            Value::Bool(b) => {
                if b {
                    1
                } else {
                    0
                }
            }
            Value::Str(s) => match std::ffi::CString::new(s) {
                Ok(cs) => cs.into_raw() as i64,
                Err(err) => {
                    eprintln!("warning: bridge string contains interior NUL: {err}");
                    0
                }
            },
            Value::Void => 0,
            _ => 0,
        },
        Some(Err(e)) => {
            eprintln!("💥 Error in bridge call to {name}: {e}");
            0
        }
        None => {
            eprintln!("💥 Bridge call function {name} not found");
            0
        }
    }
}

// ── I/O port stubs (no storage — just logging) ────────────────────

fn builtin_hr_io_write_u8(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 2 {
        return Err(format!(
            "hr_io_write_u8 expects 2 arguments, got {}",
            args.len()
        ));
    }
    match (&args[0], &args[1]) {
        (Value::Int(port), Value::Int(val)) => {
            SIM_IO_PORTS.write().unwrap().insert(*port, *val as u8);
            Ok(Value::Int(0))
        }
        _ => Err("hr_io_write_u8 expects (int, int)".to_string()),
    }
}

fn builtin_hr_io_read_u8(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 1 {
        return Err(format!(
            "hr_io_read_u8 expects 1 argument, got {}",
            args.len()
        ));
    }
    match &args[0] {
        Value::Int(port) => {
            let val = SIM_IO_PORTS
                .read()
                .unwrap()
                .get(port)
                .copied()
                .map_or(0, i64::from);
            Ok(Value::Int(val))
        }
        _ => Err("hr_io_read_u8 expects int".to_string()),
    }
}

// ── Memory builtins — real byte-addressable storage ───────────────

pub fn sim_write_bytes(addr: i64, val: i64, width: usize) {
    let mut mem = SIM_MEMORY.write().unwrap();
    for i in 0..width {
        let byte = ((val >> (i * 8)) & 0xFF) as u8;
        mem.insert(addr + i as i64, byte);
    }
}

pub fn sim_read_bytes(addr: i64, width: usize) -> i64 {
    let mem = SIM_MEMORY.read().unwrap();
    let mut val: i64 = 0;
    for i in 0..width {
        let byte = mem.get(&(addr + i as i64)).copied().map_or(0, i64::from);
        val |= byte << (i * 8);
    }
    val
}

pub fn sim_read_pixels(
    addr: i64,
    pitch: usize,
    (x, y, w, h): (usize, usize, usize, usize),
    back: &mut [u32],
    front: &mut [u32],
    out_width: usize,
) {
    let mem = SIM_MEMORY.read().unwrap();
    if mem.is_empty() || pitch == 0 {
        return;
    }
    let min_addr = addr + (y * pitch) as i64 + (x * 4) as i64;
    let max_addr = addr + ((y + h) * pitch) as i64 + ((x + w) * 4) as i64;

    for (&byte_addr, &byte_val) in mem.iter() {
        if byte_addr < min_addr || byte_addr > max_addr {
            continue;
        }
        let rel_addr = byte_addr - addr;
        if rel_addr < 0 {
            continue;
        }
        let row = (rel_addr / pitch as i64) as usize;
        let col = ((rel_addr % pitch as i64) / 4) as usize;
        let byte_offset = (rel_addr % 4) as usize;
        if row < h && col < w {
            let idx = (y + row) * out_width + (x + col);
            if idx < back.len() {
                let mask = 0xFF_u32 << (byte_offset * 8);
                back[idx] = (back[idx] & !mask) | ((byte_val as u32) << (byte_offset * 8));
                front[idx] = (front[idx] & !mask) | ((byte_val as u32) << (byte_offset * 8));
            }
        }
    }
}

/// Shared helper for `hr_memory_write_u{8,16,32,64}` builtins.
fn memory_write(args: Vec<Value>, width: usize) -> Result<Value, String> {
    if args.len() != 2 {
        return Err(format!(
            "hr_memory_write_u{} expects 2 arguments, got {}",
            width * 8,
            args.len()
        ));
    }
    match (&args[0], &args[1]) {
        (Value::Int(addr), Value::Int(val)) => {
            sim_write_bytes(*addr, *val, width);
            Ok(Value::Int(0))
        }
        _ => Err(format!("hr_memory_write_u{} expects (int, int)", width * 8)),
    }
}

/// Shared helper for `hr_memory_read_u{8,16,32,64}` builtins.
fn memory_read(args: Vec<Value>, width: usize) -> Result<Value, String> {
    if args.len() != 1 {
        return Err(format!(
            "hr_memory_read_u{} expects 1 argument, got {}",
            width * 8,
            args.len()
        ));
    }
    match &args[0] {
        Value::Int(addr) => Ok(Value::Int(sim_read_bytes(*addr, width))),
        _ => Err(format!("hr_memory_read_u{} expects int", width * 8)),
    }
}

fn builtin_hr_atomic_cas(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 3 {
        return Err(format!(
            "hr_atomic_cas expects 3 arguments, got {}",
            args.len()
        ));
    }
    match (&args[0], &args[1], &args[2]) {
        (Value::Int(addr), Value::Int(expected), Value::Int(desired)) => {
            let cur = sim_read_bytes(*addr, 4);
            if cur == *expected {
                sim_write_bytes(*addr, *desired, 4);
            }
            Ok(Value::Int(cur))
        }
        _ => Err("hr_atomic_cas expects (int, int, int)".to_string()),
    }
}

fn builtin_hr_atomic_add(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 2 {
        return Err(format!(
            "hr_atomic_add expects 2 arguments, got {}",
            args.len()
        ));
    }
    match (&args[0], &args[1]) {
        (Value::Int(addr), Value::Int(val)) => {
            let cur = sim_read_bytes(*addr, 4);
            let new_val = (cur as u32).wrapping_add(*val as u32) as i64;
            sim_write_bytes(*addr, new_val, 4);
            Ok(Value::Int(cur))
        }
        _ => Err("hr_atomic_add expects (int, int)".to_string()),
    }
}

fn builtin_hr_atomic_load(args: Vec<Value>) -> Result<Value, String> {
    memory_read(args, 4)
}

fn builtin_hr_atomic_store(args: Vec<Value>) -> Result<Value, String> {
    memory_write(args, 4)
}

fn sim_reg_set(reg: &RwLock<i64>, name: &str, args: Vec<Value>) -> Result<Value, String> {
    let [Value::Int(val)] = args.as_slice() else {
        return Err(format!("{name} expects 1 int argument, got {}", args.len()));
    };
    *reg.write().unwrap() = *val;
    Ok(Value::Int(0))
}

fn sim_reg_get(reg: &RwLock<i64>, name: &str, args: Vec<Value>) -> Result<Value, String> {
    if !args.is_empty() {
        return Err(format!("{name} expects 0 arguments, got {}", args.len()));
    }
    Ok(Value::Int(*reg.read().unwrap()))
}

fn builtin_hr_set_gs_base(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_set(&SIM_GS_BASE, "hr_set_gs_base", args)
}
fn builtin_hr_set_fs_base(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_set(&SIM_FS_BASE, "hr_set_fs_base", args)
}
fn builtin_hr_get_fs_base(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_get(&SIM_FS_BASE, "hr_get_fs_base", args)
}
fn builtin_hr_get_gs_base(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_get(&SIM_GS_BASE, "hr_get_gs_base", args)
}
fn builtin_hr_set_tss_rsp0(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_set(&SIM_TSS_RSP0, "hr_set_tss_rsp0", args)
}
fn builtin_hr_get_tss_rsp0(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_get(&SIM_TSS_RSP0, "hr_get_tss_rsp0", args)
}
fn builtin_hr_switch_cr3(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_set(&SIM_CR3, "hr_switch_cr3", args)
}
fn builtin_hr_read_cr3(args: Vec<Value>) -> Result<Value, String> {
    sim_reg_get(&SIM_CR3, "hr_read_cr3", args)
}

fn builtin_hr_read_gs_offset_u64(args: Vec<Value>) -> Result<Value, String> {
    let [Value::Int(offset)] = args.as_slice() else {
        return Err(format!(
            "hr_read_gs_offset_u64 expects 1 int arg, got {}",
            args.len()
        ));
    };
    let base = *SIM_GS_BASE.read().unwrap();
    Ok(Value::Int(sim_read_bytes(base + *offset, 8)))
}

fn builtin_hr_write_gs_offset_u64(args: Vec<Value>) -> Result<Value, String> {
    let [Value::Int(offset), Value::Int(val)] = args.as_slice() else {
        return Err(format!(
            "hr_write_gs_offset_u64 expects 2 int args, got {}",
            args.len()
        ));
    };
    let base = *SIM_GS_BASE.read().unwrap();
    sim_write_bytes(base + *offset, *val, 8);
    if *offset == SIM_GS_PID_OFFSET && (base == 0 || base == SIM_CPU_LOCAL_BASE) {
        SIM_CURRENT_PID.store(*val, std::sync::atomic::Ordering::SeqCst);
    }
    Ok(Value::Int(0))
}

fn builtin_hr_get_ticks(args: Vec<Value>) -> Result<Value, String> {
    if !args.is_empty() {
        return Err(format!(
            "hr_get_ticks expects 0 arguments, got {}",
            args.len()
        ));
    }
    Ok(Value::Int(
        SIM_TICKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
    ))
}

fn builtin_hr_memory_write_u8(args: Vec<Value>) -> Result<Value, String> {
    memory_write(args, 1)
}

fn builtin_hr_memory_read_u8(args: Vec<Value>) -> Result<Value, String> {
    memory_read(args, 1)
}

fn builtin_hr_memory_write_u16(args: Vec<Value>) -> Result<Value, String> {
    memory_write(args, 2)
}

fn builtin_hr_memory_read_u16(args: Vec<Value>) -> Result<Value, String> {
    memory_read(args, 2)
}

fn builtin_hr_memory_write_u32(args: Vec<Value>) -> Result<Value, String> {
    memory_write(args, 4)
}

fn builtin_hr_memory_read_u32(args: Vec<Value>) -> Result<Value, String> {
    memory_read(args, 4)
}

fn builtin_hr_memory_write_u64(args: Vec<Value>) -> Result<Value, String> {
    memory_write(args, 8)
}

fn builtin_hr_memory_read_u64(args: Vec<Value>) -> Result<Value, String> {
    memory_read(args, 8)
}

fn builtin_hr_memcpy(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 3 {
        return Err(format!(
            "hr_memcpy expects 3 args (dst, src, len), got {}",
            args.len()
        ));
    }
    match (&args[0], &args[1], &args[2]) {
        (Value::Int(dst), Value::Int(src), Value::Int(len)) => {
            if *len <= 0 {
                return Ok(Value::Int(0));
            }
            let mut store = SIM_MEMORY.write().unwrap();
            if *len > 1024 {
                let src_start = *src;
                let src_end = match src_start.checked_add(*len) {
                    Some(e) => e,
                    None => return Err("hr_memcpy integer overflow in src range".to_string()),
                };
                let dst_start = *dst;
                let dst_end = match dst_start.checked_add(*len) {
                    Some(e) => e,
                    None => return Err("hr_memcpy integer overflow in dst range".to_string()),
                };

                let copied_entries: Vec<(i64, u8)> = store
                    .iter()
                    .filter_map(|(&k, &v)| {
                        if k >= src_start && k < src_end && v != 0 {
                            Some((k - src_start, v))
                        } else {
                            None
                        }
                    })
                    .collect();

                store.retain(|&k, _| k < dst_start || k >= dst_end);
                for (offset, val) in copied_entries {
                    store.insert(dst_start + offset, val);
                }
            } else {
                for i in 0..*len {
                    if let Some(&byte) = store.get(&(src + i)).filter(|&&b| b != 0) {
                        store.insert(dst + i, byte);
                    } else {
                        store.remove(&(dst + i));
                    }
                }
            }
            Ok(Value::Int(0))
        }
        _ => Err("hr_memcpy expects (int, int, int)".to_string()),
    }
}

fn builtin_hr_memset(args: Vec<Value>) -> Result<Value, String> {
    if args.len() != 3 {
        return Err(format!(
            "hr_memset expects 3 args (dst, byte_val, len), got {}",
            args.len()
        ));
    }
    match (&args[0], &args[1], &args[2]) {
        (Value::Int(dst), Value::Int(val), Value::Int(len)) => {
            if *len <= 0 {
                return Ok(Value::Int(*dst));
            }
            if *len > SIM_MAX_MEMSET_LEN {
                return Err(format!(
                    "hr_memset len {len} exceeds SIM_MAX_MEMSET_LEN ({SIM_MAX_MEMSET_LEN})"
                ));
            }
            let byte = (*val & 0xFF) as u8;
            let end = dst
                .checked_add(*len)
                .ok_or_else(|| "hr_memset integer overflow in dst range".to_string())?;
            let mut store = SIM_MEMORY.write().unwrap();
            if byte == 0 {
                store.retain(|&k, _| k < *dst || k >= end);
            } else {
                for addr in *dst..end {
                    store.insert(addr, byte);
                }
            }
            Ok(Value::Int(*dst))
        }
        _ => Err("hr_memset expects (int, int, int)".to_string()),
    }
}

fn builtin_hr_avx2_stream_copy(args: Vec<Value>) -> Result<Value, String> {
    builtin_hr_memcpy(args)
}

/// Validates that `[uaddr .. uaddr + len)` lies inside canonical user memory outside kernel windows.
pub fn validate_sim_user_range(uaddr: i64, len: i64) -> bool {
    if len < 0 || !(SIM_PAGE_SIZE..=SIM_USER_ADDR_MAX).contains(&uaddr) {
        return false;
    }
    if len > SIM_USER_ADDR_MAX - uaddr {
        return false;
    }
    let end = uaddr + len;
    let in_kwin = (uaddr < SIM_KERNEL_WINDOW_HI && end > SIM_KERNEL_WINDOW_LO)
        || (len == 0 && (SIM_KERNEL_WINDOW_LO..SIM_KERNEL_WINDOW_HI).contains(&uaddr));
    let in_rsvd = (uaddr < SIM_PHYS_RSVD_HI && end > SIM_PHYS_RSVD_LO)
        || (len == 0 && (SIM_PHYS_RSVD_LO..SIM_PHYS_RSVD_HI).contains(&uaddr));
    !in_kwin && !in_rsvd
}

fn builtin_hr_hw_fence(_args: Vec<Value>) -> Result<Value, String> {
    std::sync::atomic::fence(std::sync::atomic::Ordering::SeqCst);
    Ok(Value::Void)
}

fn builtin_hr_hw_entropy_u64(_args: Vec<Value>) -> Result<Value, String> {
    use std::io::Read;
    let mut raw = [0u8; 8];
    let word = match std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut raw)) {
        Ok(()) => u64::from_le_bytes(raw),
        Err(err) => {
            eprintln!("hr_hw_entropy_u64: /dev/urandom fallback ({err})");
            use std::hash::{BuildHasher, Hasher};
            let seq = SIM_ENTROPY_CTR.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u64(seq);
            h.finish()
        }
    };
    let nonzero = if word == 0 {
        0x9E37_79B9_7F4A_7C15
    } else {
        word
    };
    Ok(Value::Int(nonzero as i64))
}

fn sim_frame_ref_adjust(args: Vec<Value>, inc: bool) -> Result<Value, String> {
    let Some(Value::Int(phys)) = args.first() else {
        return Err("hr_frame_ref expects 1 int arg (phys)".to_string());
    };
    if *phys < 0 {
        return Ok(Value::Int(0));
    }
    let page = *phys & !(SIM_PAGE_SIZE - 1);
    if (SIM_REFCOUNT_MIN_PHYS..SIM_REFCOUNT_MAX_PHYS).contains(&page) {
        let slot = SIM_REFCOUNT_BASE + ((page - SIM_REFCOUNT_MIN_PHYS) / SIM_PAGE_SIZE) * 4;
        let cur = sim_read_bytes(slot, 4) as u32;
        let next = if inc {
            cur.saturating_add(1)
        } else {
            cur.saturating_sub(1)
        };
        sim_write_bytes(slot, next as i64, 4);
        return Ok(Value::Int(next as i64));
    }
    let mut map = SIM_EXT_FRAME_REFS.write().unwrap();
    let entry = map.entry(page).or_insert(0);
    *entry = if inc {
        entry.saturating_add(1)
    } else {
        entry.saturating_sub(1)
    };
    let next = *entry;
    if next == 0 {
        map.remove(&page);
    }
    Ok(Value::Int(next as i64))
}

fn builtin_hr_frame_ref_inc(args: Vec<Value>) -> Result<Value, String> {
    sim_frame_ref_adjust(args, true)
}

fn builtin_hr_frame_ref_dec(args: Vec<Value>) -> Result<Value, String> {
    sim_frame_ref_adjust(args, false)
}

fn sim_user_copy(args: Vec<Value>, from_user: bool) -> Result<Value, String> {
    let [Value::Int(dst), Value::Int(src), Value::Int(len)] = args.as_slice() else {
        return Err("hr_copy_user expects 3 int args (dst, src, len)".to_string());
    };
    let (uaddr, kaddr) = if from_user {
        (*src, *dst)
    } else {
        (*dst, *src)
    };
    if !validate_sim_user_range(uaddr, *len) || kaddr < SIM_PAGE_SIZE {
        return Ok(Value::Int(SIM_ERR_EFAULT));
    }
    if *len == 0 {
        return Ok(Value::Int(0));
    }
    builtin_hr_memcpy(vec![Value::Int(*dst), Value::Int(*src), Value::Int(*len)])
}

fn builtin_hr_copy_from_user(args: Vec<Value>) -> Result<Value, String> {
    sim_user_copy(args, true)
}

fn builtin_hr_copy_to_user(args: Vec<Value>) -> Result<Value, String> {
    sim_user_copy(args, false)
}

fn builtin_hr_cpu_security_flags(_args: Vec<Value>) -> Result<Value, String> {
    Ok(Value::Int(SIM_CPU_SECURITY_ALL))
}

fn builtin_hr_get_current_pid(_args: Vec<Value>) -> Result<Value, String> {
    Ok(Value::Int(
        SIM_CURRENT_PID.load(std::sync::atomic::Ordering::SeqCst),
    ))
}

fn builtin_hr_set_current_pid(args: Vec<Value>) -> Result<Value, String> {
    let Some(Value::Int(pid)) = args.first() else {
        return Err("hr_set_current_pid expects 1 int arg (pid)".to_string());
    };
    SIM_CURRENT_PID.store(*pid, std::sync::atomic::Ordering::SeqCst);
    Ok(Value::Void)
}

fn builtin_hr_get_user_fs_base(_args: Vec<Value>) -> Result<Value, String> {
    Ok(Value::Int(
        SIM_USER_FS_BASE.load(std::sync::atomic::Ordering::SeqCst),
    ))
}

fn builtin_hr_set_user_fs_base(args: Vec<Value>) -> Result<Value, String> {
    let Some(Value::Int(addr)) = args.first() else {
        return Err("hr_set_user_fs_base expects 1 int arg (addr)".to_string());
    };
    if *addr < 0 || (*addr as u64) >= SIM_CANONICAL_USER_LIMIT {
        return Ok(Value::Int(SIM_ERR_EINVAL));
    }
    SIM_USER_FS_BASE.store(*addr, std::sync::atomic::Ordering::SeqCst);
    Ok(Value::Int(0))
}

fn builtin_hr_ring3_run_blob(args: Vec<Value>) -> Result<Value, String> {
    let [Value::Int(pid), Value::Int(code_ptr), Value::Int(code_len), Value::Int(_udata), Value::Int(ulen), Value::Int(_rdi)] =
        args.as_slice()
    else {
        return Err("hr_ring3_run_blob expects 6 int args".to_string());
    };
    if *pid <= 0
        || *code_ptr < SIM_PAGE_SIZE
        || *code_len <= 0
        || *code_len > SIM_MAX_RING3_BLOB_LEN
        || *ulen < 0
    {
        return Ok(Value::Int(SIM_ERR_EINVAL));
    }
    Ok(Value::Int(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_builtin_rust_add_integers() {
        let result = builtin_rust_add(vec![Value::Int(10), Value::Int(32)]);
        assert_eq!(result.unwrap().to_string(), "42");
    }

    #[test]
    fn test_builtin_rust_add_floats() {
        let result = builtin_rust_add(vec![Value::Float(1.5), Value::Float(2.5)]);
        assert_eq!(result.unwrap().to_string(), "4");
    }

    #[test]
    fn test_builtin_rust_add_type_mismatch() {
        let result = builtin_rust_add(vec![Value::Int(1), Value::Str("nope".into())]);
        assert!(result.is_err());
    }

    #[test]
    fn test_builtin_rust_add_wrong_arity() {
        let result = builtin_rust_add(vec![Value::Int(1)]);
        assert!(result.is_err());
    }

    #[test]
    fn test_builtin_rust_upper() {
        let result = builtin_rust_upper(vec![Value::Str("hello world".into())]);
        assert_eq!(result.unwrap().to_string(), "HELLO WORLD");
    }

    #[test]
    fn test_builtin_rust_upper_wrong_type() {
        let result = builtin_rust_upper(vec![Value::Int(42)]);
        assert!(result.is_err());
    }

    #[test]
    fn test_builtin_rust_is_positive_true() {
        let result = builtin_rust_is_positive(vec![Value::Int(42)]);
        match result.unwrap() {
            Value::Bool(b) => assert!(b),
            other => unreachable!("Expected Bool, got {other}"),
        }
    }

    #[test]
    fn test_builtin_rust_is_positive_false() {
        let result = builtin_rust_is_positive(vec![Value::Int(-5)]);
        match result.unwrap() {
            Value::Bool(b) => assert!(!b),
            other => unreachable!("Expected Bool, got {other}"),
        }
    }

    #[test]
    fn test_builtin_rust_is_positive_zero() {
        let result = builtin_rust_is_positive(vec![Value::Int(0)]);
        match result.unwrap() {
            Value::Bool(b) => assert!(!b),
            other => unreachable!("Expected Bool, got {other}"),
        }
    }

    #[test]
    fn test_register_and_call() {
        register("test_bridge_fn", |args| {
            let sum: i64 = args
                .iter()
                .map(|v| match v {
                    Value::Int(n) => *n,
                    _ => 0,
                })
                .sum();
            Ok(Value::Int(sum))
        });
        let result = call(
            "test_bridge_fn",
            vec![Value::Int(1), Value::Int(2), Value::Int(3)],
        );
        assert!(result.is_some());
        assert_eq!(result.unwrap().unwrap().to_string(), "6");
    }

    #[test]
    fn test_call_unknown_returns_none() {
        let result = call("zzz_nonexistent_bridge_fn", vec![]);
        assert!(result.is_none());
    }

    #[test]
    fn test_is_registered() {
        // "rust_add" is registered as a builtin
        assert!(is_registered("rust_add"));
        assert!(!is_registered("zzz_nonexistent"));
    }

    #[test]
    fn test_list_functions_includes_builtins() {
        let fns = list_functions();
        assert!(fns.iter().any(|i| i == "rust_add"));
        assert!(fns.iter().any(|i| i == "rust_upper"));
        assert!(fns.iter().any(|i| i == "rust_is_positive"));
        // Verify memory builtins are registered
        assert!(fns.iter().any(|i| i == "hr_memory_write_u32"));
        assert!(fns.iter().any(|i| i == "hr_memory_read_u32"));
        assert!(fns.iter().any(|i| i == "hr_memory_write_u64"));
        assert!(fns.iter().any(|i| i == "hr_memory_read_u64"));
        assert!(fns.iter().any(|i| i == "hr_set_gs_base"));
        assert!(fns.iter().any(|i| i == "hr_read_gs_offset_u64"));
        assert!(fns.iter().any(|i| i == "hr_write_gs_offset_u64"));
    }

    /// Lock to serialize memory tests that share the global SIM_MEMORY.
    static MEM_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn test_memory_u8_round_trip() {
        let _lock = MEM_TEST_LOCK.lock().unwrap();
        clear_simulated_memory();
        builtin_hr_memory_write_u8(vec![Value::Int(100), Value::Int(42)]).unwrap();
        let result = builtin_hr_memory_read_u8(vec![Value::Int(100)]);
        assert_eq!(result.unwrap().to_string(), "42");
    }

    #[test]
    fn test_memory_u32_round_trip() {
        let _lock = MEM_TEST_LOCK.lock().unwrap();
        clear_simulated_memory();
        builtin_hr_memory_write_u32(vec![Value::Int(200), Value::Int(0xDEADBEEF)]).unwrap();
        let result = builtin_hr_memory_read_u32(vec![Value::Int(200)]);
        assert_eq!(result.unwrap().to_string(), "3735928559");
    }

    #[test]
    fn test_gs_offset_u64_round_trip() {
        let _lock = MEM_TEST_LOCK.lock().unwrap();
        clear_simulated_memory();
        builtin_hr_set_gs_base(vec![Value::Int(0x380000)]).unwrap();
        builtin_hr_write_gs_offset_u64(vec![Value::Int(8), Value::Int(12345)]).unwrap();
        let result = builtin_hr_read_gs_offset_u64(vec![Value::Int(8)]);
        assert_eq!(result.unwrap().to_string(), "12345");
    }
}
