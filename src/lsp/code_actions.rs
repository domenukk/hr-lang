//! LSP `textDocument/codeAction` quick-fix provider for HR-Lang.
//!
//! Provides quick-fixes for common HR-Lang pitfalls:
//! - Converting double-quoted strings (`"..."`) to brace strings (`{{...}}`).
//! - Converting immutable `fr` variable bindings to mutable `jk` bindings.

use std::collections::HashMap;

use tower_lsp::lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, Diagnostic, Position, Range, TextEdit, Url,
    WorkspaceEdit,
};

use super::rename::byte_span_to_lsp_range;
use crate::lexer::token::{Token, TokenKind};

/// Computes `CodeActionOrCommand` quick-fixes overlapping `range` in `source`.
pub fn code_actions_at(
    uri: &Url,
    source: &str,
    range: Range,
    diagnostics: &[Diagnostic],
) -> Vec<CodeActionOrCommand> {
    let mut actions = Vec::new();

    collect_double_quote_quick_fixes(uri, source, range, diagnostics, &mut actions);
    collect_fr_to_jk_quick_fixes(uri, source, range, diagnostics, &mut actions);

    actions
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QuoteScanMode {
    Code,
    BraceString,
    Template(usize),
    BlockComment,
}

fn escape_for_double_brace_literal(inner: &str) -> String {
    let bytes = inner.as_bytes();
    let mut out = String::with_capacity(inner.len());
    for (idx, ch) in inner.char_indices() {
        if idx == 0 && ch == '{' {
            out.push_str("\\u{7b}");
        } else if ch == '}'
            && (bytes.get(idx + 1) == Some(&b'}')
                || (idx > 0 && bytes[idx - 1] == b'}')
                || (idx + 1 == bytes.len() && !(idx > 0 && bytes[idx - 1] == b'{')))
        {
            out.push_str("\\u{7d}");
        } else {
            out.push(ch);
        }
    }
    out
}

fn collect_double_quote_quick_fixes(
    uri: &Url,
    source: &str,
    range: Range,
    diagnostics: &[Diagnostic],
    out: &mut Vec<CodeActionOrCommand>,
) {
    let start_line = range.start.line as usize;
    let end_line = range.end.line as usize;
    let mut mode = QuoteScanMode::Code;

    for (line_idx, raw_line) in source.split('\n').enumerate() {
        if line_idx > end_line {
            break;
        }
        let line = match raw_line.strip_suffix('\r') {
            Some(stripped) => stripped,
            None => raw_line,
        };
        let found = find_double_quoted_literals_in_line(line, &mut mode);
        if line_idx < start_line {
            continue;
        }
        for (q_start_byte, q_end_byte, inner) in found {
            let start_utf16 = line[..q_start_byte].encode_utf16().count() as u32;
            let end_utf16 = line[..q_end_byte].encode_utf16().count() as u32;
            let lit_range = Range {
                start: Position::new(line_idx as u32, start_utf16),
                end: Position::new(line_idx as u32, end_utf16),
            };

            let matching_diags: Vec<Diagnostic> = diagnostics
                .iter()
                .filter(|d| d.range.start.line == line_idx as u32)
                .cloned()
                .collect();

            let escaped_inner = escape_for_double_brace_literal(&inner);
            let mut changes = HashMap::with_capacity(1);
            changes.insert(
                uri.clone(),
                vec![TextEdit {
                    range: lit_range,
                    new_text: format!("{{{{{escaped_inner}}}}}"),
                }],
            );

            out.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: "Convert double-quoted string to {{...}}".to_string(),
                kind: Some(CodeActionKind::QUICKFIX),
                diagnostics: (!matching_diags.is_empty()).then_some(matching_diags),
                edit: Some(WorkspaceEdit::new(changes)),
                is_preferred: Some(true),
                ..CodeAction::default()
            }));
        }
    }
}

