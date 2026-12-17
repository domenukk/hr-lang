// Strict TypeScript controller for the live hr_frontend.wasm playground
// (with bounded, cancellable Web Worker execution), HR-OS bare-metal
// screenshot switcher, and quickstart install tabs.

import {
  EXAMPLES,
  INSTALL_SNIPPETS,
  MASCOT_NOTES_SRC,
  MASCOT_WRITEUP_SRC,
  OP_EQ,
  OP_NEQ,
  OS_FEATURED_SLIDE_IDS,
  OS_SLIDES,
} from "./catalog.js";
import {
  decodeSharedSource,
  encodeSharedSource,
  mountHeroSnippetRunner,
  mountOsThumbnailStrip,
  type HeroRunResult,
  type OsThumbStripHandle,
} from "./hero_and_gallery.js";
import { attachHrPlaygroundEditor, type HrPlaygroundEditorController } from "./hr_editor.js";

let editorController: HrPlaygroundEditorController | null = null;

const PLAYGROUND_LOAD_TIMEOUT_MS = 30_000;
const PLAYGROUND_EXEC_TIMEOUT_MS = 3000;
const PLAYGROUND_MAX_OUTPUT_LINES = 2048;

interface HrDiagnostic {
  readonly stage: string;
  readonly line: number;
  readonly col: number;
  readonly len: number;
  readonly message: string;
  readonly hint?: string;
}

interface HrCompileReport {
  readonly success: boolean;
  readonly stage?: string;
  readonly error?: string;
  readonly tokenCount?: number;
  readonly itemCount?: number;
  readonly wasmBytes?: number;
  readonly functions?: readonly string[];
  readonly diagnostics?: readonly HrDiagnostic[];
}

interface HrFrontendExports extends WebAssembly.Exports {
  readonly memory: WebAssembly.Memory;
  readonly hr_wasm_alloc: (size: number) => number;
  readonly hr_wasm_free: () => void;
  readonly hr_wasm_compile_source: (ptr: number, len: number) => number;
  readonly hr_wasm_format_source: (ptr: number, len: number) => number;
  readonly hr_wasm_get_output_ptr: () => number;
  readonly hr_wasm_get_output_len: () => number;
  readonly hr_wasm_get_report_ptr: () => number;
  readonly hr_wasm_get_report_len: () => number;
}

type WorkerResponse =
  | {
      readonly reqId: number;
      readonly kind: "run-ok";
      readonly compileMs: number;
      readonly runMs: number;
      readonly wasmBytes: number;
      readonly lines: readonly string[];
      readonly returnValue: number | null;
    }
  | {
      readonly reqId: number;
      readonly kind: "compile-err";
      readonly compileMs: number;
      readonly stage: string;
      readonly error: string;
      readonly diagnostics: readonly HrDiagnostic[];
    }
  | {
      readonly reqId: number;
      readonly kind: "format-ok";
      readonly formatted: string;
    }
  | {
      readonly reqId: number;
      readonly kind: "format-err";
      readonly error: string;
      readonly diagnostics: readonly HrDiagnostic[];
    }
  | {
      readonly reqId: number;
      readonly kind: "runtime-err";
      readonly error: string;
    };

type WorkerMessage =
  | WorkerResponse
  | {
      readonly reqId: number;
      readonly kind: "ready";
    };

