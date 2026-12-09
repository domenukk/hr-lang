#!/usr/bin/env python3
"""patch-relocs.py — Rewrite R_68K_PLT32 relocations to R_68K_32.

The LLVM M68K backend generates R_68K_PLT32 (type 0x0d / 13) relocations
for function calls even when compiling with RelocMode::Static.
This is a known limitation. For bare-metal linking (no PLT/GOT available),
we rewrite them to R_68K_32 (type 0x01 / 1) — absolute 32-bit relocations
which match the JSR abs.l instruction encoding that LLVM emits.

Usage: python3 patch-relocs.py <input.o> <output.o>
       python3 patch-relocs.py <input.o>   (in-place)
"""

import struct
import sys
sys.dont_write_bytecode = True
import shutil

R_68K_32 = 1
R_68K_PLT32 = 13

# ELF constants
EI_DATA = 5
ELFDATA2MSB = 2
SHT_RELA = 4


def patch_elf_relocs(data: bytearray) -> int:
    """Patch R_68K_PLT32 → R_68K_PC32 in an ELF32 big-endian object file."""

    # Verify ELF magic
    if data[:4] != b'\x7fELF':
        raise ValueError("Not an ELF file")

    # Verify 32-bit big-endian (M68K)
    ei_class = data[4]
    ei_data = data[EI_DATA]
    if ei_class != 1:  # ELFCLASS32
        raise ValueError(f"Expected 32-bit ELF, got class {ei_class}")
    if ei_data != ELFDATA2MSB:
        raise ValueError(f"Expected big-endian ELF, got data {ei_data}")

    # Parse ELF header (big-endian 32-bit)
    e_shoff = struct.unpack_from('>I', data, 0x20)[0]
    e_shentsize = struct.unpack_from('>H', data, 0x2E)[0]
    e_shnum = struct.unpack_from('>H', data, 0x30)[0]

    patched = 0

    for i in range(e_shnum):
        sh_offset = e_shoff + i * e_shentsize
        sh_type = struct.unpack_from('>I', data, sh_offset + 4)[0]

        if sh_type != SHT_RELA:
            continue

        # RELA section found
        rela_off = struct.unpack_from('>I', data, sh_offset + 16)[0]
        rela_size = struct.unpack_from('>I', data, sh_offset + 20)[0]
        rela_entsize = struct.unpack_from('>I', data, sh_offset + 36)[0]

        if rela_entsize == 0:
            rela_entsize = 12  # standard RELA entry size for ELF32

        num_entries = rela_size // rela_entsize

        for j in range(num_entries):
            entry_off = rela_off + j * rela_entsize
            r_info = struct.unpack_from('>I', data, entry_off + 4)[0]

            r_sym = r_info >> 8
            r_type = r_info & 0xFF

            if r_type == R_68K_PLT32:
                # Rewrite to R_68K_32 (absolute 32-bit)
                new_info = (r_sym << 8) | R_68K_32
                struct.pack_into('>I', data, entry_off + 4, new_info)
                patched += 1

    return patched


def main():
    if len(sys.argv) < 2:
        print(f"Usage: {sys.argv[0]} <input.o> [output.o]", file=sys.stderr)
        sys.exit(1)

    input_path = sys.argv[1]
    output_path = sys.argv[2] if len(sys.argv) > 2 else input_path

    with open(input_path, 'rb') as f:
        data = bytearray(f.read())

    count = patch_elf_relocs(data)

    with open(output_path, 'wb') as f:
        f.write(data)

    if count > 0:
        print(f"Patched {count} R_68K_PLT32 → R_68K_32 relocations in {output_path}",
              file=sys.stderr)


if __name__ == '__main__':
    main()
