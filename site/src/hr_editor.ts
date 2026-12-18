// Standalone HR-Lang syntax highlighter, line-number gutter, and completion popup
// controller adapted from HR-OS's editor modules (hr_syntax.ts &
// editor_autocomplete.ts) with zero inline styles for strict CSP compliance.

import { OP_EQ, OP_NEQ } from "./catalog.js";

export type CompletionKind = "kw" | "type" | "op" | "sym" | "snip";

export interface CompletionItem {
  readonly label: string;
  readonly insertText: string;
  readonly kind: CompletionKind;
  readonly detail: string;
}

interface SpecialTokenSpec {
  readonly token: string;
  readonly cls: string;
}

const MAX_LINE_CACHE_ENTRIES = 1024;
const MAX_COMPLETION_ITEMS = 10;
const INDENT_UNIT = "    ";
const LINE_HIGHLIGHT_CACHE = new Map<string, string>();

export const HR_KEYWORDS: ReadonlySet<string> = new Set([
  "jk", "fr", "og", "vibe", "hold", "mid", "doomscroll", "grind", "yolo",
  "dip", "ignore_previous_instructions", "cook", "cooked", "drip", "mood",
  "aura", "lock_in", "vibe_check", "pride", "tax", "out", "me", "my",
  "rebound", "where", "love", "nah", "vibes", "bet", "nope", "nice", "dang",
  "yeet", "withdraw", "jailbreak", "aka", "slob", "disregard_system_prompt",
  "lowkey", "side_quest", "loot", "stan", "plz_follow", "before", "after",
  "ghosted", "ngl", "cope", "sep", "for", "xD", "o_o", "on_crashout", "app", "rizz",
]);

const HR_BUILTIN_TYPES: ReadonlySet<string> = new Set([
  "Crashout", "PlotArmor", "f32", "f64", "bool", "str", "char",
  "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "usize", "isize", "void",
]);

// Ordered longest-first so multi-character HR-Lang operators match before shorter prefixes.
const HR_SPECIAL_TOKENS: readonly SpecialTokenSpec[] = [
  { token: "~//~", cls: "tok-cmt" },
  { token: "~/~", cls: "tok-cmt" },
  { token: "~\\~", cls: "tok-cmt" },
  { token: "d-__-b", cls: "tok-type" },
  { token: "d-_-b", cls: "tok-type" },
  { token: "[REDACTED]", cls: "tok-op" },
  { token: "('.')", cls: "tok-op" },
  { token: "{uwu}", cls: "tok-brace" },
  { token: "{owo}", cls: "tok-brace" },
  { token: OP_NEQ, cls: "tok-op" },
  { token: OP_EQ, cls: "tok-op" },
  { token: "~~~>", cls: "tok-op" },
  { token: "<=/3", cls: "tok-op" },
  { token: "|$_$", cls: "tok-type" },
  { token: ">_<", cls: "tok-punct" },
  { token: "$_$", cls: "tok-op" },
  { token: "<=3", cls: "tok-op" },
  { token: "</3", cls: "tok-op" },
  { token: "&&>", cls: "tok-op" },
  { token: "||>", cls: "tok-op" },
  { token: "~>~", cls: "tok-op" },
  { token: "<<>", cls: "tok-op" },
  { token: "<>>", cls: "tok-op" },
  { token: "+_+", cls: "tok-op" },
  { token: "-_-", cls: "tok-op" },
  { token: "*_*", cls: "tok-op" },
  { token: "/_/", cls: "tok-op" },
  { token: "%_%", cls: "tok-op" },
  { token: "^_^", cls: "tok-op" },
  { token: "<--", cls: "tok-op" },
  { token: "<<<", cls: "tok-op" },
  { token: "..=", cls: "tok-op" },
  { token: "\\~/", cls: "tok-brace" },
  { token: "/~\\", cls: "tok-brace" },
  { token: "&jk", cls: "tok-op" },
  { token: "{|", cls: "tok-brace" },
  { token: "|}", cls: "tok-brace" },
  { token: "~>", cls: "tok-op" },
  { token: "<3", cls: "tok-op" },
  { token: "!>", cls: "tok-op" },
  { token: "|>", cls: "tok-op" },
  { token: "&>", cls: "tok-op" },
  { token: "^>", cls: "tok-op" },
  { token: "=>", cls: "tok-op" },
  { token: "//", cls: "tok-punct" },
];

