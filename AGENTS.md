# AGENTS.md

- Keep every file `< 1,200` lines; use `<module>/mod.rs` directories (zero `#[path]`).
- Zero lint/formatter suppressions (`#[allow]`, `#[rustfmt::skip]`, `NOLINT`, `@ts-ignore`).
- Propagate or log all errors explicitly (zero discarded `Result`s, `.ok()`, or empty `Err(_)` / `catch {}`).
- Use named constants and strong structs/enums; run Python with `python3 -B`; bound Cargo jobs (`-j 2`, `--test-threads=2`).
- Keep `src/lexer/token.rs`, `grammar.ebnf`, `docs/SPEC.md`, and `src/types/stdlib_sigs.rs` in sync; run `python3 -B scripts/lint_hygiene.py`.
