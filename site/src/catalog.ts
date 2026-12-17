// Static content catalog for the HR-Lang landing page:
// runnable playground examples, HR-OS showcase slides, and quickstart install snippets.

export const OP_EQ = "=_=";
export const OP_NEQ = "!_=";
export const MASCOT_NOTES_SRC = "assets/hr_mascot_notes.svg";
export const MASCOT_WRITEUP_SRC = "assets/hr_mascot_writeup.svg";

export const HERO_SNIPPET: string = [
  "drip Eng {uwu} d-_-b shipped >_< {owo}",
  "aura Scorable {uwu} cook score |&me, d-_-b b lowkey 10| ~> d-_-b >_< {owo}",
  "lock_in Eng's Scorable {uwu}",
  "    cook score |&me, d-_-b b lowkey 10| ~> d-_-b {uwu}",
  "        cooked my shipped *_* 5 +_+ b >_< {owo}",
  "{owo}",
  "fr e ~> Eng {| shipped: 6 |} >_<",
  "ngl (e's score //) >_<   ngl (e's score 25 //) >_<   ~//~ 40, 55",
].join("\n");

export const OS_FEATURED_SLIDE_IDS: readonly string[] = [
  "doom",
  "browser",
  "studio",
  "acid2",
];

export interface PlaygroundExample {
  readonly id: string;
  readonly label: string;
  readonly source: string;
}

export interface OsSlide {
  readonly id: string;
  readonly label: string;
  readonly src: string;
  readonly alt: string;
  readonly caption: string;
}

export interface InstallSnippet {
  readonly id: string;
  readonly label: string;
  readonly code: string;
}

