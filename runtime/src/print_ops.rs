//! Console printing, tagged result/option formatting, panic handlers, and FFI demo shims.

use std::{
    ffi::CStr,
    io::{self, Write},
    os::raw::c_char,
};

use crate::{from_c_str, handles, to_c_string};

/// Called by native array bounds checks when an index is out of range.
/// Uses `panic!()` so that `RUST_BACKTRACE=1` produces a full stack trace.
#[no_mangle]
pub extern "C-unwind" fn hr_oob_panic(index: i64, len: i64) -> ! {
    panic!("Array index out of bounds: index {index} but length is {len}. Stay in your lane!");
}

/// Called when integer division or modulo by zero occurs at runtime.
#[no_mangle]
pub extern "C-unwind" fn hr_zero_div_panic() -> ! {
    panic!("Attempted to divide by zero!");
}

/// Prints an integer followed by a newline.
#[no_mangle]
pub extern "C" fn hr_print_int(val: i64) {
    println!("{val}");
}

/// Prints an unsigned 64-bit integer followed by a newline.
#[no_mangle]
pub extern "C" fn hr_print_u64(val: u64) {
    println!("{val}");
}

/// Prints an unsigned 64-bit integer to stderr followed by a newline.
#[no_mangle]
pub extern "C" fn hr_eprint_u64(val: u64) {
    eprintln!("{val}");
}

/// Prints an unsigned 64-bit integer without a trailing newline.
#[no_mangle]
pub extern "C" fn hr_put_u64(val: u64) {
    print!("{val}");
    flush_stdout();
}

/// Smart print for an i64 that may be a handle or a plain integer.
///
/// # Safety
/// `val` may refer to a live runtime handle.
#[no_mangle]
pub unsafe extern "C" fn hr_print_i64_smart(val: i64) {
    handles::print_i64_smart(val);
}

fn flush_stdout() {
    if let Err(err) = io::stdout().flush() {
        eprintln!("[HR-Runtime] stdout flush error: {err}");
    }
}

/// Prints a C string without a trailing newline.
///
/// # Safety
/// `ptr` must point to a valid null-terminated C string or be null.
#[no_mangle]
pub unsafe extern "C" fn hr_put_str(ptr: *const c_char) {
    if !ptr.is_null() {
        let cstr = unsafe { CStr::from_ptr(ptr) };
        print!("{}", cstr.to_string_lossy());
        flush_stdout();
    }
}

/// Prints an integer without a trailing newline.
#[no_mangle]
pub extern "C" fn hr_put_int(val: i64) {
    print!("{val}");
    flush_stdout();
}

/// Prints a bool (`i64`: `0` = `"nah"`, non-zero = `"love"`) without a trailing newline.
#[no_mangle]
pub extern "C" fn hr_put_bool(val: i64) {
    print!("{}", if val != 0 { "love" } else { "nah" });
    flush_stdout();
}

/// Prints a float followed by a newline.
#[no_mangle]
pub extern "C" fn hr_print_float(val: f64) {
    println!("{val}");
}

/// Prints a C string followed by a newline.
///
/// # Safety
/// `ptr` must point to a valid null-terminated C string or be null.
#[no_mangle]
pub unsafe extern "C" fn hr_print_str(ptr: *const c_char) {
    if ptr.is_null() {
        println!("(null)");
    } else {
        let cstr = unsafe { CStr::from_ptr(ptr) };
        println!("{}", cstr.to_string_lossy());
    }
}

/// Prints a boolean (`i64`: 0 = "nah", non-zero = "love") unified across LLVM, GCC, `runtime`, and `runtime_nostd`.
#[no_mangle]
pub extern "C" fn hr_print_bool(val: i64) {
    println!("{}", if val != 0 { "love" } else { "nah" });
}

/// Prints a reference to an integer as "&{val}".
#[no_mangle]
pub extern "C" fn hr_print_ref_int(val: i64) {
    println!("&{val}");
}

/// Prints a mutable reference to an integer as "&jk {val}".
#[no_mangle]
pub extern "C" fn hr_print_ref_mut_int(val: i64) {
    println!("&jk {val}");
}

