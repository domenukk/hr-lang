//! HR-Lang Language Server Protocol (LSP) implementation.
//!
//! Provides single-pass diagnostics (including cross-module `tax` and `@include` resolution),
//! context-aware completion, signature help, richer local/param/field hover, cross-file
//! go-to-definition, document references, quick-fix code actions, document formatting,
//! hierarchical document symbols, and token-aware symbol renaming.

mod ast_spans;
mod code_actions;
mod completion;
mod completion_items;
mod hover;
mod nav;
mod rename;
mod rename_scopes;
mod resolver_bridge;
mod symbols;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, sync::Arc};

pub use code_actions::code_actions_at;
pub use completion::complete_at;
pub use hover::{hover_at, hover_info};
pub use nav::{find_references_at, signature_help_at};
pub use rename::{prepare_rename_at, rename_symbol_in_source};
pub use symbols::{document_symbols, document_symbols_with_source, format_document};
use tokio::sync::RwLock;
use tower_lsp::{
    jsonrpc::Result as LspResult, lsp_types::*, Client, LanguageServer, LspService, Server,
};

use crate::{
    ast::{Item, Program, Stmt},
    error::HrError,
    span::Span,
};

const SERVER_NAME: &str = "hr-lang-lsp";
const SERVER_INIT_MESSAGE: &str = "HR-Lang Language Server initialized";

// ── LSP Backend ─────────────────────────────────────────────────

/// Cached open document entry storing UTF-8 text alongside open-file AST, resolved AST,
/// and latest single-pass diagnostics.
struct CachedDoc {
    source: String,
    program: Option<Program>,
    resolved_program: Option<Program>,
    diagnostics: Vec<Diagnostic>,
}

/// The HR-Lang LSP backend, holding open document state.
pub struct HrLangBackend {
    client: Client,
    documents: Arc<RwLock<HashMap<Url, CachedDoc>>>,
}