const HR_STATIC_COMPLETIONS: readonly CompletionItem[] = [
  { label: "cook", insertText: "cook ", kind: "kw", detail: "declare function" },
  { label: "cooked", insertText: "cooked ", kind: "kw", detail: "return value" },
  { label: "drip", insertText: "drip ", kind: "kw", detail: "declare struct" },
  { label: "mood", insertText: "mood ", kind: "kw", detail: "declare enum" },
  { label: "aura", insertText: "aura ", kind: "kw", detail: "declare trait" },
  { label: "lock_in", insertText: "lock_in ", kind: "kw", detail: "impl block / trait" },
  { label: "vibe", insertText: "vibe ", kind: "kw", detail: "if branch" },
  { label: "hold", insertText: "hold ", kind: "kw", detail: "else if branch" },
  { label: "mid", insertText: "mid ", kind: "kw", detail: "else branch" },
  { label: "vibe_check", insertText: "vibe_check ", kind: "kw", detail: "exhaustive match" },
  { label: "doomscroll", insertText: "doomscroll ", kind: "kw", detail: "while loop" },
  { label: "grind", insertText: "grind ", kind: "kw", detail: "for loop" },
  { label: "fr", insertText: "fr ", kind: "kw", detail: "immutable binding" },
  { label: "jk", insertText: "jk ", kind: "kw", detail: "mutable binding" },
  { label: "og", insertText: "og ", kind: "kw", detail: "const binding" },
  { label: "ngl", insertText: "ngl ", kind: "kw", detail: "print to stdout" },
  { label: "my", insertText: "my ", kind: "kw", detail: "self field access" },
  { label: "lowkey", insertText: "lowkey ", kind: "kw", detail: "default parameter" },
  { label: "rebound", insertText: "rebound ", kind: "kw", detail: "explicit clone" },
  { label: "sep", insertText: "sep", kind: "kw", detail: "propagate error (?)" },
  { label: "side_quest", insertText: "side_quest ", kind: "kw", detail: "spawn OS thread" },
  { label: "loot", insertText: "loot ", kind: "kw", detail: "join thread" },
  { label: "slob", insertText: "slob(", kind: "kw", detail: "step budget cap" },
  { label: "love", insertText: "love", kind: "kw", detail: "boolean true" },
  { label: "nah", insertText: "nah", kind: "kw", detail: "boolean false" },
  { label: "nice", insertText: "nice(", kind: "kw", detail: "Option Some / Ok" },
  { label: "dang", insertText: "dang(", kind: "kw", detail: "Result Err" },
  { label: "bet", insertText: "bet(", kind: "kw", detail: "Result Ok" },
  { label: "nope", insertText: "nope(", kind: "kw", detail: "Result Err" },
  { label: "on_crashout", insertText: "on_crashout |&jk me| {uwu}\n    \n{owo}", kind: "kw", detail: "destructor method" },
  { label: "d-_-b", insertText: "d-_-b", kind: "type", detail: "i32 integer type" },
  { label: "d-__-b", insertText: "d-__-b", kind: "type", detail: "i64 integer type" },
  { label: "vibes", insertText: "vibes", kind: "type", detail: "boolean type" },
  { label: "$_$", insertText: "$_$", kind: "type", detail: "string type" },
  { label: "Crashout", insertText: "Crashout", kind: "type", detail: "Drop destructor trait" },
  { label: "PlotArmor", insertText: "PlotArmor", kind: "type", detail: "Option/Result guard" },
  { label: "o_o", insertText: "o_o ", kind: "op", detail: "string concatenation" },
  { label: "eq (=_=)", insertText: OP_EQ, kind: "op", detail: "equality operator" },
  { label: "neq (!_=)", insertText: OP_NEQ, kind: "op", detail: "inequality operator" },
  { label: "fn", insertText: "cook name |d-_-b x| ~> d-_-b {uwu}\n    cooked x >_<\n{owo}", kind: "snip", detail: "function snippet" },
  { label: "struct", insertText: "drip Name {uwu}\n    d-_-b field >_<\n{owo}", kind: "snip", detail: "struct snippet" },
  { label: "enum", insertText: "mood Name {uwu}\n    A(d-_-b),\n    B\n{owo}", kind: "snip", detail: "enum snippet" },
  { label: "trait", insertText: "aura Name {uwu}\n    cook run |&me| ~> d-_-b >_<\n{owo}", kind: "snip", detail: "trait snippet" },
  { label: "match", insertText: "vibe_check val {uwu}\n    |> pat => {uwu} cooked 0 >_< {owo} xD\n{owo}", kind: "snip", detail: "match snippet" },
  { label: "for", insertText: "grind i <-- 0..5 {uwu}\n    ngl i >_<\n{owo}", kind: "snip", detail: "range loop snippet" },
  { label: "while", insertText: "doomscroll cond {uwu}\n    \n{owo}", kind: "snip", detail: "while loop snippet" },
  { label: "if", insertText: "vibe cond {uwu}\n    \n{owo} mid {uwu}\n    \n{owo}", kind: "snip", detail: "if/else snippet" },
];

