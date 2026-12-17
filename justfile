version := `python3 -B -c 'import pathlib, tomllib; print(tomllib.loads(pathlib.Path("Cargo.toml").read_text(encoding="utf-8"))["package"]["version"])'`

default:
    @just --list

# ══════════════════════════════════════════════════════════════════════════════
# HR-Lang — Compiler, Backends, Runtime & Developer Tooling
# ══════════════════════════════════════════════════════════════════════════════

# Build hr-lang (debug, with CIT W^X JIT, LLVM 21 codegen, and LSP)
[group('hr-lang')]
build:
    cargo build -j 4 --all-targets --features codegen,lsp,cit-jit

# Build hr-lang (release, with CIT W^X JIT, LLVM 21 codegen, and LSP)
[group('hr-lang')]
build-release:
    cargo build -j 4 --release --locked --features codegen,lsp,cit-jit --bin hr-lang
    cargo build -j 4 --release --locked -p hr-runtime

# Build standalone hr-lang without LLVM (CIT W^X JIT + LSP + unified MIR Wasm)
[group('hr-lang')]
build-standalone:
    cargo build -j 4 --release --locked --no-default-features --features std,templates-std,lsp,cit-jit --bin hr-lang

# Build minimal hr-lang without LLVM or Cranelift (Rust 1.87+ MSRV)
[group('hr-lang')]
build-minimal:
    cargo build -j 4 --release --locked --no-default-features --features std,templates-std --bin hr-lang

# Install hr-lang binary into ~/.cargo/bin (with CIT W^X JIT, LLVM 21 codegen, and LSP)
[group('hr-lang')]
install:
    cargo install --path . --locked --features codegen,lsp,cit-jit

# Install standalone hr-lang binary into ~/.cargo/bin (no LLVM required)
[group('hr-lang')]
install-standalone:
    cargo install --path . --locked --no-default-features --features std,templates-std,lsp,cit-jit

# Run HR-Lang workspace tests (including CIT W^X JIT, LLVM 21 codegen, and LSP)
[group('hr-lang')]
test:
    cargo test -j 4 --locked --workspace --all-targets --features codegen,lsp,cit-jit -- --test-threads=2

# Run HR-Lang workspace tests without LLVM codegen
[group('hr-lang')]
test-no-codegen:
    cargo test -j 4 --locked --workspace --all-targets --features lsp,cit-jit -- --test-threads=2

# Clippy, unit-test, and smoke-test the pure-Rust CIT W^X Tier-1 JIT (no LLVM)
[group('hr-lang')]
test-cit-jit:
    cargo clippy -j 4 --locked --lib --bins --features cit-jit -- -D warnings
    cargo test -j 4 --locked --lib --features cit-jit jit:: -- --test-threads=2
    cargo run -j 4 --locked --no-default-features --features std,templates-std,cit-jit --bin hr-lang -- jit --tier cit examples/hello.hr

# Run Language Server Protocol (LSP) unit and integration tests
[group('hr-lang')]
test-lsp:
    cargo test -j 4 --locked --lib --features lsp lsp -- --test-threads=2
    cargo test -j 4 --locked --features lsp --test lsp_tests -- --test-threads=2

# Run #![no_std] embeddable HR-Lang frontend tests
[group('hr-lang')]
test-frontend:
    cd hr-frontend && cargo test -j 4 --locked -- --test-threads=2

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
    cargo test -j 4 --test "{{suite}}" --features codegen,cit-jit -- --test-threads=2

# Run a single test by name
[group('hr-lang')]
test-one name:
    cargo test -j 4 "{{name}}" --features codegen,cit-jit -- --test-threads=2

# Run Clippy across the HR-Lang workspace (CIT + LLVM 21 + LSP)
[group('hr-lang')]
clippy:
    cargo clippy -j 4 --locked --workspace --all-targets --features codegen,lsp,cit-jit -- -D warnings

# Build Rustdoc across the workspace with warnings denied
[group('hr-lang')]
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps --features codegen,lsp,cit-jit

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
    cargo run -j 4 --features cit-jit -- run "{{file}}"

# Run an HR-Lang file via the JIT (CIT Tier-1 / LLVM 21 auto-tier)
[group('hr-lang')]
jit file:
    cargo run -j 4 --features codegen,cit-jit -- jit "{{file}}"

# Start the interactive HR-Lang REPL
[group('hr-lang')]
repl:
    cargo run -j 4 --features codegen,cit-jit -- repl

# Type-check, consent-check, and borrow-check an HR-Lang file
[group('hr-lang')]
check file:
    cargo run -j 4 -- check "{{file}}"

