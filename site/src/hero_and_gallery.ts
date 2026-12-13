// Editable & runnable hero snippet controller and visible HR-OS screenshot strip
// for the HR-Lang landing page (zero inline styles for strict CSP compliance).

import { HERO_SNIPPET, type OsSlide } from "./catalog.js";
import { attachHrPlaygroundEditor } from "./hr_editor.js";

export interface HeroDiagnostic {
  readonly stage: string;
  readonly line: number;
  readonly col: number;
  readonly message: string;
  readonly hint?: string;
}

const SHARE_HASH_PREFIX = "#code=";
const MAX_SHARED_SOURCE_BYTES = 16_384;

export function encodeSharedSource(source: string): string {
  const bytes = new TextEncoder().encode(source);
  if (bytes.length > MAX_SHARED_SOURCE_BYTES) {
    throw new Error(`Snippet exceeds ${MAX_SHARED_SOURCE_BYTES}-byte share limit`);
  }
  let binary = "";
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i] ?? 0);
  }
  const b64 = btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
  return `${SHARE_HASH_PREFIX}${b64}`;
}

export function decodeSharedSource(hash: string): string | null {
  if (!hash.startsWith(SHARE_HASH_PREFIX)) {
    return null;
  }
  const encoded = hash.slice(SHARE_HASH_PREFIX.length).trim();
  if (!encoded) {
    return null;
  }
  try {
    const padded = encoded.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (encoded.length % 4)) % 4);
    const binary = atob(padded);
    if (binary.length > MAX_SHARED_SOURCE_BYTES) {
      console.warn("Ignored oversized shared playground snippet");
      return null;
    }
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) {
      bytes[i] = binary.charCodeAt(i);
    }
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch (err: unknown) {
    console.warn("Ignored malformed #code= playground hash:", err);
    return null;
  }
}

export type HeroRunResult =
  | {
      readonly kind: "ok";
      readonly compileMs: number;
      readonly runMs: number;
      readonly wasmBytes: number;
      readonly lines: readonly string[];
      readonly returnValue: number | null;
    }
  | {
      readonly kind: "compile-err";
      readonly stage: string;
      readonly error: string;
      readonly diagnostics: readonly HeroDiagnostic[];
    }
  | {
      readonly kind: "error";
      readonly message: string;
    };

export interface HeroRunnerHandle {
  run(): Promise<void>;
}

export interface OsThumbStripHandle {
  setActiveId(slideId: string): void;
}

export function mountHeroSnippetRunner(
  executeSource: (source: string) => Promise<HeroRunResult>,
  openInPlayground: (source: string) => void,
): HeroRunnerHandle | null {
  const editor = document.getElementById("hero-editor") as HTMLTextAreaElement | null;
  const highlight = document.getElementById("hero-highlight");
  const gutter = document.getElementById("hero-gutter");
  const popup = document.getElementById("hero-autocomplete");
  const runBtn = document.getElementById("hero-run-btn") as HTMLButtonElement | null;
  const openBtn = document.getElementById("hero-open-pg-btn") as HTMLButtonElement | null;
  const statusEl = document.getElementById("hero-status");
  const outputEl = document.getElementById("hero-output");
  const metricsEl = document.getElementById("hero-metrics");

  if (!editor || !highlight || !gutter || !popup || !statusEl || !outputEl || !metricsEl) {
    return null;
  }

  editor.value = HERO_SNIPPET;
  const controller = attachHrPlaygroundEditor(editor, highlight, gutter, popup);
  let heroGen = 0;

  const run = async (): Promise<void> => {
    const gen = ++heroGen;
    if (runBtn) runBtn.disabled = true;
    statusEl.className = "hero-status";
    statusEl.textContent = "Running...";

    try {
      const res = await executeSource(editor.value);
      if (gen !== heroGen) {
        return;
      }
      if (res.kind === "ok") {
        controller.setErrorLines([]);
        statusEl.className = "hero-status is-ok";
        statusEl.textContent = "OK";
        const parts = [...res.lines];
        if (res.returnValue !== null) {
          parts.push(`exit: ${res.returnValue}`);
        }
        outputEl.textContent = parts.length > 0 ? parts.join("  |  ") : "(no stdout)";
        metricsEl.textContent = `${res.compileMs.toFixed(1)} ms · ${res.wasmBytes} B Wasm`;
      } else if (res.kind === "compile-err") {
        controller.setErrorLines(res.diagnostics.map((d) => d.line));
        statusEl.className = "hero-status is-err";
        statusEl.textContent = `Rejected (${res.stage})`;
        const first = res.diagnostics[0];
        outputEl.textContent = first
          ? `line ${first.line}:${first.col} — ${first.message}`
          : res.error;
        metricsEl.textContent = "0 B emitted";
      } else {
        statusEl.className = "hero-status is-err";
        statusEl.textContent = "Error";
        outputEl.textContent = res.message;
        metricsEl.textContent = "";
      }
    } catch (err: unknown) {
      if (gen !== heroGen) {
        return;
      }
      statusEl.className = "hero-status is-err";
      statusEl.textContent = "Error";
      outputEl.textContent = err instanceof Error ? err.message : String(err);
      metricsEl.textContent = "";
    } finally {
      if (gen === heroGen && runBtn) {
        runBtn.disabled = false;
      }
    }
  };

  if (runBtn) {
    runBtn.addEventListener("click", () => {
      void run();
    });
  }
  if (openBtn) {
    openBtn.addEventListener("click", () => {
      openInPlayground(editor.value);
    });
  }
  editor.addEventListener("keydown", (ev: KeyboardEvent) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.key === "Enter") {
      ev.preventDefault();
      void run();
    }
  });

  return { run };
}

export function mountOsThumbnailStrip(
  slides: readonly OsSlide[],
  featuredIds: readonly string[],
  onSelectSlideId: (slideId: string) => void,
): OsThumbStripHandle | null {
  const grid = document.getElementById("os-thumb-grid");
  if (!grid) {
    return null;
  }

  const byId = new Map<string, OsSlide>();
  for (const slide of slides) {
    byId.set(slide.id, slide);
  }

  grid.textContent = "";
  const cards = new Map<string, HTMLButtonElement>();
  for (const id of featuredIds) {
    const slide = byId.get(id);
    if (!slide) {
      continue;
    }
    const card = document.createElement("button");
    card.type = "button";
    card.className = "os-thumb-card";
    card.dataset.slideId = slide.id;
    card.setAttribute("aria-pressed", "false");

    const img = document.createElement("img");
    img.src = slide.src;
    img.alt = slide.alt;
    img.loading = "eager";

    const cap = document.createElement("span");
    cap.className = "os-thumb-label";
    cap.textContent = slide.label;

    card.appendChild(img);
    card.appendChild(cap);
    card.addEventListener("click", () => {
      onSelectSlideId(slide.id);
    });

    cards.set(slide.id, card);
    grid.appendChild(card);
  }

  return {
    setActiveId(slideId: string): void {
      cards.forEach((btn, id) => {
        const active = id === slideId;
        btn.classList.toggle("is-active", active);
        btn.setAttribute("aria-pressed", active ? "true" : "false");
      });
    },
  };
}