/// Prints a reference to a string as "&{str}".
///
/// # Safety
/// `ptr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_print_ref_str(ptr: *const c_char) {
    if ptr.is_null() {
        println!("&(null)");
    } else {
        let cstr = unsafe { CStr::from_ptr(ptr) };
        println!("&{}", cstr.to_string_lossy());
    }
}

/// Prints a mutable reference to a string as "&jk {str}".
///
/// # Safety
/// `ptr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn hr_print_ref_mut_str(ptr: *const c_char) {
    if ptr.is_null() {
        println!("&jk (null)");
    } else {
        let cstr = unsafe { CStr::from_ptr(ptr) };
        println!("&jk {}", cstr.to_string_lossy());
    }
}

/// Prints an integer to stderr followed by a newline.
#[no_mangle]
pub extern "C" fn hr_eprint_int(val: i64) {
    eprintln!("{val}");
}

/// Prints a float to stderr followed by a newline.
#[no_mangle]
pub extern "C" fn hr_eprint_float(val: f64) {
    eprintln!("{val}");
}

/// Prints a C string to stderr followed by a newline.
///
/// # Safety
/// `ptr` must point to a valid null-terminated C string or be null.
#[no_mangle]
pub unsafe extern "C" fn hr_eprint_str(ptr: *const c_char) {
    if ptr.is_null() {
        eprintln!("(null)");
    } else {
        let cstr = unsafe { CStr::from_ptr(ptr) };
        eprintln!("{}", cstr.to_string_lossy());
    }
}

/// Prints a boolean (`i64`: 0 = "nah", non-zero = "love") to stderr.
#[no_mangle]
pub extern "C" fn hr_eprint_bool(val: i64) {
    eprintln!("{}", if val != 0 { "love" } else { "nah" });
}

/// Prints a Result `{tag, payload}` matching the interpreter format.
/// tag=1 -> `nice(<native_handle:payload>)`, tag=2 -> `nice(str)`, tag=0 -> `dang(error_message)`.
///
/// # Safety
/// When `tag == 0` or `tag == 2`, `payload` is interpreted as a `*const c_char` pointer.
#[no_mangle]
pub unsafe extern "C" fn hr_print_result(tag: i64, payload: i64) {
    if tag == 1 {
        println!("nice(<native_handle:{}>)", payload);
    } else if tag == 2 {
        let ptr = payload as usize as *const c_char;
        if ptr.is_null() {
            println!("nice((null))");
        } else {
            let cstr = unsafe { CStr::from_ptr(ptr) };
            println!("nice({})", cstr.to_string_lossy());
        }
    } else {
        let ptr = payload as usize as *const c_char;
        if ptr.is_null() {
            println!("dang((null))");
        } else {
            let cstr = unsafe { CStr::from_ptr(ptr) };
            println!("dang({})", cstr.to_string_lossy());
        }
    }
}

/// Prints an Option `{tag, payload}` matching the interpreter format (`bet(...)` or `nope`).
///
/// # Safety
/// When `tag == 2`, `payload` is interpreted as a `*const c_char` pointer.
#[no_mangle]
pub unsafe extern "C" fn hr_print_option(tag: i64, payload: i64) {
    if tag == 0 {
        println!("nope");
    } else if tag == 2 {
        let ptr = payload as usize as *const c_char;
        if ptr.is_null() {
            println!("bet()");
        } else {
            let cstr = unsafe { CStr::from_ptr(ptr) };
            println!("bet({})", cstr.to_string_lossy());
        }
    } else {
        println!("bet({payload})");
    }
}

/// Converts an Option `{tag, payload}` to its string representation (`bet(...)` or `nope`).
///
/// # Safety
/// When `tag == 2`, `payload` is interpreted as a `*const c_char` pointer.
#[no_mangle]
pub unsafe extern "C" fn hr_option_to_str(tag: i64, payload: i64) -> *mut c_char {
    if tag == 0 {
        to_c_string("nope")
    } else if tag == 2 {
        let ptr = payload as usize as *const c_char;
        let s = unsafe { from_c_str(ptr) };
        to_c_string(&format!("bet({s})"))
    } else {
        to_c_string(&format!("bet({payload})"))
    }
}

