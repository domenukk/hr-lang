import { ChildProcessWithoutNullStreams, spawn } from "child_process";
import * as vscode from "vscode";
import {
  isObjectRecord,
  LogMessageParams,
  LspCodeAction,
  LspCompletionItem,
  LspCompletionList,
  LspDiagnostic,
  LspDocumentSymbol,
  LspHover,
  LspLocation,
  LspPrepareRenameResult,
  LspRange,
  LspSignatureHelp,
  LspTextEdit,
  LspWorkspaceEdit,
  mapCompletionKind,
  mapDiagnosticSeverity,
  mapDocumentSymbol,
  mapMarkupOrString,
  mapWorkspaceEdit,
  PublishDiagnosticsParams,
  toLspDiagnosticSeverity,
  toLspPosition,
  toLspRange,
  toVscodeRange,
} from "./lsp_types_map";

const LANGUAGE_ID = "hr";
const CONFIG_SECTION = "hrLang";
const DEFAULT_SERVER_PATH = "hr-lang";
const DEFAULT_SERVER_ARGS: readonly string[] = ["lsp"];
const REQUEST_TIMEOUT_MS = 15000;
const CONTENT_LENGTH_PREFIX = "Content-Length:";
const HEADER_DELIMITER = "\r\n\r\n";
const MAX_HEADER_BYTES = 16 * 1024;
const MAX_CONTENT_LENGTH_BYTES = 32 * 1024 * 1024;
const LSP_INSERT_TEXT_FORMAT_SNIPPET = 2;

const EQUAL_OPERATOR = "=_=";
const NOT_EQUAL_OPERATOR = "!_=";

interface JsonRpcError {
  readonly code: number;
  readonly message: string;
}

interface JsonRpcEnvelope {
  readonly jsonrpc: string;
  readonly id?: number;
  readonly method?: string;
  readonly params?: unknown;
  readonly result?: unknown;
  readonly error?: JsonRpcError;
}

interface PendingRequest {
  readonly resolve: (value: unknown) => void;
  readonly reject: (reason: Error) => void;
  readonly timer: TimerHandle;
}

class HrLangLanguageClient implements vscode.Disposable {
  private proc: ChildProcessWithoutNullStreams | null = null;
  private startingProc: ChildProcessWithoutNullStreams | null = null;
  private rxBuffer: NodeBuffer = Buffer.from("", "utf8");
  private nextRequestId = 1;
  private readyPromise: Promise<boolean> | null = null;
  private readonly pending = new Map<number, PendingRequest>();

  constructor(
    private readonly output: vscode.OutputChannel,
    private readonly diagnostics: vscode.DiagnosticCollection,
  ) {}

  public start(): Promise<boolean> {
    if (this.readyPromise !== null) {
      return this.readyPromise;
    }
    this.readyPromise = this.spawnAndInitialize();
    return this.readyPromise;
  }

  public async stop(): Promise<void> {
    this.readyPromise = null;
    const current = this.proc;
    const starting = this.startingProc;
    this.proc = null;
    this.startingProc = null;
    this.diagnostics.clear();
    this.rejectAllPending("HR-Lang language server stopped");

    if (current !== null) {
      const shutdownId = this.nextRequestId;
      this.nextRequestId += 1;
      try {
        this.writeMessageToProcess(current, {
          jsonrpc: "2.0",
          id: shutdownId,
          method: "shutdown",
        });
        this.writeMessageToProcess(current, {
          jsonrpc: "2.0",
          method: "exit",
        });
      } catch (err: unknown) {
        this.output.appendLine(`Failed sending LSP shutdown frame: ${String(err)}`);
      }
    }

    for (const handle of [current, starting]) {
      if (handle === null) {
        continue;
      }
      this.terminateProcess(handle);
    }
  }

  private terminateProcess(handle: ChildProcessWithoutNullStreams): void {
    try {
      handle.stdin.end();
      if (!handle.killed) {
        handle.kill();
      }
    } catch (err: unknown) {
      this.output.appendLine(`Failed to terminate hr-lang lsp process: ${String(err)}`);
    }
  }

