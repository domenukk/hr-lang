<p align="center">
  <img src="../site/assets/hr_mascot_notes.svg" alt="HR-Lang mascot scribbling checklist notes" width="104" height="104">
</p>

# HR-Lang Examples Index

Complete catalog of runnable `.hr` programs, multi-file projects, Rust embedding demos, WebAssembly fixtures, and Motorola 68000 / Sega Mega Drive ROM samples.

## How to Run

### Linux & macOS

```bash
hr-lang check examples/hello.hr                            # Type, consent, and borrow check
hr-lang run examples/hello.hr                              # Interpreter
hr-lang jit examples/hello.hr                              # LLVM 18 MCJIT (--features codegen)
hr-lang build --backend llvm examples/hello.hr -o hello    # Native AOT executable
hr-lang build --backend gcc examples/hello.hr -o hello_gcc # Native AOT via optional libgccjit
```

### WebAssembly (Browser, Node.js, or `hr_wasm`)

Any example marked **Yes** in the **Wasm** column compiles via the unified MIR backend and passes `WebAssembly.validate()`:

```bash
hr-lang build --emit-wasm examples/fibonacci.hr -o fib.wasm     # 32-bit boundary ABI (CompatI32)
hr-lang build --emit-wasm64 examples/fibonacci.hr -o fib64.wasm # 64-bit i64 ABI (StandardI64)
```

### Inside HR-OS (Bare-Metal QEMU, Android AVF, or Browser Demo)

