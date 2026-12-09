//! Context-aware LSP completion provider and receiver type inference for HR-Lang.

use std::collections::HashSet;

use tower_lsp::lsp_types::{CompletionItem, CompletionItemKind, Position};

use super::completion_items::{
    collect_declaration_completion_item, collect_stdlib_module_completions, complete_general,
    format_fn_decl_detail, push_unique,
};
use crate::{
    ast::{
        types::HrType, EnumDecl, Expr, FunctionDecl, ImplBlock, Item, ModuleDecl, Param, Program,
        Stmt, StructDecl, TraitDecl,
    },
    lexer::token,
};

/// Computes completion candidates at `position` in `source`.
pub fn complete_at(
    source: &str,
    program: Option<&Program>,
    position: Position,
) -> Vec<CompletionItem> {
    let recovered = if program.is_none() {
        recover_program_for_completion(source, position.line as usize)
    } else {
        None
    };
    let active_program = program.or(recovered.as_ref());

    let line_prefix = line_prefix_up_to_position(source, position);
    if let Some((receiver, member_prefix)) = extract_possessive_context(line_prefix) {
        return complete_possessive(
            &receiver,
            &member_prefix,
            active_program,
            position.line as usize + 1,
        );
    }

    let word_prefix = trailing_ident_prefix(line_prefix);
    complete_general(word_prefix, active_program, position.line as usize + 1)
}

pub(super) fn line_prefix_up_to_position(source: &str, position: Position) -> &str {
    let Some(line) = source.split('\n').nth(position.line as usize) else {
        return "";
    };
    let line = match line.strip_suffix('\r') {
        Some(stripped) => stripped,
        None => line,
    };
    let target_utf16 = position.character as usize;
    let mut utf16_acc = 0usize;
    for (byte_idx, ch) in line.char_indices() {
        if utf16_acc >= target_utf16 {
            return &line[..byte_idx];
        }
        utf16_acc += ch.len_utf16();
    }
    line
}

pub(super) fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

pub(super) fn trailing_ident_prefix(prefix: &str) -> &str {
    let bytes = prefix.as_bytes();
    let mut start = bytes.len();
    while start > 0 && is_ident_byte(bytes[start - 1]) {
        start -= 1;
    }
    &prefix[start..]
}

/// Detects possessive member access before the cursor (`expr's `, `expr's pre`, `expr' `, `expr'`, or `my `).
pub(super) fn extract_possessive_context(line_prefix: &str) -> Option<(String, String)> {
    let member_prefix = trailing_ident_prefix(line_prefix);
    let before_member = &line_prefix[..line_prefix.len() - member_prefix.len()];
    let had_space = before_member.ends_with([' ', '\t']);
    let trimmed = before_member.trim_end_matches([' ', '\t']);

    if let Some(stem) = trimmed.strip_suffix("'s") {
        let recv = trailing_ident_prefix(stem);
        if !recv.is_empty() {
            return Some((recv.to_string(), member_prefix.to_string()));
        }
    }

    if let Some(stem) = trimmed.strip_suffix('\'') {
        if !stem.ends_with('\'') {
            let recv = trailing_ident_prefix(stem);
            if !recv.is_empty() {
                return Some((recv.to_string(), member_prefix.to_string()));
            }
        }
    }

    if had_space {
        let prev_word = trailing_ident_prefix(trimmed);
        let before_my = &trimmed[..trimmed.len() - prev_word.len()];
        if prev_word == token::KW_MY
            && (before_my.is_empty() || !is_ident_byte(before_my.as_bytes()[before_my.len() - 1]))
        {
            return Some((token::KW_ME.to_string(), member_prefix.to_string()));
        }
    }

    None
}

pub(super) fn recover_program_for_completion(
    source: &str,
    cursor_line_idx: usize,
) -> Option<Program> {
    match crate::lexer::tokenize(source) {
        Ok(tokens) => match crate::parser::parse(tokens) {
            Ok(prog) => Some(prog),
            Err(_parse_errs) => recover_sanitized_program(source, cursor_line_idx),
        },
        Err(_lex_errs) => recover_sanitized_program(source, cursor_line_idx),
    }
}

