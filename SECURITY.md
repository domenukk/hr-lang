# Security Policy

## Supported Versions

| Version | Supported |
|---------|-----------|
| `0.1.x` (`main`) | Yes |

## Scope & Trust Boundaries

This repository covers the **HR-Lang compiler, runtimes, standard toolchain, and web playground**:

- Static-analysis soundness (`src/types/`, `src/consent/`, `src/borrow_checker/`) and constructive proof kernel (`src/itp/`).
- Typed CFG MIR, code generators, and runtime memory safety (`src/mir/`, `src/codegen/`, `src/gcc/`, `src/wasm_codegen/`, `runtime/`, `hr-frontend/`, `hr-codegen-cl/`, `hr_wasm/`).
- WASI filesystem/network sandboxing (`hr_wasm/src/wasi/`), template path confinement (`runtime/src/rizz_ops.rs`), VS Code workspace-trust checks (`editors/vscode/`), and bounded Web Worker execution (`site/`).

For **HR-OS** (microkernel privilege isolation, bare-metal TLS 1.3/net stack, `CosmoBrowse` / Servo port, and Cobalt desktop), see [`domenukk/hr-os` Security Policy](https://github.com/domenukk/hr-os/blob/main/SECURITY.md) and report advisories at [domenukk/hr-os/security/advisories/new](https://github.com/domenukk/hr-os/security/advisories/new).

## Reporting a Vulnerability

Please do not open a public GitHub issue for undisclosed security vulnerabilities.

Report security issues privately via [GitHub Private Vulnerability Reporting](https://github.com/domenukk/hr-lang/security/advisories/new). Include the affected component and file path(s), a minimal runnable proof-of-concept and reproduction command, and the security boundary crossed. Reports are triaged promptly and fixed with regression tests prior to disclosure.
