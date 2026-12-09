declare interface NodeBuffer {
  readonly length: number;
  indexOf(value: string, byteOffset?: number, encoding?: "utf8"): number;
  subarray(start?: number, end?: number): NodeBuffer;
  toString(encoding?: "utf8", start?: number, end?: number): string;
}

declare interface NodeBufferConstructor {
  from(input: string, encoding?: "utf8"): NodeBuffer;
  concat(list: readonly NodeBuffer[], totalLength?: number): NodeBuffer;
  byteLength(input: string, encoding?: "utf8"): number;
}

declare const Buffer: NodeBufferConstructor;

declare interface NodeProcess {
  readonly pid: number;
}

declare const process: NodeProcess;

declare type TimerHandle = { readonly __timerBrand: unique symbol };
declare function setTimeout(callback: () => void, ms: number): TimerHandle;
declare function clearTimeout(handle: TimerHandle): void;

declare module "child_process" {
  export interface WritablePipe {
    write(chunk: string | NodeBuffer, callback?: (err?: Error | null) => void): boolean;
    end(): void;
  }

  export interface ReadablePipe {
    on(event: "data", listener: (chunk: NodeBuffer) => void): this;
    on(event: "error", listener: (err: Error) => void): this;
  }

  export interface ChildProcessWithoutNullStreams {
    readonly stdin: WritablePipe;
    readonly stdout: ReadablePipe;
    readonly stderr: ReadablePipe;
    readonly killed: boolean;
    on(event: "error", listener: (err: Error) => void): this;
    on(event: "exit", listener: (code: number | null, signal: string | null) => void): this;
    kill(signal?: string): boolean;
  }

  export interface SpawnOptionsWithoutStdio {
    readonly stdio?: readonly ["pipe", "pipe", "pipe"];
    readonly cwd?: string;
  }

  export function spawn(
    command: string,
    args: readonly string[],
    options?: SpawnOptionsWithoutStdio,
  ): ChildProcessWithoutNullStreams;
}

declare module "vscode" {
  export interface Disposable {
    dispose(): void;
  }

  export class Uri {
    readonly scheme: string;
    readonly fsPath: string;
    static parse(value: string, strict?: boolean): Uri;
    static file(path: string): Uri;
    toString(skipEncoding?: boolean): string;
  }

  export class Position {
    readonly line: number;
    readonly character: number;
    constructor(line: number, character: number);
  }

  export class Range {
    readonly start: Position;
    readonly end: Position;
    constructor(start: Position, end: Position);
    constructor(startLine: number, startCharacter: number, endLine: number, endCharacter: number);
  }

  export class Selection extends Range {
    readonly anchor: Position;
    readonly active: Position;
    readonly isEmpty: boolean;
    constructor(anchor: Position, active: Position);
  }

  export class Location {
    readonly uri: Uri;
    readonly range: Range;
    constructor(uri: Uri, rangeOrPosition: Range | Position);
  }

  export class TextEdit {
    readonly range: Range;
    readonly newText: string;
    constructor(range: Range, newText: string);
    static replace(range: Range, newText: string): TextEdit;
  }

  export class WorkspaceEdit {
    set(uri: Uri, edits: readonly TextEdit[]): void;
  }

  export enum DiagnosticSeverity {
    Error = 0,
    Warning = 1,
    Information = 2,
    Hint = 3,
  }

  export class Diagnostic {
    range: Range;
    message: string;
    severity: DiagnosticSeverity;
    source?: string;
    constructor(range: Range, message: string, severity?: DiagnosticSeverity);
  }

  export interface DiagnosticCollection extends Disposable {
    set(uri: Uri, diagnostics: readonly Diagnostic[] | undefined): void;
    delete(uri: Uri): void;
    clear(): void;
  }

  export class MarkdownString {
    value: string;
    isTrusted?: boolean;
    constructor(value?: string);
  }

  export class SnippetString {
    value: string;
    constructor(value?: string);
  }

  export class Hover {
    readonly contents: MarkdownString[];
    readonly range?: Range;
    constructor(contents: MarkdownString | MarkdownString[], range?: Range);
  }

