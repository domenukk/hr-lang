//! LSP `textDocument/signatureHelp` (for HR-Lang `fn arg1 / arg2 //` calls)
//! and `textDocument/references` providers.

use tower_lsp::lsp_types::{
    Location, ParameterInformation, ParameterLabel, Position, SignatureHelp, SignatureInformation,
    Url,
};

use super::{
    completion::{
        hr_type_base_name, infer_receiver_type_name, recover_program_for_completion,
        resolve_import_alias,
    },
    completion_items::lookup_stdlib_sig,
    rename::{byte_span_to_lsp_range, find_ident_token_at_offset, position_to_byte_offset},
};
use crate::{
    ast::{ExternDecl, FunctionDecl, Item, Program},
    lexer::token::{self, Token, TokenKind},
};

/// Computes `SignatureHelp` at `position` for active HR-Lang calls (`fn arg1 / arg2 //`,
/// `(fn arg1 / arg2 //)`, `recv's method arg1 / arg2 //`, or `my method arg1 / arg2 //`).
pub fn signature_help_at(
    source: &str,
    program: Option<&Program>,
    position: Position,
) -> Option<SignatureHelp> {
    let cursor_byte = position_to_byte_offset(source, position)?;
    let (receiver, callee_name, active_param) = extract_active_call_site(source, cursor_byte)?;

    let recovered = if program.is_none() {
        recover_program_for_completion(source, position.line as usize)
    } else {
        None
    };
    let active_prog = program.or(recovered.as_ref());
    let cursor_line_1based = position.line as usize + 1;

    let sig_info = resolve_signature_info(
        receiver.as_deref(),
        &callee_name,
        active_prog,
        cursor_line_1based,
    )?;

    let clamped_param = if let Some(ref params) = sig_info.parameters {
        if params.is_empty() {
            0
        } else {
            (active_param as u32).min((params.len() - 1) as u32)
        }
    } else {
        active_param as u32
    };

    Some(SignatureHelp {
        signatures: vec![sig_info],
        active_signature: Some(0),
        active_parameter: Some(clamped_param),
    })
}

/// Scans tokens before `cursor_byte` to identify an unclosed HR-Lang call expression
/// and count top-level `/` (`TokenKind::Slash`) argument separators.
fn extract_active_call_site(
    source: &str,
    cursor_byte: usize,
) -> Option<(Option<String>, String, usize)> {
    let prefix = &source[..cursor_byte.min(source.len())];
    let (tokens, base_offset) = tokenize_prefix_for_call(prefix)?;
    let non_eof: &[Token] = match tokens.last() {
        Some(t) if t.kind == TokenKind::Eof => &tokens[..tokens.len() - 1],
        _ => &tokens,
    };
    if non_eof.is_empty() {
        return None;
    }

    // If the token immediately preceding the cursor closed a call (`//`), we are outside it.
    if non_eof.last().is_some_and(|t| t.kind == TokenKind::CallEnd) {
        return None;
    }

    let mut top_level: Vec<&Token> = Vec::new();
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut block_depth = 0usize;
    let mut struct_depth = 0usize;

    for tok in non_eof.iter().rev() {
        match &tok.kind {
            TokenKind::RParen => paren_depth += 1,
            TokenKind::LParen => {
                if paren_depth == 0 {
                    break;
                }
                paren_depth -= 1;
                continue;
            }
            TokenKind::RBracket => bracket_depth += 1,
            TokenKind::LBracket => {
                if bracket_depth == 0 {
                    break;
                }
                bracket_depth -= 1;
                continue;
            }
            TokenKind::BlockClose => block_depth += 1,
            TokenKind::BlockOpen => {
                if block_depth == 0 {
                    break;
                }
                block_depth -= 1;
                continue;
            }
            TokenKind::StructLitClose => struct_depth += 1,
            TokenKind::StructLitOpen => {
                if struct_depth == 0 {
                    break;
                }
                struct_depth -= 1;
                continue;
            }
            _ => {}
        }

        if paren_depth > 0 || bracket_depth > 0 || block_depth > 0 || struct_depth > 0 {
            continue;
        }

        if is_call_boundary_token(&tok.kind) {
            break;
        }
        top_level.push(tok);
    }

    top_level.reverse();
    parse_callee_and_slash_count(&top_level, prefix.len().saturating_sub(base_offset))
}