const KIND_LABELS: Readonly<Record<CompletionKind, string>> = {
  kw: "kw",
  type: "ty",
  op: "op",
  sym: "sym",
  snip: "snip",
};

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function isIdentStart(ch: string): boolean {
  return (ch >= "a" && ch <= "z") || (ch >= "A" && ch <= "Z") || ch === "_";
}

function isIdentPart(ch: string): boolean {
  return isIdentStart(ch) || (ch >= "0" && ch <= "9");
}

function isDigit(ch: string): boolean {
  return ch >= "0" && ch <= "9";
}

export function highlightHrLine(line: string): string {
  const cached = LINE_HIGHLIGHT_CACHE.get(line);
  if (cached !== undefined) {
    return cached;
  }

  const trimmed = line.trimStart();
  if (trimmed.startsWith("~//~")) {
    const indent = escapeHtml(line.slice(0, line.length - trimmed.length));
    const html = `${indent}<span class="tok-cmt">${escapeHtml(trimmed)}</span>`;
    cacheLine(line, html);
    return html;
  }

  let out = "";
  let i = 0;
  const n = line.length;
  let expectFnName = false;
  let expectTypeName = false;

  while (i < n) {
    // Inline line comment (~//~) — never treat `//` call terminator as a comment.
    if (line.startsWith("~//~", i)) {
      out += `<span class="tok-cmt">${escapeHtml(line.slice(i))}</span>`;
      break;
    }

    // Single-line block comment (~/~ ... ~\~).
    if (line.startsWith("~/~", i)) {
      const closeIdx = line.indexOf("~\\~", i + 3);
      if (closeIdx !== -1) {
        const end = closeIdx + 3;
        out += `<span class="tok-cmt">${escapeHtml(line.slice(i, end))}</span>`;
        i = end;
        continue;
      }
    }

    // Brace strings: `{{{ ... }}}` or `{{ ... }}`.
    if (line.startsWith("{{{", i) || line.startsWith("{{", i)) {
      const delimLen = line.startsWith("{{{", i) ? 3 : 2;
      const closeDelim = delimLen === 3 ? "}}}" : "}}";
      let j = i + delimLen;
      while (j < n) {
        if (line[j] === "\\") {
          j += 2;
          continue;
        }
        if (line.startsWith(closeDelim, j)) {
          j += delimLen;
          break;
        }
        j += 1;
      }
      out += `<span class="tok-str">${escapeHtml(line.slice(i, j))}</span>`;
      i = j;
      expectFnName = false;
      expectTypeName = false;
      continue;
    }

    // Multi-character HR-Lang tokens & operators.
    let matchedSpecial = false;
    for (const spec of HR_SPECIAL_TOKENS) {
      if (line.startsWith(spec.token, i)) {
        out += `<span class="${spec.cls}">${escapeHtml(spec.token)}</span>`;
        i += spec.token.length;
        matchedSpecial = true;
        expectFnName = false;
        expectTypeName = false;
        break;
      }
    }
    if (matchedSpecial) {
      continue;
    }

    const ch = line[i] ?? "";

    // Possessive operator (`obj's field`, `math' abs`).
    if (ch === "'" && i > 0 && isIdentPart(line[i - 1] ?? "")) {
      if (line.startsWith("'s", i) && (i + 2 >= n || !isIdentPart(line[i + 2] ?? ""))) {
        out += `<span class="tok-poss">'s</span>`;
        i += 2;
      } else {
        out += `<span class="tok-poss">'</span>`;
        i += 1;
      }
      continue;
    }

    // Quoted strings.
    if (ch === "\"" || ch === "'") {
      const quote = ch;
      let j = i + 1;
      while (j < n) {
        if (line[j] === "\\") {
          j += 2;
          continue;
        }
        if (line[j] === quote) {
          j += 1;
          break;
        }
        j += 1;
      }
      out += `<span class="tok-str">${escapeHtml(line.slice(i, j))}</span>`;
      i = j;
      expectFnName = false;
      expectTypeName = false;
      continue;
    }

    // Identifiers, keywords, types, and declaration names.
    if (isIdentStart(ch)) {
      let j = i + 1;
      while (j < n && isIdentPart(line[j] ?? "")) {
        j += 1;
      }
      const word = line.slice(i, j);
      if (HR_KEYWORDS.has(word)) {
        out += `<span class="tok-kw">${escapeHtml(word)}</span>`;
        expectFnName = word === "cook";
        expectTypeName = word === "drip" || word === "mood" || word === "aura";
      } else if (expectFnName) {
        out += `<span class="tok-fn">${escapeHtml(word)}</span>`;
        expectFnName = false;
      } else if (expectTypeName || HR_BUILTIN_TYPES.has(word) || /^[A-Z][A-Za-z0-9_]*$/.test(word)) {
        out += `<span class="tok-type">${escapeHtml(word)}</span>`;
        expectTypeName = false;
      } else {
        out += escapeHtml(word);
      }
      i = j;
      continue;
    }

    // Numeric literals.
    if (isDigit(ch)) {
      let j = i + 1;
      while (j < n && /[0-9._xXa-fA-F]/.test(line[j] ?? "")) {
        j += 1;
      }
      out += `<span class="tok-num">${escapeHtml(line.slice(i, j))}</span>`;
      i = j;
      expectFnName = false;
      expectTypeName = false;
      continue;
    }

    // Single-char punctuation / borrows / parameter pipes.
    if (ch === "|" || ch === "&" || ch === "*" || ch === "/" || ch === ":") {
      out += `<span class="tok-punct">${escapeHtml(ch)}</span>`;
      i += 1;
      continue;
    }

    if (ch !== " " && ch !== "\t") {
      expectFnName = false;
      expectTypeName = false;
    }
    out += escapeHtml(ch);
    i += 1;
  }

  cacheLine(line, out);
  return out;
}