const PLAYGROUND_WORKER_SCRIPT = `
"use strict";
let compilerExports = null;
let loadPromise = null;
const enc = new TextEncoder();
const dec = new TextDecoder("utf-8");

async function ensureCompiler(wasmUrl) {
  if (compilerExports) return compilerExports;
  if (loadPromise) return loadPromise;
  loadPromise = (async () => {
    const resp = await fetch(wasmUrl);
    if (!resp.ok) throw new Error("Failed to fetch hr_frontend.wasm (HTTP " + resp.status + ")");
    const bytes = await resp.arrayBuffer();
    const compiled = await WebAssembly.instantiate(bytes, {});
    const ex = compiled.instance.exports;
    if (!(ex.memory instanceof WebAssembly.Memory) || typeof ex.hr_wasm_compile_source !== "function") {
      throw new Error("hr_frontend.wasm missing expected compiler exports");
    }
    compilerExports = ex;
    return ex;
  })().catch((err) => {
    loadPromise = null;
    throw err;
  });
  return loadPromise;
}

function readReport(ex) {
  const ptr = ex.hr_wasm_get_report_ptr();
  const len = ex.hr_wasm_get_report_len();
  if (len <= 0) return { success: false };
  const json = dec.decode(new Uint8Array(ex.memory.buffer, ptr, len));
  const parsed = JSON.parse(json);
  return parsed && typeof parsed === "object" ? parsed : { success: false };
}

function runGuest(wasmBytes) {
  const lines = [];
  let mem = null;
  const pushLine = (s) => {
    if (lines.length < ${PLAYGROUND_MAX_OUTPUT_LINES}) lines.push(s);
  };
  const readStr = (ptr, len) => {
    const uPtr = ptr >>> 0;
    const uLen = len >>> 0;
    if (!mem || uLen === 0) return "";
    const view = new Uint8Array(mem.buffer);
    if (uPtr > view.length || uLen > view.length - uPtr) return "";
    return dec.decode(view.subarray(uPtr, uPtr + uLen));
  };
  const mod = new WebAssembly.Module(wasmBytes.slice().buffer);
  const envMap = Object.assign(Object.create(null), {
    ui_set_text: (p, l, v) => pushLine(readStr(p, l) + " = " + (v | 0)),
    ui_notify: (p, l) => pushLine(readStr(p, l)),
    vfs_sync: () => undefined,
    hr_print_i32: (v) => pushLine(String(v | 0)),
    hr_print_str: (p, l) => pushLine(readStr(p, l)),
    port_get_cap: () => 1,
    port_lookup_cap_for_pid: () => 1,
    proc_get_port: () => 1,
    syscall_current_pid: () => 1,
    userslice_check_read: () => 1,
    userslice_check_write: () => 1,
  });
  for (const imp of WebAssembly.Module.imports(mod)) {
    if (imp.module === "env" && imp.kind === "function" && !Object.hasOwn(envMap, imp.name)) {
      envMap[imp.name] = () => 0;
    }
  }
  const inst = new WebAssembly.Instance(mod, { env: envMap });
  if (inst.exports.memory instanceof WebAssembly.Memory) mem = inst.exports.memory;
  const entry =
    typeof inst.exports.main === "function"
      ? inst.exports.main
      : typeof inst.exports._start === "function"
        ? inst.exports._start
        : null;
  let returnValue = null;
  if (entry !== null) {
    const raw = entry();
    if (typeof raw === "number") returnValue = raw | 0;
  }
  return { lines, returnValue };
}

self.onmessage = async (ev) => {
  const { reqId, action, source, wasmUrl } = ev.data;
  try {
    const ex = await ensureCompiler(wasmUrl);
    self.postMessage({ reqId, kind: "ready" });
    const srcBytes = enc.encode(source);
    if (action === "format") {
      try {
        const ptr = ex.hr_wasm_alloc(srcBytes.length);
        new Uint8Array(ex.memory.buffer, ptr, srcBytes.length).set(srcBytes);
        const ok = ex.hr_wasm_format_source(ptr, srcBytes.length);
        if (ok === 1) {
          const outPtr = ex.hr_wasm_get_output_ptr();
          const outLen = ex.hr_wasm_get_output_len();
          const formatted = dec.decode(new Uint8Array(ex.memory.buffer, outPtr, outLen));
          self.postMessage({ reqId, kind: "format-ok", formatted });
        } else {
          const rep = readReport(ex);
          self.postMessage({
            reqId,
            kind: "format-err",
            error: rep.error || "Syntax error (cannot format)",
            diagnostics: Array.isArray(rep.diagnostics) ? rep.diagnostics : [],
          });
        }
      } finally {
        if (typeof ex.hr_wasm_free === "function") ex.hr_wasm_free();
      }
      return;
    }

    let wasmBytes = null;
    let compileMs = 0;
    try {
      const t0 = performance.now();
      const inPtr = ex.hr_wasm_alloc(srcBytes.length);
      new Uint8Array(ex.memory.buffer, inPtr, srcBytes.length).set(srcBytes);
      const ok = ex.hr_wasm_compile_source(inPtr, srcBytes.length);
      compileMs = performance.now() - t0;
      const rep = readReport(ex);
      if (ok !== 1 || !rep.success) {
        self.postMessage({
          reqId,
          kind: "compile-err",
          compileMs,
          stage: rep.stage || "check",
          error: rep.error || "Static verification rejected this program.",
          diagnostics: Array.isArray(rep.diagnostics) ? rep.diagnostics : [],
        });
        return;
      }
      const outPtr = ex.hr_wasm_get_output_ptr();
      const outLen = ex.hr_wasm_get_output_len();
      wasmBytes = new Uint8Array(ex.memory.buffer, outPtr, outLen).slice();
    } finally {
      if (typeof ex.hr_wasm_free === "function") ex.hr_wasm_free();
    }

    const r0 = performance.now();
    const res = runGuest(wasmBytes);
    const runMs = performance.now() - r0;
    self.postMessage({
      reqId,
      kind: "run-ok",
      compileMs,
      runMs,
      wasmBytes: wasmBytes.length,
      lines: res.lines,
      returnValue: res.returnValue,
    });
  } catch (err) {
    self.postMessage({
      reqId,
      kind: "runtime-err",
      error: err instanceof Error ? err.message : String(err),
    });
  }
};
`;

let fallbackExports: HrFrontendExports | null = null;
let fallbackLoadPromise: Promise<HrFrontendExports> | null = null;
let playgroundWorker: Worker | null = null;
let playgroundWorkerUrl: string | null = null;
let activeCancelFn: (() => void) | null = null;
let requestCounter = 0;
let runGeneration = 0;

function resolveCompilerWasmUrl(): string {
  return new URL("./hr_frontend.wasm", import.meta.url).href;
}