fn tokenize_prefix_for_call(prefix: &str) -> Option<(Vec<Token>, usize)> {
    match crate::lexer::tokenize(prefix) {
        Ok(tokens) => Some((tokens, 0)),
        Err(_prefix_lex_errs) => {
            let last_line_start = prefix.rfind('\n').map_or(0, |idx| idx + 1);
            match crate::lexer::tokenize(&prefix[last_line_start..]) {
                Ok(tokens) => Some((tokens, last_line_start)),
                Err(_line_lex_errs) => None,
            }
        }
    }
}

fn is_call_boundary_token(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Terminator
            | TokenKind::Assign
            | TokenKind::Comma
            | TokenKind::Colon
            | TokenKind::Pipe
            | TokenKind::CallEnd
            | TokenKind::ForIn
            | TokenKind::MatchArmEnd
            | TokenKind::Cook
            | TokenKind::Cooked
            | TokenKind::Ngl
            | TokenKind::Cope
            | TokenKind::Vibe
            | TokenKind::Hold
            | TokenKind::Mid
            | TokenKind::VibeCheck
            | TokenKind::Doomscroll
            | TokenKind::Grind
            | TokenKind::Yolo
            | TokenKind::Dip
            | TokenKind::Jk
            | TokenKind::Fr
            | TokenKind::Og
            | TokenKind::Drip
            | TokenKind::Mood
            | TokenKind::Aura
            | TokenKind::LockIn
            | TokenKind::Pride
            | TokenKind::Tax
    )
}

fn parse_callee_and_slash_count(
    top_level: &[&Token],
    prefix_byte_len: usize,
) -> Option<(Option<String>, String, usize)> {
    if top_level.is_empty() {
        return None;
    }

    let (receiver, callee_name, callee_end_byte, args_start_idx) = match top_level {
        [recv_tok, poss_tok, callee_tok, ..]
            if matches!(recv_tok.kind, TokenKind::Ident(_))
                && poss_tok.kind == TokenKind::Possessive
                && matches!(callee_tok.kind, TokenKind::Ident(_)) =>
        {
            let TokenKind::Ident(ref r) = recv_tok.kind else {
                return None;
            };
            let TokenKind::Ident(ref c) = callee_tok.kind else {
                return None;
            };
            (
                Some(r.clone()),
                c.clone(),
                callee_tok.span.start + callee_tok.span.len,
                3,
            )
        }
        [my_tok, callee_tok, ..]
            if my_tok.kind == TokenKind::MyKw && matches!(callee_tok.kind, TokenKind::Ident(_)) =>
        {
            let TokenKind::Ident(ref c) = callee_tok.kind else {
                return None;
            };
            (
                Some(token::KW_ME.to_string()),
                c.clone(),
                callee_tok.span.start + callee_tok.span.len,
                2,
            )
        }
        [callee_tok, ..] if matches!(callee_tok.kind, TokenKind::Ident(_)) => {
            let TokenKind::Ident(ref c) = callee_tok.kind else {
                return None;
            };
            (
                None,
                c.clone(),
                callee_tok.span.start + callee_tok.span.len,
                1,
            )
        }
        _ => return None,
    };

    let arg_tokens = &top_level[args_start_idx..];
    // Require either at least one argument/slash token OR trailing whitespace after callee name.
    if arg_tokens.is_empty() && prefix_byte_len <= callee_end_byte {
        return None;
    }

    let slash_count = arg_tokens
        .iter()
        .filter(|tok| tok.kind == TokenKind::ArgSep)
        .count();
    Some((receiver, callee_name, slash_count))
}

