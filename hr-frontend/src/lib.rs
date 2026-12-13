//! `#![no_std]`-compatible HR-Lang compiler frontend, full static verification pipeline
//! (`types`, `consent`, `borrow_checker`), AST formatter, and WebAssembly bytecode emitter.

#![cfg_attr(target_os = "none", no_std)]

extern crate alloc;

#[cfg(not(target_os = "none"))]
pub(crate) use ::rustc_hash;

#[cfg(target_os = "none")]
pub(crate) mod rustc_hash {
    pub type FxHashMap<K, V> = alloc::collections::BTreeMap<K, V>;
    pub type FxHashSet<T> = alloc::collections::BTreeSet<T>;
}

pub(crate) mod colored {
    use alloc::string::String;
    use core::fmt;

    pub struct ColoredString(String);

    impl ColoredString {
        pub fn bold(self) -> Self {
            self
        }
    }

    impl fmt::Display for ColoredString {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }

    pub trait Colorize {
        fn red(self) -> ColoredString;
        fn yellow(self) -> ColoredString;
        fn cyan(self) -> ColoredString;
        fn dimmed(self) -> ColoredString;
    }

    impl Colorize for &str {
        fn red(self) -> ColoredString {
            ColoredString(alloc::string::ToString::to_string(self))
        }
        fn yellow(self) -> ColoredString {
            ColoredString(alloc::string::ToString::to_string(self))
        }
        fn cyan(self) -> ColoredString {
            ColoredString(alloc::string::ToString::to_string(self))
        }
        fn dimmed(self) -> ColoredString {
            ColoredString(alloc::string::ToString::to_string(self))
        }
    }

    impl Colorize for String {
        fn red(self) -> ColoredString {
            self.as_str().red()
        }
        fn yellow(self) -> ColoredString {
            self.as_str().yellow()
        }
        fn cyan(self) -> ColoredString {
            self.as_str().cyan()
        }
        fn dimmed(self) -> ColoredString {
            self.as_str().dimmed()
        }
    }

    impl Colorize for &String {
        fn red(self) -> ColoredString {
            self.as_str().red()
        }
        fn yellow(self) -> ColoredString {
            self.as_str().yellow()
        }
        fn cyan(self) -> ColoredString {
            self.as_str().cyan()
        }
        fn dimmed(self) -> ColoredString {
            self.as_str().dimmed()
        }
    }
}

pub mod ast;
#[cfg(not(target_os = "none"))]
pub mod borrow_checker;
#[cfg(not(target_os = "none"))]
pub mod consent;
pub mod error;
pub mod formatter;
pub mod lexer;
pub mod middle;
pub mod mir;
pub mod optimizer;
pub mod parser;
pub mod span;
#[cfg(not(target_os = "none"))]
pub mod types;
pub mod wasm_codegen;

use alloc::{format, string::String, vec::Vec};
use core::{
    cell::UnsafeCell,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicBool, Ordering},
};

struct WasmCompilerState {
    input_buf: Vec<u8>,
    wasm_output: Vec<u8>,
    json_report: Vec<u8>,
}

struct WasmStateSpinLock {
    locked: AtomicBool,
    cell: UnsafeCell<WasmCompilerState>,
}

// SAFETY: Exclusive mutable access to `cell` is serialized by `locked` Acquire/Release CAS.
unsafe impl Sync for WasmStateSpinLock {}

struct WasmStateGuard<'a> {
    lock: &'a WasmStateSpinLock,
}

impl WasmStateSpinLock {
    const fn new(initial: WasmCompilerState) -> Self {
        Self {
            locked: AtomicBool::new(false),
            cell: UnsafeCell::new(initial),
        }
    }

    fn lock(&self) -> WasmStateGuard<'_> {
        loop {
            match self.locked.compare_exchange_weak(
                false,
                true,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(_prev) => break,
                Err(_observed) => core::hint::spin_loop(),
            }
        }
        WasmStateGuard { lock: self }
    }
}

impl Deref for WasmStateGuard<'_> {
    type Target = WasmCompilerState;

    fn deref(&self) -> &Self::Target {
        // SAFETY: Guard holds exclusive ownership of `lock`.
        unsafe { &*self.lock.cell.get() }
    }
}

impl DerefMut for WasmStateGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: Guard holds exclusive ownership of `lock`.
        unsafe { &mut *self.lock.cell.get() }
    }
}

impl Drop for WasmStateGuard<'_> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
    }
}

