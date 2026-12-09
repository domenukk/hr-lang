//! JIT and LLVM codegen declarations & runtime symbol bindings for `rizz` / `md-tmpl` templates.

use inkwell::AddressSpace;

use super::{declare_fn, runtime_symbols::JitSymbolEntry, Codegen, *};

/// Declares all template and `rizz` runtime functions in the LLVM module.
pub(crate) fn declare_rizz_fns<'ctx>(cg: &mut Codegen<'ctx>) {
    let i64_ty = cg.i64_type();
    let ptr_ty = cg.context.ptr_type(AddressSpace::default());
    let void_ty = cg.context.void_type();
    let result_ty = cg
        .context
        .struct_type(&[i64_ty.into(), i64_ty.into()], false);

    declare_fn(
        cg,
        "hr_template_parse",
        i64_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_template_blank",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_template_flex",
        ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_template_peek_at",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_template_context_put_on",
        void_ty.fn_type(&[i64_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );

    declare_fn(
        cg,
        "hr_rizz_ayo",
        result_ty.fn_type(&[ptr_ty.into()], false),
    );
    declare_fn(
        cg,
        "hr_rizz_yoink",
        result_ty.fn_type(&[ptr_ty.into(), ptr_ty.into()], false),
    );
    declare_fn(cg, "hr_rizz_blank", i64_ty.fn_type(&[], false));
    declare_fn(
        cg,
        "hr_rizz_blank_full",
        i64_ty.fn_type(&[i64_ty.into()], false),
    );
    for name in [
        "hr_rizz_put_on",
        "hr_rizz_put_on_int",
        "hr_rizz_put_on_bool",
    ] {
        declare_fn(
            cg,
            name,
            i64_ty.fn_type(&[i64_ty.into(), ptr_ty.into(), i64_ty.into()], false),
        );
    }
    declare_fn(
        cg,
        "hr_rizz_put_on_str",
        i64_ty.fn_type(&[i64_ty.into(), ptr_ty.into(), ptr_ty.into()], false),
    );
    for name in ["hr_rizz_flex", "hr_rizz_flex_raw"] {
        declare_fn(
            cg,
            name,
            ptr_ty.fn_type(&[i64_ty.into(), i64_ty.into()], false),
        );
    }
    declare_fn(cg, "hr_rizz_dump", void_ty.fn_type(&[i64_ty.into()], false));
    declare_fn(
        cg,
        "hr_rizz_peek_at",
        ptr_ty.fn_type(&[i64_ty.into()], false),
    );
}

/// Returns static JIT symbol entries for template, `rizz`, and `fmt` runtime functions.
pub(crate) fn rizz_jit_symbol_entries() -> Vec<JitSymbolEntry> {
    vec![
        JitSymbolEntry::new("hr_template_parse", hr_template_parse as *const () as usize),
        JitSymbolEntry::new("hr_template_blank", hr_template_blank as *const () as usize),
        JitSymbolEntry::new("hr_template_flex", hr_template_flex as *const () as usize),
        JitSymbolEntry::new(
            "hr_template_peek_at",
            hr_template_peek_at as *const () as usize,
        ),
        JitSymbolEntry::new(
            "hr_template_context_put_on",
            hr_template_context_put_on as *const () as usize,
        ),
        JitSymbolEntry::new("hr_rizz_ayo", hr_rizz_ayo as *const () as usize),
        JitSymbolEntry::new("hr_rizz_yoink", hr_rizz_yoink as *const () as usize),
        JitSymbolEntry::new("hr_rizz_blank", hr_rizz_blank as *const () as usize),
        JitSymbolEntry::new(
            "hr_rizz_blank_full",
            hr_rizz_blank_full as *const () as usize,
        ),
        JitSymbolEntry::new("hr_rizz_put_on", hr_rizz_put_on as *const () as usize),
        JitSymbolEntry::new(
            "hr_rizz_put_on_str",
            hr_rizz_put_on_str as *const () as usize,
        ),
        JitSymbolEntry::new(
            "hr_rizz_put_on_int",
            hr_rizz_put_on_int as *const () as usize,
        ),
        JitSymbolEntry::new(
            "hr_rizz_put_on_bool",
            hr_rizz_put_on_bool as *const () as usize,
        ),
        JitSymbolEntry::new("hr_rizz_flex", hr_rizz_flex as *const () as usize),
        JitSymbolEntry::new("hr_rizz_flex_raw", hr_rizz_flex_raw as *const () as usize),
        JitSymbolEntry::new("hr_rizz_dump", hr_rizz_dump as *const () as usize),
        JitSymbolEntry::new("hr_rizz_peek_at", hr_rizz_peek_at as *const () as usize),
        JitSymbolEntry::new("hr_fmt_format_1", hr_fmt_format_1 as *const () as usize),
        JitSymbolEntry::new("hr_fmt_format_2", hr_fmt_format_2 as *const () as usize),
        JitSymbolEntry::new("hr_fmt_format_3", hr_fmt_format_3 as *const () as usize),
        JitSymbolEntry::new("hr_fmt_format_4", hr_fmt_format_4 as *const () as usize),
        JitSymbolEntry::new("hr_fmt_format_5", hr_fmt_format_5 as *const () as usize),
        JitSymbolEntry::new("hr_fmt_format_6", hr_fmt_format_6 as *const () as usize),
    ]
}
