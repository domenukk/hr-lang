//! `#![no_std]` + `alloc` WebAssembly codegen facade delegating to the unified MIR emitter
//! ([`crate::mir::wasm64`]) in [`WasmAbiMode::CompatI32`] mode, plus `Form1.hr` UI code-behind
//! extraction ([`extract_hr_code_behind`]).

use alloc::{borrow::Cow, format, string::String, vec::Vec};

use crate::{
    ast::Program,
    mir::wasm64::{compile_program_to_wasm as compile_mir_program_to_wasm, WasmAbiMode},
};

/// Strips any `app <id> { ... }` UI manifest block from a mixed `Form1.hr` file
/// so the pure HR-Lang code-behind (`cook ...`, `og ...`, etc.) can be parsed by `hr_frontend`.
pub fn extract_hr_code_behind(raw_source: &str) -> String {
    let mut out = String::with_capacity(raw_source.len());
    let lines: Vec<&str> = raw_source.lines().collect();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if trimmed.starts_with("app ") && trimmed.ends_with('{') {
            let mut depth = 1i32;
            let mut in_backtick = false;
            out.push('\n');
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
                out.push('\n');
                i += 1;
            }
            continue;
        }
        let raw_line = lines[i];
        let trimmed_end = raw_line.trim_end();
        let mut normalized_line = String::with_capacity(trimmed_end.len() + 8);
        let mut in_quote = false;
        for ch in trimmed_end.chars() {
            if ch == '"' && !trimmed.starts_with("~//~") {
                normalized_line.push_str(if in_quote { "}}" } else { "{{" });
                in_quote = !in_quote;
            } else {
                normalized_line.push(ch);
            }
        }
        if (trimmed.starts_with("ui_set_text ")
            || trimmed.starts_with("ui_notify ")
            || trimmed.starts_with("vfs_sync "))
            && normalized_line.ends_with(">_<")
            && !normalized_line.contains("// >_<")
            && !normalized_line.contains("//>_<")
        {
            let without_term = normalized_line.trim_end_matches(">_<").trim_end();
            out.push_str(without_term);
            out.push_str(" // >_<\n");
            i += 1;
            continue;
        }
        out.push_str(&normalized_line);
        out.push('\n');
        i += 1;
    }
    out
}

/// Compiles a parsed HR-Lang [`Program`] into a browser/JS-compatible `.wasm` binary module
/// through the unified shared MIR backend (`WasmAbiMode::CompatI32`).
pub fn compile_program_to_wasm(program: &Program) -> Result<Vec<u8>, String> {
    compile_mir_program_to_wasm(program, WasmAbiMode::CompatI32)
}

#[inline]
fn needs_code_behind_extraction(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        match bytes[i] {
            b'"' => return true,
            b'a' if bytes[i..].starts_with(b"app ") => return true,
            b'u' if bytes[i..].starts_with(b"ui_set_text ")
                || bytes[i..].starts_with(b"ui_notify ") =>
            {
                return true;
            }
            b'v' if bytes[i..].starts_with(b"vfs_sync ") => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

/// Compiles raw HR-Lang source text (or a mixed `Form1.hr` with an `app <id> { ... }` header)
/// directly into a `.wasm` binary module via the unified MIR backend (`WasmAbiMode::CompatI32`).
pub fn compile_source_to_wasm(raw_source: &str) -> Result<Vec<u8>, String> {
    let clean: Cow<'_, str> = if !needs_code_behind_extraction(raw_source) {
        Cow::Borrowed(raw_source)
    } else {
        Cow::Owned(extract_hr_code_behind(raw_source))
    };
    let tokens = crate::lexer::tokenize(&clean)
        .map_err(|errs| format!("Lexer error: {}", errs[0].message))?;
    let mut program = crate::parser::parse(tokens)
        .map_err(|errs| format!("Parser error: {}", errs[0].message))?;
    crate::middle::desugar_templates_and_normalize_types(&mut program.items);
    compile_program_to_wasm(&program)
}

#[cfg(test)]
mod tests;
