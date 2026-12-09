# Contributing to HR-Lang

- **Toolchain**: Stable Rust `1.87+` and Node.js `18+` (`git config core.symlinks true`). LLVM 18 (`--features codegen`, `LLVM_SYS_180_PREFIX`) and `libgccjit` (`--backend gcc`) are optional.
- **Rules**: Keep every file `< 1,200` lines, use `<module>/mod.rs` layout, add zero lint/format suppressions, handle every `Result` explicitly, run `python3 -B`, and keep `src/lexer/token.rs`, `grammar.ebnf`, `docs/SPEC.md`, and `src/types/stdlib_sigs.rs` synchronized.

```bash
just fmt-check && python3 -B scripts/lint_hygiene.py
cargo clippy --workspace --all-targets --features codegen,lsp -- -D warnings
HR_REQUIRE_GCCJIT=1 cargo test --workspace --features codegen,lsp -- --test-threads=2
just test-frontend && just test-codegen-cl && just test-wasm && just test-fuzz
python3 -B site/build_site.py --out-dir dist/site
```

Publish order for crates.io: `hr-runtime` + `libhr_common` → `hr-lang` → `hr-embed` → `hr-macros`. Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE).