fn resolve_signature_info(
    receiver: Option<&str>,
    callee_name: &str,
    program: Option<&Program>,
    cursor_line_1based: usize,
) -> Option<SignatureInformation> {
    if let Some(sig) = lookup_stdlib_sig(receiver, callee_name) {
        let params: Vec<ParameterInformation> = sig
            .params
            .iter()
            .map(|(name, ty, _, _)| ParameterInformation {
                label: ParameterLabel::Simple(format!("{name}: {ty}")),
                documentation: None,
            })
            .collect();
        let param_labels: Vec<String> = sig
            .params
            .iter()
            .map(|(name, ty, _, _)| format!("{name}: {ty}"))
            .collect();
        let prefix = match receiver {
            Some(r) => {
                let poss = crate::formatter::possessive_form(r);
                format!("{r}{poss} {callee_name}")
            }
            None => format!("cook {callee_name}"),
        };
        return Some(SignatureInformation {
            label: format!(
                "{prefix} |{}| ~> {}",
                param_labels.join(", "),
                sig.return_type
            ),
            documentation: None,
            parameters: Some(params),
            active_parameter: None,
        });
    }

    let prog = program?;
    if let Some(recv) = receiver {
        let mut target_types = vec![recv.to_string()];
        if let Some(inferred) = infer_receiver_type_name(prog, recv, cursor_line_1based) {
            if !target_types.contains(&inferred) {
                target_types.push(inferred);
            }
        }
        if let Some(aliased) = resolve_import_alias(&prog.items, recv) {
            if !target_types.contains(&aliased) {
                target_types.push(aliased);
            }
        }
        for target in &target_types {
            if let Some(sig) = find_method_or_module_sig(&prog.items, target, callee_name) {
                return Some(sig);
            }
        }
        return None;
    }

    find_free_fn_sig(&prog.items, callee_name)
}

