//! Token-span-accurate symbol rename provider for HR-Lang.
//!
//! Uses [`crate::lexer::tokenize`] token spans directly so comments (`~//~`, `~/~...~\~`)
//! and string/template literals (`{{...}}`, `{{{...}}}`) are never modified during rename,
//! and automatically updates adjacent possessive suffixes (`'s` vs `'`) when sibilant endings change.

use tower_lsp::lsp_types::{Position, Range, TextEdit};

use crate::lexer::token::{
    keyword_lookup, Token, TokenKind, LIT_POSSESSIVE_BARE, LIT_POSSESSIVE_S,
};

/// Validates and locates the identifier token under `position` for `textDocument/prepareRename`.
pub fn prepare_rename_at(source: &str, position: Position) -> Option<(Range, String)> {
    let tokens = match crate::lexer::tokenize(source) {
        Ok(tokens) => tokens,
        Err(_lex_errs) => return None,
    };
    let cursor_byte = position_to_byte_offset(source, position)?;
    let tok = find_ident_token_at_offset(&tokens, cursor_byte)?;
    let TokenKind::Ident(ref name) = tok.kind else {
        return None;
    };
    let range = byte_span_to_lsp_range(
        source,
        tok.span.start,
        tok.span.start.saturating_add(tok.span.len),
    );
    Some((range, name.clone()))
}

/// Renames all lexical identifier occurrences matching the identifier at `position` to `new_name`.
///
/// Returns `None` if `position` does not point to a valid identifier token, if `source` has
/// lexical errors, or if `new_name` is not a valid non-keyword HR-Lang identifier.
pub fn rename_symbol_in_source(
    source: &str,
    position: Position,
    new_name: &str,
) -> Option<Vec<TextEdit>> {
    if !is_valid_new_identifier(new_name) {
        return None;
    }

    let tokens = match crate::lexer::tokenize(source) {
        Ok(tokens) => tokens,
        Err(_lex_errs) => return None,
    };
    let cursor_byte = position_to_byte_offset(source, position)?;
    let target_idx = find_ident_index_at_offset(&tokens, cursor_byte)?;
    let TokenKind::Ident(ref target_name) = tokens[target_idx].kind else {
        return None;
    };
    let symbol_roles = classify_symbol_roles(&tokens);
    let target_role = symbol_roles[target_idx];
    let scope_index = if target_role == SymbolRole::ValueOrType {
        match crate::parser::parse(tokens.clone()) {
            Ok(program) => Some(super::rename_scopes::ScopeIndex::build(
                &program,
                &tokens,
                source.len(),
            )),
            Err(_parse_errs) => None,
        }
    } else {
        None
    };
    let target_binding = scope_index
        .as_ref()
        .and_then(|si| si.resolve_at(tokens[target_idx].span.start, target_name));

    let mut edits = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let TokenKind::Ident(ref ident_name) = tok.kind else {
            continue;
        };
        if ident_name != target_name || symbol_roles[idx] != target_role {
            continue;
        }
        if let Some(si) = scope_index.as_ref() {
            if si.resolve_at(tok.span.start, ident_name) != target_binding {
                continue;
            }
        }

        let tok_start = tok.span.start;
        let tok_end = tok.span.start.saturating_add(tok.span.len);

        if let Some(next_tok) = tokens.get(idx + 1) {
            if next_tok.kind == TokenKind::Possessive && next_tok.span.start == tok_end {
                let desired_poss = required_possessive_suffix(new_name, next_tok.span.len);
                let poss_start = super::clamp_to_char_boundary(source, next_tok.span.start);
                let poss_end = super::clamp_to_char_boundary(
                    source,
                    next_tok.span.start.saturating_add(next_tok.span.len),
                );
                let current_poss = &source[poss_start..poss_end];
                if desired_poss != current_poss {
                    edits.push(TextEdit {
                        range: byte_span_to_lsp_range(source, tok_start, poss_end),
                        new_text: format!("{new_name}{desired_poss}"),
                    });
                    continue;
                }
            }
        }

        edits.push(TextEdit {
            range: byte_span_to_lsp_range(source, tok_start, tok_end),
            new_text: new_name.to_string(),
        });
    }

    (!edits.is_empty()).then_some(edits)
}