/// Converts a Result `{tag, payload}` to its string representation (`nice(...)` or `dang(...)`).
///
/// # Safety
/// When `tag == 0` or `tag == 2`, `payload` is interpreted as a `*const c_char` pointer.
#[no_mangle]
pub unsafe extern "C" fn hr_result_to_str(tag: i64, payload: i64) -> *mut c_char {
    if tag == 1 {
        to_c_string(&format!("nice({payload})"))
    } else if tag == 2 {
        let ptr = payload as usize as *const c_char;
        let s = unsafe { from_c_str(ptr) };
        to_c_string(&format!("nice({s})"))
    } else {
        let ptr = payload as usize as *const c_char;
        let s = unsafe { from_c_str(ptr) };
        to_c_string(&format!("dang({s})"))
    }
}

/// Built-in `jailbreak {{rust}}` bridge function: converts a C string to uppercase.
///
/// # Safety
/// `ptr` must be null or point to a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn rust_upper(ptr: *const c_char) -> *mut c_char {
    let s = unsafe { from_c_str(ptr) };
    to_c_string(&s.to_uppercase())
}

/// Built-in `jailbreak {{rust}}` bridge function: adds two integers.
#[no_mangle]
pub extern "C" fn rust_add(a: i64, b: i64) -> i64 {
    a.wrapping_add(b)
}

/// Built-in `jailbreak {{rust}}` bridge function: checks if an integer is positive.
#[no_mangle]
pub extern "C" fn rust_is_positive(n: i64) -> bool {
    n > 0
}

