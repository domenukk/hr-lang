//! HR-Lang runtime functions for the LLVM codegen backend.
//!
//! These `extern "C"` functions are linked into the compiled program
//! and called from generated LLVM IR for I/O, string operations, etc.

use inkwell::AddressSpace;

use super::Codegen;

// ── LLVM declarations ──────────────────────────────────────────

/// Declares all runtime functions in the LLVM module.
pub(crate) fn declare_runtime_functions(cg: &mut Codegen<'_>) {
    super::slob::declare_slob_runtime_functions(cg);
    let void_ty = cg.context.void_type();
    let i64_ty = cg.i64_type();
    let f64_ty = cg.f64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    // All result types use unified {tag: i64, payload: i64}
    let result_ty = cg
        .context
        .struct_type(&[i64_ty.into(), i64_ty.into()], false);
    let int_slice_ty = cg
        .context
        .struct_type(&[ptr_ty.into(), i64_ty.into()], false);

    // ── Print builtins ──
    declare_fn(cg, "hr_print_int", void_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(cg, "hr_print_u64", void_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_eprint_u64",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(cg, "hr_put_u64", void_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_print_i64_smart",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_print_float",
        void_ty.fn_type(&[f64_ty.into()], false),
    );
    declare_fn(cg, "hr_print_str", void_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(
        cg,
        "hr_print_bool",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(cg, "hr_put_str", void_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(cg, "hr_put_int", void_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(cg, "hr_put_bool", void_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_print_ref_int",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_print_ref_mut_int",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_print_ref_str",
        void_ty.fn_type(&[ptr_ty.into()], false),
    );

    declare_fn(
        cg,
        "hr_eprint_int",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_eprint_float",
        void_ty.fn_type(&[f64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_eprint_str",
        void_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_eprint_bool",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_print_result",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_print_option",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_option_to_str",
        ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_result_to_str",
        ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );

    // ── String operations ──
    declare_fn(
        cg,
        "hr_str_concat",
        ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_join_parts",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_eq",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_int_to_str", ptr_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_uint_to_str",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_to_uint",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_float_to_str",
        ptr_ty.fn_type(&[f64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_bool_to_str",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(cg, "hr_str_dup", ptr_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(
        cg,
        "hr_str_append_owned",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_is_growable",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_str_to_int", i64_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(
        cg,
        "hr_str_to_float",
        f64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_new_boxed",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_from_boxed",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_rx_sus",
        result_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_rx_busted",
        result_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_clone", i64_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(cg, "hr_str_len", i64_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(cg, "hr_str_trim", ptr_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(
        cg,
        "hr_str_split",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_contains",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_replace",
        ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_to_upper",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_to_lower",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_char_code_at",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_starts_with",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_ends_with",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_str_chars", i64_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(
        cg,
        "hr_str_slice",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_index_of",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_repeat",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_reverse",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_pad_start",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_str_pad_end",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into(), ptr_ty.into()], false),
    );

    // ── Net module ──
    declare_fn(
        cg,
        "hr_net_open_up",
        result_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_net_slide_into",
        result_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_net_let_in",
        result_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_net_binge",
        result_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_net_rant",
        result_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_net_ghost", void_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_net_read_bytes",
        result_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    for hr_fn in ["hr_hr_lex", "hr_hr_parse", "hr_hr_interpret"] {
        declare_fn(cg, hr_fn, result_ty.fn_type(&[ptr_ty.into()], false));
    }
    declare_fn(cg, "hr_hr_mandatory_fun", ptr_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_hr_complaint",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hr_performance_review_int",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hr_performance_review_float",
        ptr_ty.fn_type(&[f64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hr_performance_review_bool",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hr_performance_review_str",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );

    // ── HTTP module ──
    declare_fn(
        cg,
        "hr_http_parse_request",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_http_format_response",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_http_status_text",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_http_req_method",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_http_req_path",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_http_req_body",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_http_req_header",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_http_req_free",
        void_ty.fn_type(&[i64_ty.into()], false),
    );

    // ── Log module ──
    declare_fn(cg, "hr_log_info", void_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(cg, "hr_log_warn", void_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(cg, "hr_log_error", void_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(cg, "hr_log_debug", void_ty.fn_type(&[ptr_ty.into()], false));
    declare_fn(
        cg,
        "hr_log_set_level",
        void_ty.fn_type(&[ptr_ty.into()], false),
    );

    // ── IO module ──
    declare_fn(
        cg,
        "hr_io_file_exists",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_read_file",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_mime_type",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_io_read_line", ptr_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_io_write_file",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_list_dir",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_create_dir",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_remove_file",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_env_var",
        result_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_io_args", i64_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_io_file_size",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );

    // ── Format module (arity variants) ──
    declare_fn(
        cg,
        "hr_fmt_format_1",
        ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_fmt_format_2",
        ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_fmt_format_3",
        ptr_ty.fn_type(
            &[ptr_ty.into(), ptr_ty.into(), ptr_ty.into(), ptr_ty.into()],
            false,
        ),
    );
    declare_fn(
        cg,
        "hr_fmt_format_4",
        ptr_ty.fn_type(
            &[
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
            ],
            false,
        ),
    );
    declare_fn(
        cg,
        "hr_fmt_format_5",
        ptr_ty.fn_type(
            &[
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
            ],
            false,
        ),
    );
    declare_fn(
        cg,
        "hr_fmt_format_6",
        ptr_ty.fn_type(
            &[
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
                ptr_ty.into(),
            ],
            false,
        ),
    );

    // ── Thread module ──
    declare_fn(
        cg,
        "hr_thread_sleep",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(cg, "hr_thread_will_spawn", void_ty.fn_type(&[], false));
    declare_fn(cg, "hr_thread_spawn_failed", void_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_thread_register",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_thread_join_take",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );

    // ── Process module ──
    declare_fn(
        cg,
        "hr_process_exit",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_process_command",
        ptr_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_process_command_argv",
        ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), i64_ty.into()], false),
    );

    // ── HashMap access ──
    declare_fn(
        cg,
        "hr_hashmap_get",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_hashmap_new", i64_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_hashmap_insert",
        void_ty.fn_type(&[i64_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_get_option",
        result_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_contains",
        i64_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_len",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_keys",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_remove",
        void_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_values",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_handle_retain",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_insert_word",
        void_ty.fn_type(&[i64_ty.into(), ptr_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_get_word",
        i64_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_get_option_word",
        result_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_values_word",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_insert_int_str",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_insert_int_word",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_get_int_str",
        ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_get_int_word",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_get_option_int_str",
        result_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_get_option_int_word",
        result_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_contains_int",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_remove_int",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_clear",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_clear",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_keys_word",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_hashmap_entries",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_join",
        ptr_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_reverse",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_contains_int",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_contains_str",
        i64_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );

    // ── Tuple access ──
    declare_fn(
        cg,
        "hr_tuple_get",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(cg, "hr_is_tuple", i64_ty.fn_type(&[i64_ty.into()], false));

    // ── String memory management ──
    declare_fn(cg, "hr_str_free", void_ty.fn_type(&[ptr_ty.into()], false));

    // ── Runtime lifecycle ──
    declare_fn(cg, "hr_runtime_init", void_ty.fn_type(&[], false));
    declare_fn(cg, "hr_runtime_cleanup", void_ty.fn_type(&[], false));

    // ── Array operations ──
    declare_fn(cg, "hr_array_len", i64_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_array_get_str",
        ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_get_int",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_free",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(cg, "hr_array_new_str", i64_ty.fn_type(&[], false));
    declare_fn(cg, "hr_array_new_int", i64_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_array_push_str",
        void_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_push_int",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_pop_str",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_pop_int",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_int_array_slice",
        int_slice_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_int_array_slot_ptr",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_from_ints",
        i64_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_try_pop_int",
        result_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_is_int",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_is_any",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_print_array",
        void_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_set_int",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_set_str",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_map",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_array_filter",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    runtime_rizz::declare_rizz_fns(cg);

    // ── Struct field access ──
    declare_fn(
        cg,
        "hr_struct_get_field",
        i64_ty.fn_type(&[i64_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_struct_new", i64_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_struct_set_field",
        void_ty.fn_type(&[i64_ty.into(), ptr_ty.into(), i64_ty.into()], false),
    );

    // ── Regex module ──
    declare_fn(
        cg,
        "hr_rx_vibes_with",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_rx_mega_sus",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_rx_makeover",
        ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_rx_full_makeover",
        ptr_ty.fn_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_rx_break_up",
        i64_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_rx_ayo", result_ty.fn_type(&[ptr_ty.into()], false));

    // ── Math module ──
    declare_fn(
        cg,
        "hr_math_abs_int",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_abs_float",
        f64_ty.fn_type(&[f64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_min_int",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_min_float",
        f64_ty.fn_type(&[f64_ty.into(), f64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_max_int",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_max_float",
        f64_ty.fn_type(&[f64_ty.into(), f64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_sqrt_int",
        f64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_sqrt_float",
        f64_ty.fn_type(&[f64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_pow_int",
        i64_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_math_pow_float",
        f64_ty.fn_type(&[f64_ty.into(), f64_ty.into()], false),
    );
    declare_fn(cg, "hr_math_floor", i64_ty.fn_type(&[f64_ty.into()], false));
    declare_fn(cg, "hr_math_ceil", i64_ty.fn_type(&[f64_ty.into()], false));

    // ── Time module ──
    declare_fn(cg, "hr_time_now", i64_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_time_elapsed",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );

    // ── Memory allocations for Enums and native arrays ──
    declare_fn(cg, "malloc", ptr_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "realloc",
        ptr_ty.fn_type(&[ptr_ty.into(), i64_ty.into()], false),
    );
    declare_fn(cg, "free", void_ty.fn_type(&[ptr_ty.into()], false));

    // Bounds-check panic (called by native array get/set on OOB)
    declare_fn(
        cg,
        "hr_oob_panic",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    // Zero-division panic (called by sdiv/srem on zero divisor)
    declare_fn(cg, "hr_zero_div_panic", void_ty.fn_type(&[], false));

    // ── Low-Level Bare-Metal Memory and I/O Builtins ──
    declare_fn(
        cg,
        "hr_memory_read_u8",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_memory_write_u8",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_memory_read_u16",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_memory_write_u16",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_memory_read_u32",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_memory_write_u32",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_memory_read_u64",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_memory_write_u64",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(cg, "hr_io_read_u8", i64_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_io_write_u8",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_read_u16",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_write_u16",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_read_u32",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_io_write_u32",
        void_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(cg, "hr_arch_id", i64_ty.fn_type(&[], false));
    runtime_attrs::apply_runtime_attributes(cg);
}

/// Helper to declare a function in the module and register it in the functions map.
pub(crate) fn declare_fn<'ctx>(
    cg: &mut Codegen<'ctx>,
    name: &str,
    fn_type: inkwell::types::FunctionType<'ctx>,
) {
    let func = cg.module.add_function(name, fn_type, None);
    cg.functions.insert(name.to_string(), func);
}

pub use hr_runtime::*;

mod runtime_attrs;
mod runtime_rizz;

mod runtime_symbols;
pub use runtime_symbols::*;
