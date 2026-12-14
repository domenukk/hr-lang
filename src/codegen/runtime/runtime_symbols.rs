//! Process-once LLVM MCJIT runtime symbol registration and fast per-module mapping.

use std::sync::OnceLock;

use inkwell::values::BasicValue;
use rustc_hash::FxHashMap;

use super::*;

/// Named runtime symbol binding entry (symbol name -> function address).
#[derive(Debug, Clone, Copy)]
pub(crate) struct JitSymbolEntry {
    pub(crate) name: &'static str,
    pub(crate) addr: usize,
}

impl JitSymbolEntry {
    pub(crate) const fn new(name: &'static str, addr: usize) -> Self {
        Self { name, addr }
    }
}

extern "C" {
    fn LLVMAddSymbol(symbol_name: *const std::os::raw::c_char, symbol_value: *mut std::ffi::c_void);
    fn malloc(size: usize) -> *mut std::ffi::c_void;
    fn realloc(ptr: *mut std::ffi::c_void, size: usize) -> *mut std::ffi::c_void;
    fn free(ptr: *mut std::ffi::c_void);
}

fn jit_symbol_table() -> &'static FxHashMap<&'static str, usize> {
    static TABLE: OnceLock<FxHashMap<&'static str, usize>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut entries: Vec<JitSymbolEntry> = vec![
            // Slob step-budget runtime
            JitSymbolEntry::new(
                "hr_slob_reset",
                super::super::slob::hr_slob_reset as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_slob_step",
                super::super::slob::hr_slob_step as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_slob_enter",
                super::super::slob::hr_slob_enter as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_slob_exit",
                super::super::slob::hr_slob_exit as *const () as usize,
            ),
            // Print builtins
            JitSymbolEntry::new("hr_print_int", hr_print_int as *const () as usize),
            JitSymbolEntry::new("hr_print_u64", hr_print_u64 as *const () as usize),
            JitSymbolEntry::new("hr_eprint_u64", hr_eprint_u64 as *const () as usize),
            JitSymbolEntry::new("hr_put_u64", hr_put_u64 as *const () as usize),
            JitSymbolEntry::new("hr_print_float", hr_print_float as *const () as usize),
            JitSymbolEntry::new("hr_print_str", hr_print_str as *const () as usize),
            JitSymbolEntry::new("hr_print_bool", hr_print_bool as *const () as usize),
            JitSymbolEntry::new("hr_print_ref_int", hr_print_ref_int as *const () as usize),
            JitSymbolEntry::new(
                "hr_print_ref_mut_int",
                crate::codegen::runtime::hr_print_ref_mut_int as *const () as usize,
            ),
            JitSymbolEntry::new("hr_print_ref_str", hr_print_ref_str as *const () as usize),
            JitSymbolEntry::new("hr_eprint_int", hr_eprint_int as *const () as usize),
            JitSymbolEntry::new("hr_eprint_float", hr_eprint_float as *const () as usize),
            JitSymbolEntry::new("hr_eprint_str", hr_eprint_str as *const () as usize),
            JitSymbolEntry::new("hr_eprint_bool", hr_eprint_bool as *const () as usize),
            JitSymbolEntry::new("hr_print_result", hr_print_result as *const () as usize),
            JitSymbolEntry::new("hr_print_option", hr_print_option as *const () as usize),
            JitSymbolEntry::new("hr_option_to_str", hr_option_to_str as *const () as usize),
            JitSymbolEntry::new("hr_result_to_str", hr_result_to_str as *const () as usize),
            JitSymbolEntry::new(
                "hr_print_i64_smart",
                jit_print_i64_smart as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_put_str",
                crate::codegen::runtime::hr_put_str as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_put_int",
                crate::codegen::runtime::hr_put_int as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_put_bool",
                crate::codegen::runtime::hr_put_bool as *const () as usize,
            ),
            // Array operations
            JitSymbolEntry::new("hr_print_array", hr_print_array as *const () as usize),
            JitSymbolEntry::new("hr_array_is_any", hr_array_is_any as *const () as usize),
            JitSymbolEntry::new("hr_array_is_int", hr_array_is_int as *const () as usize),
            JitSymbolEntry::new("hr_array_set_int", hr_array_set_int as *const () as usize),
            JitSymbolEntry::new("hr_array_set_str", hr_array_set_str as *const () as usize),
            JitSymbolEntry::new("hr_array_free", hr_array_free as *const () as usize),
            JitSymbolEntry::new("hr_array_len", hr_array_len as *const () as usize),
            JitSymbolEntry::new("hr_array_new_str", hr_array_new_str as *const () as usize),
            JitSymbolEntry::new("hr_array_new_int", hr_array_new_int as *const () as usize),
            JitSymbolEntry::new(
                "hr_array_new_boxed",
                hr_runtime::hr_array_new_boxed as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_array_from_boxed",
                hr_runtime::hr_array_from_boxed as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_array_from_ints",
                hr_array_from_ints as *const () as usize,
            ),
            JitSymbolEntry::new("hr_array_push_str", hr_array_push_str as *const () as usize),
            JitSymbolEntry::new("hr_array_push_int", hr_array_push_int as *const () as usize),
            JitSymbolEntry::new("hr_array_pop_str", hr_array_pop_str as *const () as usize),
            JitSymbolEntry::new("hr_array_pop_int", hr_array_pop_int as *const () as usize),
            JitSymbolEntry::new(
                "hr_array_try_pop_int",
                hr_array_try_pop_int as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_int_array_slice",
                hr_int_array_slice as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_int_array_slot_ptr",
                hr_runtime::hr_int_array_slot_ptr as *const () as usize,
            ),
            JitSymbolEntry::new("hr_array_get_str", hr_array_get_str as *const () as usize),
            JitSymbolEntry::new("hr_array_get_int", hr_array_get_int as *const () as usize),
            JitSymbolEntry::new("hr_array_map", hr_array_map as *const () as usize),
            JitSymbolEntry::new("hr_array_filter", hr_array_filter as *const () as usize),
            JitSymbolEntry::new(
                "hr_array_clear",
                hr_runtime::hr_array_clear as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_array_join",
                hr_runtime::hr_array_join as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_array_reverse",
                hr_runtime::hr_array_reverse as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_array_contains_int",
                hr_runtime::hr_array_contains_int as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_array_contains_str",
                hr_runtime::hr_array_contains_str as *const () as usize,
            ),
            // String operations
            JitSymbolEntry::new("hr_str_concat", hr_str_concat as *const () as usize),
            JitSymbolEntry::new(
                "hr_str_join_parts",
                hr_runtime::hr_str_join_parts as *const () as usize,
            ),
            JitSymbolEntry::new("hr_str_eq", hr_str_eq as *const () as usize),
            JitSymbolEntry::new("hr_int_to_str", hr_int_to_str as *const () as usize),
            JitSymbolEntry::new("hr_uint_to_str", hr_uint_to_str as *const () as usize),
            JitSymbolEntry::new("hr_str_to_uint", hr_str_to_uint as *const () as usize),
            JitSymbolEntry::new("hr_float_to_str", hr_float_to_str as *const () as usize),
            JitSymbolEntry::new("hr_bool_to_str", hr_bool_to_str as *const () as usize),
            JitSymbolEntry::new("hr_str_free", hr_str_free as *const () as usize),
            JitSymbolEntry::new("hr_str_dup", hr_str_dup as *const () as usize),
            JitSymbolEntry::new("hr_memcpy", hr_memcpy as *const () as usize),
            JitSymbolEntry::new("hr_str_to_int", hr_str_to_int as *const () as usize),
            JitSymbolEntry::new(
                "hr_str_to_float",
                hr_runtime::hr_str_to_float as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_append_owned",
                hr_runtime::hr_str_append_owned as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_is_growable",
                hr_runtime::hr_str_is_growable as *const () as usize,
            ),
            JitSymbolEntry::new("hr_str_len", hr_str_len as *const () as usize),
            JitSymbolEntry::new("hr_str_trim", hr_str_trim as *const () as usize),
            JitSymbolEntry::new("hr_str_split", hr_str_split as *const () as usize),
            JitSymbolEntry::new("hr_str_contains", hr_str_contains as *const () as usize),
            JitSymbolEntry::new("hr_str_replace", hr_str_replace as *const () as usize),
            JitSymbolEntry::new("hr_str_to_upper", hr_str_to_upper as *const () as usize),
            JitSymbolEntry::new("hr_str_to_lower", hr_str_to_lower as *const () as usize),
            JitSymbolEntry::new(
                "hr_str_char_code_at",
                hr_runtime::hr_str_char_code_at as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_starts_with",
                hr_runtime::hr_str_starts_with as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_ends_with",
                hr_runtime::hr_str_ends_with as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_chars",
                hr_runtime::hr_str_chars as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_slice",
                hr_runtime::hr_str_slice as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_index_of",
                hr_runtime::hr_str_index_of as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_repeat",
                hr_runtime::hr_str_repeat as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_reverse",
                hr_runtime::hr_str_reverse as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_pad_start",
                hr_runtime::hr_str_pad_start as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_str_pad_end",
                hr_runtime::hr_str_pad_end as *const () as usize,
            ),
            // Struct, tuple, and handle operations
            JitSymbolEntry::new("hr_clone", hr_clone as *const () as usize),
            JitSymbolEntry::new(
                "hr_handle_retain",
                hr_runtime::hr_handle_retain as *const () as usize,
            ),
            JitSymbolEntry::new("hr_struct_new", hr_struct_new as *const () as usize),
            JitSymbolEntry::new(
                "hr_struct_set_field",
                hr_struct_set_field as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_struct_get_field",
                hr_struct_get_field as *const () as usize,
            ),
            JitSymbolEntry::new("hr_tuple_get", hr_tuple_get as *const () as usize),
            JitSymbolEntry::new("hr_is_tuple", hr_is_tuple as *const () as usize),
            // HashMap operations
            JitSymbolEntry::new("hr_hashmap_new", hr_hashmap_new as *const () as usize),
            JitSymbolEntry::new("hr_hashmap_insert", hr_hashmap_insert as *const () as usize),
            JitSymbolEntry::new("hr_hashmap_get", hr_hashmap_get as *const () as usize),
            JitSymbolEntry::new(
                "hr_hashmap_get_option",
                hr_hashmap_get_option as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_contains",
                hr_hashmap_contains as *const () as usize,
            ),
            JitSymbolEntry::new("hr_hashmap_len", hr_hashmap_len as *const () as usize),
            JitSymbolEntry::new("hr_hashmap_keys", hr_hashmap_keys as *const () as usize),
            JitSymbolEntry::new(
                "hr_hashmap_remove",
                hr_runtime::hr_hashmap_remove as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_values",
                hr_runtime::hr_hashmap_values as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_insert_word",
                hr_runtime::hr_hashmap_insert_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_get_word",
                hr_runtime::hr_hashmap_get_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_get_option_word",
                hr_runtime::hr_hashmap_get_option_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_values_word",
                hr_runtime::hr_hashmap_values_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_insert_int_str",
                hr_runtime::hr_hashmap_insert_int_str as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_insert_int_word",
                hr_runtime::hr_hashmap_insert_int_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_get_int_str",
                hr_runtime::hr_hashmap_get_int_str as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_get_int_word",
                hr_runtime::hr_hashmap_get_int_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_get_option_int_str",
                hr_runtime::hr_hashmap_get_option_int_str as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_get_option_int_word",
                hr_runtime::hr_hashmap_get_option_int_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_contains_int",
                hr_runtime::hr_hashmap_contains_int as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_remove_int",
                hr_runtime::hr_hashmap_remove_int as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_clear",
                hr_runtime::hr_hashmap_clear as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_keys_word",
                hr_runtime::hr_hashmap_keys_word as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hashmap_entries",
                hr_runtime::hr_hashmap_entries as *const () as usize,
            ),
            // Regex operations
            JitSymbolEntry::new("hr_rx_vibes_with", hr_rx_vibes_with as *const () as usize),
            JitSymbolEntry::new("hr_rx_mega_sus", hr_rx_mega_sus as *const () as usize),
            JitSymbolEntry::new("hr_rx_makeover", hr_rx_makeover as *const () as usize),
            JitSymbolEntry::new(
                "hr_rx_full_makeover",
                hr_rx_full_makeover as *const () as usize,
            ),
            JitSymbolEntry::new("hr_rx_ayo", hr_rx_ayo as *const () as usize),
            JitSymbolEntry::new("hr_rx_break_up", hr_rx_break_up as *const () as usize),
            JitSymbolEntry::new("hr_rx_sus", hr_runtime::hr_rx_sus as *const () as usize),
            JitSymbolEntry::new(
                "hr_rx_busted",
                hr_runtime::hr_rx_busted as *const () as usize,
            ),
            // Networking, HTTP, logging, script, and process runtime
            JitSymbolEntry::new("hr_net_open_up", hr_net_open_up as *const () as usize),
            JitSymbolEntry::new("hr_net_slide_into", hr_net_slide_into as *const () as usize),
            JitSymbolEntry::new("hr_net_let_in", hr_net_let_in as *const () as usize),
            JitSymbolEntry::new("hr_net_binge", hr_net_binge as *const () as usize),
            JitSymbolEntry::new("hr_net_rant", hr_net_rant as *const () as usize),
            JitSymbolEntry::new("hr_net_ghost", hr_net_ghost as *const () as usize),
            JitSymbolEntry::new("hr_net_read_bytes", hr_net_read_bytes as *const () as usize),
            JitSymbolEntry::new(
                "hr_http_parse_request",
                hr_runtime::hr_http_parse_request as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_http_format_response",
                hr_runtime::hr_http_format_response as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_http_status_text",
                hr_runtime::hr_http_status_text as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_http_req_method",
                hr_runtime::hr_http_req_method as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_http_req_path",
                hr_runtime::hr_http_req_path as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_http_req_body",
                hr_runtime::hr_http_req_body as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_http_req_header",
                hr_runtime::hr_http_req_header as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_http_req_free",
                hr_runtime::hr_http_req_free as *const () as usize,
            ),
            JitSymbolEntry::new("hr_log_info", hr_runtime::hr_log_info as *const () as usize),
            JitSymbolEntry::new("hr_log_warn", hr_runtime::hr_log_warn as *const () as usize),
            JitSymbolEntry::new(
                "hr_log_error",
                hr_runtime::hr_log_error as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_log_debug",
                hr_runtime::hr_log_debug as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_log_set_level",
                hr_runtime::hr_log_set_level as *const () as usize,
            ),
            JitSymbolEntry::new("hr_hr_lex", hr_runtime::hr_hr_lex as *const () as usize),
            JitSymbolEntry::new("hr_hr_parse", hr_runtime::hr_hr_parse as *const () as usize),
            JitSymbolEntry::new(
                "hr_hr_interpret",
                hr_runtime::hr_hr_interpret as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hr_mandatory_fun",
                hr_runtime::hr_hr_mandatory_fun as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hr_complaint",
                hr_runtime::hr_hr_complaint as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hr_performance_review_int",
                hr_runtime::hr_hr_performance_review_int as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hr_performance_review_float",
                hr_runtime::hr_hr_performance_review_float as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hr_performance_review_bool",
                hr_runtime::hr_hr_performance_review_bool as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_hr_performance_review_str",
                hr_runtime::hr_hr_performance_review_str as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_process_exit",
                hr_runtime::hr_process_exit as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_process_command",
                hr_runtime::hr_process_command as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_process_command_argv",
                hr_runtime::hr_process_command_argv as *const () as usize,
            ),
            // Math, time, thread, IO, memory, and trap/allocator builtins
            JitSymbolEntry::new("hr_math_abs_int", hr_math_abs_int as *const () as usize),
            JitSymbolEntry::new("hr_math_abs_float", hr_math_abs_float as *const () as usize),
            JitSymbolEntry::new("hr_math_min_int", hr_math_min_int as *const () as usize),
            JitSymbolEntry::new("hr_math_min_float", hr_math_min_float as *const () as usize),
            JitSymbolEntry::new("hr_math_max_int", hr_math_max_int as *const () as usize),
            JitSymbolEntry::new("hr_math_max_float", hr_math_max_float as *const () as usize),
            JitSymbolEntry::new("hr_math_sqrt_int", hr_math_sqrt_int as *const () as usize),
            JitSymbolEntry::new(
                "hr_math_sqrt_float",
                hr_math_sqrt_float as *const () as usize,
            ),
            JitSymbolEntry::new("hr_math_pow_int", hr_math_pow_int as *const () as usize),
            JitSymbolEntry::new("hr_math_pow_float", hr_math_pow_float as *const () as usize),
            JitSymbolEntry::new("hr_math_floor", hr_math_floor as *const () as usize),
            JitSymbolEntry::new("hr_math_ceil", hr_math_ceil as *const () as usize),
            JitSymbolEntry::new("hr_time_now", hr_time_now as *const () as usize),
            JitSymbolEntry::new("hr_time_elapsed", hr_time_elapsed as *const () as usize),
            JitSymbolEntry::new("hr_thread_sleep", hr_thread_sleep as *const () as usize),
            JitSymbolEntry::new(
                "hr_thread_will_spawn",
                hr_thread_will_spawn as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_thread_spawn_failed",
                hr_runtime::hr_thread_spawn_failed as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_thread_register",
                hr_thread_register as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_thread_join_take",
                hr_thread_join_take as *const () as usize,
            ),
            JitSymbolEntry::new("hr_io_read_line", hr_io_read_line as *const () as usize),
            JitSymbolEntry::new("hr_io_read_file", hr_io_read_file as *const () as usize),
            JitSymbolEntry::new("hr_io_write_file", hr_io_write_file as *const () as usize),
            JitSymbolEntry::new("hr_io_file_exists", hr_io_file_exists as *const () as usize),
            JitSymbolEntry::new("hr_io_remove_file", hr_io_remove_file as *const () as usize),
            JitSymbolEntry::new("hr_io_file_size", hr_io_file_size as *const () as usize),
            JitSymbolEntry::new("hr_io_create_dir", hr_io_create_dir as *const () as usize),
            JitSymbolEntry::new("hr_io_list_dir", hr_io_list_dir as *const () as usize),
            JitSymbolEntry::new("hr_io_args", hr_io_args as *const () as usize),
            JitSymbolEntry::new("hr_io_mime_type", hr_io_mime_type as *const () as usize),
            JitSymbolEntry::new(
                "hr_io_env_var",
                hr_runtime::hr_io_env_var as *const () as usize,
            ),
            JitSymbolEntry::new("hr_arch_id", hr_arch_id as *const () as usize),
            JitSymbolEntry::new("hr_memory_read_u8", hr_memory_read_u8 as *const () as usize),
            JitSymbolEntry::new(
                "hr_memory_write_u8",
                hr_memory_write_u8 as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_memory_read_u16",
                hr_memory_read_u16 as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_memory_write_u16",
                hr_memory_write_u16 as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_memory_read_u32",
                hr_memory_read_u32 as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_memory_write_u32",
                hr_memory_write_u32 as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_memory_read_u64",
                hr_memory_read_u64 as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_memory_write_u64",
                hr_memory_write_u64 as *const () as usize,
            ),
            JitSymbolEntry::new("hr_io_read_u8", hr_io_read_u8 as *const () as usize),
            JitSymbolEntry::new("hr_io_write_u8", hr_io_write_u8 as *const () as usize),
            JitSymbolEntry::new("hr_io_read_u16", hr_io_read_u16 as *const () as usize),
            JitSymbolEntry::new("hr_io_write_u16", hr_io_write_u16 as *const () as usize),
            JitSymbolEntry::new("hr_io_read_u32", hr_io_read_u32 as *const () as usize),
            JitSymbolEntry::new("hr_io_write_u32", hr_io_write_u32 as *const () as usize),
            JitSymbolEntry::new("hr_runtime_init", jit_runtime_noop as *const () as usize),
            JitSymbolEntry::new("hr_runtime_cleanup", jit_runtime_noop as *const () as usize),
            JitSymbolEntry::new(
                "hr_rust_bridge_call",
                crate::stdlib::rust_bridge::hr_rust_bridge_call as *const () as usize,
            ),
            JitSymbolEntry::new(
                "hr_jit_overflow_trap",
                super::super::expr::checked_arith::hr_jit_overflow_trap as *const () as usize,
            ),
            JitSymbolEntry::new("hr_oob_panic", hr_oob_panic as *const () as usize),
            JitSymbolEntry::new("hr_zero_div_panic", hr_zero_div_panic as *const () as usize),
            JitSymbolEntry::new("malloc", malloc as *const () as usize),
            JitSymbolEntry::new("realloc", realloc as *const () as usize),
            JitSymbolEntry::new("free", free as *const () as usize),
        ];
        entries.extend(super::runtime_rizz::rizz_jit_symbol_entries());

        let mut map = FxHashMap::default();
        for entry in entries {
            map.insert(entry.name, entry.addr);
            match std::ffi::CString::new(entry.name) {
                Ok(cname) => unsafe {
                    LLVMAddSymbol(cname.as_ptr(), entry.addr as *mut std::ffi::c_void);
                },
                Err(err) => {
                    eprintln!(
                        "⚠️  [jit] Cannot register symbol '{}' with interior NUL: {err}",
                        entry.name
                    );
                }
            }
        }
        map
    })
}