fn find_method_or_module_sig(
    items: &[Item],
    target_name: &str,
    callee_name: &str,
) -> Option<SignatureInformation> {
    for item in items {
        match item {
            Item::Impl(imp) if hr_type_base_name(&imp.target_type) == Some(target_name) => {
                if let Some(m) = imp.methods.iter().find(|m| m.name == callee_name) {
                    return Some(build_fn_signature_info(m, true));
                }
            }
            Item::Trait(t) if t.name == target_name => {
                if let Some(m) = t.methods.iter().find(|m| m.name == callee_name) {
                    return Some(build_fn_signature_info(m, true));
                }
            }
            Item::Module(m) => {
                if m.name == target_name {
                    if let Some(sig) = find_free_fn_sig(&m.items, callee_name) {
                        return Some(sig);
                    }
                }
                if let Some(nested) = find_method_or_module_sig(&m.items, target_name, callee_name)
                {
                    return Some(nested);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_free_fn_sig(items: &[Item], callee_name: &str) -> Option<SignatureInformation> {
    for item in items {
        match item {
            Item::Function(f) if f.name == callee_name => {
                return Some(build_fn_signature_info(f, false));
            }
            Item::ExternBlock(eb) => {
                if let Some(decl) = eb.declarations.iter().find(|d| d.name == callee_name) {
                    return Some(build_extern_signature_info(&eb.language, decl));
                }
            }
            Item::Module(m) => {
                if let Some(sig) = find_free_fn_sig(&m.items, callee_name) {
                    return Some(sig);
                }
            }
            _ => {}
        }
    }
    None
}

fn build_fn_signature_info(f: &FunctionDecl, skip_self: bool) -> SignatureInformation {
    let call_params: Vec<&crate::ast::Param> = f
        .params
        .iter()
        .filter(|p| !(skip_self && p.name == "self"))
        .collect();

    let params_info: Vec<ParameterInformation> = call_params
        .iter()
        .map(|p| ParameterInformation {
            label: ParameterLabel::Simple(format!("{}: {}", p.name, p.ty)),
            documentation: None,
        })
        .collect();
    let param_labels: Vec<String> = call_params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect();
    let ret = f
        .return_type
        .as_ref()
        .map_or_else(String::new, |ty| format!(" ~> {ty}"));

    SignatureInformation {
        label: format!("cook {} |{}|{ret}", f.name, param_labels.join(", ")),
        documentation: None,
        parameters: Some(params_info),
        active_parameter: None,
    }
}

fn build_extern_signature_info(lang: &str, decl: &ExternDecl) -> SignatureInformation {
    let params_info: Vec<ParameterInformation> = decl
        .params
        .iter()
        .map(|p| ParameterInformation {
            label: ParameterLabel::Simple(format!("{}: {}", p.name, p.ty)),
            documentation: None,
        })
        .collect();
    let param_labels: Vec<String> = decl
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name, p.ty))
        .collect();
    let ret = decl
        .return_type
        .as_ref()
        .map_or_else(String::new, |ty| format!(" ~> {ty}"));

    SignatureInformation {
        label: format!(
            "jailbreak {{{{{lang}}}}} cook {} |{}|{ret}",
            decl.name,
            param_labels.join(", ")
        ),
        documentation: None,
        parameters: Some(params_info),
        active_parameter: None,
    }
}

// ── Document Symbol References ──────────────────────────────────

/// Finds all lexical identifier references to the symbol at `position` in `source`,
/// ignoring comments and string/template literals and honoring `include_declaration`.
pub fn find_references_at(
    uri: &Url,
    source: &str,
    position: Position,
    include_declaration: bool,
) -> Option<Vec<Location>> {
    let tokens = match crate::lexer::tokenize(source) {
        Ok(tokens) => tokens,
        Err(_lex_errs) => return None,
    };
    let cursor_byte = position_to_byte_offset(source, position)?;
    let target_tok = find_ident_token_at_offset(&tokens, cursor_byte)?;
    let TokenKind::Ident(ref target_name) = target_tok.kind else {
        return None;
    };

    let mut locations = Vec::new();
    for (idx, tok) in tokens.iter().enumerate() {
        let TokenKind::Ident(ref ident_name) = tok.kind else {
            continue;
        };
        if ident_name != target_name {
            continue;
        }
        if !include_declaration && is_ident_declaration_site(&tokens, idx) {
            continue;
        }
        let range = byte_span_to_lsp_range(source, tok.span.start, tok.span.start + tok.span.len);
        locations.push(Location {
            uri: uri.clone(),
            range,
        });
    }

    Some(locations)
}

fn is_ident_declaration_site(tokens: &[Token], idx: usize) -> bool {
    let prev = idx.checked_sub(1).and_then(|i| tokens.get(i));
    let prev2 = idx.checked_sub(2).and_then(|i| tokens.get(i));
    let next = tokens.get(idx + 1);

    if let Some(p) = prev {
        if matches!(
            p.kind,
            TokenKind::Cook
                | TokenKind::Drip
                | TokenKind::Mood
                | TokenKind::Aura
                | TokenKind::Stan
                | TokenKind::Pride
                | TokenKind::Aka
                | TokenKind::Jk
                | TokenKind::Fr
        ) {
            return true;
        }
        // `grind x <-- ...`
        if p.kind == TokenKind::Grind && next.is_some_and(|n| n.kind == TokenKind::ForIn) {
            return true;
        }
        // Typed variable / constant / parameter / field declaration (`fr Type name ~>`, `Type name,`, `Type name|`, `Type name >_<`)
        if is_type_end_token(&p.kind) {
            if prev2
                .is_some_and(|p2| matches!(p2.kind, TokenKind::Og | TokenKind::Jk | TokenKind::Fr))
            {
                return true;
            }
            if next.is_some_and(|n| {
                matches!(
                    n.kind,
                    TokenKind::Assign
                        | TokenKind::Comma
                        | TokenKind::Pipe
                        | TokenKind::Lowkey
                        | TokenKind::Terminator
                )
            }) {
                return true;
            }
        }
    }
    false
}

fn is_type_end_token(kind: &TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::TypeInt
            | TokenKind::TypeFloat
            | TokenKind::TypeStr
            | TokenKind::TypeChar
            | TokenKind::Vibes
            | TokenKind::TypeVoid
            | TokenKind::RBracket
            | TokenKind::RParen
            | TokenKind::Ident(_)
    )
}