fn collect_namespace_identifiers(tokens: &[Token]) -> std::collections::HashSet<&str> {
    let mut ns: std::collections::HashSet<&str> =
        crate::parser::STDLIB_MODULES.iter().copied().collect();
    let mut i = 0usize;
    while i < tokens.len() {
        match &tokens[i].kind {
            TokenKind::Pride | TokenKind::Mood => {
                if let Some(Token {
                    kind: TokenKind::Ident(ref name),
                    ..
                }) = tokens.get(i + 1)
                {
                    ns.insert(name.as_str());
                }
            }
            TokenKind::Tax => {
                let mut last_seg: Option<&str> = None;
                let mut j = i + 1;
                while j < tokens.len() && tokens[j].kind != TokenKind::Terminator {
                    if let TokenKind::Ident(ref seg) = tokens[j].kind {
                        last_seg = Some(seg.as_str());
                    }
                    j += 1;
                }
                if let Some(seg) = last_seg {
                    ns.insert(seg);
                }
                i = j;
            }
            _ => {}
        }
        i += 1;
    }
    ns
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SymbolRole {
    ValueOrType,
    StructField,
    Method,
}

fn is_method_decl_at(tokens: &[Token], idx: usize) -> bool {
    let mut k = idx;
    while k > 0 {
        k -= 1;
        match tokens[k].kind {
            TokenKind::Tenure(_) => continue,
            TokenKind::Cook => return true,
            _ => return false,
        }
    }
    false
}

fn looks_like_call_at(tokens: &[Token], idx: usize) -> bool {
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    for tok in tokens.iter().skip(idx + 1) {
        match tok.kind {
            TokenKind::LParen => paren_depth += 1,
            TokenKind::RParen => {
                if paren_depth == 0 {
                    return false;
                }
                paren_depth -= 1;
            }
            TokenKind::LBracket | TokenKind::StructLitOpen => bracket_depth += 1,
            TokenKind::RBracket | TokenKind::StructLitClose => {
                if bracket_depth == 0 {
                    return false;
                }
                bracket_depth -= 1;
            }
            TokenKind::CallEnd if paren_depth == 0 && bracket_depth == 0 => return true,
            TokenKind::ArgSep if paren_depth == 0 && bracket_depth == 0 => return true,
            TokenKind::Terminator
            | TokenKind::BlockOpen
            | TokenKind::BlockClose
            | TokenKind::Assign
            | TokenKind::Comma
            | TokenKind::FatArrow
            | TokenKind::MatchArmEnd
                if paren_depth == 0 && bracket_depth == 0 =>
            {
                return false;
            }
            _ => {}
        }
    }
    false
}

fn classify_symbol_roles(tokens: &[Token]) -> Vec<SymbolRole> {
    let namespaces = collect_namespace_identifiers(tokens);
    let mut type_names: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut method_names: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut field_names: std::collections::HashSet<&str> = std::collections::HashSet::new();

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum PendingBlock {
        None,
        Drip,
        ImplOrAura,
    }

    let mut pending = PendingBlock::None;
    let mut drip_depth = 0usize;
    let mut impl_depth = 0usize;

    for (idx, tok) in tokens.iter().enumerate() {
        match &tok.kind {
            TokenKind::Drip => {
                pending = PendingBlock::Drip;
                if let Some(Token {
                    kind: TokenKind::Ident(ref sname),
                    ..
                }) = tokens.get(idx + 1)
                {
                    type_names.insert(sname.as_str());
                }
            }
            TokenKind::LockIn | TokenKind::Aura => {
                if tok.kind == TokenKind::LockIn {
                    let mut j = idx + 1;
                    if tokens.get(j).is_some_and(|t| t.kind == TokenKind::LBracket) {
                        while j < tokens.len() && tokens[j].kind != TokenKind::RBracket {
                            j += 1;
                        }
                        j += 1;
                    }
                    if let Some(Token {
                        kind: TokenKind::Ident(ref tname),
                        ..
                    }) = tokens.get(j)
                    {
                        type_names.insert(tname.as_str());
                    }
                }
                if idx == 0 || tokens[idx - 1].kind != TokenKind::Possessive {
                    pending = PendingBlock::ImplOrAura;
                }
            }
            TokenKind::BlockOpen => match pending {
                PendingBlock::Drip => {
                    pending = PendingBlock::None;
                    drip_depth = 1;
                }
                PendingBlock::ImplOrAura => {
                    pending = PendingBlock::None;
                    impl_depth = 1;
                }
                PendingBlock::None => {
                    if drip_depth > 0 {
                        drip_depth += 1;
                    }
                    if impl_depth > 0 {
                        impl_depth += 1;
                    }
                }
            },
            TokenKind::BlockClose => {
                drip_depth = drip_depth.saturating_sub(1);
                impl_depth = impl_depth.saturating_sub(1);
            }
            TokenKind::Ident(name) => {
                if drip_depth == 1
                    && tokens.get(idx + 1).is_some_and(|n| {
                        matches!(
                            n.kind,
                            TokenKind::Terminator | TokenKind::Comma | TokenKind::BlockClose
                        )
                    })
                {
                    field_names.insert(name.as_str());
                } else if impl_depth == 1 && is_method_decl_at(tokens, idx) {
                    method_names.insert(name.as_str());
                }
            }
            _ => {}
        }
    }

    let mut roles = vec![SymbolRole::ValueOrType; tokens.len()];
    pending = PendingBlock::None;
    drip_depth = 0;
    impl_depth = 0;
    let mut struct_lit_depth = 0usize;

    for (idx, tok) in tokens.iter().enumerate() {
        match &tok.kind {
            TokenKind::Drip => pending = PendingBlock::Drip,
            TokenKind::LockIn | TokenKind::Aura => {
                if idx == 0 || tokens[idx - 1].kind != TokenKind::Possessive {
                    pending = PendingBlock::ImplOrAura;
                }
            }
            TokenKind::BlockOpen => match pending {
                PendingBlock::Drip => {
                    pending = PendingBlock::None;
                    drip_depth = 1;
                }
                PendingBlock::ImplOrAura => {
                    pending = PendingBlock::None;
                    impl_depth = 1;
                }
                PendingBlock::None => {
                    if drip_depth > 0 {
                        drip_depth += 1;
                    }
                    if impl_depth > 0 {
                        impl_depth += 1;
                    }
                }
            },
            TokenKind::BlockClose => {
                drip_depth = drip_depth.saturating_sub(1);
                impl_depth = impl_depth.saturating_sub(1);
            }
            TokenKind::StructLitOpen => struct_lit_depth += 1,
            TokenKind::StructLitClose => struct_lit_depth = struct_lit_depth.saturating_sub(1),
            TokenKind::Ident(name) => {
                if impl_depth == 1 && is_method_decl_at(tokens, idx) {
                    roles[idx] = SymbolRole::Method;
                    continue;
                }
                let is_drip_field = drip_depth == 1
                    && tokens.get(idx + 1).is_some_and(|n| {
                        matches!(
                            n.kind,
                            TokenKind::Terminator | TokenKind::Comma | TokenKind::BlockClose
                        )
                    });
                let is_struct_lit_key = struct_lit_depth > 0
                    && idx > 0
                    && matches!(
                        tokens[idx - 1].kind,
                        TokenKind::StructLitOpen | TokenKind::Comma
                    )
                    && tokens
                        .get(idx + 1)
                        .is_some_and(|n| n.kind == TokenKind::Colon);
                if is_drip_field || is_struct_lit_key {
                    roles[idx] = SymbolRole::StructField;
                    continue;
                }
                if idx > 0 && tokens[idx - 1].kind == TokenKind::MyKw {
                    let is_method = method_names.contains(name.as_str())
                        && (!field_names.contains(name.as_str())
                            || looks_like_call_at(tokens, idx));
                    roles[idx] = if is_method {
                        SymbolRole::Method
                    } else {
                        SymbolRole::StructField
                    };
                    continue;
                }
                if idx > 0 && tokens[idx - 1].kind == TokenKind::Possessive {
                    let recv_name = idx.checked_sub(2).and_then(|ri| match &tokens[ri].kind {
                        TokenKind::Ident(r) => Some(r.as_str()),
                        _ => None,
                    });
                    if recv_name.is_some_and(|r| namespaces.contains(r)) {
                        roles[idx] = SymbolRole::ValueOrType;
                    } else if recv_name.is_some_and(|r| type_names.contains(r))
                        || (method_names.contains(name.as_str())
                            && (!field_names.contains(name.as_str())
                                || looks_like_call_at(tokens, idx)))
                    {
                        roles[idx] = SymbolRole::Method;
                    } else {
                        roles[idx] = SymbolRole::StructField;
                    }
                }
            }
            _ => {}
        }
    }
    roles
}

fn find_ident_index_at_offset(tokens: &[Token], cursor_byte: usize) -> Option<usize> {
    let mut boundary_match: Option<usize> = None;
    for (idx, tok) in tokens.iter().enumerate() {
        if !matches!(tok.kind, TokenKind::Ident(_)) {
            continue;
        }
        let start = tok.span.start;
        let end = tok.span.start + tok.span.len;
        if cursor_byte >= start && cursor_byte < end {
            return Some(idx);
        }
        if cursor_byte == end {
            boundary_match = Some(idx);
        }
    }
    boundary_match
}

fn is_valid_new_identifier(name: &str) -> bool {
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    if !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
        return false;
    }
    if !bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return false;
    }
    keyword_lookup(name).is_none()
}

