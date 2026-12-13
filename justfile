default:
    @just --list

# ══════════════════════════════════════════════════════════════════════════════
# HR-Lang — Compiler, Backends, Runtime & Developer Tooling
# ══════════════════════════════════════════════════════════════════════════════

# Build hr-lang (debug, with native LLVM codegen)
[group('hr-lang')]
build:
    cargo build -j 4 --all-targets --features codegen

# Build hr-lang (release, with native LLVM codegen and LSP)
[group('hr-lang')]
build-release:
    cargo build -j 4 --release --all-targets --features codegen,lsp

# Build standalone hr-lang without LLVM (pure Rust interpreter + checker + unified MIR Wasm emitter)
[group('hr-lang')]
build-standalone:
    cargo build -j 4 --release --no-default-features --features std,templates-std

# Install hr-lang binary into ~/.cargo/bin
[group('hr-lang')]
install:
    cargo install --path . --features codegen,lsp

# Run HR-Lang workspace tests (including LLVM codegen)
[group('hr-lang')]
test:
    cargo test -j 4 --workspace --all-targets --features codegen -- --test-threads=2

# Run HR-Lang workspace tests without LLVM codegen
[group('hr-lang')]
test-no-codegen:
    cargo test -j 4 --workspace --all-targets -- --test-threads=2

# Run Language Server Protocol (LSP) unit and integration tests
[group('hr-lang')]
test-lsp:
    cargo test -j 4 --lib --features lsp lsp -- --test-threads=2
    cargo test -j 4 --features lsp --test lsp_tests -- --test-threads=2

# Run #![no_std] embeddable HR-Lang frontend tests
[group('hr-lang')]
test-frontend:
    cd hr-frontend && cargo test -j 4 -- --test-threads=2

# Run Cranelift JIT backend tests
[group('hr-lang')]
test-codegen-cl:
    cd hr-codegen-cl && cargo test -j 4 -- --test-threads=2

# Run WebAssembly Cranelift JIT and WASI P1/P3 runtime tests
[group('hr-lang')]
test-wasm:
    cd hr_wasm && cargo test -j 4 -- --test-threads=2

# Run LibAFL grammar and Wasm fuzzing tests
[group('hr-lang')]
test-fuzz:
    cd fuzz && cargo test -j 4 -- --test-threads=2

# Run a specific integration test suite (e.g. lexer_tests, parser_tests, type_tests, consent_tests)
[group('hr-lang')]
test-suite suite:
    cargo test -j 4 --test "{{suite}}" --features codegen -- --test-threads=2

# Run a single test by name
[group('hr-lang')]
test-one name:
    cargo test -j 4 "{{name}}" --features codegen -- --test-threads=2

# Run Clippy across the HR-Lang workspace
[group('hr-lang')]
clippy:
    cargo clippy -j 4 --workspace --all-targets --features codegen,lsp -- -D warnings

# Check Rust formatting across HR-Lang workspace and all standalone crates
[group('hr-lang')]
fmt-check:
    cargo fmt -p hr-lang -p hr-runtime -p hrms -p hr-chat -p hr-embed -p hr-macros -p libhr_common -- --check
    cargo fmt --manifest-path crates/hr-gcc/Cargo.toml --all -- --check
    cargo fmt --manifest-path hr-frontend/Cargo.toml -- --check
    cargo fmt --manifest-path hr-codegen-cl/Cargo.toml -- --check
    cargo fmt --manifest-path hr_wasm/Cargo.toml -- --check
    cargo fmt --manifest-path fuzz/Cargo.toml -- --check
    cargo fmt --manifest-path examples/after-hours/Cargo.toml -- --check
    cargo fmt --manifest-path examples/hr-crate/Cargo.toml -- --check
    cargo fmt --manifest-path examples/embed-demo/Cargo.toml -- --check
    cargo fmt --manifest-path test_wasm/Cargo.toml -- --check
    cargo fmt --manifest-path wasm_test_bin/Cargo.toml -- --check
    cargo fmt --manifest-path wasm_webserver/Cargo.toml -- --check

# Format all Rust crates across HR-Lang
[group('hr-lang')]
fmt:
    cargo fmt -p hr-lang -p hr-runtime -p hrms -p hr-chat -p hr-embed -p hr-macros -p libhr_common
    cargo fmt --manifest-path crates/hr-gcc/Cargo.toml --all
    cargo fmt --manifest-path hr-frontend/Cargo.toml
    cargo fmt --manifest-path hr-codegen-cl/Cargo.toml
    cargo fmt --manifest-path hr_wasm/Cargo.toml
    cargo fmt --manifest-path fuzz/Cargo.toml
    cargo fmt --manifest-path examples/after-hours/Cargo.toml
    cargo fmt --manifest-path examples/hr-crate/Cargo.toml
    cargo fmt --manifest-path examples/embed-demo/Cargo.toml
    cargo fmt --manifest-path test_wasm/Cargo.toml
    cargo fmt --manifest-path wasm_test_bin/Cargo.toml
    cargo fmt --manifest-path wasm_webserver/Cargo.toml

# Run repository hygiene and architectural invariant checks
[group('hr-lang')]
hygiene:
    python3 -B scripts/lint_hygiene.py --self-test
    python3 -B scripts/lint_hygiene.py

# Run an HR-Lang file in the interpreter
[group('hr-lang')]
run file:
    cargo run -j 4 --features codegen -- run "{{file}}"

# Start the interactive HR-Lang REPL
[group('hr-lang')]
repl:
    cargo run -j 4 --features codegen -- repl

# Type-check, consent-check, and borrow-check an HR-Lang file
[group('hr-lang')]
check file:
    cargo run -j 4 --features codegen -- check "{{file}}"

# Lint an HR-Lang file
[group('hr-lang')]
lint file:
    cargo run -j 4 --features codegen -- lint "{{file}}"

# Benchmark an HR-Lang file
[group('hr-lang')]
bench file:
    cargo run -j 4 --features codegen -- bench "{{file}}"

# Compile an HR-Lang file into a native binary
[group('hr-lang')]
compile file output:
    cargo run -j 4 --features codegen -- build "{{file}}" -o "{{output}}"

# Build the userspace HR-Lang runtime static library
[group('hr-lang')]
build-runtime:
    cargo build -j 4 -p hr-runtime

# Build the static GitHub Pages landing page with live hr_frontend.wasm playground into dist/site/
[group('hr-lang')]
site-build:
    python3 -B site/build_site.py --out-dir dist/site

# Run headless Chrome CDP end-to-end verification against dist/site/
[group('hr-lang')]
site-test: site-build
    python3 -B site/test_playground_e2e.py -v