static WASM_STATE: WasmStateSpinLock = WasmStateSpinLock::new(WasmCompilerState {
    input_buf: Vec::new(),
    wasm_output: Vec::new(),
    json_report: Vec::new(),
});

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn span_to_utf16_col_and_len(source: &str, s: span::Span) -> (usize, usize, usize) {
    let ln = s.line.max(1);
    let byte_col = s.col.max(1);
    let Some(line_str) = source.split('\n').nth(ln - 1) else {
        return (ln, byte_col, s.len.max(1));
    };
    let mut start_b = (byte_col - 1).min(line_str.len());
    while start_b > 0 && !line_str.is_char_boundary(start_b) {
        start_b -= 1;
    }
    let mut end_b = start_b.saturating_add(s.len.max(1)).min(line_str.len());
    while end_b > start_b && !line_str.is_char_boundary(end_b) {
        end_b -= 1;
    }
    let utf16_col = 1 + line_str[..start_b].encode_utf16().count();
    let utf16_len = line_str[start_b..end_b].encode_utf16().count().max(1);
    (ln, utf16_col, utf16_len)
}

fn build_error_report_json(source: &str, stage: &str, errs: &[error::HrError]) -> String {
    let primary = errs
        .first()
        .map(|e| {
            let (ln, cl) = e.span.map_or((1, 1), |s| {
                let (l, c, _) = span_to_utf16_col_and_len(source, s);
                (l, c)
            });
            format!(
                "{stage} error at line {ln}, col {cl}: {}",
                escape_json_str(&e.message)
            )
        })
        .unwrap_or_else(|| format!("{stage} error"));

    let mut diag_entries = Vec::with_capacity(errs.len());
    for err in errs {
        let (ln, utf16_col, utf16_len, byte_col) = err.span.map_or((1, 1, 1, 1), |s| {
            let (l, c, ulen) = span_to_utf16_col_and_len(source, s);
            (l, c, ulen, s.col.max(1))
        });
        let hint_field = match err.hint.as_deref() {
            Some(h) if !h.trim().is_empty() => format!(",\"hint\":\"{}\"", escape_json_str(h)),
            _ => String::new(),
        };
        diag_entries.push(format!(
            "{{\"stage\":\"{}\",\"line\":{},\"col\":{},\"utf16_col\":{},\"byte_col\":{},\"len\":{},\"message\":\"{}\"{}}}",
            escape_json_str(stage),
            ln,
            utf16_col,
            utf16_col,
            byte_col,
            utf16_len,
            escape_json_str(&err.message),
            hint_field
        ));
    }

    format!(
        "{{\"success\":false,\"stage\":\"{}\",\"error\":\"{}\",\"diagnostics\":[{}]}}",
        escape_json_str(stage),
        primary,
        diag_entries.join(",")
    )
}

#[cfg(not(target_os = "none"))]
fn inject_wasm_host_declarations(program: &mut ast::Program, clean_hr: &str) {
    use alloc::string::ToString;

    use ast::{types::HrType, Expr, ExternBlockDecl, ExternDecl, Item, Param, Stmt};

    let zero_span = span::Span::new(0, 0, 0, 0);
    let mut declared_fns = rustc_hash::FxHashSet::default();
    let mut declared_vars = rustc_hash::FxHashSet::default();

    for item in &program.items {
        match item {
            Item::Function(f) => {
                declared_fns.insert(f.name.clone());
            }
            Item::ExternBlock(eb) => {
                for decl in &eb.declarations {
                    declared_fns.insert(decl.name.clone());
                }
            }
            Item::Stmt(Stmt::VarDecl { name, .. } | Stmt::ConstDecl { name, .. }) => {
                declared_vars.insert(name.clone());
            }
            _ => {}
        }
    }

    struct HostFnSpec<'a> {
        name: &'a str,
        params: &'a [(&'a str, HrType)],
        ret_ty: Option<HrType>,
    }

    let host_fn_specs: &[HostFnSpec<'_>] = &[
        HostFnSpec {
            name: "ui_set_text",
            params: &[("id", HrType::Str), ("val", HrType::Int)],
            ret_ty: None,
        },
        HostFnSpec {
            name: "ui_notify",
            params: &[("msg", HrType::Str)],
            ret_ty: None,
        },
        HostFnSpec {
            name: "vfs_sync",
            params: &[("path", HrType::Str), ("val", HrType::Int)],
            ret_ty: None,
        },
        HostFnSpec {
            name: "hr_print_i32",
            params: &[("val", HrType::Int)],
            ret_ty: None,
        },
        HostFnSpec {
            name: "hr_print_str",
            params: &[("ptr", HrType::Int), ("len", HrType::Int)],
            ret_ty: None,
        },
        HostFnSpec {
            name: "hr_memory_read_u32",
            params: &[("addr", HrType::Int)],
            ret_ty: Some(HrType::Int),
        },
        HostFnSpec {
            name: "hr_memory_write_u32",
            params: &[("addr", HrType::Int), ("val", HrType::Int)],
            ret_ty: None,
        },
        HostFnSpec {
            name: "hr_memory_read_u8",
            params: &[("addr", HrType::Int)],
            ret_ty: Some(HrType::Int),
        },
        HostFnSpec {
            name: "hr_memory_write_u8",
            params: &[("addr", HrType::Int), ("val", HrType::Int)],
            ret_ty: None,
        },
        HostFnSpec {
            name: "hr_memcpy",
            params: &[
                ("dst", HrType::Int),
                ("src", HrType::Int),
                ("len", HrType::Int),
            ],
            ret_ty: None,
        },
    ];

    let mut missing_decls = Vec::new();
    for spec in host_fn_specs {
        if !declared_fns.contains(spec.name) && clean_hr.contains(spec.name) {
            let ast_params = spec
                .params
                .iter()
                .map(|(pname, pty)| Param {
                    name: (*pname).to_string(),
                    ty: pty.clone(),
                    is_mutable: false,
                    default_value: None,
                    span: zero_span,
                })
                .collect();
            missing_decls.push(ExternDecl {
                name: spec.name.to_string(),
                params: ast_params,
                return_type: spec.ret_ty.clone(),
                span: zero_span,
            });
        }
    }

    let mut prefix_items = Vec::new();
    if !declared_vars.contains("state_count") && clean_hr.contains("state_count") {
        prefix_items.push(Item::Stmt(Stmt::VarDecl {
            name: "state_count".to_string(),
            ty: Some(HrType::Int),
            value: Expr::IntLit {
                value: 0,
                span: zero_span,
            },
            is_mutable: true,
            span: zero_span,
        }));
    }
    if !missing_decls.is_empty() {
        prefix_items.push(Item::ExternBlock(ExternBlockDecl {
            language: "wasm".to_string(),
            declarations: missing_decls,
            is_public: false,
            span: zero_span,
        }));
    }
    if !prefix_items.is_empty() {
        let mut combined = Vec::with_capacity(prefix_items.len() + program.items.len());
        combined.extend(prefix_items);
        combined.append(&mut program.items);
        program.items = combined;
    }
}