  export enum CompletionItemKind {
    Text = 0,
    Method = 1,
    Function = 2,
    Constructor = 3,
    Field = 4,
    Variable = 5,
    Class = 6,
    Interface = 7,
    Module = 8,
    Property = 9,
    Unit = 10,
    Value = 11,
    Enum = 12,
    Keyword = 13,
    Snippet = 14,
    Color = 15,
    File = 16,
    Reference = 17,
    Folder = 18,
    EnumMember = 19,
    Constant = 20,
    Struct = 21,
    Event = 22,
    Operator = 23,
    TypeParameter = 24,
  }

  export class CompletionItem {
    label: string;
    kind?: CompletionItemKind;
    detail?: string;
    documentation?: string | MarkdownString;
    insertText?: string | SnippetString;
    filterText?: string;
    constructor(label: string, kind?: CompletionItemKind);
  }

  export class ParameterInformation {
    label: string | [number, number];
    documentation?: string | MarkdownString;
    constructor(label: string | [number, number], documentation?: string | MarkdownString);
  }

  export class SignatureInformation {
    label: string;
    documentation?: string | MarkdownString;
    parameters: ParameterInformation[];
    activeParameter?: number;
    constructor(label: string, documentation?: string | MarkdownString);
  }

  export class SignatureHelp {
    signatures: SignatureInformation[];
    activeSignature: number;
    activeParameter: number;
  }

  export class CodeActionKind {
    static readonly QuickFix: CodeActionKind;
    readonly value: string;
    private constructor(value: string);
  }

  export class CodeAction {
    title: string;
    kind?: CodeActionKind;
    diagnostics?: Diagnostic[];
    edit?: WorkspaceEdit;
    isPreferred?: boolean;
    constructor(title: string, kind?: CodeActionKind);
  }

  export enum SymbolKind {
    File = 0,
    Module = 1,
    Namespace = 2,
    Package = 3,
    Class = 4,
    Method = 5,
    Property = 6,
    Field = 7,
    Constructor = 8,
    Enum = 9,
    Interface = 10,
    Function = 11,
    Variable = 12,
    Constant = 13,
    String = 14,
    Number = 15,
    Boolean = 16,
    Array = 17,
    Object = 18,
    Key = 19,
    Null = 20,
    EnumMember = 21,
    Struct = 22,
    Event = 23,
    Operator = 24,
    TypeParameter = 25,
  }

  export class DocumentSymbol {
    name: string;
    detail: string;
    kind: SymbolKind;
    range: Range;
    selectionRange: Range;
    children: DocumentSymbol[];
    constructor(
      name: string,
      detail: string,
      kind: SymbolKind,
      range: Range,
      selectionRange: Range,
    );
  }

  export interface CancellationToken {
    readonly isCancellationRequested: boolean;
  }

  export interface FormattingOptions {
    readonly tabSize: number;
    readonly insertSpaces: boolean;
  }

  export interface TextDocument {
    readonly uri: Uri;
    readonly languageId: string;
    readonly version: number;
    getText(range?: Range): string;
  }

  export interface TextDocumentChangeEvent {
    readonly document: TextDocument;
  }

  export interface ConfigurationChangeEvent {
    affectsConfiguration(section: string): boolean;
  }

  export interface WorkspaceConfiguration {
    get<T>(section: string, defaultValue: T): T;
  }

  export interface WorkspaceFolder {
    readonly uri: Uri;
    readonly name: string;
  }

  export interface TextEditorEdit {
    replace(location: Position | Range | Selection, value: string): void;
  }

  export interface TextEditor {
    readonly document: TextDocument;
    readonly selections: readonly Selection[];
    edit(callback: (editBuilder: TextEditorEdit) => void): Promise<boolean>;
  }

  export interface OutputChannel extends Disposable {
    appendLine(value: string): void;
    show(preserveFocus?: boolean): void;
  }

  export interface DocumentSelector {
    readonly language: string;
    readonly scheme?: string;
  }

  export interface DefinitionProvider {
    provideDefinition(
      document: TextDocument,
      position: Position,
      token: CancellationToken,
    ): Promise<Location | Location[] | null>;
  }

  export interface HoverProvider {
    provideHover(
      document: TextDocument,
      position: Position,
      token: CancellationToken,
    ): Promise<Hover | null>;
  }

  export interface CompletionItemProvider {
    provideCompletionItems(
      document: TextDocument,
      position: Position,
      token: CancellationToken,
    ): Promise<CompletionItem[] | null>;
  }