/// Registers JIT symbol mappings for external declarations in `module` using the process-once
/// runtime table, falling back to `dlsym` only for referenced non-standard extern symbols.
pub(crate) fn register_jit_symbols<'ctx>(
    engine: &inkwell::execution_engine::ExecutionEngine<'ctx>,
    module: &inkwell::module::Module<'ctx>,
) {
    let table = jit_symbol_table();
    let mut func = module.get_first_function();
    while let Some(f) = func {
        let next = f.get_next_function();
        if !f.as_global_value().is_declaration() {
            func = next;
            continue;
        }
        let name = match f.get_name().to_str() {
            Ok(s) => s,
            Err(err) => {
                eprintln!("⚠️  [jit] LLVM function name is not valid UTF-8: {err}");
                func = next;
                continue;
            }
        };
        if name.starts_with("llvm.") {
            func = next;
            continue;
        }
        if let Some(&addr) = table.get(name) {
            engine.add_global_mapping(&f, addr);
            func = next;
            continue;
        }
        let is_used = f
            .as_global_value()
            .as_pointer_value()
            .get_first_use()
            .is_some();
        if !is_used {
            engine.add_global_mapping(&f, jit_runtime_noop as *const () as usize);
            func = next;
            continue;
        }
        match std::ffi::CString::new(name) {
            Ok(c_name) => {
                let sym = unsafe { libc::dlsym(libc::RTLD_DEFAULT, c_name.as_ptr()) };
                if !sym.is_null() {
                    unsafe {
                        LLVMAddSymbol(c_name.as_ptr(), sym);
                    }
                    engine.add_global_mapping(&f, sym as usize);
                } else {
                    eprintln!(
                        "⚠️  [jit] Unresolved external runtime symbol '{name}' referenced in JIT module — binding trap stub"
                    );
                    unsafe {
                        LLVMAddSymbol(
                            c_name.as_ptr(),
                            jit_unresolved_symbol_trap as *const () as *mut std::ffi::c_void,
                        );
                    }
                    engine.add_global_mapping(&f, jit_unresolved_symbol_trap as *const () as usize);
                }
            }
            Err(err) => {
                eprintln!("⚠️  [jit] External symbol '{name}' contains interior NUL: {err}");
            }
        }
        func = next;
    }
}