  public async restart(): Promise<boolean> {
    await this.stop();
    return this.start();
  }

  public dispose(): void {
    void this.stop();
  }

  public syncDidOpen(doc: vscode.TextDocument): void {
    if (doc.languageId !== LANGUAGE_ID || this.proc === null) {
      return;
    }
    this.sendNotification("textDocument/didOpen", {
      textDocument: {
        uri: doc.uri.toString(),
        languageId: doc.languageId,
        version: doc.version,
        text: doc.getText(),
      },
    });
  }

  public syncDidChange(doc: vscode.TextDocument): void {
    if (doc.languageId !== LANGUAGE_ID || this.proc === null) {
      return;
    }
    this.sendNotification("textDocument/didChange", {
      textDocument: {
        uri: doc.uri.toString(),
        version: doc.version,
      },
      contentChanges: [{ text: doc.getText() }],
    });
  }

  public syncDidSave(doc: vscode.TextDocument): void {
    if (doc.languageId !== LANGUAGE_ID || this.proc === null) {
      return;
    }
    this.sendNotification("textDocument/didSave", {
      textDocument: { uri: doc.uri.toString() },
    });
  }

  public syncDidClose(doc: vscode.TextDocument): void {
    if (doc.languageId !== LANGUAGE_ID) {
      return;
    }
    this.diagnostics.delete(doc.uri);
    if (this.proc === null) {
      return;
    }
    this.sendNotification("textDocument/didClose", {
      textDocument: { uri: doc.uri.toString() },
    });
  }

