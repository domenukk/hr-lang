//! Document formatting and hierarchical `DocumentSymbol` provider for HR-Lang.

use serde::Serialize;
use tower_lsp::lsp_types::{DocumentSymbol, Position, Range, SymbolKind, SymbolTag, TextEdit};

use crate::{
    ast::{
        EnumDecl, ExternBlockDecl, FunctionDecl, ImplBlock, Item, ModuleDecl, Program, StanDecl,
        Stmt, StructDecl, TraitDecl,
    },
    lsp::{completion_items::format_fn_decl_detail, span_to_range_in_source},
};

/// Wire-compatible builder for `lsp_types::DocumentSymbol` that omits the deprecated
/// `deprecated: Option<bool>` field while constructing strongly-typed `DocumentSymbol` nodes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentSymbolWire {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    kind: SymbolKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    tags: Option<Vec<SymbolTag>>,
    range: Range,
    selection_range: Range,
    #[serde(skip_serializing_if = "Option::is_none")]
    children: Option<Vec<DocumentSymbol>>,
}

fn build_document_symbol(
    name: String,
    detail: Option<String>,
    kind: SymbolKind,
    range: Range,
    selection_range: Range,
    children: Vec<DocumentSymbol>,
) -> Option<DocumentSymbol> {
    let wire = DocumentSymbolWire {
        name,
        detail,
        kind,
        tags: None,
        range,
        selection_range,
        children: (!children.is_empty()).then_some(children),
    };
    let encoded = match serde_json::to_vec(&wire) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("warning: failed to serialize LSP DocumentSymbol: {err}");
            return None;
        }
    };
    match serde_json::from_slice(&encoded) {
        Ok(symbol) => Some(symbol),
        Err(err) => {
            eprintln!("warning: failed to deserialize LSP DocumentSymbol: {err}");
            None
        }
    }
}

/// Formats `source` using [`crate::formatter::Formatter`] and returns a single full-document
/// [`TextEdit`] when the formatted text differs from `source`.
///
/// Returns `None` if `source` contains lex/parse errors or is already canonically formatted.
pub fn format_document(source: &str) -> Option<Vec<TextEdit>> {
    let tokens = match crate::lexer::tokenize(source) {
        Ok(tokens) => tokens,
        Err(_lex_errs) => return None,
    };
    let program = match crate::parser::parse(tokens) {
        Ok(program) => program,
        Err(_parse_errs) => return None,
    };
    let formatted = crate::formatter::Formatter::new(source).format(&program);
    if formatted == source {
        return None;
    }
    Some(vec![TextEdit {
        range: full_document_range(source),
        new_text: formatted,
    }])
}

fn full_document_range(source: &str) -> Range {
    let mut line_count = 0u32;
    let mut last_line = source;
    for (idx, part) in source.split('\n').enumerate() {
        if idx > 0 {
            line_count += 1;
        }
        last_line = part;
    }
    let end_character = last_line.encode_utf16().count() as u32;
    Range {
        start: Position::new(0, 0),
        end: Position::new(line_count, end_character),
    }
}

/// Extracts hierarchical [`DocumentSymbol`] entries for all top-level and nested items in `program`.
pub fn document_symbols(program: &Program) -> Vec<DocumentSymbol> {
    document_symbols_with_source(program, "")
}

/// Extracts hierarchical [`DocumentSymbol`] entries using `source` for UTF-16 column conversion.
pub fn document_symbols_with_source(program: &Program, source: &str) -> Vec<DocumentSymbol> {
    collect_symbols_from_items(&program.items, source)
}

fn collect_symbols_from_items(items: &[Item], source: &str) -> Vec<DocumentSymbol> {
    let mut symbols = Vec::new();
    for item in items {
        if let Some(sym) = item_to_document_symbol(item, source) {
            symbols.push(sym);
        }
    }
    symbols
}

fn item_to_document_symbol(item: &Item, source: &str) -> Option<DocumentSymbol> {
    match item {
        Item::Function(f) => function_to_symbol(f, SymbolKind::FUNCTION, source),
        Item::Struct(s) => struct_to_symbol(s, source),
        Item::Enum(e) => enum_to_symbol(e, source),
        Item::Trait(t) => trait_to_symbol(t, source),
        Item::Impl(imp) => impl_to_symbol(imp, source),
        Item::Stan(st) => stan_to_symbol(st, source),
        Item::Module(m) => module_to_symbol(m, source),
        Item::ExternBlock(eb) => extern_block_to_symbol(eb, source),
        Item::TypeAlias { name, target, span } => {
            let sel = span_to_range_in_source(*span, source);
            build_document_symbol(
                name.clone(),
                Some(target.to_string()),
                SymbolKind::TYPE_PARAMETER,
                sel,
                sel,
                Vec::new(),
            )
        }
        Item::Stmt(Stmt::ConstDecl { name, ty, span, .. }) => {
            let sel = span_to_range_in_source(*span, source);
            build_document_symbol(
                name.clone(),
                Some(ty.to_string()),
                SymbolKind::CONSTANT,
                sel,
                sel,
                Vec::new(),
            )
        }
        Item::Import(_) | Item::Stmt(_) => None,
    }
}

fn function_to_symbol(f: &FunctionDecl, kind: SymbolKind, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(f.span, source);
    let mut full = sel;
    for stmt in &f.body {
        full = merge_ranges(full, span_to_range_in_source(stmt.span(), source));
    }
    build_document_symbol(
        f.name.clone(),
        Some(format_fn_decl_detail(f)),
        kind,
        full,
        sel,
        Vec::new(),
    )
}