#[cfg(not(target_os = "none"))]
fn verify_static_semantics(
    program: &ast::Program,
    clean_hr: &str,
) -> Result<(), (&'static str, Vec<error::HrError>)> {
    let mut static_program = program.clone();
    inject_wasm_host_declarations(&mut static_program, clean_hr);

    if let Err(errs) = types::check(&static_program) {
        return Err(("types", errs));
    }
    if let Err(errs) = consent::check_consent(&static_program) {
        return Err(("consent", errs));
    }
    if let Err(errs) = borrow_checker::check_program(&static_program) {
        return Err(("borrow_checker", errs));
    }
    Ok(())
}

/// Allocates/resizes the shared input buffer in WASM linear memory and returns its pointer.
///
/// # Safety
/// Must be called from a single-threaded WebAssembly host context before writing `size` bytes
/// into the returned buffer pointer.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_alloc(size: usize) -> *mut u8 {
    let mut st = WASM_STATE.lock();
    st.input_buf.clear();
    if st.input_buf.capacity() > size.saturating_mul(4).max(65_536) {
        st.input_buf.shrink_to(size);
    }
    st.input_buf.resize(size, 0);
    st.input_buf.as_mut_ptr()
}

/// Releases and shrinks all shared WASM compiler buffers (`input_buf`, `wasm_output`, `json_report`).
///
/// # Safety
/// Must not be called while a host caller is concurrently reading pointers previously returned by
/// `hr_wasm_alloc`, `hr_wasm_get_output_ptr`, or `hr_wasm_get_report_ptr`.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_free() {
    let mut st = WASM_STATE.lock();
    st.input_buf = Vec::new();
    st.wasm_output = Vec::new();
    st.json_report = Vec::new();
}