  export interface DocumentFormattingEditProvider {
    provideDocumentFormattingEdits(
      document: TextDocument,
      options: FormattingOptions,
      token: CancellationToken,
    ): Promise<TextEdit[] | null>;
  }

  export interface DocumentSymbolProvider {
    provideDocumentSymbols(
      document: TextDocument,
      token: CancellationToken,
    ): Promise<DocumentSymbol[] | null>;
  }

  export interface RenameProvider {
    prepareRename?(
      document: TextDocument,
      position: Position,
      token: CancellationToken,
    ): Promise<{ range: Range; placeholder: string } | Range | null>;
    provideRenameEdits(
      document: TextDocument,
      position: Position,
      newName: string,
      token: CancellationToken,
    ): Promise<WorkspaceEdit | null>;
  }

  export interface ReferenceContext {
    readonly includeDeclaration: boolean;
  }

  export interface ReferenceProvider {
    provideReferences(
      document: TextDocument,
      position: Position,
      context: ReferenceContext,
      token: CancellationToken,
    ): Promise<Location[] | null>;
  }

  export interface SignatureHelpProvider {
    provideSignatureHelp(
      document: TextDocument,
      position: Position,
      token: CancellationToken,
    ): Promise<SignatureHelp | null>;
  }

  export interface CodeActionContext {
    readonly diagnostics: readonly Diagnostic[];
  }

  export interface CodeActionProvider {
    provideCodeActions(
      document: TextDocument,
      range: Range | Selection,
      context: CodeActionContext,
      token: CancellationToken,
    ): Promise<CodeAction[] | null>;
  }

  export interface ExtensionContext {
    readonly subscriptions: Disposable[];
  }

  export namespace workspace {
    export const isTrusted: boolean;
    export const textDocuments: readonly TextDocument[];
    export const workspaceFolders: readonly WorkspaceFolder[] | undefined;
    export function getConfiguration(section?: string): WorkspaceConfiguration;
    export function onDidGrantWorkspaceTrust(listener: () => void): Disposable;
    export function onDidOpenTextDocument(
      listener: (doc: TextDocument) => void,
    ): Disposable;
    export function onDidChangeTextDocument(
      listener: (event: TextDocumentChangeEvent) => void,
    ): Disposable;
    export function onDidSaveTextDocument(
      listener: (doc: TextDocument) => void,
    ): Disposable;
    export function onDidCloseTextDocument(
      listener: (doc: TextDocument) => void,
    ): Disposable;
    export function onDidChangeConfiguration(
      listener: (event: ConfigurationChangeEvent) => void,
    ): Disposable;
  }

  export namespace window {
    export const activeTextEditor: TextEditor | undefined;
    export function createOutputChannel(name: string): OutputChannel;
    export function showInformationMessage(message: string): Promise<string | undefined>;
    export function showErrorMessage(message: string): Promise<string | undefined>;
  }

  export namespace commands {
    export function registerCommand(
      command: string,
      callback: () => void | Promise<void>,
    ): Disposable;
  }

  export namespace languages {
    export function createDiagnosticCollection(name?: string): DiagnosticCollection;
    export function registerDefinitionProvider(
      selector: DocumentSelector,
      provider: DefinitionProvider,
    ): Disposable;
    export function registerHoverProvider(
      selector: DocumentSelector,
      provider: HoverProvider,
    ): Disposable;
    export function registerCompletionItemProvider(
      selector: DocumentSelector,
      provider: CompletionItemProvider,
      ...triggerCharacters: string[]
    ): Disposable;
    export function registerDocumentFormattingEditProvider(
      selector: DocumentSelector,
      provider: DocumentFormattingEditProvider,
    ): Disposable;
    export function registerDocumentSymbolProvider(
      selector: DocumentSelector,
      provider: DocumentSymbolProvider,
    ): Disposable;
    export function registerRenameProvider(
      selector: DocumentSelector,
      provider: RenameProvider,
    ): Disposable;
    export function registerReferenceProvider(
      selector: DocumentSelector,
      provider: ReferenceProvider,
    ): Disposable;
    export function registerSignatureHelpProvider(
      selector: DocumentSelector,
      provider: SignatureHelpProvider,
      ...triggerCharacters: string[]
    ): Disposable;
    export function registerCodeActionsProvider(
      selector: DocumentSelector,
      provider: CodeActionProvider,
    ): Disposable;
  }
}