export const EXAMPLES: readonly PlaygroundExample[] = [
  {
    id: "structs",
    label: "Possessives & Traits",
    source: [
      "~//~ Possessives ('s, my), aura traits, and lowkey defaults",
      "drip Engineer {uwu}",
      "    d-_-b shipped >_<",
      "{owo}",
      "",
      "aura Scorable {uwu}",
      "    cook score |&me, d-_-b bonus lowkey 10| ~> d-_-b >_<",
      "{owo}",
      "",
      "lock_in Engineer's Scorable {uwu}",
      "    cook score |&me, d-_-b bonus lowkey 10| ~> d-_-b {uwu}",
      "        cooked my shipped *_* 5 +_+ bonus >_<",
      "    {owo}",
      "{owo}",
      "",
      "cook main || ~> d-_-b {uwu}",
      "    fr eng ~> Engineer {| shipped: 6 |} >_<",
      "    fr base ~> eng's score // >_<",
      "    fr boosted ~> eng's score 25 // >_<",
      "    ngl {{Default bonus (10):}} >_<",
      "    ngl base >_<",
      "    ngl {{Custom bonus (25):}} >_<",
      "    ngl boosted >_<",
      "    cooked base +_+ boosted >_<",
      "{owo}",
      "",
      "main // >_<",
    ].join("\n"),
  },
  {
    id: "fib",
    label: "Fibonacci",
    source: [
      "~//~ Recursive Fibonacci compiled to Wasm in the browser",
      "cook fib |d-_-b n| ~> d-_-b {uwu}",
      "    vibe n <=3 1 {uwu}",
      "        cooked n >_<",
      "    {owo}",
      "    cooked (fib (n -_- 1) //) +_+ (fib (n -_- 2) //) >_<",
      "{owo}",
      "",
      "cook main || ~> d-_-b {uwu}",
      "    fr d-_-b ans ~> fib 12 // >_<",
      "    ngl {{fib(12) =}} >_<",
      "    ngl ans >_<",
      "    cooked ans >_<",
      "{owo}",
      "",
      "main // >_<",
    ].join("\n"),
  },
  {
    id: "match",
    label: "Enums & Match",
    source: [
      "~//~ Algebraic enums (mood) and exhaustive vibe_check match",
      "mood Packet {uwu}",
      "    Ping(d-_-b),",
      "    Data(d-_-b),",
      "    Close",
      "{owo}",
      "",
      "cook score |Packet p| ~> d-_-b {uwu}",
      "    vibe_check p {uwu}",
      "        |> Ping(seq) => {uwu} cooked seq +_+ 1 >_< {owo} xD",
      "        |> Data(bytes) => {uwu} cooked bytes *_* 2 >_< {owo} xD",
      "        |> Close => {uwu} cooked 0 >_< {owo} xD",
      "    {owo}",
      "{owo}",
      "",
      "cook main || ~> d-_-b {uwu}",
      "    fr d-_-b total ~> (score (Ping 7 //) //) +_+ (score (Data 64 //) //) >_<",
      "    ngl {{Packet score:}} >_<",
      "    ngl total >_<",
      "    cooked total >_<",
      "{owo}",
      "",
      "main // >_<",
    ].join("\n"),
  },
  {
    id: "crashout",
    label: "Crashout (Drop)",
    source: [
      "~//~ Deterministic Crashout destructors lowered through unified MIR",
      "drip Lease {uwu}",
      "    d-_-b id >_<",
      "{owo}",
      "",
      "lock_in Lease's Crashout {uwu}",
      "    cook on_crashout |&jk me| {uwu}",
      "        ngl {{Releasing lease:}} >_<",
      "        ngl my id >_<",
      "    {owo}",
      "{owo}",
      "",
      "cook use_lease |d-_-b id| ~> d-_-b {uwu}",
      "    fr Lease l ~> Lease {| id: id |} >_<",
      "    ngl {{Acquired lease:}} >_<",
      "    ngl l's id >_<",
      "    cooked l's id *_* 10 >_<",
      "{owo}",
      "",
      "cook main || ~> d-_-b {uwu}",
      "    fr d-_-b res ~> use_lease 7 // >_<",
      "    ngl {{Result:}} >_<",
      "    ngl res >_<",
      "    cooked res >_<",
      "{owo}",
      "",
      "main // >_<",
    ].join("\n"),
  },
  {
    id: "loops",
    label: "Loops & Primes",
    source: [
      "~//~ Count primes <= 100 with jk bindings and doomscroll",
      "cook is_prime |d-_-b n| ~> d-_-b {uwu}",
      "    vibe n <3 2 {uwu}",
      "        cooked 0 >_<",
      "    {owo}",
      "    jk d-_-b d ~> 2 >_<",
      "    doomscroll (d *_* d) <=3 n {uwu}",
      `        vibe (n %_% d) ${OP_EQ} 0 {uwu}`,
      "            cooked 0 >_<",
      "        {owo}",
      "        d ~> d +_+ 1 >_<",
      "    {owo}",
      "    cooked 1 >_<",
      "{owo}",
      "",
      "cook main || ~> d-_-b {uwu}",
      "    jk d-_-b count ~> 0 >_<",
      "    jk d-_-b k ~> 2 >_<",
      "    doomscroll k <=3 100 {uwu}",
      "        count ~> count +_+ (is_prime k //) >_<",
      "        k ~> k +_+ 1 >_<",
      "    {owo}",
      "    ngl {{Primes <= 100:}} >_<",
      "    ngl count >_<",
      "    cooked count >_<",
      "{owo}",
      "",
      "main // >_<",
    ].join("\n"),
  },
  {
    id: "borrow",
    label: "Borrow Checker",
    source: [
      "~//~ Intentional error: mutating count while &count is live.",
      "~//~ Comment out `count ~> 99 >_<` and Run to pass borrow check.",
      "cook main || ~> d-_-b {uwu}",
      "    jk d-_-b count ~> 41 >_<",
      "    fr &d-_-b view ~> &count >_<",
      "    count ~> 99 >_<",
      "    fr d-_-b ans ~> *view +_+ 1 >_<",
      "    ngl ans >_<",
      "    cooked ans >_<",
      "{owo}",
      "",
      "main // >_<",
    ].join("\n"),
  },
];