/// Thread-safe, `#![no_std]`-compatible HR-Lang-to-Wasm compilation helper that owns
/// all intermediate and output buffers without touching shared global state.
pub fn compile_source_isolated(slice: &[u8]) -> (u32, String, Vec<u8>) {
    let Ok(raw_source) = core::str::from_utf8(slice) else {
        return (
            0,
            String::from(
                "{\"success\":false,\"stage\":\"utf8\",\"error\":\"Invalid UTF-8 source\",\"diagnostics\":[]}",
            ),
            Vec::new(),
        );
    };

    let clean_hr = wasm_codegen::extract_hr_code_behind(raw_source);
    let tokens = match lexer::tokenize(&clean_hr) {
        Ok(t) => t,
        Err(errs) => {
            return (
                0,
                build_error_report_json(&clean_hr, "lexer", &errs),
                Vec::new(),
            )
        }
    };
    let token_count = tokens.len();

    let program = match parser::parse(tokens) {
        Ok(p) => p,
        Err(errs) => {
            return (
                0,
                build_error_report_json(&clean_hr, "parser", &errs),
                Vec::new(),
            )
        }
    };

    #[cfg(not(target_os = "none"))]
    let mut program = program;
    #[cfg(not(target_os = "none"))]
    {
        middle::desugar_templates_and_normalize_types(&mut program.items);
        if let Err((stage, errs)) = verify_static_semantics(&program, &clean_hr) {
            return (
                0,
                build_error_report_json(&clean_hr, stage, &errs),
                Vec::new(),
            );
        }
    }

    let mut fn_names = Vec::new();
    let mut const_names = Vec::new();
    for item in &program.items {
        match item {
            ast::Item::Function(f) => fn_names.push(format!("\"{}\"", escape_json_str(&f.name))),
            ast::Item::Stmt(ast::Stmt::ConstDecl { name, .. }) => {
                const_names.push(format!("\"{}\"", escape_json_str(name)));
            }
            _ => {}
        }
    }

    match wasm_codegen::compile_program_to_wasm(&program) {
        Ok(wasm_bytes) => {
            let wasm_len = wasm_bytes.len();
            let json = format!(
                "{{\"success\":true,\"tokenCount\":{},\"itemCount\":{},\"wasmBytes\":{},\"functions\":[{}],\"constants\":[{}],\"diagnostics\":[]}}",
                token_count,
                program.items.len(),
                wasm_len,
                fn_names.join(","),
                const_names.join(",")
            );
            (1, json, wasm_bytes)
        }
        Err(err) => {
            let esc = escape_json_str(&err);
            let json = format!(
                "{{\"success\":false,\"stage\":\"wasm_codegen\",\"error\":\"{esc}\",\"diagnostics\":[{{\"stage\":\"wasm_codegen\",\"line\":1,\"col\":1,\"len\":1,\"message\":\"{esc}\"}}]}}"
            );
            (0, json, Vec::new())
        }
    }
}

/// Compiles UTF-8 HR-Lang source code at `(src_ptr, src_len)` through the real Rust
/// Lexer -> Parser -> TypeChecker -> ConsentChecker -> BorrowChecker -> Optimizer ->
/// WebAssembly Binary Codegen pipeline.
/// Returns `1` on success (`wasm_output` holds the emitted `.wasm` binary), or `0` on error.
///
/// # Safety
/// `src_ptr` must point to a valid, initialized byte slice of at least `src_len` bytes in
/// linear memory for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_compile_source(src_ptr: *const u8, src_len: usize) -> u32 {
    let owned_input = if src_len == 0 || src_ptr.is_null() {
        Vec::new()
    } else {
        let st = WASM_STATE.lock();
        let bytes = core::slice::from_raw_parts(src_ptr, src_len).to_vec();
        drop(st);
        bytes
    };
    let (ok, report_json, wasm_bytes) = compile_source_isolated(&owned_input);
    let mut st = WASM_STATE.lock();
    st.wasm_output = wasm_bytes;
    st.json_report.clear();
    st.json_report.extend_from_slice(report_json.as_bytes());
    ok
}

fn split_app_manifest_prefix(raw_source: &str) -> Option<(String, String)> {
    let lines: Vec<&str> = raw_source.lines().collect();
    let mut i = 0usize;
    let mut app_end_line: Option<usize> = None;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with("app ") && trimmed.ends_with('{') {
            let mut depth = 1i32;
            let mut in_backtick = false;
            i += 1;
            while i < lines.len() && depth > 0 {
                for ch in lines[i].chars() {
                    if ch == '`' {
                        in_backtick = !in_backtick;
                    } else if !in_backtick && ch == '{' {
                        depth += 1;
                    } else if !in_backtick && ch == '}' {
                        depth -= 1;
                    }
                }
                i += 1;
            }
            app_end_line = Some(i);
            break;
        }
        i += 1;
    }
    let split_idx = app_end_line?;
    let prefix = lines[..split_idx]
        .iter()
        .map(|ln| ln.trim_end())
        .collect::<Vec<_>>()
        .join("\n");
    let suffix = lines[split_idx..].join("\n");
    Some((prefix, suffix))
}

