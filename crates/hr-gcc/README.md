# hr-gcc

Standalone GCC `libgccjit` frontend and Motorola 68000 cross-compiler for [HR-Lang](../../README.md).

## Overview

`hr-gcc` compiles statically checked `.hr` source files to native host (`--target native`) or Motorola 68000 (`--target m68k`, default) ELF object files, standalone native executables (`--link-bin`, automatically selecting `lld` on Linux when available), GNU assembly (`--emit-asm`), or GCC GIMPLE IR (`--emit-gimple`), or runs them in-memory via `libgccjit` (`--jit`). It uses zero crates.io dependencies and builds completely offline with standard `cargo` (the main workspace also ships `--bin hr-gcc`).

## Build

```bash
cargo build --release --manifest-path crates/hr-gcc/Cargo.toml
```

## Usage

```bash
# Compile HR-Lang source to a Motorola 68000 ELF object (default target; -O0..-O3 supported)
./crates/hr-gcc/target/release/hr-gcc --target m68k -O2 game_addon.hr -o game_addon.o

# Emit Motorola 68000 GNU assembly
./crates/hr-gcc/target/release/hr-gcc --target m68k --emit-asm game_addon.hr -o game_addon_m68k.s

# Compile and link a standalone native executable at -O3
./crates/hr-gcc/target/release/hr-gcc --target native -O3 --link-bin script.hr -o script

# Run a program in-memory via GCC JIT on the host
./crates/hr-gcc/target/release/hr-gcc --jit script.hr

# Dump GCC GIMPLE IR
./crates/hr-gcc/target/release/hr-gcc --target native --emit-gimple script.hr -o script.gimple
```

## Environment Variables

- `HR_GCCJIT_PATH`: Explicit path to `libgccjit.so` (or `libgccjit.dylib` on macOS).
- `HR_REQUIRE_GCCJIT`: When set (e.g. `HR_REQUIRE_GCCJIT=1` in CI), causes unit and integration tests to fail instead of skipping if `libgccjit` is unavailable.

## Tests

```bash
cargo test --manifest-path crates/hr-gcc/Cargo.toml -- --test-threads=2
```

## License

Dual-licensed under [`LICENSE-MIT`](../../LICENSE-MIT) or [`LICENSE-APACHE`](../../LICENSE-APACHE).