fn recover_sanitized_program(source: &str, cursor_line_idx: usize) -> Option<Program> {
    let mut sanitized = String::with_capacity(source.len());
    for (idx, raw_line) in source.split_inclusive('\n').enumerate() {
        if idx == cursor_line_idx {
            if raw_line.ends_with('\n') {
                sanitized.push('\n');
            }
        } else {
            sanitized.push_str(raw_line);
        }
    }
    let tokens = match crate::lexer::tokenize(&sanitized) {
        Ok(tokens) => tokens,
        Err(_lex_errs) => return None,
    };
    let prog = match crate::parser::parse(tokens) {
        Ok(prog) => prog,
        Err(_parse_errs) => return None,
    };
    Some(prog)
}

// ── Possessive Completions ──────────────────────────────────────

fn complete_possessive(
    receiver: &str,
    member_prefix: &str,
    program: Option<&Program>,
    cursor_line_1based: usize,
) -> Vec<CompletionItem> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();

    collect_stdlib_module_completions(receiver, member_prefix, &mut items, &mut seen);

    if let Some(prog) = program {
        let mut target_types = Vec::new();
        target_types.push(receiver.to_string());

        if let Some(inferred_ty) = infer_receiver_type_name(prog, receiver, cursor_line_1based) {
            if !target_types.contains(&inferred_ty) {
                target_types.push(inferred_ty);
            }
        }

        for type_or_mod in &target_types {
            collect_ast_possessive_items(
                &prog.items,
                type_or_mod,
                member_prefix,
                &mut items,
                &mut seen,
            );
        }

        if let Some(aliased_mod) = resolve_import_alias(&prog.items, receiver) {
            collect_ast_possessive_items(
                &prog.items,
                &aliased_mod,
                member_prefix,
                &mut items,
                &mut seen,
            );
        }
    }

    items.sort_by(|a, b| a.label.cmp(&b.label));
    items
}

fn collect_ast_possessive_items(
    ast_items: &[Item],
    target_name: &str,
    member_prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for item in ast_items {
        match item {
            Item::Struct(s) if s.name == target_name => {
                add_struct_field_completions(s, member_prefix, out, seen);
            }
            Item::Enum(e) if e.name == target_name => {
                add_enum_variant_completions(e, member_prefix, out, seen);
            }
            Item::Trait(t) if t.name == target_name => {
                add_trait_method_completions(t, member_prefix, out, seen);
            }
            Item::Impl(imp) if hr_type_base_name(&imp.target_type) == Some(target_name) => {
                add_impl_method_completions(imp, member_prefix, out, seen);
            }
            Item::Module(m) => {
                if m.name == target_name {
                    add_module_member_completions(m, member_prefix, out, seen);
                }
                collect_ast_possessive_items(&m.items, target_name, member_prefix, out, seen);
            }
            _ => {}
        }
    }
}

fn add_struct_field_completions(
    s: &StructDecl,
    member_prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for field in &s.fields {
        if field.name.starts_with(member_prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: field.name.clone(),
                    kind: Some(CompletionItemKind::FIELD),
                    detail: Some(format!("{}: {}", s.name, field.ty)),
                    ..CompletionItem::default()
                },
            );
        }
    }
}

fn add_enum_variant_completions(
    e: &EnumDecl,
    member_prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for variant in &e.variants {
        if variant.name.starts_with(member_prefix) {
            let detail = if variant.fields.is_empty() {
                e.name.clone()
            } else {
                let payloads: Vec<String> =
                    variant.fields.iter().map(ToString::to_string).collect();
                format!("{}({})", e.name, payloads.join(", "))
            };
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: variant.name.clone(),
                    kind: Some(CompletionItemKind::ENUM_MEMBER),
                    detail: Some(detail),
                    ..CompletionItem::default()
                },
            );
        }
    }
}

fn add_trait_method_completions(
    t: &TraitDecl,
    member_prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for method in &t.methods {
        if method.name.starts_with(member_prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: method.name.clone(),
                    kind: Some(CompletionItemKind::METHOD),
                    detail: Some(format_fn_decl_detail(method)),
                    ..CompletionItem::default()
                },
            );
        }
    }
}

fn add_impl_method_completions(
    imp: &ImplBlock,
    member_prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for method in &imp.methods {
        if method.name.starts_with(member_prefix) {
            push_unique(
                out,
                seen,
                CompletionItem {
                    label: method.name.clone(),
                    kind: Some(CompletionItemKind::METHOD),
                    detail: Some(format_fn_decl_detail(method)),
                    ..CompletionItem::default()
                },
            );
        }
    }
}

fn add_module_member_completions(
    m: &ModuleDecl,
    member_prefix: &str,
    out: &mut Vec<CompletionItem>,
    seen: &mut HashSet<(String, u32)>,
) {
    for item in &m.items {
        collect_declaration_completion_item(item, member_prefix, out, seen);
    }
}