/// Finds `(start_byte, end_byte_exclusive, escaped_inner)` for double-quoted literals `"..."`
/// while tracking multi-line `{{...}}`, `{{{...}}}`, `~/~...~\~` block comments, and `~//~` comments.
fn find_double_quoted_literals_in_line(
    line: &str,
    mode: &mut QuoteScanMode,
) -> Vec<(usize, usize, String)> {
    let bytes = line.as_bytes();
    let mut results = Vec::new();
    let mut i = 0usize;

    while i < bytes.len() {
        match *mode {
            QuoteScanMode::BlockComment => {
                if bytes[i..].starts_with(b"~\\~") {
                    i += 3;
                    *mode = QuoteScanMode::Code;
                } else {
                    i += 1;
                }
                continue;
            }
            QuoteScanMode::Template(brace_count) => {
                let mut close_run = 0usize;
                while i + close_run < bytes.len() && bytes[i + close_run] == b'}' {
                    close_run += 1;
                }
                if close_run >= brace_count {
                    i += brace_count;
                    *mode = QuoteScanMode::Code;
                } else if close_run > 0 {
                    i += close_run;
                } else {
                    i += 1;
                }
                continue;
            }
            QuoteScanMode::BraceString => {
                if (bytes[i] == b'\\' && i + 1 < bytes.len()) || bytes[i..].starts_with(b"{}") {
                    i += 2;
                } else if bytes[i..].starts_with(b"}}") {
                    i += 2;
                    *mode = QuoteScanMode::Code;
                } else {
                    i += 1;
                }
                continue;
            }
            QuoteScanMode::Code => {}
        }

        if bytes[i..].starts_with(b"~//~") {
            break;
        }
        if bytes[i..].starts_with(b"~/~") {
            *mode = QuoteScanMode::BlockComment;
            i += 3;
            continue;
        }
        let mut open_run = 0usize;
        while i + open_run < bytes.len() && bytes[i + open_run] == b'{' {
            open_run += 1;
        }
        if open_run >= 3 {
            *mode = QuoteScanMode::Template(open_run);
            i += open_run;
            continue;
        }
        if open_run == 2 {
            *mode = QuoteScanMode::BraceString;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            let start = i;
            i += 1;
            let mut inner = String::new();
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    if bytes[i + 1] == b'"' {
                        inner.push('"');
                        i += 2;
                        continue;
                    }
                    if let Some(ch) = line[i..].chars().next() {
                        inner.push(ch);
                        i += ch.len_utf8();
                    }
                    if i < bytes.len() {
                        if let Some(ch2) = line[i..].chars().next() {
                            inner.push(ch2);
                            i += ch2.len_utf8();
                        }
                    }
                    continue;
                }
                if bytes[i] == b'"' {
                    i += 1;
                    closed = true;
                    break;
                }
                if let Some(ch) = line[i..].chars().next() {
                    inner.push(ch);
                    i += ch.len_utf8();
                } else {
                    i += 1;
                }
            }
            if closed {
                results.push((start, i, inner));
                continue;
            }
            break;
        }
        i += 1;
    }

    results
}

fn collect_fr_to_jk_quick_fixes(
    uri: &Url,
    source: &str,
    range: Range,
    diagnostics: &[Diagnostic],
    out: &mut Vec<CodeActionOrCommand>,
) {
    let Ok(tokens) = crate::lexer::tokenize(source) else {
        return;
    };

    let start_line_1based = range.start.line as usize + 1;
    let end_line_1based = range.end.line as usize + 1;
    let mut emitted_fr_starts = Vec::new();

    // 1. Direct quick-fix ONLY when cursor/selection is on an actual `fr` variable declaration.
    for (idx, tok) in tokens.iter().enumerate() {
        if tok.kind == TokenKind::Fr
            && tok.span.line >= start_line_1based
            && tok.span.line <= end_line_1based
        {
            if let Some(var_label) = find_bound_var_after_fr(&tokens, idx) {
                push_fr_replacement_action(
                    uri,
                    source,
                    tok,
                    Some(var_label),
                    Vec::new(),
                    &mut emitted_fr_starts,
                    out,
                );
            }
        }
    }

    // 2. Diagnostic-driven quick-fix when mutating/borrowing `&jk` an immutable `fr` variable.
    for diag in diagnostics {
        if diag.range.end.line < range.start.line || diag.range.start.line > range.end.line {
            continue;
        }
        let msg_lower = diag.message.to_lowercase();
        let is_mutability_diag = msg_lower.contains("immutable")
            || msg_lower.contains("mutable")
            || msg_lower.contains("jk")
            || msg_lower.contains("consent")
            || msg_lower.contains("reassign");
        if !is_mutability_diag {
            continue;
        }

        let diag_line_1based = diag.range.start.line as usize + 1;
        for ident_tok in tokens
            .iter()
            .filter(|t| t.span.line == diag_line_1based && matches!(t.kind, TokenKind::Ident(_)))
        {
            let TokenKind::Ident(ref var_name) = ident_tok.kind else {
                continue;
            };
            if let Some(fr_tok) = find_fr_decl_token_for_var(&tokens, var_name, diag_line_1based) {
                push_fr_replacement_action(
                    uri,
                    source,
                    fr_tok,
                    Some(var_name.as_str()),
                    vec![diag.clone()],
                    &mut emitted_fr_starts,
                    out,
                );
            }
        }
    }
}