  public async requestDefinition(
    doc: vscode.TextDocument,
    pos: vscode.Position,
  ): Promise<vscode.Location | vscode.Location[] | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendRequest("textDocument/definition", {
      textDocument: { uri: doc.uri.toString() },
      position: toLspPosition(pos),
    });
    if (raw === null || raw === undefined) {
      return null;
    }
    if (Array.isArray(raw)) {
      const locs: vscode.Location[] = [];
      for (const entry of raw) {
        const parsed = this.parseLocation(entry);
        if (parsed !== null) {
          locs.push(parsed);
        }
      }
      return locs;
    }
    return this.parseLocation(raw);
  }

  public async requestReferences(
    doc: vscode.TextDocument,
    pos: vscode.Position,
    context: vscode.ReferenceContext,
  ): Promise<vscode.Location[] | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendRequest("textDocument/references", {
      textDocument: { uri: doc.uri.toString() },
      position: toLspPosition(pos),
      context: { includeDeclaration: context.includeDeclaration },
    });
    if (!Array.isArray(raw)) {
      return null;
    }
    const locs: vscode.Location[] = [];
    for (const entry of raw) {
      const parsed = this.parseLocation(entry);
      if (parsed !== null) {
        locs.push(parsed);
      }
    }
    return locs;
  }

  public async requestHover(
    doc: vscode.TextDocument,
    pos: vscode.Position,
  ): Promise<vscode.Hover | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendPassiveRequest("textDocument/hover", {
      textDocument: { uri: doc.uri.toString() },
      position: toLspPosition(pos),
    });
    if (!isObjectRecord(raw)) {
      return null;
    }
    const hover = raw as unknown as LspHover;
    const text =
      typeof hover.contents === "string"
        ? hover.contents
        : isObjectRecord(hover.contents) && typeof hover.contents.value === "string"
          ? hover.contents.value
          : null;
    if (text === null) {
      return null;
    }
    const md = new vscode.MarkdownString(text);
    const range = hover.range !== undefined ? toVscodeRange(hover.range) : undefined;
    return new vscode.Hover(md, range);
  }

  public async requestSignatureHelp(
    doc: vscode.TextDocument,
    pos: vscode.Position,
  ): Promise<vscode.SignatureHelp | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendPassiveRequest("textDocument/signatureHelp", {
      textDocument: { uri: doc.uri.toString() },
      position: toLspPosition(pos),
    });
    if (!isObjectRecord(raw) || !Array.isArray(raw.signatures)) {
      return null;
    }
    const sigHelp = raw as unknown as LspSignatureHelp;
    const result = new vscode.SignatureHelp();
    result.activeSignature = sigHelp.activeSignature ?? 0;
    result.activeParameter = sigHelp.activeParameter ?? 0;
    result.signatures = sigHelp.signatures.map((sig) => {
      const item = new vscode.SignatureInformation(
        sig.label,
        mapMarkupOrString(sig.documentation),
      );
      item.parameters = (sig.parameters ?? []).map((param) => {
        const label: string | [number, number] =
          typeof param.label === "string" ? param.label : [param.label[0], param.label[1]];
        return new vscode.ParameterInformation(label, mapMarkupOrString(param.documentation));
      });
      if (sig.activeParameter !== undefined) {
        item.activeParameter = sig.activeParameter;
      }
      return item;
    });
    return result;
  }

  public async requestCompletions(
    doc: vscode.TextDocument,
    pos: vscode.Position,
  ): Promise<vscode.CompletionItem[] | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendPassiveRequest("textDocument/completion", {
      textDocument: { uri: doc.uri.toString() },
      position: toLspPosition(pos),
    });
    if (raw === null || raw === undefined) {
      return null;
    }
    const list: readonly LspCompletionItem[] = Array.isArray(raw)
      ? (raw as readonly LspCompletionItem[])
      : isObjectRecord(raw) && Array.isArray((raw as unknown as LspCompletionList).items)
        ? (raw as unknown as LspCompletionList).items
        : [];

    return list.map((entry) => {
      const item = new vscode.CompletionItem(entry.label, mapCompletionKind(entry.kind));
      if (entry.detail !== undefined) {
        item.detail = entry.detail;
      }
      const docContent = mapMarkupOrString(entry.documentation);
      if (docContent !== undefined) {
        item.documentation = docContent;
      }
      if (entry.insertText !== undefined) {
        item.insertText =
          entry.insertTextFormat === LSP_INSERT_TEXT_FORMAT_SNIPPET
            ? new vscode.SnippetString(entry.insertText)
            : entry.insertText;
      }
      if (entry.filterText !== undefined) {
        item.filterText = entry.filterText;
      }
      return item;
    });
  }

  public async requestCodeActions(
    doc: vscode.TextDocument,
    range: vscode.Range,
    context: vscode.CodeActionContext,
  ): Promise<vscode.CodeAction[] | null> {
    if (!(await this.start())) {
      return null;
    }
    const lspDiags: LspDiagnostic[] = context.diagnostics.map((d) => ({
      range: toLspRange(d.range),
      severity: toLspDiagnosticSeverity(d.severity),
      source: d.source,
      message: d.message,
    }));
    const raw = await this.sendRequest("textDocument/codeAction", {
      textDocument: { uri: doc.uri.toString() },
      range: toLspRange(range),
      context: { diagnostics: lspDiags },
    });
    if (!Array.isArray(raw)) {
      return null;
    }
    const actions: vscode.CodeAction[] = [];
    for (const entry of raw) {
      if (!isObjectRecord(entry) || typeof entry.title !== "string") {
        continue;
      }
      const ca = entry as unknown as LspCodeAction;
      const action = new vscode.CodeAction(ca.title, vscode.CodeActionKind.QuickFix);
      const edit = mapWorkspaceEdit(ca.edit);
      if (edit !== null) {
        action.edit = edit;
      }
      if (ca.isPreferred !== undefined) {
        action.isPreferred = ca.isPreferred;
      }
      actions.push(action);
    }
    return actions;
  }

  public async requestFormatting(
    doc: vscode.TextDocument,
    options: vscode.FormattingOptions,
  ): Promise<vscode.TextEdit[] | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendRequest("textDocument/formatting", {
      textDocument: { uri: doc.uri.toString() },
      options: {
        tabSize: options.tabSize,
        insertSpaces: options.insertSpaces,
      },
    });
    if (!Array.isArray(raw)) {
      return null;
    }
    return (raw as readonly LspTextEdit[]).map(
      (edit) => new vscode.TextEdit(toVscodeRange(edit.range), edit.newText),
    );
  }

  public async requestDocumentSymbols(
    doc: vscode.TextDocument,
  ): Promise<vscode.DocumentSymbol[] | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendPassiveRequest("textDocument/documentSymbol", {
      textDocument: { uri: doc.uri.toString() },
    });
    if (!Array.isArray(raw)) {
      return null;
    }
    return (raw as readonly LspDocumentSymbol[]).map(mapDocumentSymbol);
  }

  public async requestPrepareRename(
    doc: vscode.TextDocument,
    pos: vscode.Position,
  ): Promise<{ range: vscode.Range; placeholder: string } | vscode.Range | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendRequest("textDocument/prepareRename", {
      textDocument: { uri: doc.uri.toString() },
      position: toLspPosition(pos),
    });
    if (!isObjectRecord(raw)) {
      return null;
    }
    if ("range" in raw && isObjectRecord(raw.range)) {
      const prep = raw as unknown as LspPrepareRenameResult;
      return {
        range: toVscodeRange(prep.range),
        placeholder: prep.placeholder ?? "",
      };
    }
    if ("start" in raw && "end" in raw) {
      return toVscodeRange(raw as unknown as LspRange);
    }
    return null;
  }

  public async requestRename(
    doc: vscode.TextDocument,
    pos: vscode.Position,
    newName: string,
  ): Promise<vscode.WorkspaceEdit | null> {
    if (!(await this.start())) {
      return null;
    }
    const raw = await this.sendRequest("textDocument/rename", {
      textDocument: { uri: doc.uri.toString() },
      position: toLspPosition(pos),
      newName,
    });
    if (!isObjectRecord(raw)) {
      return null;
    }
    return mapWorkspaceEdit(raw as unknown as LspWorkspaceEdit);
  }

  private parseLocation(raw: unknown): vscode.Location | null {
    if (!isObjectRecord(raw) || typeof raw.uri !== "string" || !isObjectRecord(raw.range)) {
      return null;
    }
    const loc = raw as unknown as LspLocation;
    return new vscode.Location(vscode.Uri.parse(loc.uri), toVscodeRange(loc.range));
  }

  private async spawnAndInitialize(): Promise<boolean> {
    if (!vscode.workspace.isTrusted) {
      this.output.appendLine(
        "Workspace is untrusted; refusing to spawn HR-Lang LSP server process.",
      );
      this.readyPromise = null;
      return false;
    }
    const cfg = vscode.workspace.getConfiguration(CONFIG_SECTION);
    const serverPath = cfg.get<string>("serverPath", DEFAULT_SERVER_PATH);
    const serverArgs = cfg.get<readonly string[]>("args", DEFAULT_SERVER_ARGS);
    const rootFolder = vscode.workspace.workspaceFolders?.[0];
    const rootUri = rootFolder !== undefined ? rootFolder.uri.toString() : null;

    this.output.appendLine(`Starting HR-Lang LSP: ${serverPath} ${serverArgs.join(" ")}`);

    let child: ChildProcessWithoutNullStreams;
    try {
      child = spawn(serverPath, serverArgs, {
        stdio: ["pipe", "pipe", "pipe"],
        cwd: rootFolder?.uri.fsPath,
      });
    } catch (err: unknown) {
      this.output.appendLine(`Failed to spawn '${serverPath}': ${String(err)}`);
      this.readyPromise = null;
      return false;
    }

    this.startingProc = child;
    this.rxBuffer = Buffer.from("", "utf8");

    child.stdout.on("data", (chunk: NodeBuffer) => {
      if (this.startingProc !== child && this.proc !== child) {
        return;
      }
      this.handleStdoutChunk(chunk);
    });
    child.stderr.on("data", (chunk: NodeBuffer) => {
      const text = chunk.toString("utf8").trimEnd();
      if (text.length > 0) {
        this.output.appendLine(text);
      }
    });
    child.on("error", (err: Error) => {
      this.output.appendLine(`HR-Lang LSP process error: ${err.message}`);
      const isActiveChild = this.proc === child || this.startingProc === child;
      if (this.startingProc === child) {
        this.startingProc = null;
      }
      if (this.proc === child) {
        this.proc = null;
      }
      if (isActiveChild) {
        this.readyPromise = null;
        this.rejectAllPending(err.message);
      }
    });
    child.on("exit", (code: number | null, signal: string | null) => {
      this.output.appendLine(
        `HR-Lang LSP exited (code=${String(code)}, signal=${String(signal)})`,
      );
      const isActiveChild = this.proc === child || this.startingProc === child;
      if (this.startingProc === child) {
        this.startingProc = null;
      }
      if (this.proc === child) {
        this.proc = null;
      }
      if (isActiveChild) {
        this.readyPromise = null;
        this.rejectAllPending("HR-Lang LSP process exited");
      }
    });

    try {
      await this.sendRequestOnProcess(child, "initialize", {
        processId: process.pid,
        rootUri,
        capabilities: {
          textDocument: {
            synchronization: { didSave: true },
            completion: {
              completionItem: {
                snippetSupport: true,
                documentationFormat: ["markdown", "plaintext"],
              },
            },
            hover: { contentFormat: ["markdown", "plaintext"] },
            signatureHelp: {
              signatureInformation: { documentationFormat: ["markdown", "plaintext"] },
            },
            definition: {},
            references: {},
            codeAction: {},
            formatting: {},
            documentSymbol: { hierarchicalDocumentSymbolSupport: true },
            rename: { prepareSupport: true },
            publishDiagnostics: {},
          },
        },
      });

      if (this.startingProc !== child) {
        this.terminateProcess(child);
        return false;
      }

      this.writeMessageToProcess(child, {
        jsonrpc: "2.0",
        method: "initialized",
        params: {},
      });

      // Only expose `this.proc` after `initialize` + `initialized` complete so
      // `didOpen`/`didChange`/`didSave` notifications never fire prematurely.
      this.proc = child;
      this.startingProc = null;

      for (const doc of vscode.workspace.textDocuments) {
        this.syncDidOpen(doc);
      }
      return true;
    } catch (err: unknown) {
      this.output.appendLine(`HR-Lang LSP initialization failed: ${String(err)}`);
      const isActiveChild = this.proc === child || this.startingProc === child;
      if (this.startingProc === child) {
        this.startingProc = null;
      }
      if (this.proc === child) {
        this.proc = null;
      }
      if (isActiveChild) {
        this.readyPromise = null;
      }
      this.terminateProcess(child);
      return false;
    }
  }

  private async sendPassiveRequest(method: string, params: unknown): Promise<unknown> {
    try {
      return await this.sendRequest(method, params);
    } catch (err: unknown) {
      this.output.appendLine(`HR-Lang LSP '${method}' failed: ${String(err)}`);
      return null;
    }
  }

  private sendNotification(method: string, params: unknown): void {
    if (this.proc === null) {
      return;
    }
    this.writeMessageToProcess(this.proc, {
      jsonrpc: "2.0",
      method,
      params,
    });
  }

  private sendRequest(method: string, params: unknown): Promise<unknown> {
    if (this.proc === null) {
      return Promise.reject(new Error("HR-Lang LSP server is not running"));
    }
    return this.sendRequestOnProcess(this.proc, method, params);
  }

  private sendRequestOnProcess(
    targetProc: ChildProcessWithoutNullStreams,
    method: string,
    params: unknown,
  ): Promise<unknown> {
    const id = this.nextRequestId;
    this.nextRequestId += 1;

    return new Promise<unknown>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`LSP request '${method}' timed out`));
      }, REQUEST_TIMEOUT_MS);

      this.pending.set(id, { resolve, reject, timer });
      this.writeMessageToProcess(targetProc, {
        jsonrpc: "2.0",
        id,
        method,
        params,
      });
    });
  }

  private writeMessageToProcess(
    targetProc: ChildProcessWithoutNullStreams,
    payload: JsonRpcEnvelope,
  ): void {
    const json = JSON.stringify(payload);
    const byteLength = Buffer.byteLength(json, "utf8");
    const frame = `${CONTENT_LENGTH_PREFIX} ${byteLength}${HEADER_DELIMITER}${json}`;
    targetProc.stdin.write(frame, (err?: Error | null) => {
      if (err !== undefined && err !== null) {
        this.output.appendLine(`Failed writing LSP frame: ${err.message}`);
      }
    });
  }

  private handleStdoutChunk(chunk: NodeBuffer): void {
    this.rxBuffer = Buffer.concat([this.rxBuffer, chunk]);

    while (true) {
      const headerEnd = this.rxBuffer.indexOf(HEADER_DELIMITER, 0, "utf8");
      if (headerEnd < 0) {
        if (this.rxBuffer.length > MAX_HEADER_BYTES) {
          this.output.appendLine(
            `Dropping oversized unframed LSP header buffer (${this.rxBuffer.length} bytes)`,
          );
          this.rxBuffer = Buffer.from("", "utf8");
        }
        return;
      }

      const headerText = this.rxBuffer.subarray(0, headerEnd).toString("utf8");
      const contentLength = this.parseContentLength(headerText);
      if (contentLength === null) {
        this.output.appendLine(`Malformed or oversized LSP header: ${headerText}`);
        this.rxBuffer = this.rxBuffer.subarray(headerEnd + HEADER_DELIMITER.length);
        continue;
      }

      const bodyStart = headerEnd + HEADER_DELIMITER.length;
      const frameEnd = bodyStart + contentLength;
      if (this.rxBuffer.length < frameEnd) {
        return;
      }

      const bodyJson = this.rxBuffer.subarray(bodyStart, frameEnd).toString("utf8");
      this.rxBuffer = this.rxBuffer.subarray(frameEnd);

      try {
        const parsed: unknown = JSON.parse(bodyJson);
        if (isObjectRecord(parsed)) {
          this.dispatchEnvelope(parsed as unknown as JsonRpcEnvelope);
        }
      } catch (err: unknown) {
        this.output.appendLine(`Failed to parse LSP JSON frame: ${String(err)}`);
      }
    }
  }

  private parseContentLength(headerText: string): number | null {
    for (const rawLine of headerText.split("\r\n")) {
      if (rawLine.toLowerCase().startsWith(CONTENT_LENGTH_PREFIX.toLowerCase())) {
        const numText = rawLine.slice(CONTENT_LENGTH_PREFIX.length).trim();
        if (!/^[0-9]+$/.test(numText)) {
          return null;
        }
        const parsed = Number.parseInt(numText, 10);
        if (Number.isSafeInteger(parsed) && parsed >= 0 && parsed <= MAX_CONTENT_LENGTH_BYTES) {
          return parsed;
        }
        return null;
      }
    }
    return null;
  }

  private dispatchEnvelope(envelope: JsonRpcEnvelope): void {
    if (typeof envelope.id === "number" && envelope.method === undefined) {
      const waiter = this.pending.get(envelope.id);
      if (waiter === undefined) {
        return;
      }
      this.pending.delete(envelope.id);
      clearTimeout(waiter.timer);
      if (envelope.error !== undefined) {
        waiter.reject(new Error(`${envelope.error.message} (${envelope.error.code})`));
      } else {
        waiter.resolve(envelope.result ?? null);
      }
      return;
    }

    if (envelope.method === "textDocument/publishDiagnostics" && isObjectRecord(envelope.params)) {
      const diagParams = envelope.params as unknown as PublishDiagnosticsParams;
      const mapped = diagParams.diagnostics.map((d) => {
        const diag = new vscode.Diagnostic(
          toVscodeRange(d.range),
          d.message,
          mapDiagnosticSeverity(d.severity),
        );
        diag.source = d.source;
        return diag;
      });
      this.diagnostics.set(vscode.Uri.parse(diagParams.uri), mapped);
      return;
    }

    if (envelope.method === "window/logMessage" && isObjectRecord(envelope.params)) {
      const logParams = envelope.params as unknown as LogMessageParams;
      this.output.appendLine(logParams.message);
    }
  }

  private rejectAllPending(reason: string): void {
    for (const [, waiter] of this.pending) {
      clearTimeout(waiter.timer);
      waiter.reject(new Error(reason));
    }
    this.pending.clear();
  }
}

