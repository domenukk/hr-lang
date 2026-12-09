<p align="center">
  <img src="site/assets/hr_mascot.svg" alt="HR-Lang mascot" width="132" height="132">
</p>

# HR-Lang

> *"Human Rust" — a programming language for the agentic era.*

**HR-Lang** pairs readable syntax — English possessives, modern keywords, and clean call separators — with borrow-checked memory safety and `rustc -O3`-class native speed. Zero garbage collector; compiles to Linux, macOS, WebAssembly, bare-metal `x86_64` / `AArch64`, and Motorola 68000.

**[Landing Page](https://domenukk.github.io/hr-lang/)** · **[Live Playground](https://domenukk.github.io/hr-lang/#playground)** · **[HR-OS Live](https://domenukk.github.io/hr-os/)** · **[Spec](docs/SPEC.md)** · **[Grammar](grammar.ebnf)** · **[Examples](examples/README.md)** · **[Releases](https://github.com/domenukk/hr-lang/releases/latest)**

---

[![HR-Lang live browser playground](site/assets/hr_playground.png)](https://domenukk.github.io/hr-lang/#playground)

## Example

```hr
drip Engineer {uwu}
    d-_-b shipped >_<
{owo}

aura Scorable {uwu}
    cook score |&me, d-_-b bonus lowkey 10| ~> d-_-b >_<
{owo}

lock_in Engineer's Scorable {uwu}
    cook score |&me, d-_-b bonus lowkey 10| ~> d-_-b {uwu}
        cooked my shipped *_* 5 +_+ bonus >_<
    {owo}
{owo}

fr eng ~> Engineer {| shipped: 6 |} >_<
ngl (eng's score //) >_<      ~//~ 40 (uses default bonus)
ngl (eng's score 25 //) >_<   ~//~ 55
```

- **Legible syntax**: English possessives (`eng's score //`, `my shipped`, `lock_in Engineer's Scorable`), expressive keywords (`cook`, `drip`, `aura`, `vibe`, `fr`, `lowkey`), and `/` ... `//` argument delimiters.
- **Native speed**: LLVM 18 `-O3` + `lld` (plus GCC `libgccjit`, Cranelift, and WebAssembly) matching or beating `rustc -O3` on compute, sorting, enums, strings, and multithreaded workloads, with faster static checks.
- **Memory safety without GC**: Bidirectional type inference, move tracking, non-lexical lifetime borrows (`&T` / `&jk T`), deterministic `Crashout` destructors, and bounded `slob(N)` step budgets.
- **Complete toolchain**: Formatter, linter, test runner, doc generator, REPL, LSP + [VS Code extension](editors/vscode/), Rust embedding (`hr-embed`, `hr-macros`), and WASI runtime (`hr_wasm`).

---

## Quick Start

```bash
# Install standalone CLI + LSP (stable Rust 1.87+, no LLVM required)
cargo install hr-lang --features lsp

# Or build with native LLVM 18 JIT & AOT (prebuilt archives on GitHub Releases)
cargo build --release --features codegen,lsp
```

```bash
hr-lang check examples/traits_and_defaults.hr
hr-lang run examples/traits_and_defaults.hr
hr-lang jit examples/traits_and_defaults.hr
hr-lang build --backend llvm examples/traits_and_defaults.hr -o app && ./app
hr-lang build --emit-wasm examples/traits_and_defaults.hr -o app.wasm
```

Full setup guide: [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md).

---

## Syntax & Docs

| HR-Lang | Rust | Notes |
|---------|------|-------|
| `eng's score 25 //` · `my field` | `eng.score(25)` · `self.field` | English possessives (`'s`, `my`) and `/` ... `//` calls |
| `cook f \|T a, T b lowkey v\| ~> R` | `fn f(a: T, b: T) -> R` | Function with `lowkey` default; `cooked x >_<` returns |
| `{uwu}` ... `{owo}` · `>_<` · `~//~` | `{` ... `}` · `;` · `//` | Blocks, terminator, and line comment |
| `fr` / `jk` / `og` · `&x` / `&jk x` | `let` / `let mut` / `const` · `&` / `&mut` | Bindings and borrows (`rebound` clones) |
| `drip` / `mood` / `aura` / `lock_in` / `Crashout` | `struct` / `enum` / `trait` / `impl` / `Drop` | Types, traits, generics, and destructors |
| `vibe` / `hold` / `mid` · `vibe_check` · `sep` | `if` / `else if` / `else` · `match` · `?` | Branching, pattern matching, and error propagation |
| `grind` / `doomscroll` · `side_quest` / `loot` | `for` / `while` · `spawn` / `join` | Loops and OS threads (`slob(N)` caps steps) |

Docs: **[`docs/SPEC.md`](docs/SPEC.md)** · **[`grammar.ebnf`](grammar.ebnf)** · **[`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md)** · [`hookups.toml`](hookups.toml)

---

## Examples & Showcase

All `61` files in [`examples/`](examples/) and `21` in [`projects/`](projects/) pass `hr-lang check`; see **[`examples/README.md`](examples/README.md)** for the complete Linux/macOS, WebAssembly, and HR-OS compatibility index (plus [`megadrive/`](megadrive/) Motorola 68000 ROMs and Rust embedding crates).

### [HR-OS](https://github.com/domenukk/hr-os) — Written in HR-Lang

An 80-module capability microkernel and bare-metal Servo desktop OS (`x86_64`, `AArch64`, OVMF UEFI, Android AVF/pKVM, and browser WebAssembly). **[Boot HR-OS in your browser →](https://domenukk.github.io/hr-os/)**

| Desktop Boot (QEMU `x86_64`) | Live HTTPS Browsing (TLS 1.3, Native Servo) |
|---|---|
| ![HR-OS bare-metal desktop boot](site/assets/01_qemu_desktop_boot.png) | ![Hacker News over TLS 1.3 on HR-OS](site/assets/03_qemu_cosmobrowse_web_and_tabs.png) |
| **W3C Acid2 (Native Servo, 0 Red Pixels)** | **HR-DOOM (HR-Lang → WebAssembly)** |
| ![W3C Acid2 on bare-metal Servo](site/assets/04_qemu_cosmobrowse_acid2.png) | ![HR-DOOM on bare-metal HR-OS](site/assets/09_qemu_hr_doom.gif) |

---

## GitHub Pages Sites

Both repos publish automatically via GitHub Actions on push to `main` (enable **Settings → Pages → Source: GitHub Actions**):

| Site | URL | Workflow |
|------|-----|----------|
| HR-Lang Landing Page | https://domenukk.github.io/hr-lang/ | [`.github/workflows/pages.yml`](.github/workflows/pages.yml) |
| HR-Lang Live Playground | https://domenukk.github.io/hr-lang/#playground | [`.github/workflows/pages.yml`](.github/workflows/pages.yml) |
| HR-OS Landing Page | https://domenukk.github.io/hr-os/ | [`hr-os/.github/workflows/pages.yml`](https://github.com/domenukk/hr-os/blob/main/.github/workflows/pages.yml) |
| HR-OS Fullscreen Browser OS | https://domenukk.github.io/hr-os/desktop_shell.html | [`hr-os/.github/workflows/pages.yml`](https://github.com/domenukk/hr-os/blob/main/.github/workflows/pages.yml) |

---

## Development & License

```bash
just hygiene && just fmt-check   # Hygiene (<1,200 lines, 0 suppressions) & rustfmt
just test                        # Full test suite (or: just test-no-codegen)
just site-build && just site-test # Build static site + run Chrome CDP playground E2E
```

Crates: [`src/`](src/) · [`runtime/`](runtime/) · [`crates/hr-embed/`](crates/hr-embed/) · [`crates/hr-macros/`](crates/hr-macros/) · [`crates/hr-gcc/`](crates/hr-gcc/) · [`crates/libhr_common/`](crates/libhr_common/) · [`hr-frontend/`](hr-frontend/) · [`hr-codegen-cl/`](hr-codegen-cl/) · [`hr_wasm/`](hr_wasm/) · [`fuzz/`](fuzz/)

[`CONTRIBUTING.md`](CONTRIBUTING.md) · [`SECURITY.md`](SECURITY.md) · [`CHANGELOG.md`](CHANGELOG.md) · [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) — Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE).