fn struct_to_symbol(s: &StructDecl, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(s.span, source);
    let mut full = sel;
    let mut children = Vec::with_capacity(s.fields.len());
    for field in &s.fields {
        let field_range = span_to_range_in_source(field.span, source);
        full = merge_ranges(full, field_range);
        if let Some(child) = build_document_symbol(
            field.name.clone(),
            Some(field.ty.to_string()),
            SymbolKind::FIELD,
            field_range,
            field_range,
            Vec::new(),
        ) {
            children.push(child);
        }
    }
    build_document_symbol(
        s.name.clone(),
        None,
        SymbolKind::STRUCT,
        full,
        sel,
        children,
    )
}

fn enum_to_symbol(e: &EnumDecl, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(e.span, source);
    let mut full = sel;
    let mut children = Vec::with_capacity(e.variants.len());
    for variant in &e.variants {
        let var_range = span_to_range_in_source(variant.span, source);
        full = merge_ranges(full, var_range);
        let detail = if variant.fields.is_empty() {
            None
        } else {
            let payloads: Vec<String> = variant.fields.iter().map(ToString::to_string).collect();
            Some(format!("({})", payloads.join(", ")))
        };
        if let Some(child) = build_document_symbol(
            variant.name.clone(),
            detail,
            SymbolKind::ENUM_MEMBER,
            var_range,
            var_range,
            Vec::new(),
        ) {
            children.push(child);
        }
    }
    build_document_symbol(e.name.clone(), None, SymbolKind::ENUM, full, sel, children)
}

fn trait_to_symbol(t: &TraitDecl, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(t.span, source);
    let mut full = sel;
    let mut children = Vec::with_capacity(t.methods.len());
    for method in &t.methods {
        if let Some(child) = function_to_symbol(method, SymbolKind::METHOD, source) {
            full = merge_ranges(full, child.range);
            children.push(child);
        }
    }
    build_document_symbol(
        t.name.clone(),
        None,
        SymbolKind::INTERFACE,
        full,
        sel,
        children,
    )
}

fn impl_to_symbol(imp: &ImplBlock, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(imp.span, source);
    let mut full = sel;
    let mut children = Vec::with_capacity(imp.methods.len());
    for method in &imp.methods {
        if let Some(child) = function_to_symbol(method, SymbolKind::METHOD, source) {
            full = merge_ranges(full, child.range);
            children.push(child);
        }
    }
    let target = imp.target_type.to_string();
    let label = match &imp.trait_name {
        Some(trait_name) => {
            let poss = crate::formatter::possessive_form(&target);
            format!("{target}{poss} {trait_name}")
        }
        None => target,
    };
    build_document_symbol(
        label,
        Some(crate::lexer::token::KW_LOCK_IN.to_string()),
        SymbolKind::CLASS,
        full,
        sel,
        children,
    )
}

fn stan_to_symbol(st: &StanDecl, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(st.span, source);
    let mut full = sel;
    for stmt in st.before_body.iter().chain(st.after_body.iter()) {
        full = merge_ranges(full, span_to_range_in_source(stmt.span(), source));
    }
    build_document_symbol(
        st.name.clone(),
        Some(format!("for {{{{{}}}}}", st.target_pattern)),
        SymbolKind::EVENT,
        full,
        sel,
        Vec::new(),
    )
}

fn module_to_symbol(m: &ModuleDecl, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(m.span, source);
    let children = collect_symbols_from_items(&m.items, source);
    let mut full = sel;
    for child in &children {
        full = merge_ranges(full, child.range);
    }
    build_document_symbol(
        m.name.clone(),
        None,
        SymbolKind::MODULE,
        full,
        sel,
        children,
    )
}

fn extern_block_to_symbol(eb: &ExternBlockDecl, source: &str) -> Option<DocumentSymbol> {
    let sel = span_to_range_in_source(eb.span, source);
    let mut full = sel;
    let mut children = Vec::with_capacity(eb.declarations.len());
    for decl in &eb.declarations {
        let d_range = span_to_range_in_source(decl.span, source);
        full = merge_ranges(full, d_range);
        let params: Vec<String> = decl
            .params
            .iter()
            .map(|p| format!("{}: {}", p.name, p.ty))
            .collect();
        let ret = decl
            .return_type
            .as_ref()
            .map(|ty| format!(" ~> {ty}"))
            .unwrap_or_else(String::new);
        if let Some(child) = build_document_symbol(
            decl.name.clone(),
            Some(format!("|{}|{ret}", params.join(", "))),
            SymbolKind::FUNCTION,
            d_range,
            d_range,
            Vec::new(),
        ) {
            children.push(child);
        }
    }
    build_document_symbol(
        format!("jailbreak {{{{{}}}}}", eb.language),
        None,
        SymbolKind::NAMESPACE,
        full,
        sel,
        children,
    )
}

fn merge_ranges(a: Range, b: Range) -> Range {
    let start = if (b.start.line, b.start.character) < (a.start.line, a.start.character) {
        b.start
    } else {
        a.start
    };
    let end = if (b.end.line, b.end.character) > (a.end.line, a.end.character) {
        b.end
    } else {
        a.end
    };
    Range { start, end }
}