export const OS_SLIDES: readonly OsSlide[] = [
  {
    id: "browser",
    label: "Hacker News",
    src: "assets/03_qemu_cosmobrowse_web_and_tabs.png",
    alt: "CosmoBrowse rendering live Hacker News over TLS 1.3 inside bare-metal HR-OS",
    caption:
      "CosmoBrowse rendering live HTTPS Hacker News in a dedicated native Servo WebView with per-tab/per-site partitioned cookie jars and bare-metal TLS 1.3 WebPKI.",
  },
  {
    id: "studio",
    label: "HR-Code 6.0",
    src: "assets/05_qemu_hrcode_studio_live_app.png",
    alt: "HR-Code 6.0 visual form designer compiling hr_counter.hr to WebAssembly inside bare-metal HR-OS",
    caption:
      "HR-Code 6.0 compiling hr_counter.hr to WebAssembly via in-OS hr_frontend.wasm (type, consent, and NLL borrow checks) and syncing hr_counter.hrapp to ExFAT on bare metal.",
  },
  {
    id: "terminal",
    label: "Command Prompt",
    src: "assets/06_qemu_explorer_and_terminal.png",
    alt: "HR-OS Command Prompt running WASI binaries, pipes, and live TLS 1.3 curl",
    caption:
      "Command Prompt running WASI Preview 1 binaries via SpiderMonkey Wasm JIT (hello.wasm, prime sieve), ExFAT pipes, and live TLS 1.3 curl on bare metal.",
  },
  {
    id: "doom",
    label: "DOM (GIF)",
    src: "assets/09_qemu_hr_doom.gif",
    alt: "Animated capture of DOM HR-Lang 2.5D raycaster running in bare-metal HR-OS",
    caption:
      "Live animated capture of DOM — a 320x192 software-rendered 2.5D raycaster written in HR-Lang (textured floors/ceilings, dynamic lights, 3 weapons, 5 interconnected puzzle sectors with keycards, breaker switches, laser gates, and secrets), compiled to WebAssembly, and running on bare-metal QEMU and Android AVF/pKVM.",
  },
  {
    id: "acid2",
    label: "W3C Acid2",
    src: "assets/04_qemu_cosmobrowse_acid2.png",
    alt: "W3C Acid2 reference test passing natively in bare-metal Servo on HR-OS",
    caption:
      "W3C Acid2 yellow smiley rendered natively on bare metal by Servo's Stylo CSS engine and WebRender SWGL with zero red error pixels.",
  },
  {
    id: "ietf",
    label: "IETF TLS 1.3",
    src: "assets/10_qemu_cosmobrowse_ietf.png",
    alt: "CosmoBrowse rendering ietf.org over bare-metal TLS 1.3",
    caption:
      "Responsive ietf.org hero photography, webfonts, and isolated tab cookie jar rendered natively over bare-metal Intel E1000 TCP + TLS 1.3.",
  },
  {
    id: "desktop",
    label: "Desktop Boot",
    src: "assets/01_qemu_desktop_boot.png",
    alt: "HR-OS bare-metal Cobalt desktop boot rendered by Servo in QEMU",
    caption:
      "Bare-metal x86_64 QEMU boot of HR-OS rendering the 21-app Cobalt desktop shell and CosmoBrowse Start Page with 0 RWX pages.",
  },
  {
    id: "start-menu",
    label: "Start Menu",
    src: "assets/02_qemu_start_menu.png",
    alt: "HR-OS two-column Cobalt Start Menu launching built-in desktop applications in QEMU",
    caption:
      "Two-column Cobalt Start Menu rendered by Servo on bare metal with direct launchers across all 21 bundled desktop, development, and system applications.",
  },
  {
    id: "wasm-studio",
    label: "WASM Studio",
    src: "assets/08_qemu_wasm_studio.png",
    alt: "WASM Studio executing hello.wasm via SpiderMonkey Wasm JIT inside HR-OS",
    caption:
      "WASM Studio executing WASI Preview 1 and HR-Lang WebAssembly modules directly on bare metal via SpiderMonkey's x86_64 Wasm JIT.",
  },
  {
    id: "multitask",
    label: "Multitasking",
    src: "assets/07_qemu_wm_snap_and_multitask.png",
    alt: "HR-OS Window Manager snapping and Task Manager live kernel telemetry",
    caption:
      "Window Manager edge-snap, 8-direction resize, and Task Manager reading live hardware W^X, buddy allocator, and capability IPC telemetry.",
  },
];

