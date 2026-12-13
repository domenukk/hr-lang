//! Strictly sound LLVM 21 function and parameter optimization attributes for runtime FFI symbols.
//!
//! Soundness invariants:
//! - `hr_oob_panic` and `hr_zero_div_panic` carry `cold` + `noreturn` + `uwtable`, NEVER `nounwind`
//!   (Rust `#[should_panic]` tests unwind across them).
//! - Unwinding runtime helpers (`hr_array_map`, `hr_array_filter`, `hr_array_get_*`,
//!   `hr_array_set_*`, `hr_tuple_get`) NEVER carry `nounwind`.
//! - `memory(none)` (`MemoryEffects::none()`) is restricted strictly to total, side-effect-free
//!   `hr_math_*` and `hr_arch_id` functions.

use inkwell::{
    attributes::{Attribute, AttributeLoc},
    context::Context,
    values::FunctionValue,
};

use super::Codegen;
use crate::codegen::debug_info::attach_uwtable;

/// LLVM 21 `MemoryEffects` bit encoding (`IRMemLocation` x `ModRefInfo`):
/// 4 locations (`ArgMem = 0`, `InaccessibleMem = 2`, `ErrnoMem = 4`, `Other = 6`), 2 bits each
/// (`NoModRef = 0`, `Ref = 1`, `Mod = 2`, `ModRef = 3`).
const LLVM_MEMORY_NONE: u64 = 0;
/// `memory(argmem: read)` — reads only through pointer arguments (`Ref = 1` at `ArgMem = 0`).
const LLVM_MEMORY_ARGMEM_READ: u64 = 0x01;
/// `memory(inaccessiblemem: read)` — reads only runtime-internal TLS metadata (`Ref = 1` at `InaccessibleMem = 2`),
/// so element stores in generated IR never clobber CSE/LICM while any resizing/spawning runtime call does.
const LLVM_MEMORY_INACCESSIBLE_READ: u64 = 0x04;

fn add_fn_flag<'ctx>(ctx: &'ctx Context, func: FunctionValue<'ctx>, name: &str, val: u64) {
    let kind_id = Attribute::get_named_enum_kind_id(name);
    if kind_id != 0 {
        func.add_attribute(
            AttributeLoc::Function,
            ctx.create_enum_attribute(kind_id, val),
        );
    }
}

fn add_param_flag<'ctx>(ctx: &'ctx Context, func: FunctionValue<'ctx>, param_idx: u32, name: &str) {
    if param_idx < func.count_params() {
        let kind_id = Attribute::get_named_enum_kind_id(name);
        if kind_id != 0 {
            func.add_attribute(
                AttributeLoc::Param(param_idx),
                ctx.create_enum_attribute(kind_id, 0),
            );
        }
    }
}

fn add_return_flag<'ctx>(ctx: &'ctx Context, func: FunctionValue<'ctx>, name: &str) {
    let kind_id = Attribute::get_named_enum_kind_id(name);
    if kind_id != 0 {
        func.add_attribute(AttributeLoc::Return, ctx.create_enum_attribute(kind_id, 0));
    }
}

fn mark_nounwind_willreturn<'ctx>(ctx: &'ctx Context, func: FunctionValue<'ctx>) {
    add_fn_flag(ctx, func, "nounwind", 0);
    add_fn_flag(ctx, func, "willreturn", 0);
}

fn mark_readonly_ptr_params<'ctx>(
    ctx: &'ctx Context,
    func: FunctionValue<'ctx>,
    param_indices: &[u32],
) {
    for &idx in param_indices {
        add_param_flag(ctx, func, idx, "captures");
        add_param_flag(ctx, func, idx, "readonly");
    }
}

