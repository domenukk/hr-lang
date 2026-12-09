# HR-Lang Motorola 68000 / Sega Mega Drive SDK

Cross-compilation runtime, linker script, startup assembly, and ROM builder targeting Motorola 68000 / Sega Mega Drive hardware from [HR-Lang](../README.md) (`hr-lang build --target m68k`, `hr-megadrive`, and [`crates/hr-gcc`](../crates/hr-gcc/README.md)).

## Layout

| Path | Description |
|------|-------------|
| `entry.S`, `alloc.S`, `megadrive.x` | M68000 vector table, ROM header, `.bss`/`.data`/stack startup, bump allocator, and ROM/WRAM linker map (`64 KiB` work RAM). |
| `hr_runtime_m68k.c`, `hr_bridge.c`, `mem_intrinsics.c`, `serial.c` | Minimal 32-bit M68000 C runtime providing string, integer, MMIO, VDP tile/text, serial, and controller pad helpers. |
| `build_hr_rom.py`, `patch-bral.py`, `patch-bral-obj.py`, `patch-relocs.py` | End-to-end `.hr` / `.o` to `.bin` ROM pipeline (supporting `hr-gcc` `libgccjit` and LLVM M68k backends, linking against required `librom.a` via `LIBROM` / `RUST6800_ROOT`). |
| `test_m68k_runtime.py`, `test_megadrive_roms.py`, `tests/` | Sample `.hr` Mega Drive programs, `qemu-m68k` C-runtime verification, and headless MAME (`--backend gcc\|llvm`) ROM verification suites. |

## Usage

```bash
# Type-check a Mega Drive HR-Lang program (no cross-toolchain required)
cargo run --release -- check megadrive/tests/hello_serial.hr

# Build a bootable Mega Drive ROM image (requires clang/m68k cross-toolchain and libgccjit)
python3 -B megadrive/build_hr_rom.py megadrive/tests/hello_serial.hr /tmp/hello_serial.bin

# Run automated M68k runtime (qemu-m68k) and MAME ROM verification
python3 -B megadrive/test_m68k_runtime.py
python3 -B megadrive/test_megadrive_roms.py --backend gcc
```

## License

Dual-licensed under [`LICENSE-MIT`](../LICENSE-MIT) or [`LICENSE-APACHE`](../LICENSE-APACHE).