fn is_stmt_boundary_before(tokens: &[Token], idx: usize) -> bool {
    idx == 0
        || matches!(
            tokens[idx - 1].kind,
            TokenKind::BlockOpen
                | TokenKind::Terminator
                | TokenKind::FatArrow
                | TokenKind::MatchArmEnd
        )
}

/// Returns the bound variable name when `tokens[fr_idx]` is a genuine `Stmt::VarDecl` binding
/// (`fr [Type] name ~> expr`), rejecting parameter lists and types.
fn find_bound_var_after_fr(tokens: &[Token], fr_idx: usize) -> Option<&str> {
    if !is_stmt_boundary_before(tokens, fr_idx) {
        return None;
    }
    let mut bracket_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut j = fr_idx + 1;
    while j < tokens.len() {
        match &tokens[j].kind {
            TokenKind::LBracket => bracket_depth += 1,
            TokenKind::RBracket => {
                if bracket_depth == 0 {
                    return None;
                }
                bracket_depth -= 1;
            }
            TokenKind::LParen => paren_depth += 1,
            TokenKind::RParen => {
                if paren_depth == 0 {
                    return None;
                }
                paren_depth -= 1;
            }
            TokenKind::Assign if bracket_depth == 0 && paren_depth == 0 => {
                if j == fr_idx + 1 {
                    return None;
                }
                if let TokenKind::Ident(ref var_name) = tokens[j - 1].kind {
                    return Some(var_name.as_str());
                }
                return None;
            }
            TokenKind::Terminator
            | TokenKind::BlockOpen
            | TokenKind::BlockClose
            | TokenKind::Pipe
            | TokenKind::Cook
            | TokenKind::Lowkey
                if bracket_depth == 0 && paren_depth == 0 =>
            {
                return None;
            }
            TokenKind::Comma if bracket_depth == 0 && paren_depth == 0 => {
                return None;
            }
            _ => {}
        }
        j += 1;
    }
    None
}

fn find_fr_decl_token_for_var<'a>(
    tokens: &'a [Token],
    target_var: &str,
    before_line_1based: usize,
) -> Option<&'a Token> {
    let mut found: Option<&'a Token> = None;
    for (idx, tok) in tokens.iter().enumerate() {
        if tok.span.line > before_line_1based {
            break;
        }
        if tok.kind == TokenKind::Fr && find_bound_var_after_fr(tokens, idx) == Some(target_var) {
            found = Some(tok);
        }
    }
    found
}

fn push_fr_replacement_action(
    uri: &Url,
    source: &str,
    fr_tok: &Token,
    var_name: Option<&str>,
    diags: Vec<Diagnostic>,
    emitted_fr_starts: &mut Vec<usize>,
    out: &mut Vec<CodeActionOrCommand>,
) {
    if emitted_fr_starts.contains(&fr_tok.span.start) {
        return;
    }
    emitted_fr_starts.push(fr_tok.span.start);

    let edit_range = byte_span_to_lsp_range(
        source,
        fr_tok.span.start,
        fr_tok.span.start + fr_tok.span.len,
    );
    let mut changes = HashMap::with_capacity(1);
    changes.insert(
        uri.clone(),
        vec![TextEdit {
            range: edit_range,
            new_text: crate::lexer::token::KW_JK.to_string(),
        }],
    );

    let title = match var_name {
        Some(name) => format!("Change immutable 'fr' binding '{name}' to mutable 'jk'"),
        None => "Change immutable 'fr' binding to mutable 'jk'".to_string(),
    };

    out.push(CodeActionOrCommand::CodeAction(CodeAction {
        title,
        kind: Some(CodeActionKind::QUICKFIX),
        diagnostics: (!diags.is_empty()).then_some(diags),
        edit: Some(WorkspaceEdit::new(changes)),
        is_preferred: Some(true),
        ..CodeAction::default()
    }));
}