function canUseBlobWorker(): boolean {
  return (
    typeof Worker === "function" &&
    typeof Blob === "function" &&
    typeof URL !== "undefined" &&
    typeof URL.createObjectURL === "function"
  );
}

function destroyPlaygroundWorker(): void {
  if (playgroundWorker !== null) {
    playgroundWorker.terminate();
    playgroundWorker = null;
  }
  if (playgroundWorkerUrl !== null) {
    URL.revokeObjectURL(playgroundWorkerUrl);
    playgroundWorkerUrl = null;
  }
}

function getOrCreatePlaygroundWorker(): Worker | null {
  if (playgroundWorker !== null) {
    return playgroundWorker;
  }
  if (!canUseBlobWorker()) {
    return null;
  }
  try {
    const blob = new Blob([PLAYGROUND_WORKER_SCRIPT], { type: "application/javascript" });
    playgroundWorkerUrl = URL.createObjectURL(blob);
    playgroundWorker = new Worker(playgroundWorkerUrl);
    return playgroundWorker;
  } catch (err: unknown) {
    console.debug("Worker initialization fell back to main thread:", err);
    destroyPlaygroundWorker();
    return null;
  }
}

function isFrontendExports(ex: WebAssembly.Exports): ex is HrFrontendExports {
  return (
    ex.memory instanceof WebAssembly.Memory &&
    typeof ex.hr_wasm_alloc === "function" &&
    typeof ex.hr_wasm_compile_source === "function" &&
    typeof ex.hr_wasm_format_source === "function" &&
    typeof ex.hr_wasm_get_output_ptr === "function" &&
    typeof ex.hr_wasm_get_output_len === "function" &&
    typeof ex.hr_wasm_get_report_ptr === "function" &&
    typeof ex.hr_wasm_get_report_len === "function"
  );
}

async function loadFallbackCompiler(): Promise<HrFrontendExports> {
  if (fallbackExports !== null) {
    return fallbackExports;
  }
  if (fallbackLoadPromise !== null) {
    return fallbackLoadPromise;
  }
  fallbackLoadPromise = (async () => {
    const resp = await fetch(resolveCompilerWasmUrl());
    if (!resp.ok) {
      throw new Error(`Failed to fetch hr_frontend.wasm (HTTP ${resp.status})`);
    }
    const bytes = await resp.arrayBuffer();
    const compiled = await WebAssembly.instantiate(bytes, {});
    if (!isFrontendExports(compiled.instance.exports)) {
      throw new Error("hr_frontend.wasm missing expected compiler exports");
    }
    fallbackExports = compiled.instance.exports;
    return fallbackExports;
  })().catch((err: unknown) => {
    fallbackLoadPromise = null;
    throw err;
  });
  return fallbackLoadPromise;
}

function parseReport(rawJson: string): HrCompileReport {
  const parsed: unknown = JSON.parse(rawJson);
  if (typeof parsed !== "object" || parsed === null) {
    return { success: false, error: "Malformed compiler report" };
  }
  return parsed as HrCompileReport;
}

function executeFallbackWasm(wasmBytes: Uint8Array): {
  readonly lines: readonly string[];
  readonly returnValue: number | null;
} {
  const lines: string[] = [];
  const pushLine = (line: string): void => {
    if (lines.length < PLAYGROUND_MAX_OUTPUT_LINES) {
      lines.push(line);
    }
  };
  const decoder = new TextDecoder("utf-8");
  let instanceMem: WebAssembly.Memory | null = null;
  const readMemStr = (ptr: number, len: number): string => {
    const uPtr = ptr >>> 0;
    const uLen = len >>> 0;
    if (instanceMem === null || uLen === 0) return "";
    const view = new Uint8Array(instanceMem.buffer);
    if (uPtr > view.length || uLen > view.length - uPtr) return "";
    return decoder.decode(view.subarray(uPtr, uPtr + uLen));
  };
  const mod = new WebAssembly.Module(wasmBytes.slice().buffer);
  const envMap: Record<string, WebAssembly.ImportValue> = Object.assign(
    Object.create(null) as Record<string, WebAssembly.ImportValue>,
    {
      ui_set_text: (ptr: number, len: number, val: number) => {
        pushLine(`${readMemStr(ptr, len)} = ${val | 0}`);
      },
      ui_notify: (ptr: number, len: number) => {
        pushLine(readMemStr(ptr, len));
      },
      vfs_sync: () => undefined,
      hr_print_i32: (val: number) => {
        pushLine(String(val | 0));
      },
      hr_print_str: (ptr: number, len: number) => {
        pushLine(readMemStr(ptr, len));
      },
      port_get_cap: () => 1,
      port_lookup_cap_for_pid: () => 1,
      proc_get_port: () => 1,
      syscall_current_pid: () => 1,
      userslice_check_read: () => 1,
      userslice_check_write: () => 1,
    },
  );
  for (const imp of WebAssembly.Module.imports(mod)) {
    if (imp.module === "env" && imp.kind === "function" && !Object.hasOwn(envMap, imp.name)) {
      envMap[imp.name] = () => 0;
    }
  }
  const inst = new WebAssembly.Instance(mod, { env: envMap });
  if (inst.exports.memory instanceof WebAssembly.Memory) {
    instanceMem = inst.exports.memory;
  }
  const entry =
    typeof inst.exports.main === "function"
      ? (inst.exports.main as () => unknown)
      : typeof inst.exports._start === "function"
        ? (inst.exports._start as () => unknown)
        : null;
  let returnValue: number | null = null;
  if (entry !== null) {
    const rawRet = entry();
    if (typeof rawRet === "number") {
      returnValue = rawRet | 0;
    }
  }
  return { lines, returnValue };
}