/// No-op stub for runtime lifecycle functions and unreferenced declarations in JIT mode.
pub extern "C" fn jit_runtime_noop() -> i64 {
    0
}

/// Loud trap stub invoked if JIT code ever calls an unresolved external symbol at runtime.
pub extern "C-unwind" fn jit_unresolved_symbol_trap() -> ! {
    panic!("JIT invoked an unresolved external runtime symbol!");
}

static JIT_LIFECYCLE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static ACTIVE_INPROCESS_JITS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

/// Records entry into an in-process JIT execution so concurrent `jit_run` / `jit_call`
/// threads never wipe live global handle registries while a sibling thread is mid-execution.
pub(crate) fn jit_enter() {
    let _guard = JIT_LIFECYCLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ACTIVE_INPROCESS_JITS.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

/// Releases an in-process JIT execution lease, draining global handle registries once the
/// last active in-process JIT invocation completes (including on caught `C-unwind` panics).
pub(crate) fn jit_cleanup() {
    let _guard = JIT_LIFECYCLE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if ACTIVE_INPROCESS_JITS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel) == 1 {
        hr_runtime::hr_runtime_cleanup();
    }
}

/// Smart printer for i64 values in JIT mode.
/// Delegates to `crate::stdlib::handles` and `hr_runtime::hr_print_i64_smart`.
///
/// # Safety
/// Assumes valid memory and handle invariants.
pub unsafe extern "C" fn jit_print_i64_smart(val: i64) {
    if let Some(s) = crate::stdlib::handles::get_string(val) {
        println!("{s}");
        return;
    }
    hr_runtime::hr_print_i64_smart(val);
}