Portable examples (marked **Yes** in **Wasm / HR-OS**) run directly inside **[HR-OS](https://github.com/domenukk/hr-os)** (including the live hosted desktop at [domenukk.github.io/hr-os](https://domenukk.github.io/hr-os/)):

- Open **HR-Code 6.0**, paste or open the `.hr` file, and press **Compile** / **Run** (uses in-OS `hr_frontend.wasm`).
- Or in **Command Prompt**, run `hr check <file.hr>`, `hr build <file.hr>`, or `wasi run <file.wasm>`.
- For bare-metal networking and desktop GUI `.hrapp` examples, see [`hr-os/boot/examples/`](https://github.com/domenukk/hr-os/tree/main/boot/examples).

---

## Standalone `.hr` Examples (`examples/*.hr`)

All `35` standalone files pass `hr-lang check`. Host-only I/O, regex, template-file, TCP, and thread examples run on Linux/macOS (`run`, `jit`, `llvm`); portable examples also compile cleanly with `--emit-wasm`.

### Basics & Algorithms

| File | Description | Linux/macOS | Wasm / HR-OS |
|------|-------------|:-----------:|:------------:|
| [`hello.hr`](hello.hr) | Minimal hello-world showing `cook`, `ngl`, and string literals | `run`, `jit` | Yes |
| [`fibonacci.hr`](fibonacci.hr) | Recursive Fibonacci sequence (`0..55`) | `run`, `jit`, `llvm` | Yes |
| [`factorial.hr`](factorial.hr) | Recursive factorial calculation | `run`, `jit` | Yes |
| [`fizzbuzz.hr`](fizzbuzz.hr) | Classic FizzBuzz with `vibe` / `hold` / `mid` and `%_%` | `run`, `jit` | Yes |
| [`99_bottles.hr`](99_bottles.hr) | Countdown loop and string formatting | `run`, `jit` | Yes |
| [`binary_search.hr`](binary_search.hr) | Iterative binary search over a sorted array | `run`, `jit` | Yes |
| [`sorting.hr`](sorting.hr) | Quicksort implementation over arrays | `run`, `jit` | Yes |
| [`linked_list.hr`](linked_list.hr) | Linked-list manipulation | `run`, `jit` | Yes |
| [`calculator.hr`](calculator.hr) | Arithmetic expression evaluator | `run`, `jit` | Yes |
| [`bf_interpreter.hr`](bf_interpreter.hr) | Turing-complete Brainfuck interpreter in HR-Lang | `run`, `jit` | Yes |

### Types, Ownership, Traits & Language Features

| File | Description | Linux/macOS | Wasm / HR-OS |
|------|-------------|:-----------:|:------------:|
| [`consent_demo.hr`](consent_demo.hr) | Ownership moves, `&T` shared borrows, and `&jk T` mutable borrows | `run`, `jit` | Yes |
| [`traits_and_defaults.hr`](traits_and_defaults.hr) | `aura` traits, `lock_in` impls, `lowkey` default params, and `Crashout` destructors | `run`, `jit`, `llvm` | Yes |
| [`account_demo.hr`](account_demo.hr) | Structs (`drip`), methods (`lock_in`), and stateful encapsulation | `run`, `jit` | Yes |
| [`stanning.hr`](stanning.hr) | Opt-in aspect-oriented programming (`stan` / `plz_follow` / `before` / `after`) | `run`, `jit` | Yes |
| [`recent_features_demo.hr`](recent_features_demo.hr) | Compile-time `{{{ }}}` templates and mixed-type `o_o` concat | `run`, `jit` | Yes |
| [`deep_dive_example.hr`](deep_dive_example.hr) | Combined language tour covering functions, types, and stdlib | `run`, `jit` | Host only |
| [`short_showcase.hr`](short_showcase.hr) | Compact feature showcase | `run`, `jit` | Host only |
| [`showcase.hr`](showcase.hr) | Comprehensive end-to-end language and stdlib showcase | `run`, `jit` | Host only |

### Interactive CLI, Concurrency, Files, Templates & Networking

| File | Description | Mode / Notes | Wasm / HR-OS |
|------|-------------|--------------|:------------:|
| [`concurrency.hr`](concurrency.hr) | Spawning threads with `side_quest` and joining with `loot` | `run`, `jit` | Host only |
| [`file_io.hr`](file_io.hr) | Reading and writing local files | `run`, `jit` | Host only |
| [`database.hr`](database.hr) | In-memory employee records store | `run`, `jit` | Host only |
| [`regex_demo.hr`](regex_demo.hr) | Pattern matching with the regex stdlib module | `run`, `jit` | Host only |
| [`template_demo.hr`](template_demo.hr) | Typed Markdown template engine demo (`md-tmpl`) | `run`, `jit` | Host only |
| [`guessing_game.hr`](guessing_game.hr) | Interactive number-guessing loop (reads stdin via `<<<`) | Interactive CLI | Yes (`env.hr_read_line`) |
| [`todo_list.hr`](todo_list.hr) | Interactive task manager CLI (reads stdin via `<<<`) | Interactive CLI | Yes (`env.hr_read_line`) |
| [`hr_curl.hr`](hr_curl.hr) | Minimal HTTP client (`http_get`) | Network CLI | Host only |
| [`webserver.hr`](webserver.hr) | Host TCP HTTP server (`tcp_listen`), serving static assets from [`www/`](www/) (`index.html`, `about.html`, `style.css`) | Long-running server | Host only |

### Themed Narrative Demos

| File | Description | Linux/macOS | Wasm / HR-OS |
|------|-------------|:-----------:|:------------:|
| [`code_review.hr`](code_review.hr) | Automated code-review rules scenario | `run`, `jit` | Yes |
| [`excuses.hr`](excuses.hr) | Build-failure excuse generator (single-file) | `run`, `jit` | Yes |
| [`interview.hr`](interview.hr) | Two-sum walkthrough demonstrating `=_=` and loops | Interactive / `check` | Yes |
| [`onboarding.hr`](onboarding.hr) | Interactive-style onboarding checklist (single-file) | `run`, `jit` | Yes |
| [`performance_review.hr`](performance_review.hr) | Scoring and rating summary (single-file) | `run`, `jit` | Yes |
| [`slack_bot.hr`](slack_bot.hr) | Rule-based chat responder demo | `run`, `jit` | Yes |
| [`standup.hr`](standup.hr) | Daily standup update simulator | `run`, `jit` | Yes |
| [`vibe_matcher.hr`](vibe_matcher.hr) | Profile compatibility matching (single-file) | `run`, `jit` | Yes |

---

## Multi-File `.hr` Examples (`examples/<dir>/`)

| Directory | Entrypoint | Supporting Modules | Mode | Wasm / HR-OS |
|-----------|------------|--------------------|------|:------------:|
| [`data-pipeline/`](data-pipeline/) | [`pipeline.hr`](data-pipeline/pipeline.hr) | `transforms.hr` | `run`, `jit` | Host only |
| [`excuses/`](excuses/) | [`main.hr`](excuses/main.hr) | `excuse_data.hr` | `run`, `jit` | Yes |
| [`onboarding/`](onboarding/) | [`main.hr`](onboarding/main.hr) | `scoring.hr`, `steps.hr` | `run`, `jit` | Yes |
| [`performance_review/`](performance_review/) | [`main.hr`](performance_review/main.hr) | `scoring.hr` | `run`, `jit` | Yes |
| [`portal/`](portal/) | [`main.hr`](portal/main.hr) | `database.hr`, `html.hr`, `routes.hr` | Long-running HTTP server | Host only |
| [`script-server/`](script-server/) | [`server.hr`](script-server/server.hr) | `engine.hr` (runnable standalone) | Long-running HTTP eval server | Host only |
| [`task-manager/`](task-manager/) | [`main.hr`](task-manager/main.hr) | `storage.hr`, `tasks.hr` | `run`, `jit` | Host only |
| [`templates/`](templates/) | [`inline_template.hr`](templates/inline_template.hr), [`file_template.hr`](templates/file_template.hr) | `prompts/greeting.tmpl.md` | `run`, `jit` | Host only |
| [`vibe_matcher/`](vibe_matcher/) | [`main.hr`](vibe_matcher/main.hr) | `profiles.hr` | `run`, `jit` | Yes |

---

## Rust Embedding & Cargo Integration Demos

| Crate | Purpose | Run / Test Command |
|-------|---------|--------------------|
| [`embed-demo/`](embed-demo/) | Embed `.hr` code inside Rust with `hr-embed` and `hr-macros` | `cargo run --manifest-path examples/embed-demo/Cargo.toml` |
| [`hr-crate/`](hr-crate/) | Cargo `build.rs` integration with `src/hr_files/greetings.hr` (see [`hr-crate/README.md`](hr-crate/README.md)) | `cargo test --manifest-path examples/hr-crate/Cargo.toml` |
| [`after-hours/`](after-hours/) | Rust + LLVM-codegen HR-Lang crate with `hookups.toml` (requires LLVM 18) | `cargo test --manifest-path examples/after-hours/Cargo.toml` |

---

## Larger Projects & Additional Targets

- **[`../projects/hrms/`](../projects/hrms/)** — Workspace Rust + HR-Lang employee management app (`8` `.hr` modules under `src/hr_files/`).
- **[`../projects/hr-chat/`](../projects/hr-chat/)** — Workspace Rust + HR-Lang chat service (`12` `.hr` modules under `hr/`).
- **[`../projects/hr-nginx/`](../projects/hr-nginx/)** — Standalone HR-Lang HTTP server ([`server.hr`](../projects/hr-nginx/server.hr)).
- **[`../megadrive/`](../megadrive/)** — Motorola 68000 / Sega Mega Drive SDK and `11` `.hr` ROM examples under `megadrive/tests/` (see [`megadrive/README.md`](../megadrive/README.md)).
- **[`../wasm_examples/`](../wasm_examples/)** — `10` standalone `.wasm` fixtures (`hello`, `gcd`, `memory`, `multi`, `fuel`, `async`, `interrupt`, `linking1`, `linking2`, `threads`) for exercising [`hr_wasm/`](../hr_wasm/).
- **[HR-OS bare-metal examples & `.hrapp` desktop apps](https://github.com/domenukk/hr-os/blob/main/boot/examples/README.md)** — Bare-metal HTTP servers (`simple_webserver.hr`, `webserver.hr`, `webserver_hros.hr`) and visual `.hrapp` apps (`hr_counter`, `hr_pixel`, `hr_staff`, `hr_synth`).