pub(super) fn resolve_import_alias(items: &[Item], alias: &str) -> Option<String> {
    for item in items {
        if let Item::Import(imp) = item {
            if imp.alias.as_deref() == Some(alias) {
                return imp.path.last().cloned();
            }
        }
    }
    None
}

pub(super) fn infer_receiver_type_name(
    program: &Program,
    var_name: &str,
    cursor_line_1based: usize,
) -> Option<String> {
    infer_var_type_in_items(&program.items, var_name, cursor_line_1based)
}

fn infer_var_type_in_items(items: &[Item], var_name: &str, cursor_line: usize) -> Option<String> {
    for item in items {
        match item {
            Item::Function(f) => {
                if let Some(found) = infer_var_in_function(f, None, var_name, cursor_line) {
                    return Some(found);
                }
            }
            Item::Impl(imp) => {
                let self_type = hr_type_base_name(&imp.target_type);
                for method in &imp.methods {
                    if let Some(found) =
                        infer_var_in_function(method, self_type, var_name, cursor_line)
                    {
                        return Some(found);
                    }
                }
            }
            Item::Module(m) => {
                if let Some(found) = infer_var_type_in_items(&m.items, var_name, cursor_line) {
                    return Some(found);
                }
            }
            Item::Stmt(stmt) => {
                if let Some(found) = infer_var_in_stmt(stmt, var_name) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn infer_var_in_function(
    f: &FunctionDecl,
    self_type: Option<&str>,
    var_name: &str,
    cursor_line: usize,
) -> Option<String> {
    if f.span.line > cursor_line && cursor_line > 0 {
        return None;
    }
    if var_name == token::KW_ME || var_name == "self" {
        if let Some(st) = self_type {
            return Some(st.to_string());
        }
    }
    for Param { name, ty, .. } in &f.params {
        if name == var_name {
            return hr_type_base_name(ty).map(str::to_string).or_else(|| {
                self_type
                    .filter(|_| *ty == HrType::SelfType)
                    .map(str::to_string)
            });
        }
    }
    for stmt in &f.body {
        if let Some(found) = infer_var_in_stmt(stmt, var_name) {
            return Some(found);
        }
    }
    None
}

fn infer_var_in_stmt(stmt: &Stmt, var_name: &str) -> Option<String> {
    match stmt {
        Stmt::VarDecl {
            name, ty, value, ..
        } if name == var_name => ty
            .as_ref()
            .and_then(hr_type_base_name)
            .map(str::to_string)
            .or_else(|| infer_expr_struct_name(value)),
        Stmt::ConstDecl { name, ty, .. } if name == var_name => {
            hr_type_base_name(ty).map(str::to_string)
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => {
            for s in then_body {
                if let Some(t) = infer_var_in_stmt(s, var_name) {
                    return Some(t);
                }
            }
            for (_, body) in else_if_clauses {
                for s in body {
                    if let Some(t) = infer_var_in_stmt(s, var_name) {
                        return Some(t);
                    }
                }
            }
            if let Some(eb) = else_body {
                for s in eb {
                    if let Some(t) = infer_var_in_stmt(s, var_name) {
                        return Some(t);
                    }
                }
            }
            None
        }
        Stmt::While { body, .. }
        | Stmt::For { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::Block { stmts: body, .. } => {
            body.iter().find_map(|s| infer_var_in_stmt(s, var_name))
        }
        Stmt::Match { arms, .. } => arms
            .iter()
            .flat_map(|arm| &arm.body)
            .find_map(|s| infer_var_in_stmt(s, var_name)),
        _ => None,
    }
}

fn infer_expr_struct_name(expr: &Expr) -> Option<String> {
    match expr {
        Expr::StructLit { name, .. } => Some(name.clone()),
        Expr::Ref { value, .. }
        | Expr::RefMut { value, .. }
        | Expr::Rebound { value, .. }
        | Expr::TryPropagate { value, .. } => infer_expr_struct_name(value),
        Expr::Cast { target_type, .. } => hr_type_base_name(target_type).map(str::to_string),
        _ => None,
    }
}

pub(super) fn hr_type_base_name(ty: &HrType) -> Option<&str> {
    match ty {
        HrType::Named(name) | HrType::Generic(name, _) => Some(name.as_str()),
        HrType::Ref(inner, _) | HrType::RefMut(inner, _) => hr_type_base_name(inner),
        _ => None,
    }
}