async function insertOperatorInActiveEditor(operatorText: string): Promise<void> {
  const editor = vscode.window.activeTextEditor;
  if (editor === undefined) {
    return;
  }
  await editor.edit((editBuilder) => {
    for (const selection of editor.selections) {
      editBuilder.replace(selection, operatorText);
    }
  });
}

let activeClient: HrLangLanguageClient | null = null;

export function activate(context: vscode.ExtensionContext): void {
  const output = vscode.window.createOutputChannel("HR-Lang Language Server");
  const diagnostics = vscode.languages.createDiagnosticCollection(LANGUAGE_ID);
  const client = new HrLangLanguageClient(output, diagnostics);
  activeClient = client;

  const selector: vscode.DocumentSelector = { language: LANGUAGE_ID };

  context.subscriptions.push(
    output,
    diagnostics,
    client,
    vscode.commands.registerCommand("hrLang.insertEqual", async () => {
      await insertOperatorInActiveEditor(EQUAL_OPERATOR);
    }),
    vscode.commands.registerCommand("hrLang.insertNotEqual", async () => {
      await insertOperatorInActiveEditor(NOT_EQUAL_OPERATOR);
    }),
    vscode.commands.registerCommand("hrLang.restartServer", async () => {
      const ok = await client.restart();
      if (ok) {
        await vscode.window.showInformationMessage("HR-Lang Language Server restarted.");
      } else {
        await vscode.window.showErrorMessage(
          "Failed to start HR-Lang Language Server. Check hrLang.serverPath in settings.",
        );
      }
    }),
    vscode.workspace.onDidOpenTextDocument((doc) => {
      client.syncDidOpen(doc);
    }),
    vscode.workspace.onDidChangeTextDocument((event) => {
      client.syncDidChange(event.document);
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      client.syncDidSave(doc);
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      client.syncDidClose(doc);
    }),
    vscode.workspace.onDidChangeConfiguration((event) => {
      if (event.affectsConfiguration(CONFIG_SECTION)) {
        void client.restart();
      }
    }),
    vscode.workspace.onDidGrantWorkspaceTrust(() => {
      void client.start();
    }),
    vscode.languages.registerDefinitionProvider(selector, {
      provideDefinition: (doc, pos) => client.requestDefinition(doc, pos),
    }),
    vscode.languages.registerReferenceProvider(selector, {
      provideReferences: (doc, pos, ctx) => client.requestReferences(doc, pos, ctx),
    }),
    vscode.languages.registerHoverProvider(selector, {
      provideHover: (doc, pos) => client.requestHover(doc, pos),
    }),
    vscode.languages.registerSignatureHelpProvider(
      selector,
      {
        provideSignatureHelp: (doc, pos) => client.requestSignatureHelp(doc, pos),
      },
      " ",
      "/",
    ),
    vscode.languages.registerCompletionItemProvider(
      selector,
      {
        provideCompletionItems: (doc, pos) => client.requestCompletions(doc, pos),
      },
      "'",
      ":",
      " ",
    ),
    vscode.languages.registerCodeActionsProvider(selector, {
      provideCodeActions: (doc, range, ctx) => client.requestCodeActions(doc, range, ctx),
    }),
    vscode.languages.registerDocumentFormattingEditProvider(selector, {
      provideDocumentFormattingEdits: (doc, options) => client.requestFormatting(doc, options),
    }),
    vscode.languages.registerDocumentSymbolProvider(selector, {
      provideDocumentSymbols: (doc) => client.requestDocumentSymbols(doc),
    }),
    vscode.languages.registerRenameProvider(selector, {
      prepareRename: (doc, pos) => client.requestPrepareRename(doc, pos),
      provideRenameEdits: (doc, pos, newName) => client.requestRename(doc, pos, newName),
    }),
  );

  void client.start();
}

export async function deactivate(): Promise<void> {
  if (activeClient !== null) {
    await activeClient.stop();
    activeClient = null;
  }
}