type WorkerOutcome =
  | { readonly kind: "response"; readonly response: WorkerResponse }
  | {
      readonly kind: "timeout";
      readonly phase: "load" | "exec";
      readonly timeoutMs: number;
    }
  | { readonly kind: "stopped" }
  | { readonly kind: "unavailable" };

function dispatchWorkerAction(action: "run" | "format", source: string): Promise<WorkerOutcome> {
  if (activeCancelFn !== null) {
    const prev = activeCancelFn;
    activeCancelFn = null;
    prev();
  }
  const worker = getOrCreatePlaygroundWorker();
  if (worker === null) {
    return Promise.resolve({ kind: "unavailable" });
  }
  const reqId = ++requestCounter;
  const wasmUrl = resolveCompilerWasmUrl();

  return new Promise<WorkerOutcome>((resolve) => {
    let settled = false;
    let timer = window.setTimeout(() => {
      if (settled) return;
      settled = true;
      activeCancelFn = null;
      worker.removeEventListener("message", onMessage);
      worker.removeEventListener("error", onError);
      destroyPlaygroundWorker();
      resolve({ kind: "timeout", phase: "load", timeoutMs: PLAYGROUND_LOAD_TIMEOUT_MS });
    }, PLAYGROUND_LOAD_TIMEOUT_MS);

    const onMessage = (ev: MessageEvent<WorkerMessage>): void => {
      if (!ev.data || ev.data.reqId !== reqId || settled) return;
      if (ev.data.kind === "ready") {
        window.clearTimeout(timer);
        timer = window.setTimeout(() => {
          if (settled) return;
          settled = true;
          activeCancelFn = null;
          worker.removeEventListener("message", onMessage);
          worker.removeEventListener("error", onError);
          destroyPlaygroundWorker();
          resolve({ kind: "timeout", phase: "exec", timeoutMs: PLAYGROUND_EXEC_TIMEOUT_MS });
        }, PLAYGROUND_EXEC_TIMEOUT_MS);
        return;
      }
      settled = true;
      window.clearTimeout(timer);
      activeCancelFn = null;
      worker.removeEventListener("message", onMessage);
      worker.removeEventListener("error", onError);
      resolve({ kind: "response", response: ev.data });
    };

    const onError = (ev: ErrorEvent): void => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      activeCancelFn = null;
      worker.removeEventListener("message", onMessage);
      worker.removeEventListener("error", onError);
      destroyPlaygroundWorker();
      resolve({
        kind: "response",
        response: {
          reqId,
          kind: "runtime-err",
          error: ev.message || "Playground worker error",
        },
      });
    };

    activeCancelFn = () => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      worker.removeEventListener("message", onMessage);
      worker.removeEventListener("error", onError);
      destroyPlaygroundWorker();
      resolve({ kind: "stopped" });
    };

    worker.addEventListener("message", onMessage);
    worker.addEventListener("error", onError);
    worker.postMessage({ reqId, action, source, wasmUrl });
  });
}

function renderDiagnostics(container: HTMLElement, diags: readonly HrDiagnostic[]): void {
  container.textContent = "";
  for (const d of diags) {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "pg-diag-item";
    row.title = `Jump to line ${d.line}, column ${d.col}`;
    const main = document.createElement("span");
    main.className = "pg-diag-msg";
    main.textContent = `[${d.stage}] line ${d.line}:${d.col} — ${d.message}`;
    row.appendChild(main);
    if (d.hint && d.hint.trim().length > 0) {
      const hintEl = document.createElement("span");
      hintEl.className = "pg-diag-hint";
      hintEl.textContent = `Hint: ${d.hint}`;
      row.appendChild(hintEl);
    }
    row.addEventListener("click", () => {
      editorController?.focusPosition(d.line, d.col);
    });
    container.appendChild(row);
  }
}

function setPlaygroundMascot(mood: "notes" | "writeup"): void {
  const img = document.getElementById("pg-mascot") as HTMLImageElement | null;
  if (!img) return;
  const nextSrc = mood === "writeup" ? MASCOT_WRITEUP_SRC : MASCOT_NOTES_SRC;
  if (img.getAttribute("src") !== nextSrc) {
    img.setAttribute("src", nextSrc);
    img.alt =
      mood === "writeup"
        ? "HR-Lang mascot writing up a compiler diagnostic"
        : "HR-Lang mascot scribbling checklist notes";
  }
}

