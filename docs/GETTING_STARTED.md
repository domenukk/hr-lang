# Getting Started with HR-Lang

## 1. Install

Download prebuilt Linux, macOS, WebAssembly, or VS Code `.vsix` archives from [GitHub Releases](https://github.com/domenukk/hr-lang/releases/latest), try the [browser playground](https://domenukk.github.io/hr-lang/#playground), or build with stable Rust `1.87+`:

```bash
# Standalone CLI + LSP (zero C/LLVM dependencies)
cargo install hr-lang --features lsp

# Full native build with LLVM 18 JIT/AOT (`--features codegen`)
# Set LLVM_SYS_180_PREFIX=/usr/lib/llvm-18 (or $(brew --prefix llvm@18) on macOS) if needed
cargo build --release --features codegen,lsp
```

## 2. First Program

Scaffold a project with `hr-lang init hello_hr`, or write `demo.hr`:

```hr
drip Task {uwu}
    $_$ title >_<
    d-_-b points >_<
{owo}

cook summarize |&Task item| ~> $_$ {uwu}
    cooked item's title o_o {{ (}} o_o (item's points) ~~~> $_$ o_o {{ pts)}} >_<
{owo}

fr Task t ~> Task {| title: {{Ship compiler}}, points: 8 |} >_<
ngl (summarize &t //) >_<
```

```bash
hr-lang check demo.hr   # Lex, parse, type-check, consent-check, NLL borrow-check
hr-lang run demo.hr     # Interpret
hr-lang fmt demo.hr     # Format in place
hr-lang lint demo.hr    # Lint
hr-lang test demo.hr    # Run `test_*` / `probe_*` functions
```

Equality and inequality use `=_=` and `!_=` (`Ctrl+Alt+=` / `Ctrl+Shift+Alt+1` in the VS Code extension).

## 3. Native, JIT & WebAssembly Targets

```bash
hr-lang jit examples/fibonacci.hr                                  # JIT (`--tier auto|cit|llvm`)
hr-lang run --jit examples/fibonacci.hr                            # Adaptive interpreter-to-JIT
hr-lang build --backend llvm examples/fibonacci.hr -o fib          # LLVM 18 -O3 native binary (`--target-cpu native`, `-g`)
hr-lang build --backend llvm --target aarch64 --emit-obj examples/fibonacci.hr -o fib_aa64.o
hr-lang build --backend gcc examples/fibonacci.hr -o fib_gcc       # GCC libgccjit (-O3, or `--target m68k`)
hr-lang build --emit-wasm examples/fibonacci.hr -o fib.wasm        # 32-bit browser Wasm
hr-lang build --emit-wasm64 examples/fibonacci.hr -o fib64.wasm    # 64-bit MIR Wasm
```

## 4. Embedding & Editor Setup

- **Rust**: Depend on `hr-embed = "0.1"` and `hr-macros = "0.1"` (see [`examples/embed-demo/`](../examples/embed-demo/)).
- **WebAssembly / `#![no_std]`**: Build [`hr-frontend/`](../hr-frontend/README.md) for `wasm32-unknown-unknown`.
- **VS Code**: Install `hr-lang-vscode-*.vsix` and `hr-lang --features lsp` ([`editors/vscode/`](../editors/vscode/README.md)).

Full language reference: **[`SPEC.md`](SPEC.md)** · **[`../grammar.ebnf`](../grammar.ebnf)**.