/// Thread-safe, `#![no_std]`-compatible HR-Lang source formatter helper that owns all
/// buffers without mutating shared global state.
pub fn format_source_isolated(slice: &[u8]) -> (u32, String, Vec<u8>) {
    let Ok(raw_source) = core::str::from_utf8(slice) else {
        return (
            0,
            String::from(
                "{\"success\":false,\"stage\":\"utf8\",\"error\":\"Invalid UTF-8 source\"}",
            ),
            Vec::new(),
        );
    };

    if let Some((app_prefix, code_suffix)) = split_app_manifest_prefix(raw_source) {
        if code_suffix.trim().is_empty() {
            let formatted = format!("{app_prefix}\n");
            return (
                1,
                String::from("{\"success\":true}"),
                formatted.into_bytes(),
            );
        }
        let clean_suffix = wasm_codegen::extract_hr_code_behind(&code_suffix);
        let tokens = match lexer::tokenize(&clean_suffix) {
            Ok(t) => t,
            Err(errs) => {
                return (
                    0,
                    build_error_report_json(&clean_suffix, "lexer", &errs),
                    Vec::new(),
                )
            }
        };
        let program = match parser::parse(tokens) {
            Ok(p) => p,
            Err(errs) => {
                return (
                    0,
                    build_error_report_json(&clean_suffix, "parser", &errs),
                    Vec::new(),
                )
            }
        };
        let formatted_code = formatter::Formatter::new(&clean_suffix).format(&program);
        let combined = if formatted_code.trim().is_empty() {
            format!("{app_prefix}\n")
        } else {
            format!("{app_prefix}\n\n{}", formatted_code.trim_start())
        };
        return (1, String::from("{\"success\":true}"), combined.into_bytes());
    }

    let clean_hr = wasm_codegen::extract_hr_code_behind(raw_source);
    let tokens = match lexer::tokenize(&clean_hr) {
        Ok(t) => t,
        Err(errs) => {
            return (
                0,
                build_error_report_json(&clean_hr, "lexer", &errs),
                Vec::new(),
            )
        }
    };
    let program = match parser::parse(tokens) {
        Ok(p) => p,
        Err(errs) => {
            return (
                0,
                build_error_report_json(&clean_hr, "parser", &errs),
                Vec::new(),
            )
        }
    };
    let formatted = formatter::Formatter::new(&clean_hr).format(&program);
    (
        1,
        String::from("{\"success\":true}"),
        formatted.into_bytes(),
    )
}

/// Formats UTF-8 HR-Lang source code (or mixed `Form1.hr` app manifest + HR-Lang code-behind)
/// using the canonical Rust AST `formatter::Formatter`.
/// Writes formatted UTF-8 text to `wasm_output` and returns `1` on success (`0` on syntax error).
///
/// # Safety
/// `src_ptr` must point to a valid, initialized byte slice of at least `src_len` bytes in
/// linear memory for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_format_source(src_ptr: *const u8, src_len: usize) -> u32 {
    let owned_input = if src_len == 0 || src_ptr.is_null() {
        Vec::new()
    } else {
        let st = WASM_STATE.lock();
        let bytes = core::slice::from_raw_parts(src_ptr, src_len).to_vec();
        drop(st);
        bytes
    };
    let (ok, report_json, formatted_bytes) = format_source_isolated(&owned_input);
    let mut st = WASM_STATE.lock();
    st.wasm_output = formatted_bytes;
    st.json_report.clear();
    st.json_report.extend_from_slice(report_json.as_bytes());
    ok
}

/// Returns a pointer to the compiled `.wasm` (or formatted source) buffer in linear memory.
///
/// # Safety
/// Must be called from a single-threaded WebAssembly host after `hr_wasm_compile_source` or `hr_wasm_format_source`.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_get_output_ptr() -> *const u8 {
    WASM_STATE.lock().wasm_output.as_ptr()
}

/// Returns the byte length of the compiled `.wasm` (or formatted source) buffer in linear memory.
///
/// # Safety
/// Must be called from a single-threaded WebAssembly host after `hr_wasm_compile_source` or `hr_wasm_format_source`.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_get_output_len() -> usize {
    WASM_STATE.lock().wasm_output.len()
}

/// Returns a pointer to the UTF-8 JSON compilation report buffer in linear memory.
///
/// # Safety
/// Must be called from a single-threaded WebAssembly host after `hr_wasm_compile_source`.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_get_report_ptr() -> *const u8 {
    WASM_STATE.lock().json_report.as_ptr()
}

