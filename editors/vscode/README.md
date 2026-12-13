# HR-Lang for VS Code

Syntax highlighting, snippets, operator commands, and `hr-lang lsp` integration for `.hr` files.

## Commands

| Command | Shortcut | Action |
|---------|----------|--------|
| `hrLang.insertEqual` | `Ctrl+Alt+=` (`Cmd+Alt+=`) | Insert `=_=` |
| `hrLang.insertNotEqual` | `Ctrl+Shift+Alt+1` (`Cmd+Shift+Alt+1`) | Insert `!_=` |
| `hrLang.restartServer` | — | Restart `hr-lang lsp` |

## Setup

Install `hr-lang --features lsp` on `PATH` (or set `hrLang.serverPath` / `hrLang.args`), then install the `.vsix` from [GitHub Releases](https://github.com/domenukk/hr-lang/releases/latest):

```bash
code --install-extension hr-lang-vscode-v0.1.0.vsix
```

Dual-licensed under MIT or Apache-2.0.