function setRunningUiState(isRunning: boolean): void {
  const runBtn = document.getElementById("pg-run-btn") as HTMLButtonElement | null;
  const stopBtn = document.getElementById("pg-stop-btn") as HTMLButtonElement | null;
  const fmtBtn = document.getElementById("pg-fmt-btn") as HTMLButtonElement | null;
  if (runBtn) runBtn.disabled = isRunning;
  if (fmtBtn) fmtBtn.disabled = isRunning;
  if (stopBtn) stopBtn.hidden = !isRunning;
}

function applyWorkerResponse(
  res: WorkerResponse,
  editor: HTMLTextAreaElement,
  output: HTMLElement,
  status: HTMLElement,
  metrics: HTMLElement,
  diagBox: HTMLElement,
): void {
  switch (res.kind) {
    case "run-ok": {
      setPlaygroundMascot("notes");
      editorController?.setErrorLines([]);
      status.className = "pg-status-label is-ok";
      status.textContent = "Verified & executed";
      metrics.textContent = `Compile: ${res.compileMs.toFixed(2)} ms · Wasm: ${res.wasmBytes} B · Run: ${res.runMs.toFixed(2)} ms`;
      const rendered = [...res.lines];
      if (res.returnValue !== null) {
        rendered.push(`exit: ${res.returnValue}`);
      }
      output.textContent =
        rendered.length > 0 ? rendered.join("\n") : "(program completed with no stdout output)";
      break;
    }
    case "compile-err": {
      setPlaygroundMascot("writeup");
      editorController?.setErrorLines(res.diagnostics.map((d) => d.line));
      status.className = "pg-status-label is-err";
      status.textContent = `Rejected (${res.stage})`;
      metrics.textContent = `Check: ${res.compileMs.toFixed(2)} ms · 0 B emitted`;
      output.textContent = res.error;
      if (res.diagnostics.length > 0) {
        renderDiagnostics(diagBox, res.diagnostics);
      }
      break;
    }
    case "format-ok": {
      setPlaygroundMascot("notes");
      editor.value = res.formatted;
      editorController?.setErrorLines([]);
      editorController?.sync();
      status.className = "pg-status-label is-ok";
      status.textContent = "Formatted";
      diagBox.textContent = "";
      break;
    }
    case "format-err": {
      setPlaygroundMascot("writeup");
      editorController?.setErrorLines(res.diagnostics.map((d) => d.line));
      status.className = "pg-status-label is-err";
      const first = res.diagnostics[0];
      status.textContent = first
        ? `Format error (line ${first.line}, col ${first.col})`
        : "Syntax error (cannot format)";
      if (res.diagnostics.length > 0) {
        renderDiagnostics(diagBox, res.diagnostics);
      }
      output.textContent = res.error;
      break;
    }
    case "runtime-err": {
      setPlaygroundMascot("writeup");
      status.className = "pg-status-label is-err";
      status.textContent = "Runtime error";
      output.textContent = res.error;
      break;
    }
  }
}

async function runFallbackCompileAndExec(source: string): Promise<WorkerResponse> {
  const encoder = new TextEncoder();
  const decoder = new TextDecoder("utf-8");
  const ex = await loadFallbackCompiler();
  const srcBytes = encoder.encode(source);
  let wasmBytes: Uint8Array;
  let compileMs = 0;
  try {
    const t0 = performance.now();
    const inPtr = ex.hr_wasm_alloc(srcBytes.length);
    new Uint8Array(ex.memory.buffer, inPtr, srcBytes.length).set(srcBytes);
    const ok = ex.hr_wasm_compile_source(inPtr, srcBytes.length);
    compileMs = performance.now() - t0;
    const repPtr = ex.hr_wasm_get_report_ptr();
    const repLen = ex.hr_wasm_get_report_len();
    const report = parseReport(decoder.decode(new Uint8Array(ex.memory.buffer, repPtr, repLen)));
    if (ok !== 1 || !report.success) {
      return {
        reqId: 0,
        kind: "compile-err",
        compileMs,
        stage: report.stage ?? "check",
        error: report.error ?? "Static verification rejected this program.",
        diagnostics: report.diagnostics ?? [],
      };
    }
    const outPtr = ex.hr_wasm_get_output_ptr();
    const outLen = ex.hr_wasm_get_output_len();
    wasmBytes = new Uint8Array(ex.memory.buffer, outPtr, outLen).slice();
  } finally {
    if (typeof ex.hr_wasm_free === "function") {
      ex.hr_wasm_free();
    }
  }
  const r0 = performance.now();
  const execRes = executeFallbackWasm(wasmBytes);
  const runMs = performance.now() - r0;
  return {
    reqId: 0,
    kind: "run-ok",
    compileMs,
    runMs,
    wasmBytes: wasmBytes.length,
    lines: execRes.lines,
    returnValue: execRes.returnValue,
  };
}