impl HrLangBackend {
    /// Creates a new backend with the given LSP client handle.
    pub fn new(client: Client) -> Self {
        Self {
            client,
            documents: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Analyzes `text` in a single lex+parse+resolve+typecheck+consent+borrow+lint pass
    /// offloaded onto Tokio's blocking pool, updates the cached document state, and returns
    /// the resulting diagnostics directly.
    async fn update_document(&self, uri: &Url, text: String) -> Vec<Diagnostic> {
        let uri_for_task = uri.clone();
        let text_for_task = text.clone();
        let (parsed, resolved, diagnostics) = match tokio::task::spawn_blocking(move || {
            analyze_document_with_uri(Some(&uri_for_task), &text_for_task)
        })
        .await
        {
            Ok(result) => result,
            Err(join_err) => {
                self.client
                    .log_message(
                        MessageType::ERROR,
                        format!("LSP background analysis task failed: {join_err}"),
                    )
                    .await;
                (None, None, Vec::new())
            }
        };

        let mut docs = self.documents.write().await;
        match docs.get_mut(uri) {
            Some(existing) => {
                existing.source = text;
                if parsed.is_some() {
                    existing.program = parsed;
                    existing.resolved_program = resolved;
                }
                existing.diagnostics.clone_from(&diagnostics);
            }
            None => {
                docs.insert(
                    uri.clone(),
                    CachedDoc {
                        source: text,
                        program: parsed,
                        resolved_program: resolved,
                        diagnostics: diagnostics.clone(),
                    },
                );
            }
        }

        diagnostics
    }
}

// ── LanguageServer trait impl ───────────────────────────────────

#[tower_lsp::async_trait]
impl LanguageServer for HrLangBackend {
    async fn initialize(&self, _: InitializeParams) -> LspResult<InitializeResult> {
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Options(
                    TextDocumentSyncOptions {
                        open_close: Some(true),
                        change: Some(TextDocumentSyncKind::FULL),
                        save: Some(TextDocumentSyncSaveOptions::Supported(true)),
                        ..TextDocumentSyncOptions::default()
                    },
                )),
                definition_provider: Some(OneOf::Left(true)),
                references_provider: Some(OneOf::Left(true)),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                signature_help_provider: Some(SignatureHelpOptions {
                    trigger_characters: Some(vec![" ".to_string(), "/".to_string()]),
                    retrigger_characters: Some(vec!["/".to_string()]),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                }),
                completion_provider: Some(CompletionOptions {
                    resolve_provider: Some(false),
                    trigger_characters: Some(vec![
                        "'".to_string(),
                        ":".to_string(),
                        " ".to_string(),
                    ]),
                    ..CompletionOptions::default()
                }),
                code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
                document_formatting_provider: Some(OneOf::Left(true)),
                document_symbol_provider: Some(OneOf::Left(true)),
                rename_provider: Some(OneOf::Right(RenameOptions {
                    prepare_provider: Some(true),
                    work_done_progress_options: WorkDoneProgressOptions::default(),
                })),
                ..ServerCapabilities::default()
            },
            server_info: Some(ServerInfo {
                name: SERVER_NAME.to_string(),
                version: Some(env!("CARGO_PKG_VERSION").to_string()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, SERVER_INIT_MESSAGE)
            .await;
    }

    async fn shutdown(&self) -> LspResult<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let uri = params.text_document.uri;
        let diagnostics = self.update_document(&uri, params.text_document.text).await;
        self.client
            .publish_diagnostics(uri, diagnostics, None)
            .await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri;
        if let Some(change) = params.content_changes.into_iter().next_back() {
            let diagnostics = self.update_document(&uri, change.text).await;
            self.client
                .publish_diagnostics(uri, diagnostics, None)
                .await;
        }
    }

    async fn did_save(&self, params: DidSaveTextDocumentParams) {
        let uri = params.text_document.uri;
        let text = match params.text {
            Some(t) => Some(t),
            None => self
                .documents
                .read()
                .await
                .get(&uri)
                .map(|d| d.source.clone()),
        };
        if let Some(src) = text {
            let diagnostics = self.update_document(&uri, src).await;
            self.client
                .publish_diagnostics(uri, diagnostics, None)
                .await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        self.documents.write().await.remove(&uri);
        self.client.publish_diagnostics(uri, Vec::new(), None).await;
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> LspResult<Option<GotoDefinitionResponse>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        let location = goto_definition_location(&uri, &doc.source, doc.program.as_ref(), position);
        Ok(location.map(GotoDefinitionResponse::Scalar))
    }

    async fn references(&self, params: ReferenceParams) -> LspResult<Option<Vec<Location>>> {
        let uri = params.text_document_position.text_document.uri;
        let position = params.text_document_position.position;
        let include_decl = params.context.include_declaration;

        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        Ok(find_references_at(
            &uri,
            &doc.source,
            position,
            include_decl,
        ))
    }

    async fn hover(&self, params: HoverParams) -> LspResult<Option<Hover>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        Ok(hover_at(
            &doc.source,
            doc.program.as_ref(),
            doc.resolved_program.as_ref(),
            position,
        ))
    }

    async fn signature_help(
        &self,
        params: SignatureHelpParams,
    ) -> LspResult<Option<SignatureHelp>> {
        let uri = params.text_document_position_params.text_document.uri;
        let position = params.text_document_position_params.position;

        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        let ast = doc.resolved_program.as_ref().or(doc.program.as_ref());
        Ok(signature_help_at(&doc.source, ast, position))
    }

    async fn completion(&self, params: CompletionParams) -> LspResult<Option<CompletionResponse>> {
        let uri = params.text_document_position.text_document.uri;
        let position = params.text_document_position.position;

        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        let ast = doc.resolved_program.as_ref().or(doc.program.as_ref());
        let items = complete_at(&doc.source, ast, position);
        Ok(Some(CompletionResponse::Array(items)))
    }

    async fn code_action(&self, params: CodeActionParams) -> LspResult<Option<CodeActionResponse>> {
        let uri = params.text_document.uri;
        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        let diags: &[Diagnostic] = if params.context.diagnostics.is_empty() {
            &doc.diagnostics
        } else {
            &params.context.diagnostics
        };
        let actions = code_actions_at(&uri, &doc.source, params.range, diags);
        Ok(Some(actions))
    }

    async fn formatting(
        &self,
        params: DocumentFormattingParams,
    ) -> LspResult<Option<Vec<TextEdit>>> {
        let uri = params.text_document.uri;
        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };
        Ok(format_document(&doc.source))
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> LspResult<Option<DocumentSymbolResponse>> {
        let uri = params.text_document.uri;
        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };
        let Some(program) = doc.program.as_ref() else {
            return Ok(None);
        };
        Ok(Some(DocumentSymbolResponse::Nested(
            document_symbols_with_source(program, &doc.source),
        )))
    }

