# HR-Lang for VS Code

Syntax highlighting, code snippets, operator insertion commands, and Language Server Protocol (`hr-lang lsp`) integration for HR-Lang (`.hr`).

## Features

- **Syntax Highlighting & Bracket Matching**: TextMate grammar for HR-Lang keywords, primitive types (`d-_-b`, `d-__-b`, `$_$`, `('.')`, `vibes`, `[REDACTED]`), `{uwu}` / `{owo}` blocks, `{{...}}` strings, `{{{...}}}` templates, and `~//~` / `~/~ ... ~\~` comments.
- **Diagnostics**: Live lexer, parser, type-checker, consent-checker, and linter diagnostics, including cross-module `tax` and `@include` resolution.
- **Navigation, References & Outline**: Cross-file Go to Definition, Find References, Signature Help (`fn arg1 / arg2 //`), Markdown hover signatures (including local `fr`/`jk` bindings, parameters, and struct fields), and hierarchical Document Symbols (`cook`, `drip`, `mood`, `aura`, `lock_in`, `stan`, and `og`).
- **Context-Aware Completion & Quick-Fixes**: Keyword, type, declaration, possessive member (`expr's ` / `Type's `), stdlib module (`math's`, `fax'`, `rx'`, `http's`, `net's`, `hr's`), and `eq` / `neq` operator completions, plus Code Action quick-fixes (`"..."` to `{{...}}` and `fr` to `jk`).
- **Formatting & Rename**: Full-document formatting backed by `hr-lang fmt` and token-aware symbol renaming that skips comments and string literals while updating English possessive suffixes (`'s` vs `'`).
- **Snippets**: Built-in snippets for `cook`, `drip`, `mood`, `aura`, `lock_in`, `vibe`, `vibe_check`, `grind`, `doomscroll`, `eq`, and `neq`.

## Commands & Keybindings

| Command | Keybinding (Linux / Windows) | Keybinding (macOS) | Description |
| :--- | :--- | :--- | :--- |
| `hrLang.insertEqual` | `Ctrl+Alt+=` | `Cmd+Alt+=` | Insert the 13-byte HR-Lang equality operator |
| `hrLang.insertNotEqual` | `Ctrl+Shift+Alt+1` | `Cmd+Shift+Alt+1` | Insert the 14-byte HR-Lang inequality operator |
| `hrLang.restartServer` | — | — | Restart the `hr-lang lsp` background process |

## Setup

1. Build the HR-Lang compiler with the `lsp` feature enabled (`--features codegen` is not required for `hr-lang lsp`) and place `hr-lang` on your `PATH` (or configure `hrLang.serverPath`):

   ```bash
   cargo build --release --features lsp
   ```

2. Install a prebuilt `.vsix` bundle from [GitHub Releases](https://github.com/domenukk/hr-lang/releases), or build and package the extension from source:

   ```bash
   # Install from a release .vsix archive
   code --install-extension hr-lang-vscode-v0.1.0.vsix

   # Or compile and package locally
   cd editors/vscode
   npm ci --ignore-scripts
   npm run compile
   ./node_modules/.bin/vsce package --no-dependencies --skip-license -o hr-lang-vscode.vsix
   code --install-extension hr-lang-vscode.vsix
   ```

## Extension Settings

- `hrLang.serverPath` (default: `"hr-lang"`): Path or executable name for the `hr-lang` binary.
- `hrLang.args` (default: `["lsp"]`): Command-line arguments passed when starting the language server.

## License

Dual-licensed under [`LICENSE-MIT`](LICENSE-MIT) or [`LICENSE-APACHE`](LICENSE-APACHE).