async function runPlayground(): Promise<void> {
  const editor = document.getElementById("pg-editor") as HTMLTextAreaElement | null;
  const output = document.getElementById("pg-output");
  const status = document.getElementById("pg-status");
  const metrics = document.getElementById("pg-metrics");
  const diagBox = document.getElementById("pg-diagnostics");
  if (!editor || !output || !status || !metrics || !diagBox) {
    return;
  }

  const gen = ++runGeneration;
  setRunningUiState(true);
  status.className = "pg-status-label";
  status.textContent = "Running...";
  diagBox.textContent = "";
  const runStarted = performance.now();

  try {
    const outcome = await dispatchWorkerAction("run", editor.value);
    if (gen !== runGeneration) {
      return;
    }
    if (outcome.kind === "stopped") {
      status.className = "pg-status-label is-err";
      status.textContent = "Stopped";
      metrics.textContent = `Stopped after ${(performance.now() - runStarted).toFixed(0)} ms`;
      output.textContent = "Execution stopped by user.";
      return;
    }
    if (outcome.kind === "timeout") {
      status.className = "pg-status-label is-err";
      if (outcome.phase === "load") {
        status.textContent = `Compiler load timed out (${outcome.timeoutMs} ms)`;
        metrics.textContent = `Timed out downloading hr_frontend.wasm after ${outcome.timeoutMs} ms`;
        output.textContent = `Timed out downloading or instantiating hr_frontend.wasm after ${outcome.timeoutMs} ms.`;
      } else {
        status.textContent = `Timed out (${outcome.timeoutMs} ms)`;
        metrics.textContent = `Terminated after ${outcome.timeoutMs} ms limit`;
        output.textContent = `Execution timed out after ${outcome.timeoutMs} ms and the worker was terminated.`;
      }
      return;
    }
    const res =
      outcome.kind === "response" ? outcome.response : await runFallbackCompileAndExec(editor.value);
    if (gen !== runGeneration) {
      return;
    }
    applyWorkerResponse(res, editor, output, status, metrics, diagBox);
  } catch (err: unknown) {
    if (gen !== runGeneration) {
      return;
    }
    status.className = "pg-status-label is-err";
    status.textContent = "Runtime error";
    output.textContent = err instanceof Error ? err.message : String(err);
  } finally {
    if (gen === runGeneration) {
      setRunningUiState(false);
    }
  }
}

async function formatPlayground(): Promise<void> {
  const editor = document.getElementById("pg-editor") as HTMLTextAreaElement | null;
  const output = document.getElementById("pg-output");
  const status = document.getElementById("pg-status");
  const metrics = document.getElementById("pg-metrics");
  const diagBox = document.getElementById("pg-diagnostics");
  if (!editor || !output || !status || !metrics || !diagBox) {
    return;
  }
  const gen = ++runGeneration;
  setRunningUiState(true);
  try {
    const outcome = await dispatchWorkerAction("format", editor.value);
    if (gen !== runGeneration) {
      return;
    }
    if (outcome.kind === "stopped" || outcome.kind === "timeout") {
      status.className = "pg-status-label is-err";
      status.textContent =
        outcome.kind === "timeout"
          ? outcome.phase === "load"
            ? "Compiler load timed out"
            : "Format timed out"
          : "Stopped";
      return;
    }
    if (outcome.kind === "response") {
      applyWorkerResponse(outcome.response, editor, output, status, metrics, diagBox);
      return;
    }
    const encoder = new TextEncoder();
    const decoder = new TextDecoder("utf-8");
    const ex = await loadFallbackCompiler();
    if (gen !== runGeneration) {
      return;
    }
    const srcBytes = encoder.encode(editor.value);
    try {
      const ptr = ex.hr_wasm_alloc(srcBytes.length);
      new Uint8Array(ex.memory.buffer, ptr, srcBytes.length).set(srcBytes);
      const ok = ex.hr_wasm_format_source(ptr, srcBytes.length);
      if (ok === 1) {
        const outPtr = ex.hr_wasm_get_output_ptr();
        const outLen = ex.hr_wasm_get_output_len();
        applyWorkerResponse(
          {
            reqId: 0,
            kind: "format-ok",
            formatted: decoder.decode(new Uint8Array(ex.memory.buffer, outPtr, outLen)),
          },
          editor,
          output,
          status,
          metrics,
          diagBox,
        );
      } else {
        const repPtr = ex.hr_wasm_get_report_ptr();
        const repLen = ex.hr_wasm_get_report_len();
        const rep = parseReport(decoder.decode(new Uint8Array(ex.memory.buffer, repPtr, repLen)));
        applyWorkerResponse(
          {
            reqId: 0,
            kind: "format-err",
            error: rep.error ?? "Syntax error (cannot format)",
            diagnostics: rep.diagnostics ?? [],
          },
          editor,
          output,
          status,
          metrics,
          diagBox,
        );
      }
    } finally {
      if (typeof ex.hr_wasm_free === "function") {
        ex.hr_wasm_free();
      }
    }
  } catch (err: unknown) {
    if (gen !== runGeneration) {
      return;
    }
    status.className = "pg-status-label is-err";
    status.textContent = err instanceof Error ? err.message : "Format failed";
  } finally {
    if (gen === runGeneration) {
      setRunningUiState(false);
    }
  }
}

