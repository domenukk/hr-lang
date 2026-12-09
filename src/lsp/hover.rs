//! Context-aware Markdown hover provider for HR-Lang LSP, covering top-level
//! items, struct fields, methods, function parameters, and local `fr`/`jk` bindings.

use tower_lsp::lsp_types::{Hover, HoverContents, MarkupContent, MarkupKind, Position, Range};

use super::{
    completion::{
        extract_possessive_context, hr_type_base_name, infer_receiver_type_name,
        line_prefix_up_to_position, resolve_import_alias,
    },
    completion_items::{format_fn_decl_detail, format_stdlib_sig_detail, lookup_stdlib_sig},
    rename::{byte_span_to_lsp_range, find_ident_token_at_offset, position_to_byte_offset},
};
use crate::{
    ast::{
        types::HrType, EnumDecl, Expr, ExternDecl, FieldDecl, FunctionDecl, Item, Param, Program,
        StanDecl, Stmt, StructDecl, TraitDecl,
    },
    lexer::token::{self, TokenKind},
};

/// Computes context-sensitive hover documentation (including local bindings, parameters,
/// possessive struct fields/methods, stdlib functions, and top-level declarations) at `position`.
pub fn hover_at(
    source: &str,
    program: Option<&Program>,
    resolved_program: Option<&Program>,
    position: Position,
) -> Option<Hover> {
    let (word, ident_range) = word_and_range_at_position(source, position)?;
    let active_prog = resolved_program.or(program);
    let cursor_line_1based = position.line as usize + 1;

    let line_prefix = line_prefix_up_to_position(source, position);
    if let Some((receiver, _)) = extract_possessive_context(line_prefix) {
        if let Some(val) =
            hover_possessive_member(&receiver, &word, active_prog, cursor_line_1based)
        {
            return Some(build_markdown_hover(val, Some(ident_range)));
        }
    }

    if let Some(prog) = active_prog {
        if let Some(field_hover) = hover_struct_decl_field(&prog.items, &word, cursor_line_1based) {
            return Some(build_markdown_hover(field_hover, Some(ident_range)));
        }
        if let Some(local_hover) =
            hover_local_or_param_in_items(&prog.items, &word, cursor_line_1based)
        {
            return Some(build_markdown_hover(local_hover, Some(ident_range)));
        }
    }

    let info = program
        .and_then(|prog| hover_info(prog, &word))
        .or_else(|| resolved_program.and_then(|prog| hover_info(prog, &word)))?;

    Some(build_markdown_hover(info, Some(ident_range)))
}

fn build_markdown_hover(value: String, range: Option<Range>) -> Hover {
    Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range,
    }
}

fn word_and_range_at_position(source: &str, position: Position) -> Option<(String, Range)> {
    match crate::lexer::tokenize(source) {
        Ok(tokens) => {
            if let Some(cursor_byte) = position_to_byte_offset(source, position) {
                if let Some(tok) = find_ident_token_at_offset(&tokens, cursor_byte) {
                    if let TokenKind::Ident(ref name) = tok.kind {
                        let range = byte_span_to_lsp_range(
                            source,
                            tok.span.start,
                            tok.span.start + tok.span.len,
                        );
                        return Some((name.clone(), range));
                    }
                }
            }
        }
        Err(_lex_errs) => return fallback_word_and_range(source, position),
    }
    fallback_word_and_range(source, position)
}

fn fallback_word_and_range(source: &str, position: Position) -> Option<(String, Range)> {
    let word = super::word_at_position(source, position);
    if word.is_empty() {
        return None;
    }
    Some((
        word,
        Range {
            start: position,
            end: position,
        },
    ))
}

fn hover_possessive_member(
    receiver: &str,
    member: &str,
    program: Option<&Program>,
    cursor_line_1based: usize,
) -> Option<String> {
    if let Some(sig) = lookup_stdlib_sig(Some(receiver), member) {
        let poss = crate::formatter::possessive_form(receiver);
        return Some(format!(
            "```hr\n{receiver}{poss} {member} {}\n```",
            format_stdlib_sig_detail(sig)
        ));
    }

    let prog = program?;
    let mut target_types = vec![receiver.to_string()];
    if let Some(inferred) = infer_receiver_type_name(prog, receiver, cursor_line_1based) {
        if !target_types.contains(&inferred) {
            target_types.push(inferred);
        }
    }
    if let Some(aliased) = resolve_import_alias(&prog.items, receiver) {
        if !target_types.contains(&aliased) {
            target_types.push(aliased);
        }
    }

    for target in &target_types {
        if let Some(found) = find_member_hover_in_items(&prog.items, target, member) {
            return Some(found);
        }
    }
    None
}