/// Applies strictly sound LLVM optimization attributes to all declared runtime FFI symbols.
pub(super) fn apply_runtime_attributes(cg: &Codegen<'_>) {
    let ctx = cg.context;

    // 1. Unwinding panic traps: `cold` + `noreturn` + `uwtable` (NEVER `nounwind`).
    for name in ["hr_oob_panic", "hr_zero_div_panic"] {
        if let Some(f) = cg.module.get_function(name) {
            add_fn_flag(ctx, f, "cold", 0);
            add_fn_flag(ctx, f, "noreturn", 0);
            attach_uwtable(ctx, f);
        }
    }

    // 2. Pure, total, stateless math & arch functions: `nounwind willreturn memory(none)`.
    for name in [
        "hr_math_abs_int",
        "hr_math_abs_float",
        "hr_math_min_int",
        "hr_math_min_float",
        "hr_math_max_int",
        "hr_math_max_float",
        "hr_math_sqrt_int",
        "hr_math_sqrt_float",
        "hr_math_pow_int",
        "hr_math_pow_float",
        "hr_math_floor",
        "hr_math_ceil",
        "hr_arch_id",
    ] {
        if let Some(f) = cg.module.get_function(name) {
            mark_nounwind_willreturn(ctx, f);
            add_fn_flag(ctx, f, "memory", LLVM_MEMORY_NONE);
        }
    }

    // 3. Pure read-only C-string inspectors: `nounwind willreturn memory(argmem: read)` + `nocapture readonly`.
    // Note: `hr_str_to_int` and `hr_str_to_float` log to stderr on invalid input, so they MUST NOT
    // carry `memory(argmem: read)` (which lets LLVM hoist/speculate/eliminate them across branches).
    let pure_str_readers: &[(&str, &[u32])] = &[
        ("hr_str_char_code_at", &[0]),
        ("hr_str_eq", &[0, 1]),
        ("hr_str_contains", &[0, 1]),
        ("hr_str_starts_with", &[0, 1]),
        ("hr_str_ends_with", &[0, 1]),
        ("hr_str_index_of", &[0, 1]),
    ];
    for &(name, ptr_params) in pure_str_readers {
        if let Some(f) = cg.module.get_function(name) {
            mark_nounwind_willreturn(ctx, f);
            add_fn_flag(ctx, f, "memory", LLVM_MEMORY_ARGMEM_READ);
            mark_readonly_ptr_params(ctx, f, ptr_params);
        }
    }
    for name in ["hr_str_to_int", "hr_str_to_float"] {
        if let Some(f) = cg.module.get_function(name) {
            mark_nounwind_willreturn(ctx, f);
            mark_readonly_ptr_params(ctx, f, &[0]);
        }
    }
    if let Some(f) = cg.module.get_function("hr_str_len") {
        mark_nounwind_willreturn(ctx, f);
        mark_readonly_ptr_params(ctx, f, &[0]);
    }
    if let Some(f) = cg.module.get_function("hr_str_append_owned") {
        mark_nounwind_willreturn(ctx, f);
        mark_readonly_ptr_params(ctx, f, &[2]);
    }
    if let Some(f) = cg.module.get_function("hr_str_is_growable") {
        mark_nounwind_willreturn(ctx, f);
        mark_readonly_ptr_params(ctx, f, &[0]);
    }
    if let Some(f) = cg.module.get_function("hr_int_array_slot_ptr") {
        mark_nounwind_willreturn(ctx, f);
    }
    for (name, ro_ptrs) in [
        ("hr_array_new_boxed", &[][..]),
        ("hr_array_from_boxed", &[0][..]),
        ("hr_rx_sus", &[0, 1][..]),
        ("hr_rx_busted", &[0, 1][..]),
    ] {
        if let Some(f) = cg.module.get_function(name) {
            mark_nounwind_willreturn(ctx, f);
            mark_readonly_ptr_params(ctx, f, ro_ptrs);
        }
    }

    // 4. Fresh heap-allocating string / buffer constructors: `noalias` return + `nounwind willreturn`.
    let fresh_allocators: &[(&str, &[u32])] = &[
        ("hr_str_concat", &[0, 1]),
        ("hr_str_dup", &[0]),
        ("hr_int_to_str", &[]),
        ("hr_float_to_str", &[]),
        ("hr_bool_to_str", &[]),
        ("hr_str_trim", &[0]),
        ("hr_str_replace", &[0, 1, 2]),
        ("hr_str_to_upper", &[0]),
        ("hr_str_to_lower", &[0]),
        ("hr_str_slice", &[0]),
        ("hr_str_repeat", &[0]),
        ("hr_str_reverse", &[0]),
        ("hr_str_pad_start", &[0, 2]),
        ("hr_str_pad_end", &[0, 2]),
        ("hr_option_to_str", &[]),
        ("hr_result_to_str", &[]),
        ("hr_array_join", &[1]),
        ("malloc", &[]),
    ];
    for &(name, ro_ptrs) in fresh_allocators {
        if let Some(f) = cg.module.get_function(name) {
            mark_nounwind_willreturn(ctx, f);
            add_return_flag(ctx, f, "noalias");
            mark_readonly_ptr_params(ctx, f, ro_ptrs);
        }
    }
    if let Some(f) = cg.module.get_function("hr_str_join_parts") {
        mark_nounwind_willreturn(ctx, f);
        add_return_flag(ctx, f, "noalias");
        add_param_flag(ctx, f, 0, "captures");
    }

    // 5. Direct TLS slice view: `nounwind willreturn memory(inaccessiblemem: read)`.
    // Element stores to `*slice.ptr` never alias TLS slab metadata (enabling full CSE & LICM in
    // in-place loops like quicksort), whereas any resizing/freeing/spawning FFI call modifies
    // `inaccessiblemem` and forces a fresh slice reload.
    if let Some(f) = cg.module.get_function("hr_int_array_slice") {
        mark_nounwind_willreturn(ctx, f);
        add_fn_flag(ctx, f, "memory", LLVM_MEMORY_INACCESSIBLE_READ);
    }

    // 6. Non-unwinding collection, hashmap & memory helpers (`nounwind willreturn`).
    let mutating_leaf_fns: &[(&str, &[u32])] = &[
        ("hr_array_len", &[]),
        ("hr_array_is_int", &[]),
        ("hr_array_is_any", &[]),
        ("hr_is_tuple", &[]),
        ("hr_array_contains_int", &[]),
        ("hr_hashmap_len", &[]),
        ("hr_hashmap_contains", &[1]),
        ("hr_hashmap_contains_int", &[]),
        ("hr_hashmap_get_word", &[1]),
        ("hr_hashmap_get_option_word", &[1]),
        ("hr_hashmap_get_int_word", &[]),
        ("hr_hashmap_get_option_int_word", &[]),
        ("hr_array_new_int", &[]),
        ("hr_array_new_str", &[]),
        ("hr_array_from_ints", &[0]),
        ("hr_array_push_int", &[]),
        ("hr_array_push_str", &[1]),
        ("hr_array_pop_int", &[]),
        ("hr_array_try_pop_int", &[]),
        ("hr_array_pop_str", &[]),
        ("hr_array_free", &[]),
        ("hr_array_clear", &[]),
        ("hr_array_reverse", &[]),
        ("hr_array_contains_str", &[1]),
        ("hr_clone", &[]),
        ("hr_handle_retain", &[]),
        ("hr_hashmap_new", &[]),
        ("hr_hashmap_insert", &[1, 2]),
        ("hr_hashmap_insert_word", &[1]),
        ("hr_hashmap_insert_int_str", &[2]),
        ("hr_hashmap_insert_int_word", &[]),
        ("hr_hashmap_get", &[1]),
        ("hr_hashmap_get_option", &[1]),
        ("hr_hashmap_get_int_str", &[]),
        ("hr_hashmap_get_option_int_str", &[]),
        ("hr_hashmap_remove", &[1]),
        ("hr_hashmap_remove_int", &[]),
        ("hr_hashmap_clear", &[]),
        ("hr_thread_will_spawn", &[]),
        ("hr_str_free", &[]),
        ("free", &[]),
    ];
    for &(name, ro_ptrs) in mutating_leaf_fns {
        if let Some(f) = cg.module.get_function(name) {
            mark_nounwind_willreturn(ctx, f);
            mark_readonly_ptr_params(ctx, f, ro_ptrs);
        }
    }
}