fn required_possessive_suffix(ident: &str, existing_poss_len: usize) -> &'static str {
    if ident.len() <= 1 {
        return if existing_poss_len == 1 {
            LIT_POSSESSIVE_BARE
        } else {
            LIT_POSSESSIVE_S
        };
    }
    if ident.ends_with('s')
        || ident.ends_with('x')
        || ident.ends_with('z')
        || ident.ends_with("sh")
        || ident.ends_with("ch")
    {
        LIT_POSSESSIVE_BARE
    } else {
        LIT_POSSESSIVE_S
    }
}

pub(super) fn find_ident_token_at_offset(tokens: &[Token], cursor_byte: usize) -> Option<&Token> {
    let mut boundary_match: Option<&Token> = None;
    for tok in tokens {
        if !matches!(tok.kind, TokenKind::Ident(_)) {
            continue;
        }
        let start = tok.span.start;
        let end = tok.span.start + tok.span.len;
        if cursor_byte >= start && cursor_byte < end {
            return Some(tok);
        }
        if cursor_byte == end {
            boundary_match = Some(tok);
        }
    }
    boundary_match
}

pub(super) fn position_to_byte_offset(source: &str, position: Position) -> Option<usize> {
    let target_line = position.line as usize;
    let target_utf16 = position.character as usize;
    let mut line_start_byte = 0usize;

    for (line_idx, raw_line) in source.split_inclusive('\n').enumerate() {
        if line_idx == target_line {
            let line_body = raw_line.trim_end_matches(['\r', '\n']);
            let mut utf16_acc = 0usize;
            for (byte_idx, ch) in line_body.char_indices() {
                if utf16_acc == target_utf16 {
                    return Some(line_start_byte + byte_idx);
                }
                utf16_acc += ch.len_utf16();
                if utf16_acc > target_utf16 {
                    return Some(line_start_byte + byte_idx);
                }
            }
            if utf16_acc == target_utf16 {
                return Some(line_start_byte + line_body.len());
            }
            return None;
        }
        line_start_byte += raw_line.len();
    }

    if source.is_empty() && target_line == 0 && target_utf16 == 0 {
        return Some(0);
    }
    if source.ends_with('\n')
        && target_line == source.bytes().filter(|&b| b == b'\n').count()
        && target_utf16 == 0
    {
        return Some(source.len());
    }
    None
}

pub(super) fn byte_span_to_lsp_range(source: &str, start_byte: usize, end_byte: usize) -> Range {
    Range {
        start: byte_offset_to_position(source, start_byte),
        end: byte_offset_to_position(source, end_byte),
    }
}

pub(super) fn byte_offset_to_position(source: &str, target_byte: usize) -> Position {
    let clamped = super::clamp_to_char_boundary(source, target_byte);
    let prefix = &source[..clamped];
    let mut line = 0u32;
    let mut last_line_start = 0usize;
    for (idx, b) in prefix.bytes().enumerate() {
        if b == b'\n' {
            line = line.saturating_add(1);
            last_line_start = idx + 1;
        }
    }
    let col_utf16 = prefix[last_line_start..].encode_utf16().count() as u32;
    Position::new(line, col_utf16)
}