# Lint an HR-Lang file
[group('hr-lang')]
lint file:
    cargo run -j 4 -- lint "{{file}}"

# Benchmark an HR-Lang file
[group('hr-lang')]
bench file:
    cargo run -j 4 --features codegen,cit-jit -- bench "{{file}}"

# Compile an HR-Lang file into a native binary
[group('hr-lang')]
compile file output:
    cargo run -j 4 --features codegen -- build "{{file}}" -o "{{output}}"

# Build the userspace HR-Lang runtime static library
[group('hr-lang')]
build-runtime:
    cargo build -j 4 -p hr-runtime

# ══════════════════════════════════════════════════════════════════════════════
# Static Site & Interactive Wasm Playground (GitHub Pages)
# ══════════════════════════════════════════════════════════════════════════════

# Build the static GitHub Pages landing page with live hr_frontend.wasm playground into dist/site/
[group('site')]
site-build:
    python3 -B site/build_site.py --out-dir dist/site

# Run headless Chrome CDP end-to-end verification against dist/site/
[group('site')]
site-test: site-build
    HR_PG_USE_HTTP=1 python3 -B site/test_playground_e2e.py -v

# Serve the built interactive playground locally on all interfaces (default port 8080)
[group('site')]
site-serve port="8080": site-build
    python3 -B scripts/release.py serve-site --dir dist/site --port "{{port}}"

# ══════════════════════════════════════════════════════════════════════════════
# Release & Publishing (crates.io, VS Code .vsix, GitHub Release Tags)
# ══════════════════════════════════════════════════════════════════════════════

# Print the current workspace version from Cargo.toml
[group('release')]
release-version:
    @echo "{{version}}"

# Verify stable rustc satisfies MSRV (>= 1.97.0 for cit-jit / cranelift-codegen 0.138)
[group('release')]
check-msrv:
    python3 -B scripts/release.py check-msrv --with-jit

# Verify version consistency, license mirrors, zero [patch], and zero external path deps
[group('release')]
check-versions:
    python3 -B scripts/release.py check-versions

# Mirror root LICENSE-MIT and LICENSE-APACHE into all publishable sub-crates
[group('release')]
sync-licenses:
    python3 -B scripts/release.py sync-licenses

# Check whether the declared `cit` crate version is already live on crates.io
[group('release')]
check-cit:
    python3 -B scripts/release.py check-cit

# Drop git pin from `cit` once published on crates.io and update Cargo.lock (also pass `--with-hros` via script for ../hr-os)
[group('release')]
use-crates-io-cit *args:
    python3 -B scripts/release.py use-crates-io-cit {{args}}

# Bump version across all Cargo manifests, internal deps, VS Code extension, site links, and Cargo.lock
[group('release')]
bump new_version:
    python3 -B scripts/release.py bump "{{new_version}}"

# Build and package the VS Code extension into dist/hr-lang-vscode-v<version>.vsix
[group('release')]
package-vsix:
    python3 -B scripts/release.py package-vsix

# Verify package file lists, build .crate archives for all 5 crates, and verify zero path/git keys survive
[group('release')]
publish-dry-run *args: check-msrv check-versions
    python3 -B scripts/release.py publish-dry-run {{args}}

# Full local pre-release verification gate (hygiene, fmt, clippy, doc, tests, site E2E, crate packaging)
[group('release')]
release-check: check-msrv check-versions hygiene fmt-check clippy doc test test-cit-jit test-frontend test-codegen-cl test-wasm test-fuzz site-test publish-dry-run

# Fast pre-release gate without LLVM (standalone + CIT JIT + hygiene + fmt + site E2E + crate packaging)
[group('release')]
release-check-standalone: check-msrv check-versions hygiene fmt-check test-cit-jit test-frontend test-codegen-cl test-wasm test-fuzz site-test publish-dry-run

# Publish all 5 crates to crates.io in topological order (hr-runtime -> libhr_common -> hr-lang -> hr-embed -> hr-macros)
[group('release')]
publish *args:
    python3 -B scripts/release.py publish {{args}}

# Create annotated git tag v<version> from a clean verified working tree (does not push)
[group('release')]
release-tag: check-versions
    python3 -B scripts/release.py tag

# Create annotated tag v<version> (if absent) and push main + tag to origin (triggers GitHub Release + Pages)
[group('release')]
release-push: check-versions
    python3 -B scripts/release.py tag --push

# Full end-to-end release: verify everything, publish all 5 crates to crates.io, tag v<version>, and push
[group('release')]
release: release-check publish release-push
