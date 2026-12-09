#!/usr/bin/env python3
"""patch-bral.py — Fix 68020+ bra.l instructions in M68K binaries.

Scans only 2-byte-aligned M68000 instruction words inside the `.text` section
(after the 0x200 vector/ROM header, and bounded to `.text` end when a companion
`.elf` is available) so `.rodata` constants and unaligned bytes are never modified.
"""

from __future__ import annotations

import pathlib
import struct
import sys

sys.dont_write_bytecode = True

ROM_CODE_START = 0x200
ELFDATA2MSB = 2


def find_elf_text_bounds(elf_path: pathlib.Path) -> tuple[int, int] | None:
    if not elf_path.is_file():
        return None
    elf = elf_path.read_bytes()
    if len(elf) < 0x34 or elf[:4] != b"\x7fELF" or elf[4] != 1 or elf[5] != ELFDATA2MSB:
        return None
    e_shoff = struct.unpack_from(">I", elf, 0x20)[0]
    e_shentsize = struct.unpack_from(">H", elf, 0x2E)[0]
    e_shnum = struct.unpack_from(">H", elf, 0x30)[0]
    e_shstrndx = struct.unpack_from(">H", elf, 0x32)[0]
    if e_shstrndx >= e_shnum:
        return None
    str_hdr = e_shoff + e_shstrndx * e_shentsize
    if str_hdr + 24 > len(elf):
        return None
    str_off = struct.unpack_from(">I", elf, str_hdr + 16)[0]
    str_sz = struct.unpack_from(">I", elf, str_hdr + 20)[0]
    strtab = elf[str_off : str_off + str_sz]

    for idx in range(e_shnum):
        sh = e_shoff + idx * e_shentsize
        if sh + 24 > len(elf):
            break
        sh_name = struct.unpack_from(">I", elf, sh)[0]
        if sh_name >= len(strtab):
            continue
        end_nul = strtab.find(b"\x00", sh_name)
        sec_name = strtab[sh_name : (end_nul if end_nul != -1 else len(strtab))]
        if sec_name == b".text":
            sh_addr = struct.unpack_from(">I", elf, sh + 12)[0]
            sh_size = struct.unpack_from(">I", elf, sh + 20)[0]
            return max(ROM_CODE_START, sh_addr), sh_addr + sh_size
    return None


def patch_bral(data: bytearray, text_start: int = ROM_CODE_START, text_end: int | None = None) -> int:
    """Find and patch 2-byte-aligned bra.l (0x60FF + disp32) to jmp abs.l (0x4EF9 + addr32)."""
    limit = min(len(data), text_end if text_end is not None else len(data))
    i = (max(0, text_start) + 1) & ~1
    count = 0
    while i <= limit - 6:
        if data[i] == 0x60 and data[i + 1] == 0xFF:
            disp = struct.unpack_from(">i", data, i + 2)[0]
            target_addr = (i + 2) + disp
            if ROM_CODE_START <= target_addr < limit and (target_addr & 1) == 0:
                struct.pack_into(">H", data, i, 0x4EF9)
                struct.pack_into(">I", data, i + 2, target_addr)
                count += 1
                print(f"  Patched bra.l at 0x{i:06X} -> jmp 0x{target_addr:06X}")
                i += 6
                continue
        i += 2
    return count


def main() -> None:
    args = [a for a in sys.argv[1:] if not a.startswith("--elf=")]
    elf_arg = next((a.split("=", 1)[1] for a in sys.argv[1:] if a.startswith("--elf=")), None)
    if not args:
        print(f"Usage: {sys.argv[0]} [--elf=rom.elf] <input.bin> [output.bin]", file=sys.stderr)
        sys.exit(1)

    input_path = pathlib.Path(args[0])
    output_path = pathlib.Path(args[1]) if len(args) > 1 else input_path
    elf_candidate = pathlib.Path(elf_arg) if elf_arg else input_path.with_suffix(".elf")

    data = bytearray(input_path.read_bytes())
    bounds = find_elf_text_bounds(elf_candidate)
    if bounds is not None:
        count = patch_bral(data, bounds[0], bounds[1])
    else:
        count = patch_bral(data)

    if count > 0 or output_path != input_path:
        output_path.write_bytes(data)
    if count > 0:
        print(f"Patched {count} bra.l -> jmp instruction(s) in {output_path}")
    else:
        print("No bra.l instructions found — binary is 68000-clean.")


if __name__ == "__main__":
    main()