/// Returns the byte length of the UTF-8 JSON compilation report buffer in linear memory.
///
/// # Safety
/// Must be called from a single-threaded WebAssembly host after `hr_wasm_compile_source`.
#[no_mangle]
pub unsafe extern "C" fn hr_wasm_get_report_len() -> usize {
    WASM_STATE.lock().json_report.len()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Serializes multi-step C-ABI readback tests (`hr_wasm_compile_source` -> `hr_wasm_get_output_ptr`)
    /// when `cargo test -- --test-threads=2` runs in parallel on a multi-threaded host.
    static FFI_READBACK_LOCK: Mutex<()> = Mutex::new(());

    fn compile_str(src: &str) -> (u32, String, Vec<u8>) {
        let _guard = FFI_READBACK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: Serialized host FFI transaction on valid `src` bytes.
        unsafe {
            let ok = hr_wasm_compile_source(src.as_ptr(), src.len());
            let rep_slice =
                core::slice::from_raw_parts(hr_wasm_get_report_ptr(), hr_wasm_get_report_len());
            let rep = core::str::from_utf8(rep_slice)
                .expect("hr_wasm JSON report must be valid UTF-8")
                .to_string();
            let out_slice =
                core::slice::from_raw_parts(hr_wasm_get_output_ptr(), hr_wasm_get_output_len());
            (ok, rep, out_slice.to_vec())
        }
    }

    #[test]
    fn test_compile_valid_form1_and_kernel_services() {
        let form1 = concat!(
            "app hr_counter {\n",
            "  name: \"HR Counter\",\n",
            "  width: 460,\n",
            "}\n",
            "cook CommandInc_Click |$_$ sender| ~> d-_-b {uwu}\n",
            "  jk next_val ~> state_count +_+ 1 >_<\n",
            "  state_count ~> next_val >_<\n",
            "  ui_set_text \"count-val\" / state_count // >_<\n",
            "  cooked state_count >_<\n",
            "{owo}\n"
        );
        let (ok, rep, wasm) = compile_str(form1);
        assert_eq!(ok, 1, "Expected Form1.hr to compile cleanly, got: {rep}");
        assert!(wasm.starts_with(b"\0asm\x01\x00\x00\x00"));

        let examples_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        let fib_src = std::fs::read_to_string(examples_dir.join("fibonacci.hr"))
            .expect("read examples/fibonacci.hr");
        let (ok_fib, rep_fib, wasm_fib) = compile_str(&fib_src);
        assert_eq!(ok_fib, 1, "fibonacci.hr failed: {rep_fib}");
        assert!(wasm_fib.starts_with(b"\0asm\x01\x00\x00\x00"));

        let service_src = concat!(
            "og d-_-b BASE_ADDR ~> 4096 >_<\n",
            "cook write_slot |d-_-b idx, d-_-b val| ~> d-_-b {uwu}\n",
            "  fr d-_-b addr ~> BASE_ADDR +_+ (idx *_* 4) >_<\n",
            "  hr_memory_write_u32 addr / val // >_<\n",
            "  cooked hr_memory_read_u32 addr // >_<\n",
            "{owo}\n",
            "cook main || ~> d-_-b {uwu}\n",
            "  cooked write_slot 2 / 42 // >_<\n",
            "{owo}\n"
        );
        let (ok_svc, rep_svc, wasm_svc) = compile_str(service_src);
        assert_eq!(ok_svc, 1, "inline service failed: {rep_svc}");
        assert!(wasm_svc.starts_with(b"\0asm\x01\x00\x00\x00"));
    }

    #[test]
    fn test_rejects_type_error_with_exact_app_offset_line() {
        let bad_type_src = concat!(
            "app demo {\n",
            "  name: \"Demo\",\n",
            "}\n",
            "cook broken || ~> d-_-b {uwu}\n",
            "  fr d-_-b wrong ~> {{not_an_int}} >_<\n",
            "  cooked wrong >_<\n",
            "{owo}\n"
        );
        let (ok, rep, wasm) = compile_str(bad_type_src);
        assert_eq!(ok, 0, "Expected type error rejection, got: {rep}");
        assert!(wasm.is_empty());
        assert!(rep.contains("\"stage\":\"types\""), "Report: {rep}");
        assert!(
            rep.contains("\"line\":5"),
            "Expected line 5 after 3-line app block: {rep}"
        );
    }

    #[test]
    fn test_rejects_consent_use_after_move() {
        let bad_move_src = concat!(
            "cook leak || ~> $_$ {uwu}\n",
            "  fr $_$ s1 ~> {{secret}} >_<\n",
            "  fr $_$ s2 ~> s1 >_<\n",
            "  ngl s1 >_<\n",
            "  cooked s2 >_<\n",
            "{owo}\n"
        );
        let (ok, rep, _) = compile_str(bad_move_src);
        assert_eq!(
            ok, 0,
            "Expected consent/borrow use-after-move rejection: {rep}"
        );
        assert!(
            rep.contains("\"stage\":\"consent\"") || rep.contains("\"stage\":\"borrow_checker\""),
            "Report: {rep}"
        );
        assert!(
            rep.contains("\"line\":4"),
            "Expected line 4 diagnostic: {rep}"
        );
    }

    #[test]
    fn test_format_mixed_app_and_hr_code_behind() {
        let unformatted = concat!(
            "app demo {\n",
            "  name: \"Demo\",\n",
            "}\n",
            "cook add_one |d-_-b x| ~> d-_-b {uwu}\n",
            "fr d-_-b y ~> x +_+ 1 >_<\n",
            "cooked y >_<\n",
            "{owo}\n"
        );
        let _guard = FFI_READBACK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: Serialized host FFI transaction on valid UTF-8 slice.
        unsafe {
            let ok = hr_wasm_format_source(unformatted.as_ptr(), unformatted.len());
            assert_eq!(ok, 1);
            let out_slice =
                core::slice::from_raw_parts(hr_wasm_get_output_ptr(), hr_wasm_get_output_len());
            let formatted = core::str::from_utf8(out_slice).unwrap();
            assert!(formatted.starts_with("app demo {\n  name: \"Demo\",\n}"));
            assert!(
                formatted.contains("    fr d-_-b y ~> x +_+ 1 >_<")
                    || formatted.contains("    fr d-_-b y ~> x +_+ 1 >_<"),
                "Formatted output was:\n{formatted}"
            );
        }
    }

    #[test]
    fn test_concurrent_wasm_state_compile_and_format_thread_safe() {
        let _outer = FFI_READBACK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prog_a = "cook alpha || ~> d-_-b {uwu}\n  cooked 42 >_<\n{owo}\n";
        let prog_b = "cook beta |d-_-b n| ~> d-_-b {uwu}\n  cooked n +_+ 7 >_<\n{owo}\n";

        std::thread::scope(|scope| {
            let t1 = scope.spawn(|| {
                for _ in 0..40 {
                    let (ok, rep, wasm) = compile_source_isolated(prog_a.as_bytes());
                    assert_eq!(ok, 1, "alpha isolated compile failed: {rep}");
                    assert!(rep.contains("\"alpha\""), "cross-talk in report: {rep}");
                    assert!(wasm.starts_with(b"\0asm\x01\x00\x00\x00"));
                    // Also hammer raw C-ABI concurrently without FFI_READBACK_LOCK to prove WasmStateSpinLock prevents UB:
                    unsafe {
                        assert_eq!(hr_wasm_compile_source(prog_a.as_ptr(), prog_a.len()), 1);
                    }
                }
            });
            let t2 = scope.spawn(|| {
                for _ in 0..40 {
                    let (ok, rep, wasm) = compile_source_isolated(prog_b.as_bytes());
                    assert_eq!(ok, 1, "beta isolated compile failed: {rep}");
                    assert!(rep.contains("\"beta\""), "cross-talk in report: {rep}");
                    assert!(wasm.starts_with(b"\0asm\x01\x00\x00\x00"));
                    let (fok, _, fbytes) = format_source_isolated(prog_b.as_bytes());
                    assert_eq!(fok, 1);
                    assert!(!fbytes.is_empty());
                    unsafe {
                        assert_eq!(hr_wasm_format_source(prog_b.as_ptr(), prog_b.len()), 1);
                    }
                }
            });
            t1.join().expect("thread 1 panicked");
            t2.join().expect("thread 2 panicked");
        });
    }

    #[test]
    fn test_utf16_column_reporting_alloc_copy_and_hr_wasm_free() {
        // Line 2 prefix before `@`: `~//~ é🔥 ` -> `~//~ ` (5) + `é` (1 UTF-16, 2 bytes)
        // + `🔥` (2 UTF-16, 4 bytes) + ` ` (1) -> wait: `~//~` comments skip to EOL;
        // use string literal `fr $_$ s ~> {{é🔥}} >_< @`:
        // `fr $_$ s ~> {{` (14) + `é` (1 UTF-16, 2B) + `🔥` (2 UTF-16, 4B) + `}} >_< ` (7)
        // -> `@` is at UTF-16 col 1 + (14 + 1 + 2 + 7) = 25, while byte col is 1 + (14 + 2 + 4 + 7) = 28!
        let multibyte_bad = "cook f || {uwu}\nfr $_$ s ~> {{é🔥}} >_< @\n{owo}\n";
        let _guard = FFI_READBACK_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let in_ptr = hr_wasm_alloc(multibyte_bad.len());
            core::ptr::copy_nonoverlapping(multibyte_bad.as_ptr(), in_ptr, multibyte_bad.len());
            let ok = hr_wasm_compile_source(in_ptr, multibyte_bad.len());
            assert_eq!(ok, 0);
            let rep_slice =
                core::slice::from_raw_parts(hr_wasm_get_report_ptr(), hr_wasm_get_report_len());
            let rep = core::str::from_utf8(rep_slice).unwrap();
            assert!(
                rep.contains("\"col\":25") && rep.contains("\"byte_col\":28"),
                "Expected UTF-16 col 25 and byte_col 28, got: {rep}"
            );

            hr_wasm_free();
            assert_eq!(hr_wasm_get_output_len(), 0);
            assert_eq!(hr_wasm_get_report_len(), 0);
            let st = WASM_STATE.lock();
            assert_eq!(st.input_buf.capacity(), 0);
            assert_eq!(st.wasm_output.capacity(), 0);
            assert_eq!(st.json_report.capacity(), 0);
        }
    }

    #[test]
    fn test_template_interpolation_desugared_for_wasm_and_checked() {
        let valid_tmpl = "cook render || ~> d-_-b {uwu}\n    fr $_$ label ~> {{ok}} >_<\n    ngl {{{value={{label}}!}}} >_<\n    cooked 1 >_<\n{owo}\n";
        let (ok, rep, wasm) = compile_source_isolated(valid_tmpl.as_bytes());
        assert_eq!(
            ok, 1,
            "Expected valid template interpolation to compile to wasm, got: {rep}"
        );
        assert!(wasm.starts_with(b"\0asm\x01\x00\x00\x00"));
        assert!(
            !wasm.windows(b"{{label}}".len()).any(|w| w == b"{{label}}"),
            "Desugared program must be passed to wasm_codegen rather than discarded"
        );

        let bad_tmpl = "cook render || ~> d-_-b {uwu}\n    ngl {{{bad={{no_such_ident}}!}}} >_<\n    cooked 0 >_<\n{owo}\n";
        let (bad_ok, bad_rep, _) = compile_source_isolated(bad_tmpl.as_bytes());
        assert_eq!(
            bad_ok, 0,
            "Expected invalid template interpolation to be rejected"
        );
        assert!(
            bad_rep.contains("\"stage\":\"types\""),
            "Unexpected report: {bad_rep}"
        );
    }

    #[test]
    fn test_day1_qa_formatter_struct_patterns_destructure_and_sep_wasm() {
        // HIGH-2, HIGH-3, HIGH-5, MED-2 formatting via hr-frontend
        let fmt_src = concat!(
            "drip Pt {uwu}\n    d-_-b x >_<\n    d-_-b y >_<\n{owo}\n",
            "cook demo |Pt p| ~> d-_-b {uwu}\n",
            "    jk HashMap[$_$, d-_-b] m ~> {| {{a}}: 1 |} >_<\n",
            "    fr (lo, hi) ~> (10, 20) >_<\n",
            "    fr Pt {| y: v, x |} ~> p >_<\n",
            "    vibe_check p {uwu}\n",
            "        |> Pt {| y: second, x: first |} => cooked first +_+ second +_+ lo +_+ hi +_+ v +_+ x >_< xD\n",
            "    {owo}\n",
            "{owo}\n",
        );
        let (fok, frep, fbytes) = format_source_isolated(fmt_src.as_bytes());
        assert_eq!(fok, 1, "format failed: {frep}");
        let formatted = core::str::from_utf8(&fbytes).expect("utf8");
        assert!(
            formatted.contains("jk HashMap[$_$, d-_-b] m ~>"),
            "{formatted}"
        );
        assert!(
            formatted.contains("fr (lo, hi) ~> (10, 20) >_<"),
            "{formatted}"
        );
        assert!(
            formatted.contains("fr Pt {| y: v, x |} ~> p >_<"),
            "{formatted}"
        );
        assert!(
            formatted.contains("Pt {| y: second, x: first |}"),
            "{formatted}"
        );
        assert!(!formatted.contains("_hr_destruct_"), "{formatted}");
        assert!(!formatted.contains("::"), "{formatted}");

        // HIGH-3 module-qualified struct literal formatting
        let q_src =
            "tax models >_<\ncook mk || {uwu}\n    jk t ~> models' Ticket {| id: 1 |} >_<\n{owo}\n";
        let (qok, qrep, qbytes) = format_source_isolated(q_src.as_bytes());
        assert_eq!(qok, 1, "qualified fmt failed: {qrep}");
        let qfmt = core::str::from_utf8(&qbytes).expect("utf8");
        assert!(qfmt.contains("models' Ticket {| id: 1 |}"), "{qfmt}");
        assert!(!qfmt.contains("::"), "{qfmt}");

        // HIGH-5 struct pattern + HIGH-1 sep chain compile cleanly to Wasm in hr-frontend
        let compile_src = concat!(
            "drip Pt {uwu}\n    d-_-b x >_<\n    d-_-b y >_<\n{owo}\n",
            "cook show |Pt p| ~> d-_-b {uwu}\n",
            "    vibe_check p {uwu}\n",
            "        |> Pt {| y: second, x: first |} => cooked first *_* 10 +_+ second >_< xD\n",
            "    {owo}\n",
            "{owo}\n",
            "cook direct_err || ~> d-_-b {uwu}\n",
            "    cooked dang({{boom}}) >_<\n",
            "{owo}\n",
            "cook via_sep || ~> d-_-b {uwu}\n",
            "    fr d-_-b v ~> (direct_err //) sep >_<\n",
            "    cooked nice(v) >_<\n",
            "{owo}\n",
        );
        let (cok, crep, wasm) = compile_source_isolated(compile_src.as_bytes());
        assert_eq!(cok, 1, "hr-frontend compile failed: {crep}");
        assert!(wasm.starts_with(b"\0asm\x01\x00\x00\x00"));
    }

    #[test]
    fn test_error_report_preserves_compiler_hints() {
        let bad_parse = r#"
cook main || {uwu}
    fr d-_-b x ~> 1
{owo}
"#;
        let (ok, rep, _) = compile_source_isolated(bad_parse.as_bytes());
        assert_eq!(ok, 0, "expected parse error: {rep}");
        assert!(
            rep.contains("\"hint\":\""),
            "expected compiler hint in hr-frontend JSON report: {rep}"
        );
    }
}