    async fn prepare_rename(
        &self,
        params: TextDocumentPositionParams,
    ) -> LspResult<Option<PrepareRenameResponse>> {
        let uri = params.text_document.uri;
        let position = params.position;

        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        Ok(
            prepare_rename_at(&doc.source, position).map(|(range, placeholder)| {
                PrepareRenameResponse::RangeWithPlaceholder { range, placeholder }
            }),
        )
    }

    async fn rename(&self, params: RenameParams) -> LspResult<Option<WorkspaceEdit>> {
        let uri = params.text_document_position.text_document.uri;
        let position = params.text_document_position.position;

        let docs = self.documents.read().await;
        let Some(doc) = docs.get(&uri) else {
            return Ok(None);
        };

        let Some(edits) = rename_symbol_in_source(&doc.source, position, &params.new_name) else {
            return Ok(None);
        };

        let mut changes = HashMap::with_capacity(1);
        changes.insert(uri, edits);
        Ok(Some(WorkspaceEdit::new(changes)))
    }
}

// ── Single-Pass Analysis & Diagnostics ──────────────────────────

fn analyze_document_with_uri(
    uri: Option<&Url>,
    source: &str,
) -> (Option<Program>, Option<Program>, Vec<Diagnostic>) {
    let mut diagnostics = Vec::new();

    let tokens = match crate::lexer::tokenize(source) {
        Ok(tokens) => tokens,
        Err(errors) => {
            diagnostics.extend(hr_errors_to_diagnostics_in_source(&errors, source));
            return (None, None, diagnostics);
        }
    };

    let open_program = match crate::parser::parse(tokens) {
        Ok(program) => program,
        Err(errors) => {
            diagnostics.extend(hr_errors_to_diagnostics_in_source(&errors, source));
            return (None, None, diagnostics);
        }
    };

    let (mut program, resolve_errors) =
        resolver_bridge::resolve_program_with_uri(uri, source, &open_program);
    if !resolve_errors.is_empty() {
        diagnostics.extend(hr_errors_to_diagnostics_in_source(&resolve_errors, source));
    }
    crate::middle::desugar_templates_and_normalize_types(&mut program.items);

    if let Err(errors) = crate::types::check(&program) {
        for err in &errors {
            if err
                .span
                .is_none_or(|sp| !resolver_bridge::is_imported_span(sp))
            {
                diagnostics.push(hr_error_to_diagnostic_in_source(err, source));
            }
        }
    }

    if let Err(errors) = crate::consent::check_consent(&program) {
        for err in &errors {
            if err
                .span
                .is_none_or(|sp| !resolver_bridge::is_imported_span(sp))
            {
                diagnostics.push(hr_error_to_diagnostic_in_source(err, source));
            }
        }
    }

    if let Err(errors) = crate::borrow_checker::check_program(&program) {
        for err in &errors {
            if err
                .span
                .is_none_or(|sp| !resolver_bridge::is_imported_span(sp))
            {
                diagnostics.push(hr_error_to_diagnostic_in_source(err, source));
            }
        }
    }

    let lint_diags = crate::linter::lint_resolved(&program);
    for ld in &lint_diags {
        if ld.rule_name == "borrow_checker" || resolver_bridge::is_imported_span(ld.span) {
            continue;
        }
        if ld.rule_name == "dead-import"
            && resolver_bridge::is_resolved_import_used(&open_program, &program, ld.span)
        {
            continue;
        }
        let severity = match ld.severity {
            crate::linter::LintSeverity::Warning => DiagnosticSeverity::WARNING,
            crate::linter::LintSeverity::Error => DiagnosticSeverity::ERROR,
        };
        diagnostics.push(Diagnostic {
            range: span_to_range_in_source(ld.span, source),
            severity: Some(severity),
            source: Some("hr-lang-lint".to_string()),
            message: ld.message.clone(),
            ..Diagnostic::default()
        });
    }

    (Some(open_program), Some(program), diagnostics)
}

/// Runs lexer → parser → type checker → consent checker → linter without external file resolution.
pub fn generate_diagnostics(source: &str) -> Vec<Diagnostic> {
    generate_diagnostics_with_uri(None, source)
}