fn find_member_hover_in_items(items: &[Item], target_name: &str, member: &str) -> Option<String> {
    for item in items {
        match item {
            Item::Struct(s) if s.name == target_name => {
                if let Some(fld) = s.fields.iter().find(|f| f.name == member) {
                    return Some(format_field_hover(&s.name, fld));
                }
            }
            Item::Enum(e) if e.name == target_name => {
                if let Some(v) = e.variants.iter().find(|v| v.name == member) {
                    return Some(format_enum_variant_hover(&e.name, &v.name, &v.fields));
                }
            }
            Item::Trait(t) if t.name == target_name => {
                if let Some(m) = t.methods.iter().find(|m| m.name == member) {
                    return Some(format_function_hover(m));
                }
            }
            Item::Impl(imp) if hr_type_base_name(&imp.target_type) == Some(target_name) => {
                if let Some(m) = imp.methods.iter().find(|m| m.name == member) {
                    return Some(format_function_hover(m));
                }
            }
            Item::Module(m) => {
                if m.name == target_name {
                    for sub in &m.items {
                        if let Some(h) = hover_info_in_item(sub, member) {
                            return Some(h);
                        }
                    }
                }
                if let Some(nested) = find_member_hover_in_items(&m.items, target_name, member) {
                    return Some(nested);
                }
            }
            _ => {}
        }
    }
    None
}

