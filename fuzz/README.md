# HR-Lang Fuzzing Suite

Coverage-guided `LibAFL` (`0.16.1`) grammar, binary, and differential fuzzing targets for [HR-Lang](../README.md) and [`hr_wasm`](../hr_wasm/README.md).

## Harnesses

- `fuzz_hr_pipeline` (`src/hr_grammar.rs`, `src/hr_grammar_rules.rs`, `src/wasm_vm/`, `src/bin/fuzz_hr_pipeline.rs`): Context-free Nautilus grammar generator and tree mutators producing well-typed and ill-typed HR-Lang programs across the lexer, parser, type checker, consent checker, borrow checker, optimizer, formatter idempotence, and interpreter vs `wasm_codegen` differential parity.
- `fuzz_wasm_translate` (`src/wasm_fuzz.rs`, `src/bin/fuzz_wasm_translate.rs`): Coverage-guided `havoc_mutations()` over WebAssembly binary seeds driving `wasmparser` validation and `hr_wasm::translate::compile_wasm` Cranelift compilation.

## Usage

Run lint and in-process fuzzing unit tests:

```bash
cargo clippy --manifest-path fuzz/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path fuzz/Cargo.toml -- --test-threads=2
```

Run standalone fuzzing binaries with a custom iteration budget:

```bash
FUZZ_ITERS=5000 cargo run --release --manifest-path fuzz/Cargo.toml --bin fuzz_hr_pipeline
FUZZ_ITERS=5000 cargo run --release --manifest-path fuzz/Cargo.toml --bin fuzz_wasm_translate
```

## License

Dual-licensed under [`LICENSE-MIT`](../LICENSE-MIT) or [`LICENSE-APACHE`](../LICENSE-APACHE).
