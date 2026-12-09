import * as vscode from "vscode";

export interface LspPosition {
  readonly line: number;
  readonly character: number;
}

export interface LspRange {
  readonly start: LspPosition;
  readonly end: LspPosition;
}

export interface LspLocation {
  readonly uri: string;
  readonly range: LspRange;
}

export interface LspDiagnostic {
  readonly range: LspRange;
  readonly severity?: number;
  readonly source?: string;
  readonly message: string;
}

export interface PublishDiagnosticsParams {
  readonly uri: string;
  readonly diagnostics: readonly LspDiagnostic[];
}

export interface LogMessageParams {
  readonly type: number;
  readonly message: string;
}

export interface LspMarkupContent {
  readonly kind: string;
  readonly value: string;
}

export interface LspHover {
  readonly contents: LspMarkupContent | string;
  readonly range?: LspRange;
}

export interface LspCompletionItem {
  readonly label: string;
  readonly kind?: number;
  readonly detail?: string;
  readonly documentation?: LspMarkupContent | string;
  readonly insertText?: string;
  readonly insertTextFormat?: number;
  readonly filterText?: string;
}

export interface LspCompletionList {
  readonly isIncomplete: boolean;
  readonly items: readonly LspCompletionItem[];
}

export interface LspParameterInformation {
  readonly label: string | readonly [number, number];
  readonly documentation?: LspMarkupContent | string;
}

export interface LspSignatureInformation {
  readonly label: string;
  readonly documentation?: LspMarkupContent | string;
  readonly parameters?: readonly LspParameterInformation[];
  readonly activeParameter?: number;
}

export interface LspSignatureHelp {
  readonly signatures: readonly LspSignatureInformation[];
  readonly activeSignature?: number;
  readonly activeParameter?: number;
}

export interface LspTextEdit {
  readonly range: LspRange;
  readonly newText: string;
}

export interface LspDocumentSymbol {
  readonly name: string;
  readonly detail?: string;
  readonly kind: number;
  readonly range: LspRange;
  readonly selectionRange: LspRange;
  readonly children?: readonly LspDocumentSymbol[];
}

export interface LspPrepareRenameResult {
  readonly range: LspRange;
  readonly placeholder?: string;
}

export interface LspWorkspaceEdit {
  readonly changes?: Readonly<Record<string, readonly LspTextEdit[]>>;
}

export interface LspCodeAction {
  readonly title: string;
  readonly kind?: string;
  readonly edit?: LspWorkspaceEdit;
  readonly isPreferred?: boolean;
}

export function isObjectRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function toVscodePosition(pos: LspPosition): vscode.Position {
  return new vscode.Position(pos.line, pos.character);
}

export function toVscodeRange(range: LspRange): vscode.Range {
  return new vscode.Range(toVscodePosition(range.start), toVscodePosition(range.end));
}

export function toLspPosition(pos: vscode.Position): LspPosition {
  return { line: pos.line, character: pos.character };
}

export function toLspRange(range: vscode.Range): LspRange {
  return { start: toLspPosition(range.start), end: toLspPosition(range.end) };
}

export function mapDiagnosticSeverity(lspSeverity: number | undefined): vscode.DiagnosticSeverity {
  switch (lspSeverity) {
    case 1:
      return vscode.DiagnosticSeverity.Error;
    case 2:
      return vscode.DiagnosticSeverity.Warning;
    case 3:
      return vscode.DiagnosticSeverity.Information;
    case 4:
      return vscode.DiagnosticSeverity.Hint;
    default:
      return vscode.DiagnosticSeverity.Error;
  }
}

export function toLspDiagnosticSeverity(severity: vscode.DiagnosticSeverity): number {
  switch (severity) {
    case vscode.DiagnosticSeverity.Error:
      return 1;
    case vscode.DiagnosticSeverity.Warning:
      return 2;
    case vscode.DiagnosticSeverity.Information:
      return 3;
    case vscode.DiagnosticSeverity.Hint:
      return 4;
  }
}

export function mapMarkupOrString(
  doc: LspMarkupContent | string | undefined,
): string | vscode.MarkdownString | undefined {
  if (doc === undefined) {
    return undefined;
  }
  if (typeof doc === "string") {
    return doc;
  }
  if (isObjectRecord(doc) && typeof doc.value === "string") {
    return doc.kind === "markdown" ? new vscode.MarkdownString(doc.value) : doc.value;
  }
  return undefined;
}

export function mapCompletionKind(lspKind: number | undefined): vscode.CompletionItemKind {
  if (lspKind === undefined || lspKind < 1 || lspKind > 25) {
    return vscode.CompletionItemKind.Text;
  }
  return (lspKind - 1) as vscode.CompletionItemKind;
}

export function mapSymbolKind(lspKind: number): vscode.SymbolKind {
  if (lspKind < 1 || lspKind > 26) {
    return vscode.SymbolKind.Variable;
  }
  return (lspKind - 1) as vscode.SymbolKind;
}

export function mapDocumentSymbol(sym: LspDocumentSymbol): vscode.DocumentSymbol {
  const node = new vscode.DocumentSymbol(
    sym.name,
    sym.detail ?? "",
    mapSymbolKind(sym.kind),
    toVscodeRange(sym.range),
    toVscodeRange(sym.selectionRange),
  );
  if (sym.children !== undefined) {
    node.children = sym.children.map(mapDocumentSymbol);
  }
  return node;
}

export function mapWorkspaceEdit(wsEdit: LspWorkspaceEdit | undefined): vscode.WorkspaceEdit | null {
  if (wsEdit === undefined || wsEdit.changes === undefined) {
    return null;
  }
  const result = new vscode.WorkspaceEdit();
  for (const [uriStr, edits] of Object.entries(wsEdit.changes)) {
    const mapped = edits.map((e) => new vscode.TextEdit(toVscodeRange(e.range), e.newText));
    result.set(vscode.Uri.parse(uriStr), mapped);
  }
  return result;
}