/// Runs lexer → parser → optional `tax` / `@include` resolution → type checker → consent checker → linter.
pub fn generate_diagnostics_with_uri(uri: Option<&Url>, source: &str) -> Vec<Diagnostic> {
    analyze_document_with_uri(uri, source).2
}

/// Converts a slice of `HrError` into LSP `Diagnostic` objects.
pub fn hr_errors_to_diagnostics(errors: &[HrError]) -> Vec<Diagnostic> {
    hr_errors_to_diagnostics_in_source(errors, "")
}

/// Converts a single `HrError` into an LSP `Diagnostic`.
pub fn hr_error_to_diagnostic(error: &HrError) -> Diagnostic {
    hr_error_to_diagnostic_in_source(error, "")
}

fn hr_errors_to_diagnostics_in_source(errors: &[HrError], source: &str) -> Vec<Diagnostic> {
    errors
        .iter()
        .map(|e| hr_error_to_diagnostic_in_source(e, source))
        .collect()
}

fn hr_error_to_diagnostic_in_source(error: &HrError, source: &str) -> Diagnostic {
    let range = match error.span {
        Some(span) => span_to_range_in_source(span, source),
        None => Range {
            start: Position::new(0, 0),
            end: Position::new(0, 0),
        },
    };

    let source_label = format!("hr-lang-{}", error.kind.label().to_lowercase());
    let mut message = format!("{} {}", error.kind.emoji(), error.message);
    if let Some(ref hint) = error.hint {
        message.push_str(&format!("\n💡 Hint: {hint}"));
    }
    message.push_str(&format!("\n📋 Filed by: {}", error.kind.hr_department()));

    Diagnostic {
        range,
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some(source_label),
        message,
        ..Diagnostic::default()
    }
}

// ── Go-to-definition ────────────────────────────────────────────

fn run_parse_pipeline(source: &str) -> std::result::Result<Program, Vec<HrError>> {
    let tokens = crate::lexer::tokenize(source)?;
    crate::parser::parse(tokens)
}

/// Resolves the definition [`Location`] of the symbol at `position`, searching both the open
/// document and any `tax`-imported or `@include`d `.hr` modules relative to `uri`.
pub fn goto_definition_location(
    uri: &Url,
    source: &str,
    program: Option<&Program>,
    position: Position,
) -> Option<Location> {
    let word = word_at_position(source, position);
    if word.is_empty() {
        return None;
    }

    let parsed_fallback;
    let open_program = match program {
        Some(prog) => prog,
        None => match run_parse_pipeline(source) {
            Ok(prog) => {
                parsed_fallback = prog;
                &parsed_fallback
            }
            Err(_parse_errs) => return None,
        },
    };

    if let Some(span) = find_definition(open_program, &word) {
        return Some(Location {
            uri: uri.clone(),
            range: span_to_range_in_source(span, source),
        });
    }

    let base_dir = resolver_bridge::uri_parent_dir(Some(uri))?;
    resolver_bridge::find_cross_module_definition(&base_dir, source, open_program, &word)
}

/// Finds the definition span of a declared symbol in `program` by name.
pub fn find_definition(program: &Program, name: &str) -> Option<Span> {
    program
        .items
        .iter()
        .find_map(|item| find_definition_in_item(item, name))
}

fn find_definition_in_item(item: &Item, name: &str) -> Option<Span> {
    match item {
        Item::Function(f) if f.name == name => Some(f.span),
        Item::Struct(s) if s.name == name => Some(s.span),
        Item::Enum(e) => {
            if e.name == name {
                return Some(e.span);
            }
            e.variants.iter().find(|v| v.name == name).map(|v| v.span)
        }
        Item::Trait(t) => {
            if t.name == name {
                return Some(t.span);
            }
            t.methods.iter().find(|m| m.name == name).map(|m| m.span)
        }
        Item::TypeAlias {
            name: alias_name,
            span,
            ..
        } if alias_name == name => Some(*span),
        Item::Stan(st) if st.name == name => Some(st.span),
        Item::ExternBlock(eb) => eb
            .declarations
            .iter()
            .find(|d| d.name == name)
            .map(|d| d.span),
        Item::Stmt(Stmt::ConstDecl {
            name: const_name,
            span,
            ..
        }) if const_name == name => Some(*span),
        Item::Impl(imp) => imp.methods.iter().find(|m| m.name == name).map(|m| m.span),
        Item::Module(m) => m
            .items
            .iter()
            .find_map(|sub| find_definition_in_item(sub, name)),
        _ => None,
    }
}

