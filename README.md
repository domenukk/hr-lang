<p align="center">
  <img src="site/assets/hr_mascot.svg" alt="HR-Lang mascot" width="112" height="112">
</p>

# HR-Lang

Systems programming language (*"Human Rust"*) combining English-possessive syntax with borrow-checked memory safety, no garbage collector, and native compilation (`rustc -O3`-class speed) for Linux, macOS, WebAssembly, bare-metal `x86_64` / `AArch64`, and Motorola 68000.

**[Site & Playground](https://domenukk.github.io/hr-lang/#playground)** · **[Spec](docs/SPEC.md)** · **[Grammar](grammar.ebnf)** · **[Releases](https://github.com/domenukk/hr-lang/releases/latest)** · **[HR-OS](https://github.com/domenukk/hr-os)**

[![HR-Lang live browser playground](site/assets/hr_playground.png)](https://domenukk.github.io/hr-lang/#playground)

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
ngl (eng's score //) >_<      ~//~ 40 (default bonus)
ngl (eng's score 25 //) >_<   ~//~ 55
```

## Quick Start

```bash
# Standalone CLI + LSP + pure-Rust Tier-1 W^X JIT (stable Rust 1.95+; 1.87+ without cit-jit, no LLVM)
cargo install hr-lang --features lsp,cit-jit

# Build from source (clone sibling ../cit for the path dependency; LLVM 21 optional via `codegen`):
git clone https://github.com/domenukk/cit.git && git clone https://github.com/domenukk/hr-lang.git && cd hr-lang
cargo build --release --features codegen,lsp,cit-jit

# Optional GCC backend (`--backend gcc`, `--target m68k`):
# Debian/Ubuntu: sudo apt install libgccjit-$(gcc -dumpversion | cut -d. -f1)-dev
# Fedora: sudo dnf install libgccjit-devel   |   Arch: sudo pacman -S libgccjit   |   macOS: brew install gcc
```

Prebuilt Linux, macOS, WebAssembly, and VS Code `.vsix` archives are on [GitHub Releases](https://github.com/domenukk/hr-lang/releases/latest).

```bash
hr-lang check examples/traits_and_defaults.hr
hr-lang run examples/traits_and_defaults.hr
hr-lang jit examples/traits_and_defaults.hr
hr-lang build --backend llvm examples/traits_and_defaults.hr -o app && ./app
hr-lang build --emit-wasm examples/traits_and_defaults.hr -o app.wasm
```

## Syntax

| HR-Lang | Rust | Notes |
|---------|------|-------|
| `eng's score 25 //` · `my field` | `eng.score(25)` · `self.field` | Possessives (`'s`, `my`) and `/` ... `//` call delimiters |
| `cook f \|T a, T b lowkey v\| ~> R` | `fn f(a: T, b: T) -> R` | Function with `lowkey` default; `cooked x >_<` returns |
| `{uwu}` ... `{owo}` · `>_<` · `~//~` | `{` ... `}` · `;` · `//` | Blocks, terminator, and line comment |
| `fr` / `jk` / `og` · `&x` / `&jk x` | `let` / `let mut` / `const` · `&` / `&mut` | Bindings and NLL borrows (`rebound` clones) |
| `drip` / `mood` / `aura` / `lock_in` / `Crashout` | `struct` / `enum` / `trait` / `impl` / `Drop` | Types, traits, generics, and destructors |
| `vibe` / `hold` / `mid` · `vibe_check` · `sep` | `if` / `else if` / `else` · `match` · `?` | Branching, pattern matching, and error propagation |
| `grind` / `doomscroll` · `side_quest` / `loot` | `for` / `while` · `spawn` / `join` | Loops, OS threads, and `slob(N)` step budgets |

See **[`docs/SPEC.md`](docs/SPEC.md)**, **[`grammar.ebnf`](grammar.ebnf)**, [`examples/`](examples/), [`projects/`](projects/), and [`megadrive/`](megadrive/). Built with HR-Lang: **[HR-OS](https://github.com/domenukk/hr-os)** ([live browser demo](https://domenukk.github.io/hr-os/)).

## Development & License

```bash
just hygiene && just fmt-check && just clippy && just test && just site-test
```

Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE). Notices: [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md).