#[inline(never)]
pub(crate) fn retain_runtime_symbols_inner() -> usize {
    use crate::str_ops::*;
    let syms: &[usize] = &[
        crate::hr_runtime_init as *const () as usize,
        crate::hr_runtime_cleanup as *const () as usize,
        crate::hr_str_free as *const () as usize,
        crate::hr_str_dup as *const () as usize,
        crate::hr_str_concat as *const () as usize,
        crate::hr_str_append_owned as *const () as usize,
        crate::hr_str_is_growable as *const () as usize,
        hr_str_join_parts as *const () as usize,
        hr_str_char_code_at as *const () as usize,
        crate::hr_int_to_str as *const () as usize,
        crate::hr_uint_to_str as *const () as usize,
        crate::hr_str_to_int as *const () as usize,
        crate::hr_str_to_uint as *const () as usize,
        crate::hr_str_to_float as *const () as usize,
        crate::hr_float_to_str as *const () as usize,
        crate::hr_bool_to_str as *const () as usize,
        crate::hr_str_eq as *const () as usize,
        hr_oob_panic as *const () as usize,
        hr_zero_div_panic as *const () as usize,
        hr_print_int as *const () as usize,
        hr_print_u64 as *const () as usize,
        hr_eprint_u64 as *const () as usize,
        hr_put_u64 as *const () as usize,
        hr_print_i64_smart as *const () as usize,
        hr_put_str as *const () as usize,
        hr_put_int as *const () as usize,
        hr_put_bool as *const () as usize,
        hr_print_float as *const () as usize,
        hr_print_str as *const () as usize,
        hr_print_bool as *const () as usize,
        hr_print_newline as *const () as usize,
        hr_print_ref_int as *const () as usize,
        hr_print_ref_mut_int as *const () as usize,
        hr_print_ref_str as *const () as usize,
        hr_print_ref_mut_str as *const () as usize,
        hr_eprint_int as *const () as usize,
        hr_eprint_float as *const () as usize,
        hr_eprint_str as *const () as usize,
        hr_eprint_bool as *const () as usize,
        hr_print_result as *const () as usize,
        hr_print_option as *const () as usize,
        hr_option_to_str as *const () as usize,
        hr_result_to_str as *const () as usize,
        crate::hr_array_len as *const () as usize,
        crate::hr_array_get_str as *const () as usize,
        crate::hr_array_get_int as *const () as usize,
        crate::hr_array_free as *const () as usize,
        crate::hr_array_clear as *const () as usize,
        crate::hr_array_new_str as *const () as usize,
        crate::hr_array_new_int as *const () as usize,
        crate::hr_array_new_boxed as *const () as usize,
        crate::hr_array_from_boxed as *const () as usize,
        crate::hr_array_push_str as *const () as usize,
        crate::hr_array_push_int as *const () as usize,
        crate::hr_array_pop_str as *const () as usize,
        crate::hr_array_pop_int as *const () as usize,
        crate::hr_int_array_slice as *const () as usize,
        crate::hr_int_array_slot_ptr as *const () as usize,
        crate::hr_array_from_ints as *const () as usize,
        crate::hr_array_try_pop_int as *const () as usize,
        crate::hr_thread_will_spawn as *const () as usize,
        crate::hr_thread_spawn_failed as *const () as usize,
        crate::hr_array_is_int as *const () as usize,
        crate::hr_array_is_any as *const () as usize,
        crate::hr_print_array as *const () as usize,
        crate::hr_array_set_int as *const () as usize,
        crate::hr_array_set_str as *const () as usize,
        crate::hr_array_map as *const () as usize,
        crate::hr_array_filter as *const () as usize,
        hr_array_reverse as *const () as usize,
        hr_array_join as *const () as usize,
        hr_array_contains_int as *const () as usize,
        hr_array_contains_str as *const () as usize,
        crate::hr_tuple_new as *const () as usize,
        crate::hr_tuple_push as *const () as usize,
        crate::hr_tuple_get as *const () as usize,
        crate::hr_is_tuple as *const () as usize,
        crate::hr_hashmap_new as *const () as usize,
        crate::hr_hashmap_insert as *const () as usize,
        crate::hr_hashmap_get as *const () as usize,
        crate::hr_hashmap_get_option as *const () as usize,
        crate::hr_hashmap_contains as *const () as usize,
        crate::hr_hashmap_len as *const () as usize,
        crate::hr_hashmap_keys as *const () as usize,
        hr_hashmap_remove as *const () as usize,
        hr_hashmap_values as *const () as usize,
        crate::hr_handle_retain as *const () as usize,
        crate::hr_hashmap_insert_word as *const () as usize,
        crate::hr_hashmap_get_word as *const () as usize,
        crate::hr_hashmap_get_option_word as *const () as usize,
        crate::hr_hashmap_values_word as *const () as usize,
        crate::hr_hashmap_insert_int_str as *const () as usize,
        crate::hr_hashmap_insert_int_word as *const () as usize,
        crate::hr_hashmap_get_int_str as *const () as usize,
        crate::hr_hashmap_get_int_word as *const () as usize,
        crate::hr_hashmap_get_option_int_str as *const () as usize,
        crate::hr_hashmap_get_option_int_word as *const () as usize,
        crate::hr_hashmap_contains_int as *const () as usize,
        crate::hr_hashmap_remove_int as *const () as usize,
        crate::hr_hashmap_clear as *const () as usize,
        crate::hr_hashmap_keys_word as *const () as usize,
        crate::hr_hashmap_entries as *const () as usize,
        crate::hr_struct_new as *const () as usize,
        crate::hr_struct_get_field as *const () as usize,
        crate::hr_struct_set_field as *const () as usize,
        crate::hr_clone as *const () as usize,
        crate::hr_memcpy as *const () as usize,
        crate::hr_template_parse as *const () as usize,
        crate::hr_template_blank as *const () as usize,
        crate::hr_template_flex as *const () as usize,
        crate::hr_template_peek_at as *const () as usize,
        crate::hr_template_context_put_on as *const () as usize,
        crate::hr_memory_write_u8 as *const () as usize,
        crate::hr_memory_write_u32 as *const () as usize,
        crate::hr_memory_read_u8 as *const () as usize,
        hr_memory_read_u16 as *const () as usize,
        hr_memory_write_u16 as *const () as usize,
        hr_memory_read_u32 as *const () as usize,
        hr_memory_read_u64 as *const () as usize,
        hr_memory_write_u64 as *const () as usize,
        hr_rt_memory_read_u8 as *const () as usize,
        hr_rt_memory_write_u8 as *const () as usize,
        hr_rt_memory_read_u16 as *const () as usize,
        hr_rt_memory_write_u16 as *const () as usize,
        hr_rt_memory_read_u32 as *const () as usize,
        hr_rt_memory_write_u32 as *const () as usize,
        hr_rt_memory_read_u64 as *const () as usize,
        hr_rt_memory_write_u64 as *const () as usize,
        hr_io_read_u8 as *const () as usize,
        hr_io_write_u8 as *const () as usize,
        crate::hr_malloc as *const () as usize,
        crate::hr_free as *const () as usize,
        hr_str_len as *const () as usize,
        hr_str_trim as *const () as usize,
        hr_str_split as *const () as usize,
        hr_str_contains as *const () as usize,
        hr_str_replace as *const () as usize,
        hr_str_to_upper as *const () as usize,
        hr_str_to_lower as *const () as usize,
        hr_str_starts_with as *const () as usize,
        hr_str_ends_with as *const () as usize,
        hr_str_chars as *const () as usize,
        hr_str_slice as *const () as usize,
        hr_str_index_of as *const () as usize,
        hr_str_repeat as *const () as usize,
        hr_str_reverse as *const () as usize,
        hr_str_pad_start as *const () as usize,
        hr_str_pad_end as *const () as usize,
        crate::fmt_ops::hr_fmt_format_1 as *const () as usize,
        crate::fmt_ops::hr_fmt_format_2 as *const () as usize,
        crate::fmt_ops::hr_fmt_format_3 as *const () as usize,
        crate::fmt_ops::hr_fmt_format_4 as *const () as usize,
        crate::fmt_ops::hr_fmt_format_5 as *const () as usize,
        crate::fmt_ops::hr_fmt_format_6 as *const () as usize,
        crate::http_ops::hr_http_parse_request as *const () as usize,
        crate::http_ops::hr_http_format_response as *const () as usize,
        crate::http_ops::hr_http_status_text as *const () as usize,
        crate::http_ops::hr_http_req_method as *const () as usize,
        crate::http_ops::hr_http_req_path as *const () as usize,
        crate::http_ops::hr_http_req_body as *const () as usize,
        crate::http_ops::hr_http_req_header as *const () as usize,
        crate::http_ops::hr_http_req_free as *const () as usize,
        crate::io_ops::hr_io_read_line as *const () as usize,
        crate::io_ops::hr_io_read_file as *const () as usize,
        crate::io_ops::hr_io_write_file as *const () as usize,
        crate::io_ops::hr_io_file_exists as *const () as usize,
        crate::io_ops::hr_io_list_dir as *const () as usize,
        crate::io_ops::hr_io_create_dir as *const () as usize,
        crate::io_ops::hr_io_remove_file as *const () as usize,
        crate::io_ops::hr_io_env_var as *const () as usize,
        crate::io_ops::hr_io_args as *const () as usize,
        crate::io_ops::hr_io_file_size as *const () as usize,
        crate::io_ops::hr_io_mime_type as *const () as usize,
        crate::log_ops::hr_log_debug as *const () as usize,
        crate::log_ops::hr_log_info as *const () as usize,
        crate::log_ops::hr_log_warn as *const () as usize,
        crate::log_ops::hr_log_error as *const () as usize,
        crate::log_ops::hr_log_set_level as *const () as usize,
        crate::math::hr_math_abs_int as *const () as usize,
        crate::math::hr_math_abs_float as *const () as usize,
        crate::math::hr_math_min_int as *const () as usize,
        crate::math::hr_math_min_float as *const () as usize,
        crate::math::hr_math_max_int as *const () as usize,
        crate::math::hr_math_max_float as *const () as usize,
        crate::math::hr_math_sqrt_int as *const () as usize,
        crate::math::hr_math_sqrt_float as *const () as usize,
        crate::math::hr_math_pow_int as *const () as usize,
        crate::math::hr_math_pow_float as *const () as usize,
        crate::math::hr_math_floor as *const () as usize,
        crate::math::hr_math_ceil as *const () as usize,
        crate::net_ops::hr_net_open_up as *const () as usize,
        crate::net_ops::hr_net_slide_into as *const () as usize,
        crate::net_ops::hr_net_let_in as *const () as usize,
        crate::net_ops::hr_net_binge as *const () as usize,
        crate::net_ops::hr_net_rant as *const () as usize,
        crate::net_ops::hr_net_ghost as *const () as usize,
        crate::net_ops::hr_net_read_bytes as *const () as usize,
        crate::process_ops::hr_process_exit as *const () as usize,
        crate::process_ops::hr_process_command as *const () as usize,
        crate::process_ops::hr_process_command_argv as *const () as usize,
        crate::regex_ops::hr_rx_vibes_with as *const () as usize,
        crate::regex_ops::hr_rx_sus as *const () as usize,
        crate::regex_ops::hr_rx_busted as *const () as usize,
        crate::regex_ops::hr_rx_mega_sus as *const () as usize,
        crate::regex_ops::hr_rx_makeover as *const () as usize,
        crate::regex_ops::hr_rx_full_makeover as *const () as usize,
        crate::regex_ops::hr_rx_break_up as *const () as usize,
        crate::regex_ops::hr_rx_ayo as *const () as usize,
        crate::rizz_ops::hr_rizz_ayo as *const () as usize,
        crate::rizz_ops::hr_rizz_blank as *const () as usize,
        crate::rizz_ops::hr_rizz_blank_full as *const () as usize,
        crate::rizz_ops::hr_rizz_put_on as *const () as usize,
        crate::rizz_ops::hr_rizz_put_on_str as *const () as usize,
        crate::rizz_ops::hr_rizz_put_on_int as *const () as usize,
        crate::rizz_ops::hr_rizz_put_on_bool as *const () as usize,
        crate::rizz_ops::hr_rizz_flex as *const () as usize,
        crate::rizz_ops::hr_rizz_flex_raw as *const () as usize,
        crate::rizz_ops::hr_rizz_dump as *const () as usize,
        crate::rizz_ops::hr_rizz_peek_at as *const () as usize,
        crate::rizz_ops::hr_rizz_yoink as *const () as usize,
        crate::sync_ops::hr_sync_flock as *const () as usize,
        crate::sync_ops::hr_sync_flock_try as *const () as usize,
        crate::sync_ops::hr_sync_funlock as *const () as usize,
        crate::sync_ops::hr_sync_atomic_write as *const () as usize,
        crate::sync_ops::hr_sync_atomic_read as *const () as usize,
        crate::thread_ops::hr_thread_sleep as *const () as usize,
        crate::thread_ops::hr_thread_register as *const () as usize,
        crate::thread_ops::hr_thread_join_take as *const () as usize,
        crate::time_ops::hr_time_now as *const () as usize,
        crate::time_ops::hr_time_elapsed as *const () as usize,
        crate::slob::hr_slob_reset as *const () as usize,
        crate::slob::hr_slob_step as *const () as usize,
        crate::slob::hr_slob_enter as *const () as usize,
        crate::slob::hr_slob_exit as *const () as usize,
        crate::script_ops::hr_hr_lex as *const () as usize,
        crate::script_ops::hr_hr_parse as *const () as usize,
        crate::script_ops::hr_hr_interpret as *const () as usize,
        crate::script_ops::hr_hr_mandatory_fun as *const () as usize,
        crate::script_ops::hr_hr_performance_review_int as *const () as usize,
        crate::script_ops::hr_hr_performance_review_float as *const () as usize,
        crate::script_ops::hr_hr_performance_review_bool as *const () as usize,
        crate::script_ops::hr_hr_performance_review_str as *const () as usize,
        crate::script_ops::hr_hr_complaint as *const () as usize,
    ];
    std::hint::black_box(syms.len())
}