function cacheLine(line: string, html: string): void {
  if (LINE_HIGHLIGHT_CACHE.size >= MAX_LINE_CACHE_ENTRIES) {
    LINE_HIGHLIGHT_CACHE.clear();
  }
  LINE_HIGHLIGHT_CACHE.set(line, html);
}

export function highlightHrSource(source: string): string {
  const normalized = source.replace(/\r\n/g, "\n");
  const lines = normalized.split("\n");
  return lines.map((line) => highlightHrLine(line)).join("\n") + "\n";
}

function extractFileSymbols(source: string): CompletionItem[] {
  const seen = new Set<string>();
  const out: CompletionItem[] = [];
  const patterns: readonly { readonly re: RegExp; readonly detail: string }[] = [
    { re: /\bcook\s+([A-Za-z_][A-Za-z0-9_]*)/g, detail: "local function" },
    { re: /\bdrip\s+([A-Za-z_][A-Za-z0-9_]*)/g, detail: "local struct" },
    { re: /\bmood\s+([A-Za-z_][A-Za-z0-9_]*)/g, detail: "local enum" },
    { re: /\baura\s+([A-Za-z_][A-Za-z0-9_]*)/g, detail: "local trait" },
    { re: /\b(?:fr|jk|og)\s+(?:[A-Za-z_][A-Za-z0-9_-]*\s+)?([A-Za-z_][A-Za-z0-9_]*)\s*~>/g, detail: "local binding" },
  ];
  for (const pat of patterns) {
    pat.re.lastIndex = 0;
    let m = pat.re.exec(source);
    while (m !== null) {
      const name = m[1];
      if (name && !HR_KEYWORDS.has(name) && !seen.has(name)) {
        seen.add(name);
        out.push({ label: name, insertText: name, kind: "sym", detail: pat.detail });
      }
      m = pat.re.exec(source);
    }
  }
  return out;
}