fn hover_struct_decl_field(items: &[Item], word: &str, cursor_line: usize) -> Option<String> {
    for item in items {
        match item {
            Item::Struct(s) => {
                for fld in &s.fields {
                    if fld.span.line == cursor_line && fld.name == word {
                        return Some(format_field_hover(&s.name, fld));
                    }
                }
            }
            Item::Module(m) => {
                if let Some(found) = hover_struct_decl_field(&m.items, word, cursor_line) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    None
}

fn format_field_hover(struct_name: &str, fld: &FieldDecl) -> String {
    let vis = if fld.is_public { "out " } else { "" };
    let poss = crate::formatter::possessive_form(struct_name);
    format!(
        "```hr\n{vis}{} {}\n```\n\nField `{struct_name}{poss} {}`",
        fld.ty, fld.name, fld.name
    )
}

fn hover_local_or_param_in_items(items: &[Item], name: &str, cursor_line: usize) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for item in items {
        match item {
            Item::Function(f) => {
                if let Some((start_line, text)) =
                    hover_local_or_param_in_fn(f, None, name, cursor_line, items)
                {
                    if best.as_ref().is_none_or(|(prev, _)| start_line >= *prev) {
                        best = Some((start_line, text));
                    }
                }
            }
            Item::Impl(imp) => {
                let self_ty = Some(&imp.target_type);
                for method in &imp.methods {
                    if let Some((start_line, text)) =
                        hover_local_or_param_in_fn(method, self_ty, name, cursor_line, items)
                    {
                        if best.as_ref().is_none_or(|(prev, _)| start_line >= *prev) {
                            best = Some((start_line, text));
                        }
                    }
                }
            }
            Item::Module(m) => {
                if let Some(found) = hover_local_or_param_in_items(&m.items, name, cursor_line) {
                    return Some(found);
                }
            }
            _ => {}
        }
    }
    best.map(|(_, text)| text)
}

fn hover_local_or_param_in_fn(
    f: &FunctionDecl,
    self_ty: Option<&HrType>,
    name: &str,
    cursor_line: usize,
    all_items: &[Item],
) -> Option<(usize, String)> {
    let fn_end_line = f.body.last().map_or(f.span.line + 1, |s| s.span().line + 1);
    if cursor_line < f.span.line || cursor_line > fn_end_line {
        return None;
    }

    for param in &f.params {
        if param.name == name || (param.name == "self" && (name == token::KW_ME || name == "self"))
        {
            return Some((f.span.line, format_param_hover(&f.name, param, self_ty)));
        }
    }

    for stmt in &f.body {
        if let Some(info) = hover_local_in_stmt(stmt, name, cursor_line, all_items) {
            return Some((f.span.line, info));
        }
    }
    None
}

fn format_param_hover(fn_name: &str, param: &Param, self_ty: Option<&HrType>) -> String {
    let mut_kw = if param.is_mutable { "jk " } else { "" };
    let display_ty = if param.ty == HrType::SelfType {
        self_ty
            .map(ToString::to_string)
            .unwrap_or_else(|| param.ty.to_string())
    } else {
        param.ty.to_string()
    };
    let display_name = if param.name == "self" {
        token::KW_ME
    } else {
        param.name.as_str()
    };
    format!("```hr\n{mut_kw}{display_ty} {display_name}\n```\n\nParameter of `cook {fn_name}`")
}

fn hover_local_in_stmt(
    stmt: &Stmt,
    target_name: &str,
    cursor_line: usize,
    all_items: &[Item],
) -> Option<String> {
    if stmt.span().line > cursor_line {
        return None;
    }
    match stmt {
        Stmt::VarDecl {
            name,
            ty,
            value,
            is_mutable,
            ..
        } if name == target_name => {
            let mut_kw = if *is_mutable { "jk" } else { "fr" };
            let mut_desc = if *is_mutable {
                "Mutable local binding"
            } else {
                "Immutable local binding"
            };
            let ty_str = ty
                .as_ref()
                .map(ToString::to_string)
                .or_else(|| infer_expr_type_display(value, all_items))
                .unwrap_or_else(|| "_".to_string());
            Some(format!(
                "```hr\n{mut_kw} {ty_str} {name}\n```\n\n{mut_desc}"
            ))
        }
        Stmt::ConstDecl { name, ty, .. } if name == target_name => Some(format!(
            "```hr\nog {ty} {name}\n```\n\nCompile-time constant"
        )),
        Stmt::For {
            variable,
            iterable,
            body,
            ..
        } => {
            if variable == target_name {
                let elem_ty = match iterable {
                    Expr::Range { .. } | Expr::RangeInclusive { .. } => {
                        token::LIT_TYPE_INT.to_string()
                    }
                    _ => "_".to_string(),
                };
                return Some(format!(
                    "```hr\ngrind {elem_ty} {variable}\n```\n\nLoop iteration binding"
                ));
            }
            body.iter()
                .find_map(|s| hover_local_in_stmt(s, target_name, cursor_line, all_items))
        }
        Stmt::If {
            then_body,
            else_if_clauses,
            else_body,
            ..
        } => then_body
            .iter()
            .find_map(|s| hover_local_in_stmt(s, target_name, cursor_line, all_items))
            .or_else(|| {
                else_if_clauses
                    .iter()
                    .flat_map(|(_, b)| b)
                    .find_map(|s| hover_local_in_stmt(s, target_name, cursor_line, all_items))
            })
            .or_else(|| {
                else_body.as_ref().and_then(|eb| {
                    eb.iter()
                        .find_map(|s| hover_local_in_stmt(s, target_name, cursor_line, all_items))
                })
            }),
        Stmt::While { body, .. } | Stmt::Loop { body, .. } | Stmt::Block { stmts: body, .. } => {
            body.iter()
                .find_map(|s| hover_local_in_stmt(s, target_name, cursor_line, all_items))
        }
        Stmt::Match { arms, .. } => arms
            .iter()
            .flat_map(|a| &a.body)
            .find_map(|s| hover_local_in_stmt(s, target_name, cursor_line, all_items)),
        _ => None,
    }
}

fn infer_expr_type_display(expr: &Expr, items: &[Item]) -> Option<String> {
    match expr {
        Expr::IntLit { .. } | Expr::Length { .. } => Some(token::LIT_TYPE_INT.to_string()),
        Expr::FloatLit { .. } => Some(token::LIT_TYPE_FLOAT.to_string()),
        Expr::StringLit { .. } | Expr::TemplateLit { .. } | Expr::StringInterpolation { .. } => {
            Some(token::LIT_TYPE_STR.to_string())
        }
        Expr::CharLit { .. } => Some(token::LIT_TYPE_CHAR.to_string()),
        Expr::BoolLit { .. } => Some(token::KW_VIBES.to_string()),
        Expr::StructLit { name, .. } => Some(name.clone()),
        Expr::Cast { target_type, .. } => Some(target_type.to_string()),
        Expr::Ref { value, .. } => {
            infer_expr_type_display(value, items).map(|inner| format!("&{inner}"))
        }
        Expr::RefMut { value, .. } => {
            infer_expr_type_display(value, items).map(|inner| format!("&jk {inner}"))
        }
        Expr::Call { callee, .. } => {
            if let Expr::Ident { name, .. } = callee.as_ref() {
                return find_fn_return_type(items, name);
            }
            None
        }
        _ => None,
    }
}

fn find_fn_return_type(items: &[Item], fn_name: &str) -> Option<String> {
    for item in items {
        match item {
            Item::Function(f) if f.name == fn_name => {
                return Some(
                    f.return_type
                        .as_ref()
                        .map(ToString::to_string)
                        .unwrap_or_else(|| token::LIT_TYPE_VOID.to_string()),
                );
            }
            Item::Module(m) => {
                if let Some(ret) = find_fn_return_type(&m.items, fn_name) {
                    return Some(ret);
                }
            }
            _ => {}
        }
    }
    None
}

// ── Top-Level Symbol Hover ──────────────────────────────────────

/// Builds hover information for a given name by scanning top-level and module AST declarations.
pub fn hover_info(program: &Program, name: &str) -> Option<String> {
    for item in &program.items {
        if let Some(info) = hover_info_in_item(item, name) {
            return Some(info);
        }
    }
    None
}

fn hover_info_in_item(item: &Item, name: &str) -> Option<String> {
    match item {
        Item::Function(f) if f.name == name => Some(format_function_hover(f)),
        Item::Struct(s) if s.name == name => Some(format_struct_hover(s)),
        Item::Enum(e) => {
            if e.name == name {
                return Some(format_enum_hover(e));
            }
            e.variants
                .iter()
                .find(|v| v.name == name)
                .map(|v| format_enum_variant_hover(&e.name, &v.name, &v.fields))
        }
        Item::Trait(t) => {
            if t.name == name {
                return Some(format_trait_hover(t));
            }
            t.methods
                .iter()
                .find(|m| m.name == name)
                .map(format_function_hover)
        }
        Item::TypeAlias {
            name: alias_name,
            target,
            ..
        } if alias_name == name => Some(format!("```hr\naka {alias_name} ~> {target}\n```")),
        Item::Stan(st) if st.name == name => Some(format_stan_hover(st)),
        Item::ExternBlock(eb) => eb
            .declarations
            .iter()
            .find(|d| d.name == name)
            .map(|d| format_extern_hover(&eb.language, d)),
        Item::Stmt(Stmt::ConstDecl {
            name: const_name,
            ty,
            ..
        }) if const_name == name => Some(format!("```hr\nog {ty} {const_name}\n```")),
        Item::Impl(imp) => imp
            .methods
            .iter()
            .find(|m| m.name == name)
            .map(format_function_hover),
        Item::Module(m) => m.items.iter().find_map(|sub| hover_info_in_item(sub, name)),
        _ => None,
    }
}

fn format_enum_variant_hover(enum_name: &str, var_name: &str, fields: &[HrType]) -> String {
    let poss = crate::formatter::possessive_form(enum_name);
    if fields.is_empty() {
        format!("```hr\n{enum_name}{poss} {var_name}\n```")
    } else {
        let payloads: Vec<String> = fields.iter().map(ToString::to_string).collect();
        format!(
            "```hr\n{enum_name}{poss} {var_name}({})\n```",
            payloads.join(", ")
        )
    }
}

fn format_enum_hover(e: &EnumDecl) -> String {
    let vars: Vec<String> = e
        .variants
        .iter()
        .map(|v| {
            if v.fields.is_empty() {
                format!("  {} >_<", v.name)
            } else {
                let payloads: Vec<String> = v.fields.iter().map(ToString::to_string).collect();
                format!("  {}({}) >_<", v.name, payloads.join(", "))
            }
        })
        .collect();
    format!(
        "```hr\nmood {} {{uwu}}\n{}\n{{owo}}\n```",
        e.name,
        vars.join("\n")
    )
}

fn format_trait_hover(t: &TraitDecl) -> String {
    let methods: Vec<String> = t
        .methods
        .iter()
        .map(|m| format!("  {}", format_fn_decl_detail(m)))
        .collect();
    format!(
        "```hr\naura {} {{uwu}}\n{}\n{{owo}}\n```",
        t.name,
        methods.join("\n")
    )
}

fn format_stan_hover(st: &StanDecl) -> String {
    format!(
        "```hr\nstan {} for {{{{{}}}}}\n```",
        st.name, st.target_pattern
    )
}

fn format_extern_hover(lang: &str, d: &ExternDecl) -> String {
    let params: Vec<String> = d
        .params
        .iter()
        .map(|p| format!("{} {}", p.ty, p.name))
        .collect();
    let ret = d
        .return_type
        .as_ref()
        .map_or_else(String::new, |ty| format!(" ~> {ty}"));
    format!(
        "```hr\njailbreak {{{{{lang}}}}} cook {} |{}|{ret}\n```",
        d.name,
        params.join(", ")
    )
}

fn format_function_hover(f: &FunctionDecl) -> String {
    format!(
        "```hr\n{}\n```\n\n🧠 *This function is doing the most, no cap*",
        format_fn_decl_detail(f)
    )
}

fn format_struct_hover(s: &StructDecl) -> String {
    let fields: Vec<String> = s
        .fields
        .iter()
        .map(|f| format!("  {} {} >_<", f.ty, f.name))
        .collect();
    format!(
        "```hr\ndrip {} {{uwu}}\n{}\n{{owo}}\n```\n\n💧 *This struct is straight drip, respectfully*",
        s.name,
        fields.join("\n"),
    )
}