// ── UTF-16 Span & Cursor Helpers ────────────────────────────────

/// Converts an HR-Lang `Span` (1-based) to an LSP `Range` (0-based) without source text.
pub fn span_to_range(span: Span) -> Range {
    span_to_range_in_source(span, "")
}

/// Converts an HR-Lang 1-based UTF-8 byte `Span` into a 0-based UTF-16 LSP `Range`
/// using `source_text` to map UTF-8 byte offsets to UTF-16 code units.
pub fn span_to_range_in_source(span: Span, source_text: &str) -> Range {
    let start_line = span.line.saturating_sub(1);
    let byte_col = span.col.saturating_sub(1);
    let byte_len = span.len.max(1);

    if !source_text.is_empty() {
        if let Some(raw_line) = source_text.split('\n').nth(start_line) {
            let line = match raw_line.strip_suffix('\r') {
                Some(stripped) => stripped,
                None => raw_line,
            };
            let clamped_start = clamp_to_char_boundary(line, byte_col.min(line.len()));
            let start_utf16 = line[..clamped_start].encode_utf16().count() as u32;
            let end_byte_in_line = byte_col.saturating_add(byte_len);

            if end_byte_in_line <= line.len() {
                let mut clamped_end = clamp_to_char_boundary_ceil(line, end_byte_in_line);
                if clamped_end <= clamped_start && clamped_start < line.len() {
                    clamped_end = clamped_start
                        + line[clamped_start..]
                            .chars()
                            .next()
                            .map_or(1, char::len_utf8);
                }
                let end_utf16 = line[..clamped_end]
                    .encode_utf16()
                    .count()
                    .max((start_utf16 as usize).saturating_add(1))
                    as u32;
                return Range {
                    start: Position::new(start_line as u32, start_utf16),
                    end: Position::new(start_line as u32, end_utf16),
                };
            }

            let raw_start = span.start & !ast_spans::IMPORTED_SPAN_FLAG;
            let raw_end = raw_start.saturating_add(byte_len);
            if raw_start <= source_text.len() && raw_end <= source_text.len() {
                let end_pos = rename::byte_offset_to_position(source_text, raw_end);
                return Range {
                    start: Position::new(start_line as u32, start_utf16),
                    end: end_pos,
                };
            }

            let line_utf16_len = line.encode_utf16().count() as u32;
            let end_utf16 = line_utf16_len.max(start_utf16.saturating_add(1));
            return Range {
                start: Position::new(start_line as u32, start_utf16),
                end: Position::new(start_line as u32, end_utf16),
            };
        }
    }

    let sat_u32 = |v: usize| {
        if v > u32::MAX as usize {
            u32::MAX
        } else {
            v as u32
        }
    };
    let start_line_u32 = sat_u32(start_line);
    let start_col = sat_u32(byte_col);
    let end_col = start_col.saturating_add(sat_u32(byte_len));
    Range {
        start: Position::new(start_line_u32, start_col),
        end: Position::new(start_line_u32, end_col),
    }
}

pub(super) fn clamp_to_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

pub(super) fn clamp_to_char_boundary_ceil(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

pub(super) fn word_at_position(source: &str, position: Position) -> String {
    let line_idx = position.line as usize;
    let utf16_col = position.character as usize;

    let Some(line) = source.lines().nth(line_idx) else {
        return String::new();
    };

    let mut utf16_acc = 0usize;
    let mut byte_offset = None;
    for (byte_idx, ch) in line.char_indices() {
        if utf16_acc == utf16_col {
            byte_offset = Some(byte_idx);
            break;
        }
        utf16_acc += ch.len_utf16();
    }
    let Some(col_idx) = byte_offset else {
        return String::new();
    };

    let bytes = line.as_bytes();
    if col_idx >= bytes.len() || !is_ident_char(bytes[col_idx]) {
        return String::new();
    }

    let mut start = col_idx;
    while start > 0 && is_ident_char(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = col_idx;
    while end < bytes.len() && is_ident_char(bytes[end]) {
        end += 1;
    }

    line[start..end].to_string()
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Starts the LSP server on stdin/stdout (`hr-lang lsp`).
pub async fn run_server() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(HrLangBackend::new);
    Server::new(stdin, stdout, socket).serve(service).await;
}