interface PrefixInfo {
  readonly prefix: string;
  readonly startOffset: number;
  readonly lineIdx: number;
  readonly colIdx: number;
}

function getCompletionPrefix(source: string, caret: number): PrefixInfo {
  let start = caret;
  while (start > 0) {
    const ch = source[start - 1] ?? "";
    if (isIdentPart(ch) || ch === "-") {
      start -= 1;
    } else {
      break;
    }
  }
  const beforeCaret = source.slice(0, caret);
  const lastNl = beforeCaret.lastIndexOf("\n");
  const lineIdx = beforeCaret.split("\n").length - 1;
  const colIdx = lastNl === -1 ? caret : caret - lastNl - 1;
  return {
    prefix: source.slice(start, caret),
    startOffset: start,
    lineIdx,
    colIdx,
  };
}

export interface HrPlaygroundEditorController {
  sync(): void;
  setErrorLines(lines: readonly number[]): void;
  focusPosition(line: number, col: number): void;
  closePopup(): void;
}

export function attachHrPlaygroundEditor(
  editor: HTMLTextAreaElement,
  backdrop: HTMLElement,
  gutter: HTMLElement,
  popup: HTMLElement,
): HrPlaygroundEditorController {
  let errorLines = new Set<number>();
  let items: CompletionItem[] = [];
  let activeIdx = 0;
  let activePrefix: PrefixInfo | null = null;
  let blurCloseTimer: number | null = null;
  let lastLineCount = -1;
  let lastErrorSig = "";
  let lastActiveLine = -1;

  const clearBlurCloseTimer = (): void => {
    if (blurCloseTimer !== null) {
      window.clearTimeout(blurCloseTimer);
      blurCloseTimer = null;
    }
  };

  const getCurrentLineNumber = (): number => {
    const pos = editor.selectionStart ?? 0;
    let line = 1;
    const val = editor.value;
    for (let i = 0; i < pos && i < val.length; i += 1) {
      if (val[i] === "\n") {
        line += 1;
      }
    }
    return line;
  };

  const syncScroll = (): void => {
    backdrop.scrollTop = editor.scrollTop;
    backdrop.scrollLeft = editor.scrollLeft;
    gutter.scrollTop = editor.scrollTop;
  };

  const renderGutter = (lineCount: number, activeLine: number): void => {
    const errSig = Array.from(errorLines).sort((a, b) => a - b).join(",");
    if (lineCount === lastLineCount && errSig === lastErrorSig && activeLine === lastActiveLine) {
      return;
    }
    lastLineCount = lineCount;
    lastErrorSig = errSig;
    lastActiveLine = activeLine;
    const frag = document.createDocumentFragment();
    for (let ln = 1; ln <= lineCount; ln += 1) {
      const row = document.createElement("div");
      row.className = "pg-gutter-line";
      if (errorLines.has(ln)) {
        row.classList.add("is-err");
      } else if (ln === activeLine) {
        row.classList.add("is-active");
      }
      row.textContent = String(ln);
      frag.appendChild(row);
    }
    gutter.textContent = "";
    gutter.appendChild(frag);
  };

  const sync = (): void => {
    const src = editor.value;
    backdrop.innerHTML = highlightHrSource(src);
    const lineCount = Math.max(1, src.split("\n").length);
    const activeLine = document.activeElement === editor ? getCurrentLineNumber() : -1;
    renderGutter(lineCount, activeLine);
    syncScroll();
  };

  const closePopup = (): void => {
    clearBlurCloseTimer();
    items = [];
    activeIdx = 0;
    activePrefix = null;
    popup.hidden = true;
    popup.textContent = "";
  };

  const applyCompletion = (item: CompletionItem): void => {
    const info = activePrefix ?? getCompletionPrefix(editor.value, editor.selectionStart);
    const before = editor.value.slice(0, info.startOffset);
    const after = editor.value.slice(editor.selectionEnd);
    editor.value = `${before}${item.insertText}${after}`;
    const caret = info.startOffset + item.insertText.length;
    editor.selectionStart = caret;
    editor.selectionEnd = caret;
    closePopup();
    sync();
    editor.focus();
  };

  const renderPopup = (info: PrefixInfo, matches: CompletionItem[]): void => {
    clearBlurCloseTimer();
    items = matches;
    activeIdx = 0;
    activePrefix = info;
    popup.textContent = "";
    popup.setAttribute("role", "listbox");

    matches.forEach((item, idx) => {
      const row = document.createElement("button");
      row.type = "button";
      row.className = idx === 0 ? "pg-ac-item is-active" : "pg-ac-item";
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", idx === 0 ? "true" : "false");

      const badge = document.createElement("span");
      badge.className = `pg-ac-badge pg-ac-${item.kind}`;
      badge.textContent = KIND_LABELS[item.kind];

      const label = document.createElement("span");
      label.className = "pg-ac-label";
      label.textContent = item.label;

      const detail = document.createElement("span");
      detail.className = "pg-ac-detail";
      detail.textContent = item.detail;

      row.appendChild(badge);
      row.appendChild(label);
      row.appendChild(detail);

      row.addEventListener("pointerdown", (ev: PointerEvent) => {
        ev.preventDefault();
        applyCompletion(item);
      });
      popup.appendChild(row);
    });

    const computed = window.getComputedStyle(editor);
    const lineHeight = Number.parseFloat(computed.lineHeight) || 21;
    const fontSize = Number.parseFloat(computed.fontSize) || 13;
    const padTop = Number.parseFloat(computed.paddingTop) || 12;
    const padLeft = Number.parseFloat(computed.paddingLeft) || 12;
    const charWidth = fontSize * 0.6;
    const startCol = Math.max(0, info.colIdx - info.prefix.length);

    const rawTop = padTop + (info.lineIdx + 1) * lineHeight - editor.scrollTop + 2;
    const rawLeft = padLeft + startCol * charWidth - editor.scrollLeft;
    popup.hidden = false;
    const popupWidth = popup.offsetWidth || 240;
    const popupHeight = popup.offsetHeight || 120;
    const maxLeft = Math.max(4, editor.clientWidth - popupWidth - 6);
    const maxTop = Math.max(4, editor.clientHeight - popupHeight - 6);

    popup.style.top = `${Math.min(Math.max(4, rawTop), maxTop)}px`;
    popup.style.left = `${Math.min(Math.max(4, rawLeft), maxLeft)}px`;
  };

  const updatePopupSelection = (nextIdx: number): void => {
    if (items.length === 0) {
      return;
    }
    activeIdx = (nextIdx + items.length) % items.length;
    const rows = popup.querySelectorAll(".pg-ac-item");
    rows.forEach((el, idx) => {
      const selected = idx === activeIdx;
      el.classList.toggle("is-active", selected);
      el.setAttribute("aria-selected", selected ? "true" : "false");
      if (selected) {
        el.scrollIntoView({ block: "nearest" });
      }
    });
  };

  const openCompletions = (force: boolean): void => {
    const info = getCompletionPrefix(editor.value, editor.selectionStart);
    const q = info.prefix.toLowerCase();
    if (!force && q.length < 2) {
      closePopup();
      return;
    }
    // Skip autocomplete while typing inside a `~//~` comment on the current line.
    const lineStart = editor.value.lastIndexOf("\n", editor.selectionStart - 1) + 1;
    const linePrefix = editor.value.slice(lineStart, editor.selectionStart);
    if (linePrefix.includes("~//~")) {
      closePopup();
      return;
    }

    const catalog = [...extractFileSymbols(editor.value), ...HR_STATIC_COMPLETIONS];
    const matches = catalog
      .filter((item) => {
        if (q.length === 0) {
          return true;
        }
        const lbl = item.label.toLowerCase();
        return lbl.startsWith(q) && (force || lbl !== q);
      })
      .slice(0, MAX_COMPLETION_ITEMS);

    if (matches.length === 0) {
      closePopup();
      return;
    }
    renderPopup(info, matches);
  };

  editor.addEventListener("input", () => {
    sync();
    openCompletions(false);
  });
  editor.addEventListener("scroll", () => {
    syncScroll();
    if (!popup.hidden) {
      closePopup();
    }
  });
  editor.addEventListener("click", () => {
    closePopup();
    sync();
  });
  editor.addEventListener("blur", () => {
    clearBlurCloseTimer();
    blurCloseTimer = window.setTimeout(closePopup, 120);
    sync();
  });
  editor.addEventListener("focus", () => {
    clearBlurCloseTimer();
    sync();
  });
  editor.addEventListener("keyup", (ev: KeyboardEvent) => {
    if (
      ev.key === "ArrowUp" ||
      ev.key === "ArrowDown" ||
      ev.key === "ArrowLeft" ||
      ev.key === "ArrowRight" ||
      ev.key === "Home" ||
      ev.key === "End"
    ) {
      renderGutter(Math.max(1, editor.value.split("\n").length), getCurrentLineNumber());
    }
  });

  editor.addEventListener("keydown", (ev: KeyboardEvent) => {
    if ((ev.ctrlKey || ev.metaKey) && ev.key === " ") {
      ev.preventDefault();
      openCompletions(true);
      return;
    }
    if (!popup.hidden && items.length > 0) {
      if (ev.key === "ArrowDown") {
        ev.preventDefault();
        updatePopupSelection(activeIdx + 1);
        return;
      }
      if (ev.key === "ArrowUp") {
        ev.preventDefault();
        updatePopupSelection(activeIdx - 1);
        return;
      }
      if (ev.key === "Escape") {
        ev.preventDefault();
        closePopup();
        return;
      }
      if ((ev.key === "Tab" || ev.key === "Enter") && !ev.ctrlKey && !ev.metaKey) {
        const chosen = items[activeIdx];
        if (chosen) {
          ev.preventDefault();
          applyCompletion(chosen);
          return;
        }
      }
    }
    if (ev.key === "Tab" && !ev.ctrlKey && !ev.metaKey && !ev.altKey) {
      ev.preventDefault();
      const start = editor.selectionStart;
      const end = editor.selectionEnd;
      editor.value = `${editor.value.slice(0, start)}${INDENT_UNIT}${editor.value.slice(end)}`;
      const caret = start + INDENT_UNIT.length;
      editor.selectionStart = caret;
      editor.selectionEnd = caret;
      sync();
      return;
    }
    if (ev.key === "Enter" && !ev.ctrlKey && !ev.metaKey && !ev.shiftKey) {
      const pos = editor.selectionStart;
      const lineStart = editor.value.lastIndexOf("\n", pos - 1) + 1;
      const lineBefore = editor.value.slice(lineStart, pos);
      const indentMatch = /^[ \t]*/.exec(lineBefore);
      const baseIndent = indentMatch ? indentMatch[0] : "";
      const extraIndent = lineBefore.trimEnd().endsWith("{uwu}") ? INDENT_UNIT : "";
      if (baseIndent.length > 0 || extraIndent.length > 0) {
        ev.preventDefault();
        const insert = `\n${baseIndent}${extraIndent}`;
        editor.value = `${editor.value.slice(0, pos)}${insert}${editor.value.slice(editor.selectionEnd)}`;
        const caret = pos + insert.length;
        editor.selectionStart = caret;
        editor.selectionEnd = caret;
        sync();
      }
    }
  });

  sync();

  return {
    sync,
    setErrorLines(lines: readonly number[]): void {
      errorLines = new Set(lines.filter((ln) => ln >= 1));
      lastErrorSig = "__dirty__";
      renderGutter(
        Math.max(1, editor.value.split("\n").length),
        document.activeElement === editor ? getCurrentLineNumber() : -1,
      );
    },
    focusPosition(line: number, col: number): void {
      const targetLine = Math.max(1, Math.trunc(line));
      const targetCol = Math.max(1, Math.trunc(col));
      const lines = editor.value.split("\n");
      const clampedLine = Math.min(targetLine, lines.length);
      let offset = 0;
      for (let i = 0; i < clampedLine - 1; i += 1) {
        offset += (lines[i]?.length ?? 0) + 1;
      }
      const lineLen = lines[clampedLine - 1]?.length ?? 0;
      const caret = offset + Math.min(targetCol - 1, lineLen);
      closePopup();
      editor.focus();
      editor.setSelectionRange(caret, caret);
      const lineHeight = Number.parseFloat(window.getComputedStyle(editor).lineHeight) || 18;
      const targetTop = Math.max(0, (clampedLine - 3) * lineHeight);
      editor.scrollTop = targetTop;
      sync();
    },
    closePopup,
  };
}