export const INSTALL_SNIPPETS: readonly InstallSnippet[] = [
  {
    id: "linux",
    label: "Linux x86_64",
    code: [
      "# Option A: Standalone Linux x86_64 archive (pure-Rust CIT W^X JIT + LSP, no system LLVM required)",
      "curl -fLO https://github.com/domenukk/hr-lang/releases/download/v0.1.0/hr-lang-v0.1.0-x86_64-unknown-linux-gnu-standalone.tar.gz",
      "tar -xzf hr-lang-v0.1.0-x86_64-unknown-linux-gnu-standalone.tar.gz",
      "cd hr-lang-v0.1.0-x86_64-unknown-linux-gnu-standalone",
      "./hr-lang init hello_app && ./hr-lang jit hello_app/main.hr",
      "",
      "# Option B: Full native LLVM 21 archive (requires system libllvm21, e.g. apt install llvm-21)",
      "curl -fLO https://github.com/domenukk/hr-lang/releases/download/v0.1.0/hr-lang-v0.1.0-x86_64-unknown-linux-gnu.tar.gz",
      "tar -xzf hr-lang-v0.1.0-x86_64-unknown-linux-gnu.tar.gz && cd hr-lang-v0.1.0-x86_64-unknown-linux-gnu",
      "./hr-lang init hello_app && ./hr-lang build --backend llvm hello_app/main.hr -o hello && ./hello",
    ].join("\n"),
  },
  {
    id: "macos",
    label: "macOS Apple Silicon",
    code: [
      "# Self-contained Apple Silicon binary (CLI, CIT W^X JIT, checker, formatter, Wasm compiler, LSP)",
      "curl -fLO https://github.com/domenukk/hr-lang/releases/download/v0.1.0/hr-lang-v0.1.0-aarch64-apple-darwin.tar.gz",
      "tar -xzf hr-lang-v0.1.0-aarch64-apple-darwin.tar.gz",
      "cd hr-lang-v0.1.0-aarch64-apple-darwin",
      "",
      "./hr-lang --version",
      "./hr-lang init hello_app && ./hr-lang jit hello_app/main.hr",
    ].join("\n"),
  },
  {
    id: "cargo",
    label: "Cargo / Source",
    code: [
      "# Install standalone CLI + LSP + CIT JIT from crates.io (stable Rust 1.95+; 1.87+ without cit-jit)",
      "cargo install hr-lang --features lsp,cit-jit",
      "",
      "# Or build from source alongside sibling ../cit with CIT + LLVM 21 codegen",
      "git clone https://github.com/domenukk/cit.git && git clone https://github.com/domenukk/hr-lang.git && cd hr-lang",
      "LLVM_SYS_211_PREFIX=/usr/lib/llvm-21 cargo build --release --features codegen,lsp,cit-jit",
      "cargo build --release -p hr-runtime",
    ].join("\n"),
  },
  {
    id: "embed",
    label: "Embed in Rust",
    code: [
      "# Cargo.toml — embed verified HR-Lang scripts in any Rust crate",
      "[dependencies]",
      'hr-embed = "0.1.0"',
      'hr-macros = "0.1.0"',
      "",
      "// src/main.rs",
      "let mut engine = hr_embed::HrEngine::new();",
      "let val: i64 = engine.run_and_get(",
      '    "cook add |d-_-b a, d-_-b b| ~> d-_-b {uwu} cooked a +_+ b >_< {owo}\\nfr d-_-b sum ~> add 20 / 22 // >_<",',
      '    "sum",',
      ")?;",
    ].join("\n"),
  },
  {
    id: "vscode",
    label: "VS Code & Wasm",
    code: [
      "# Install the VS Code extension (syntax highlighting, snippets, hr-lang lsp)",
      "curl -fLO https://github.com/domenukk/hr-lang/releases/download/v0.1.0/hr-lang-vscode-v0.1.0.vsix",
      "code --install-extension hr-lang-vscode-v0.1.0.vsix",
      "",
      "# Emit unified MIR, 32-bit Wasm, or 64-bit Wasm from any .hr file",
      "hr-lang build --emit-mir examples/fibonacci.hr -o fib.mir",
      "hr-lang build --emit-wasm examples/fibonacci.hr -o fib.wasm",
      "hr-lang build --emit-wasm64 examples/fibonacci.hr -o fib64.wasm",
    ].join("\n"),
  },
];