function stopPlayground(): void {
  if (activeCancelFn !== null) {
    const fn = activeCancelFn;
    activeCancelFn = null;
    fn();
  } else {
    runGeneration += 1;
  }
  setRunningUiState(false);
}

function insertAtCursor(editor: HTMLTextAreaElement, token: string): void {
  const start = editor.selectionStart;
  const end = editor.selectionEnd;
  const before = editor.value.slice(0, start);
  const after = editor.value.slice(end);
  editor.value = `${before}${token}${after}`;
  const caret = start + token.length;
  editor.selectionStart = caret;
  editor.selectionEnd = caret;
  editorController?.sync();
  editor.focus();
}

async function copyWithFeedback(btn: HTMLButtonElement, text: string): Promise<void> {
  const prev = btn.textContent ?? "Copy";
  try {
    await navigator.clipboard.writeText(text);
    btn.textContent = "Copied";
  } catch (err: unknown) {
    console.warn("Clipboard write failed:", err);
    btn.textContent = "Failed";
  }
  window.setTimeout(() => {
    btn.textContent = prev;
  }, 1400);
}

interface TabBarHandle {
  selectById(id: string): void;
}

function mountTabs<T extends { readonly id: string; readonly label: string }>(
  barId: string,
  panelId: string,
  items: readonly T[],
  onSelect: (item: T) => void,
): TabBarHandle {
  const bar = document.getElementById(barId);
  const panel = document.getElementById(panelId);
  if (!bar) {
    return { selectById: () => undefined };
  }
  bar.textContent = "";
  const buttons: HTMLButtonElement[] = [];
  const selectIndex = (targetIdx: number): void => {
    const clamped = (targetIdx + items.length) % items.length;
    buttons.forEach((b, idx) => {
      const isSelected = idx === clamped;
      b.setAttribute("aria-selected", isSelected ? "true" : "false");
      b.tabIndex = isSelected ? 0 : -1;
    });
    const activeBtn = buttons[clamped];
    if (panel && activeBtn) {
      panel.setAttribute("aria-labelledby", activeBtn.id);
    }
    const chosen = items[clamped];
    if (chosen) {
      onSelect(chosen);
    }
  };
  items.forEach((item, idx) => {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "tab-btn";
    btn.id = `${barId}-${item.id}`;
    btn.setAttribute("role", "tab");
    btn.setAttribute("aria-controls", panelId);
    btn.setAttribute("aria-selected", idx === 0 ? "true" : "false");
    btn.tabIndex = idx === 0 ? 0 : -1;
    btn.textContent = item.label;
    btn.addEventListener("click", () => selectIndex(idx));
    btn.addEventListener("keydown", (ev: KeyboardEvent) => {
      if (ev.key === "ArrowRight" || ev.key === "ArrowLeft") {
        ev.preventDefault();
        const nextIdx = (idx + (ev.key === "ArrowRight" ? 1 : -1) + items.length) % items.length;
        selectIndex(nextIdx);
        buttons[nextIdx]?.focus();
      }
    });
    buttons.push(btn);
    bar.appendChild(btn);
  });
  if (items.length > 0) {
    selectIndex(0);
  }
  return {
    selectById(id: string): void {
      const idx = items.findIndex((item) => item.id === id);
      if (idx !== -1) {
        selectIndex(idx);
      }
    },
  };
}

async function runOneOffSnippet(source: string): Promise<HeroRunResult> {
  const outcome = await dispatchWorkerAction("run", source);
  if (outcome.kind === "stopped") {
    return { kind: "error", message: "Stopped" };
  }
  if (outcome.kind === "timeout") {
    return { kind: "error", message: `Timed out (${outcome.timeoutMs} ms)` };
  }
  const res =
    outcome.kind === "response" ? outcome.response : await runFallbackCompileAndExec(source);
  switch (res.kind) {
    case "run-ok":
      return {
        kind: "ok",
        compileMs: res.compileMs,
        runMs: res.runMs,
        wasmBytes: res.wasmBytes,
        lines: res.lines,
        returnValue: res.returnValue,
      };
    case "compile-err":
      return {
        kind: "compile-err",
        stage: res.stage,
        error: res.error,
        diagnostics: res.diagnostics.map((d) => ({
          stage: d.stage,
          line: d.line,
          col: d.col,
          message: d.message,
        })),
      };
    case "runtime-err":
      return { kind: "error", message: res.error };
    case "format-ok":
    case "format-err":
      return { kind: "error", message: "Unexpected format response" };
  }
}

