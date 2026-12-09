//! Runtime symbol declarations and internal helper generation for the GCC (`libgccjit`) frontend.

mod internal_helpers;

use internal_helpers::{
    bind_host_sim_mem_runtime_helpers, emit_internal_math_abs_int, emit_internal_math_min_max_int,
    emit_internal_math_pow_int,
};
pub(crate) use internal_helpers::{
    infer_ownership, infer_runtime_return_type, register_global_const_expr,
};

use crate::{
    ast::types::HrType,
    gcc::{ffi::GccJitComparison, GccCodegen},
};

/// Declares standard HR-Lang runtime functions and emits standalone internal helpers.
pub(crate) fn declare_runtime_functions(cg: &mut GccCodegen) {
    let links_hr_runtime = if cg.target == crate::gcc::GccTargetArch::M68k {
        crate::gcc::m68k_runtime::emit_m68k_mmio_runtime(cg);
        false
    } else {
        std::hint::black_box(hr_runtime::retain_runtime_symbols());
        if !cg.functions.contains_key("hr_print_str")
            && (cg.is_jit || crate::gcc::pipeline::find_runtime_lib().is_some())
        {
            crate::gcc::m68k_runtime::emit_host_mmio_and_spill_runtime(cg);
            bind_host_sim_mem_runtime_helpers(cg);
            true
        } else {
            crate::gcc::m68k_runtime::emit_host_standalone_runtime(cg);
            false
        }
    };

    let i64_ty = cg.i64_ty;
    let u64_ty = cg.u64_ty;
    let size_t_ty = cg.size_t_ty;
    let i32_ty = cg.i32_ty;
    let f64_ty = cg.f64_ty;
    let void_ty = cg.void_ty;
    let ptr_ty = cg.ptr_ty;
    let str_ty = cg.const_char_ptr_ty;
    let res_ty = cg.result_struct_ty;

    // Lifecycle
    crate::gcc::slob::declare_slob_runtime_functions(cg);
    cg.declare_imported_fn("hr_runtime_init", void_ty, &[], HrType::Void);
    cg.declare_imported_fn("hr_runtime_cleanup", void_ty, &[], HrType::Void);
    cg.declare_imported_fn("malloc", ptr_ty, &[("size", i64_ty)], HrType::Int);
    cg.declare_imported_fn("free", void_ty, &[("ptr", ptr_ty)], HrType::Void);
    if cg.target != crate::gcc::GccTargetArch::M68k {
        cg.declare_imported_fn("abort", void_ty, &[], HrType::Void);
        cg.declare_imported_fn(
            "memset",
            ptr_ty,
            &[("dst", ptr_ty), ("val", i32_ty), ("len", size_t_ty)],
            HrType::Int,
        );
    }
    if links_hr_runtime {
        cg.declare_imported_fn(
            "hr_str_append_owned",
            str_ty,
            &[("acc", str_ty), ("is_owned", i64_ty), ("rhs", str_ty)],
            HrType::Str,
        );
        cg.declare_imported_fn(
            "hr_str_is_growable",
            i64_ty,
            &[("ptr", str_ty)],
            HrType::Int,
        );
        cg.declare_imported_fn("hr_str_to_float", f64_ty, &[("s", str_ty)], HrType::Float);
        cg.declare_imported_fn(
            "hr_array_new_boxed",
            i64_ty,
            &[("elem_size", i64_ty)],
            HrType::Int,
        );
        cg.declare_imported_fn(
            "hr_array_from_boxed",
            i64_ty,
            &[("ptr", ptr_ty), ("len", i64_ty), ("elem_size", i64_ty)],
            HrType::Int,
        );
        cg.declare_imported_fn(
            "hr_rx_sus",
            res_ty,
            &[("pat", str_ty), ("txt", str_ty)],
            HrType::Option(Box::new(HrType::Str)),
        );
        cg.declare_imported_fn(
            "hr_rx_busted",
            res_ty,
            &[("pat", str_ty), ("txt", str_ty)],
            HrType::Option(Box::new(HrType::Array(Box::new(HrType::Str)))),
        );
        cg.declare_imported_fn(
            "hr_str_join_parts",
            str_ty,
            &[
                ("ptrs", ptr_ty),
                ("owned_mask", u64_ty),
                ("count", size_t_ty),
            ],
            HrType::Str,
        );
        cg.declare_imported_fn(
            "hr_process_command_argv",
            str_ty,
            &[("prog", str_ty), ("argv", ptr_ty), ("argc", size_t_ty)],
            HrType::Str,
        );
        crate::gcc::fast_array::declare_fast_array_runtime_fns(cg);
    }

    // Printing & I/O
    cg.declare_imported_fn("hr_print_int", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_print_u64", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_eprint_u64", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_put_u64", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_print_i64_smart",
        void_ty,
        &[("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn("hr_print_str", void_ty, &[("s", str_ty)], HrType::Void);
    cg.declare_imported_fn("hr_print_newline", void_ty, &[], HrType::Void);
    cg.declare_imported_fn("hr_print_bool", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_print_float", void_ty, &[("val", f64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_print_result",
        void_ty,
        &[("tag", i64_ty), ("payload", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_print_option",
        void_ty,
        &[("tag", i64_ty), ("payload", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_print_ref_int",
        void_ty,
        &[("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_print_ref_mut_int",
        void_ty,
        &[("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn("hr_print_ref_str", void_ty, &[("s", str_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_print_ref_mut_str",
        void_ty,
        &[("s", str_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn("hr_put_str", void_ty, &[("s", str_ty)], HrType::Void);
    cg.declare_imported_fn("hr_put_int", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_put_bool", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_print_array",
        void_ty,
        &[("handle", i64_ty)],
        HrType::Void,
    );

    cg.declare_imported_fn("hr_eprint_int", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_eprint_str", void_ty, &[("s", str_ty)], HrType::Void);
    cg.declare_imported_fn("hr_eprint_bool", void_ty, &[("val", i64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_eprint_float", void_ty, &[("val", f64_ty)], HrType::Void);
    cg.declare_imported_fn("hr_io_read_line", str_ty, &[], HrType::Str);

    // Memory & I/O intrinsics (67 / 1337 / can_haz_mem8 / iz_mem8)
    cg.declare_imported_fn(
        "hr_memory_read_u8",
        i64_ty,
        &[("addr", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_memory_write_u8",
        void_ty,
        &[("addr", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_memory_read_u16",
        i64_ty,
        &[("addr", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_memory_write_u16",
        void_ty,
        &[("addr", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn("hr_io_read_u8", i64_ty, &[("port", i64_ty)], HrType::Int);
    cg.declare_imported_fn(
        "hr_io_write_u8",
        void_ty,
        &[("port", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );

    // String operations & methods
    cg.declare_imported_fn("hr_str_dup", str_ty, &[("s", str_ty)], HrType::Str);
    cg.declare_imported_fn(
        "hr_str_concat",
        str_ty,
        &[("a", str_ty), ("b", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_str_eq",
        i64_ty,
        &[("a", str_ty), ("b", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn("hr_str_len", i64_ty, &[("s", str_ty)], HrType::Int);
    cg.declare_imported_fn(
        "hr_str_char_code_at",
        i64_ty,
        &[("s", str_ty), ("idx", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn("hr_str_free", void_ty, &[("s", str_ty)], HrType::Void);
    cg.declare_imported_fn("hr_str_trim", str_ty, &[("s", str_ty)], HrType::Str);
    cg.declare_imported_fn("hr_str_to_upper", str_ty, &[("s", str_ty)], HrType::Str);
    cg.declare_imported_fn("hr_str_to_lower", str_ty, &[("s", str_ty)], HrType::Str);
    cg.declare_imported_fn(
        "hr_str_contains",
        i64_ty,
        &[("s", str_ty), ("sub", str_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn(
        "hr_str_starts_with",
        i64_ty,
        &[("s", str_ty), ("prefix", str_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn(
        "hr_str_ends_with",
        i64_ty,
        &[("s", str_ty), ("suffix", str_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn(
        "hr_str_replace",
        str_ty,
        &[("s", str_ty), ("from", str_ty), ("to", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_str_split",
        i64_ty,
        &[("s", str_ty), ("delim", str_ty)],
        HrType::Array(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_str_chars",
        i64_ty,
        &[("s", str_ty)],
        HrType::Array(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_str_slice",
        str_ty,
        &[("s", str_ty), ("start", i64_ty), ("end", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_str_index_of",
        i64_ty,
        &[("s", str_ty), ("needle", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_str_repeat",
        str_ty,
        &[("s", str_ty), ("count", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn("hr_str_reverse", str_ty, &[("s", str_ty)], HrType::Str);
    cg.declare_imported_fn(
        "hr_str_pad_start",
        str_ty,
        &[("s", str_ty), ("width", i64_ty), ("pad", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_str_pad_end",
        str_ty,
        &[("s", str_ty), ("width", i64_ty), ("pad", str_ty)],
        HrType::Str,
    );

    // Conversions
    cg.declare_imported_fn("hr_int_to_str", str_ty, &[("val", i64_ty)], HrType::Str);
    cg.declare_imported_fn("hr_uint_to_str", str_ty, &[("val", i64_ty)], HrType::Str);
    cg.declare_imported_fn("hr_str_to_uint", i64_ty, &[("s", str_ty)], HrType::Int);
    cg.declare_imported_fn("hr_bool_to_str", str_ty, &[("val", i64_ty)], HrType::Str);
    cg.declare_imported_fn("hr_float_to_str", str_ty, &[("val", f64_ty)], HrType::Str);
    cg.declare_imported_fn(
        "hr_option_to_str",
        str_ty,
        &[("tag", i64_ty), ("payload", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_result_to_str",
        str_ty,
        &[("tag", i64_ty), ("payload", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn("hr_str_to_int", i64_ty, &[("s", str_ty)], HrType::Int);
    cg.declare_imported_fn("hr_clone", i64_ty, &[("val", i64_ty)], HrType::Int);
    cg.declare_imported_fn(
        "pthread_create",
        i32_ty,
        &[
            ("thread", ptr_ty),
            ("attr", ptr_ty),
            ("start_routine", ptr_ty),
            ("arg", ptr_ty),
        ],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "pthread_join",
        i32_ty,
        &[("thread", i64_ty), ("retval", ptr_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_thread_register",
        i64_ty,
        &[("raw_tid", u64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_thread_join_take",
        ptr_ty,
        &[("handle", i64_ty), ("out_ok", ptr_ty)],
        HrType::Int,
    );

    // Format functions (fmt::format)
    let fmt_arg_names = ["tmpl", "a1", "a2", "a3", "a4", "a5", "a6"];
    for arity in 1..=6 {
        let params: Vec<_> = fmt_arg_names[..=arity]
            .iter()
            .map(|&name| (name, str_ty))
            .collect();
        cg.declare_imported_fn(
            &format!("hr_fmt_format_{arity}"),
            str_ty,
            &params,
            HrType::Str,
        );
    }

    // Template & Rizz operations
    cg.declare_imported_fn("hr_template_parse", i64_ty, &[("src", str_ty)], HrType::Int);
    cg.declare_imported_fn(
        "hr_template_blank",
        i64_ty,
        &[("tmpl", i64_ty)],
        HrType::Named("TemplateContext".to_string()),
    );
    cg.declare_imported_fn(
        "hr_template_flex",
        str_ty,
        &[("tmpl", i64_ty), ("ctx", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_template_peek_at",
        str_ty,
        &[("tmpl", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_template_context_put_on",
        void_ty,
        &[("ctx", i64_ty), ("key", str_ty), ("val", str_ty)],
        HrType::Void,
    );

    let res_int_str = HrType::Result(Box::new(HrType::Int), Box::new(HrType::Str));
    cg.declare_imported_fn(
        "hr_rizz_ayo",
        res_ty,
        &[("src", str_ty)],
        res_int_str.clone(),
    );
    cg.declare_imported_fn(
        "hr_rizz_yoink",
        res_ty,
        &[("dir", str_ty), ("name", str_ty)],
        res_int_str.clone(),
    );
    cg.declare_imported_fn("hr_rizz_blank", i64_ty, &[], HrType::Int);
    cg.declare_imported_fn(
        "hr_rizz_blank_full",
        i64_ty,
        &[("tmpl", i64_ty)],
        HrType::Int,
    );
    for name in [
        "hr_rizz_put_on",
        "hr_rizz_put_on_int",
        "hr_rizz_put_on_bool",
    ] {
        cg.declare_imported_fn(
            name,
            i64_ty,
            &[("ctx", i64_ty), ("key", str_ty), ("val", i64_ty)],
            HrType::Int,
        );
    }
    cg.declare_imported_fn(
        "hr_rizz_put_on_str",
        i64_ty,
        &[("ctx", i64_ty), ("key", str_ty), ("val", str_ty)],
        HrType::Int,
    );
    for name in ["hr_rizz_flex", "hr_rizz_flex_raw"] {
        cg.declare_imported_fn(
            name,
            str_ty,
            &[("tmpl", i64_ty), ("ctx", i64_ty)],
            HrType::Str,
        );
    }
    cg.declare_imported_fn("hr_rizz_dump", void_ty, &[("handle", i64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_rizz_peek_at",
        str_ty,
        &[("handle", i64_ty)],
        HrType::Str,
    );

    // Regex operations
    cg.declare_imported_fn(
        "hr_rx_vibes_with",
        i64_ty,
        &[("pat", str_ty), ("txt", str_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn(
        "hr_rx_mega_sus",
        i64_ty,
        &[("pat", str_ty), ("txt", str_ty)],
        HrType::Array(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_rx_makeover",
        str_ty,
        &[("pat", str_ty), ("txt", str_ty), ("rep", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_rx_full_makeover",
        str_ty,
        &[("pat", str_ty), ("txt", str_ty), ("rep", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_rx_break_up",
        i64_ty,
        &[("pat", str_ty), ("txt", str_ty)],
        HrType::Array(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn("hr_rx_ayo", res_ty, &[("pat", str_ty)], res_int_str.clone());

    // Log, Time, Thread & IO modules
    for name in [
        "hr_log_info",
        "hr_log_warn",
        "hr_log_error",
        "hr_log_debug",
        "hr_log_set_level",
    ] {
        cg.declare_imported_fn(name, void_ty, &[("msg", str_ty)], HrType::Void);
    }
    cg.declare_imported_fn("hr_time_now", i64_ty, &[], HrType::Int);
    cg.declare_imported_fn("hr_time_elapsed", i64_ty, &[("start", i64_ty)], HrType::Int);
    cg.declare_imported_fn("hr_thread_sleep", void_ty, &[("ms", i64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_io_file_exists",
        i64_ty,
        &[("path", str_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn("hr_io_read_file", str_ty, &[("path", str_ty)], HrType::Str);
    cg.declare_imported_fn("hr_io_mime_type", str_ty, &[("path", str_ty)], HrType::Str);
    cg.declare_imported_fn(
        "hr_io_write_file",
        i64_ty,
        &[("path", str_ty), ("content", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_io_list_dir",
        i64_ty,
        &[("path", str_ty)],
        HrType::Array(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn("hr_io_create_dir", i64_ty, &[("path", str_ty)], HrType::Int);
    cg.declare_imported_fn(
        "hr_io_remove_file",
        i64_ty,
        &[("path", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_io_env_var",
        res_ty,
        &[("key", str_ty)],
        HrType::Option(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_io_args",
        i64_ty,
        &[],
        HrType::Array(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn("hr_io_file_size", i64_ty, &[("path", str_ty)], HrType::Int);

    // Net & HTTP modules
    cg.declare_imported_fn(
        "hr_net_open_up",
        res_ty,
        &[("addr", str_ty)],
        res_int_str.clone(),
    );
    cg.declare_imported_fn(
        "hr_net_slide_into",
        res_ty,
        &[("addr", str_ty)],
        res_int_str.clone(),
    );
    cg.declare_imported_fn(
        "hr_net_let_in",
        res_ty,
        &[("listener", i64_ty)],
        HrType::Result(
            Box::new(HrType::Tuple(vec![HrType::Int, HrType::Str])),
            Box::new(HrType::Str),
        ),
    );
    cg.declare_imported_fn(
        "hr_net_binge",
        res_ty,
        &[("stream", i64_ty)],
        HrType::Result(Box::new(HrType::Str), Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_net_rant",
        res_ty,
        &[("stream", i64_ty), ("data", str_ty)],
        res_int_str.clone(),
    );
    cg.declare_imported_fn("hr_net_ghost", void_ty, &[("handle", i64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_net_read_bytes",
        res_ty,
        &[("stream", i64_ty), ("n", i64_ty)],
        HrType::Result(Box::new(HrType::Str), Box::new(HrType::Str)),
    );
    for hr_fn in ["hr_hr_lex", "hr_hr_parse", "hr_hr_interpret"] {
        cg.declare_imported_fn(
            hr_fn,
            res_ty,
            &[("input", str_ty)],
            HrType::Result(Box::new(HrType::Str), Box::new(HrType::Str)),
        );
    }
    cg.declare_imported_fn("hr_hr_mandatory_fun", str_ty, &[], HrType::Str);
    cg.declare_imported_fn("hr_hr_complaint", str_ty, &[("msg", str_ty)], HrType::Str);
    cg.declare_imported_fn(
        "hr_hr_performance_review_int",
        str_ty,
        &[("n", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_hr_performance_review_float",
        str_ty,
        &[("f", f64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_hr_performance_review_bool",
        str_ty,
        &[("b", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_hr_performance_review_str",
        str_ty,
        &[("s", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_http_parse_request",
        i64_ty,
        &[("raw", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_http_format_response",
        str_ty,
        &[("status", i64_ty), ("ctype", str_ty), ("body", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_http_status_text",
        str_ty,
        &[("status", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_http_req_method",
        str_ty,
        &[("req", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn("hr_http_req_path", str_ty, &[("req", i64_ty)], HrType::Str);
    cg.declare_imported_fn("hr_http_req_body", str_ty, &[("req", i64_ty)], HrType::Str);
    cg.declare_imported_fn(
        "hr_http_req_header",
        str_ty,
        &[("req", i64_ty), ("key", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_http_req_free",
        void_ty,
        &[("req", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_process_exit",
        void_ty,
        &[("code", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_process_command",
        str_ty,
        &[("cmd", str_ty)],
        HrType::Str,
    );

    // Array, Tuple, HashMap & Struct handles
    cg.declare_imported_fn("hr_array_new_int", i64_ty, &[], HrType::Int);
    cg.declare_imported_fn("hr_array_new_str", i64_ty, &[], HrType::Int);
    cg.declare_imported_fn("hr_array_len", i64_ty, &[("arr", i64_ty)], HrType::Int);
    cg.declare_imported_fn("hr_array_is_int", i64_ty, &[("arr", i64_ty)], HrType::Int);
    cg.declare_imported_fn("hr_array_is_any", i64_ty, &[("arr", i64_ty)], HrType::Int);
    cg.declare_imported_fn("hr_array_free", void_ty, &[("arr", i64_ty)], HrType::Void);
    cg.declare_imported_fn(
        "hr_array_push_int",
        void_ty,
        &[("arr", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_array_push_str",
        void_ty,
        &[("arr", i64_ty), ("val", str_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_array_get_int",
        i64_ty,
        &[("arr", i64_ty), ("idx", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_array_get_str",
        str_ty,
        &[("arr", i64_ty), ("idx", i64_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_array_set_int",
        void_ty,
        &[("arr", i64_ty), ("idx", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_array_set_str",
        void_ty,
        &[("arr", i64_ty), ("idx", i64_ty), ("val", str_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn("hr_array_pop_int", i64_ty, &[("arr", i64_ty)], HrType::Int);
    cg.declare_imported_fn("hr_array_pop_str", str_ty, &[("arr", i64_ty)], HrType::Str);
    cg.declare_imported_fn("hr_array_reverse", i64_ty, &[("arr", i64_ty)], HrType::Int);
    cg.declare_imported_fn(
        "hr_array_join",
        str_ty,
        &[("arr", i64_ty), ("sep", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_array_contains_int",
        i64_ty,
        &[("arr", i64_ty), ("val", i64_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn(
        "hr_array_contains_str",
        i64_ty,
        &[("arr", i64_ty), ("val", str_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn(
        "hr_array_map",
        i64_ty,
        &[("arr", i64_ty), ("fn_ptr", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_array_filter",
        i64_ty,
        &[("arr", i64_ty), ("fn_ptr", i64_ty)],
        HrType::Int,
    );

    cg.declare_imported_fn("hr_tuple_new", i64_ty, &[], HrType::Int);
    cg.declare_imported_fn(
        "hr_tuple_push",
        void_ty,
        &[("tup", i64_ty), ("val", i64_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_tuple_get",
        i64_ty,
        &[("tup", i64_ty), ("idx", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn("hr_is_tuple", i64_ty, &[("handle", i64_ty)], HrType::Int);

    cg.declare_imported_fn("hr_hashmap_new", i64_ty, &[], HrType::Int);
    cg.declare_imported_fn(
        "hr_hashmap_insert",
        void_ty,
        &[("hm", i64_ty), ("key", str_ty), ("val", str_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_hashmap_get",
        str_ty,
        &[("hm", i64_ty), ("key", str_ty)],
        HrType::Str,
    );
    cg.declare_imported_fn(
        "hr_hashmap_get_option",
        res_ty,
        &[("hm", i64_ty), ("key", str_ty)],
        HrType::Option(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_hashmap_remove",
        void_ty,
        &[("hm", i64_ty), ("key", str_ty)],
        HrType::Void,
    );
    cg.declare_imported_fn(
        "hr_hashmap_contains",
        i64_ty,
        &[("hm", i64_ty), ("key", str_ty)],
        HrType::Bool,
    );
    cg.declare_imported_fn("hr_hashmap_len", i64_ty, &[("hm", i64_ty)], HrType::Int);
    cg.declare_imported_fn(
        "hr_hashmap_keys",
        i64_ty,
        &[("hm", i64_ty)],
        HrType::Array(Box::new(HrType::Str)),
    );
    cg.declare_imported_fn(
        "hr_hashmap_values",
        i64_ty,
        &[("hm", i64_ty)],
        HrType::Array(Box::new(HrType::Str)),
    );
    crate::gcc::expr_stdlib::declare_typed_hashmap_runtime(cg);

    cg.declare_imported_fn("hr_struct_new", i64_ty, &[], HrType::Int);
    cg.declare_imported_fn(
        "hr_struct_get_field",
        i64_ty,
        &[("handle", i64_ty), ("field", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_struct_set_field",
        void_ty,
        &[("handle", i64_ty), ("field", str_ty), ("val", i64_ty)],
        HrType::Void,
    );

    // Math functions
    cg.declare_imported_fn("hr_math_abs_int", i64_ty, &[("x", i64_ty)], HrType::Int);
    cg.declare_imported_fn("hr_math_abs_float", f64_ty, &[("x", f64_ty)], HrType::Float);
    cg.declare_imported_fn(
        "hr_math_min_int",
        i64_ty,
        &[("a", i64_ty), ("b", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_math_min_float",
        f64_ty,
        &[("a", f64_ty), ("b", f64_ty)],
        HrType::Float,
    );
    cg.declare_imported_fn(
        "hr_math_max_int",
        i64_ty,
        &[("a", i64_ty), ("b", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_math_max_float",
        f64_ty,
        &[("a", f64_ty), ("b", f64_ty)],
        HrType::Float,
    );
    cg.declare_imported_fn("hr_math_sqrt_int", f64_ty, &[("x", i64_ty)], HrType::Float);
    cg.declare_imported_fn(
        "hr_math_sqrt_float",
        f64_ty,
        &[("x", f64_ty)],
        HrType::Float,
    );
    cg.declare_imported_fn(
        "hr_math_pow_int",
        i64_ty,
        &[("base", i64_ty), ("exp", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn(
        "hr_math_pow_float",
        f64_ty,
        &[("base", f64_ty), ("exp", f64_ty)],
        HrType::Float,
    );
    cg.declare_imported_fn("hr_math_floor", i64_ty, &[("x", f64_ty)], HrType::Int);
    cg.declare_imported_fn("hr_math_ceil", i64_ty, &[("x", f64_ty)], HrType::Int);
    cg.declare_imported_fn(
        "fmod",
        f64_ty,
        &[("x", f64_ty), ("y", f64_ty)],
        HrType::Float,
    );

    // Standard C / panic helpers
    cg.declare_imported_fn("malloc", ptr_ty, &[("size", i64_ty)], HrType::Int);
    cg.declare_imported_fn("free", void_ty, &[("ptr", ptr_ty)], HrType::Void);
    cg.declare_imported_fn(
        "realloc",
        ptr_ty,
        &[("ptr", ptr_ty), ("size", i64_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn("strlen", i64_ty, &[("s", str_ty)], HrType::Int);
    cg.declare_imported_fn(
        "strcmp",
        i32_ty,
        &[("a", str_ty), ("b", str_ty)],
        HrType::Int,
    );
    cg.declare_imported_fn("hr_zero_div_panic", void_ty, &[], HrType::Void);
    cg.declare_imported_fn(
        "hr_oob_panic",
        void_ty,
        &[("idx", i64_ty), ("len", i64_ty)],
        HrType::Void,
    );

    crate::gcc::ownership::emit_internal_checked_malloc(cg);
    emit_internal_math_pow_int(cg);
    emit_internal_math_abs_int(cg);
    emit_internal_math_min_max_int(cg, "__hr_math_min_int", GccJitComparison::Lt);
    emit_internal_math_min_max_int(cg, "__hr_math_max_int", GccJitComparison::Gt);
}