function initSite(): void {
  const editor = document.getElementById("pg-editor") as HTMLTextAreaElement | null;
  const backdrop = document.getElementById("pg-highlight");
  const gutter = document.getElementById("pg-gutter");
  const acPopup = document.getElementById("pg-autocomplete");
  const runBtn = document.getElementById("pg-run-btn") as HTMLButtonElement | null;
  const stopBtn = document.getElementById("pg-stop-btn") as HTMLButtonElement | null;
  const fmtBtn = document.getElementById("pg-fmt-btn") as HTMLButtonElement | null;
  const shareBtn = document.getElementById("pg-share-btn") as HTMLButtonElement | null;
  const eqBtn = document.getElementById("pg-insert-eq") as HTMLButtonElement | null;
  const neqBtn = document.getElementById("pg-insert-neq") as HTMLButtonElement | null;

  if (editor && backdrop && gutter && acPopup) {
    editorController = attachHrPlaygroundEditor(editor, backdrop, gutter, acPopup);
  }

  const sharedSource = decodeSharedSource(window.location.hash);
  let initialRunPromise: Promise<void> = Promise.resolve();
  let isFirstTabLoad = true;
  mountTabs("pg-tabs", "pg-panel", EXAMPLES, (ex) => {
    if (editor) {
      const useShared = isFirstTabLoad && sharedSource !== null;
      editor.value = useShared ? sharedSource : ex.source;
      editorController?.closePopup();
      editorController?.setErrorLines([]);
      editorController?.sync();
      const runPromise = runPlayground();
      if (isFirstTabLoad) {
        isFirstTabLoad = false;
        initialRunPromise = runPromise;
        if (useShared) {
          document.getElementById("playground")?.scrollIntoView({ behavior: "auto", block: "start" });
        }
      }
    }
  });

  const heroRunner = mountHeroSnippetRunner(runOneOffSnippet, (src) => {
    if (editor) {
      editor.value = src;
      editorController?.closePopup();
      editorController?.setErrorLines([]);
      editorController?.sync();
      document.getElementById("playground")?.scrollIntoView({ behavior: "smooth", block: "start" });
      void runPlayground();
    }
  });
  if (heroRunner) {
    void initialRunPromise.finally(() => {
      void heroRunner.run();
    });
  }

  if (runBtn) {
    runBtn.addEventListener("click", () => {
      void runPlayground();
    });
  }
  if (stopBtn) {
    stopBtn.addEventListener("click", stopPlayground);
  }
  if (fmtBtn) {
    fmtBtn.addEventListener("click", () => {
      void formatPlayground();
    });
  }
  if (shareBtn && editor) {
    shareBtn.addEventListener("click", () => {
      try {
        const hash = encodeSharedSource(editor.value);
        const shareUrl = `${window.location.origin}${window.location.pathname}${window.location.search}${hash}`;
        window.history.replaceState(null, "", hash);
        void copyWithFeedback(shareBtn, shareUrl);
      } catch (err: unknown) {
        console.warn("Playground share link generation failed:", err);
        shareBtn.textContent = "Too large";
        window.setTimeout(() => {
          shareBtn.textContent = "Share";
        }, 1600);
      }
    });
  }
  if (eqBtn && editor) {
    eqBtn.addEventListener("click", () => insertAtCursor(editor, OP_EQ));
  }
  if (neqBtn && editor) {
    neqBtn.addEventListener("click", () => insertAtCursor(editor, OP_NEQ));
  }
  if (editor) {
    editor.addEventListener("keydown", (ev: KeyboardEvent) => {
      if ((ev.ctrlKey || ev.metaKey) && ev.key === "Enter") {
        ev.preventDefault();
        void runPlayground();
      }
    });
  }

  const osImg = document.getElementById("os-slide-img") as HTMLImageElement | null;
  const osCap = document.getElementById("os-slide-caption");
  let osThumbStrip: OsThumbStripHandle | null = null;
  const osTabs = mountTabs("os-tabs", "os-panel", OS_SLIDES, (slide) => {
    if (osImg) {
      osImg.src = slide.src;
      osImg.alt = slide.alt;
    }
    if (osCap) {
      osCap.textContent = slide.caption;
    }
    osThumbStrip?.setActiveId(slide.id);
  });
  osThumbStrip = mountOsThumbnailStrip(OS_SLIDES, OS_FEATURED_SLIDE_IDS, (slideId) => {
    osTabs.selectById(slideId);
  });
  if (OS_SLIDES[0]) {
    osThumbStrip?.setActiveId(OS_SLIDES[0].id);
  }

  const installCode = document.getElementById("install-code");
  let activeInstallText = INSTALL_SNIPPETS[0]?.code ?? "";
  mountTabs("install-tabs", "install-panel", INSTALL_SNIPPETS, (snip) => {
    activeInstallText = snip.code;
    if (installCode) {
      installCode.textContent = snip.code;
    }
  });

  const heroCopyBtn = document.getElementById("hero-copy-btn") as HTMLButtonElement | null;
  if (heroCopyBtn) {
    heroCopyBtn.addEventListener("click", () => {
      void copyWithFeedback(heroCopyBtn, "cargo install hr-lang --features lsp,cit-jit");
    });
  }

  const installCopyBtn = document.getElementById("install-copy-btn") as HTMLButtonElement | null;
  if (installCopyBtn) {
    installCopyBtn.addEventListener("click", () => {
      void copyWithFeedback(installCopyBtn, activeInstallText);
    });
  }
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", initSite);
} else {
  initSite();
}
