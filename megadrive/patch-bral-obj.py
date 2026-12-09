#!/usr/bin/env python3
"""patch-bral-obj.py — Fix bra.l instructions in M68K ELF relocatable objects.

Patches bra.l (0x60FF, 68020+) → jmp abs.l (0x4EF9, 68000-compatible)
in ELF .o files, AND converts the associated R_68K_PC32 relocation
to R_68K_32 (absolute) since jmp uses an absolute address.

This is the proper fix at the object level, not a post-link binary hack.

Usage: python3 patch-bral-obj.py <file.o> [file2.o ...]
"""

import struct
import sys
sys.dont_write_bytecode = True

# ELF constants
R_68K_PC32 = 4   # 32-bit PC-relative
R_68K_32 = 1     # 32-bit absolute

SHT_RELA = 4
SHT_REL = 9

def read_elf32_be(data):
    """Parse minimal ELF32 big-endian header."""
    if data[:4] != b'\x7fELF':
        return None
    # e_shoff (section header table offset) at offset 32
    e_shoff = struct.unpack_from(">I", data, 32)[0]
    # e_shentsize at offset 46
    e_shentsize = struct.unpack_from(">H", data, 46)[0]
    # e_shnum at offset 48
    e_shnum = struct.unpack_from(">H", data, 48)[0]
    # e_shstrndx at offset 50
    e_shstrndx = struct.unpack_from(">H", data, 50)[0]
    return e_shoff, e_shentsize, e_shnum, e_shstrndx


def get_section_header(data, e_shoff, e_shentsize, idx):
    """Return (sh_name, sh_type, sh_offset, sh_size, sh_link, sh_info, sh_entsize)."""
    off = e_shoff + idx * e_shentsize
    sh_name = struct.unpack_from(">I", data, off)[0]
    sh_type = struct.unpack_from(">I", data, off + 4)[0]
    sh_offset = struct.unpack_from(">I", data, off + 16)[0]
    sh_size = struct.unpack_from(">I", data, off + 20)[0]
    sh_link = struct.unpack_from(">I", data, off + 24)[0]
    sh_info = struct.unpack_from(">I", data, off + 28)[0]
    sh_entsize = struct.unpack_from(">I", data, off + 36)[0]
    return sh_name, sh_type, sh_offset, sh_size, sh_link, sh_info, sh_entsize


def get_section_name(data, e_shoff, e_shentsize, e_shstrndx, sh_name_off):
    """Get section name from string table."""
    _, _, str_off, str_size, _, _, _ = get_section_header(data, e_shoff, e_shentsize, e_shstrndx)
    name_start = str_off + sh_name_off
    name_end = data.index(b'\0', name_start)
    return data[name_start:name_end].decode('ascii')


def patch_object(filepath):
    """Patch bra.l → jmp abs.l in a single ELF object file."""
    with open(filepath, 'rb') as f:
        data = bytearray(f.read())

    hdr = read_elf32_be(data)
    if not hdr:
        print(f"  {filepath}: not an ELF file, skipping")
        return 0

    e_shoff, e_shentsize, e_shnum, e_shstrndx = hdr
    patched = 0

    # Find all .text.* sections and their corresponding .rela.text.* sections
    text_sections = {}  # section index → (offset, size, name)
    rela_sections = {}  # target section index → (rela_offset, rela_size, rela_entsize)

    for i in range(e_shnum):
        sh_name, sh_type, sh_offset, sh_size, sh_link, sh_info, sh_entsize = \
            get_section_header(data, e_shoff, e_shentsize, i)
        name = get_section_name(data, e_shoff, e_shentsize, e_shstrndx, sh_name)

        if name.startswith('.text'):
            text_sections[i] = (sh_offset, sh_size, name)
        if sh_type == SHT_RELA:
            rela_sections[sh_info] = (sh_offset, sh_size, sh_entsize)

    # For each text section, look for bra.l (0x60FF) at the start
    for sec_idx, (sec_off, sec_size, sec_name) in text_sections.items():
        if sec_size < 6:
            continue
        # Check for bra.l at section start: 0x60FF followed by 4-byte displacement
        if data[sec_off] == 0x60 and data[sec_off + 1] == 0xFF:
            # Found bra.l! Replace with jmp abs.l (0x4EF9)
            data[sec_off] = 0x4E
            data[sec_off + 1] = 0xF9
            # Zero out the displacement (will be filled by relocation)
            data[sec_off + 2] = 0
            data[sec_off + 3] = 0
            data[sec_off + 4] = 0
            data[sec_off + 5] = 0

            # Now fix the relocation: R_68K_PC32 → R_68K_32
            if sec_idx in rela_sections:
                rela_off, rela_size, rela_ent = rela_sections[sec_idx]
                num_relas = rela_size // rela_ent
                for j in range(num_relas):
                    r_off = rela_off + j * rela_ent
                    r_offset = struct.unpack_from(">I", data, r_off)[0]
                    r_info = struct.unpack_from(">I", data, r_off + 4)[0]
                    r_addend = struct.unpack_from(">i", data, r_off + 8)[0]

                    r_sym = r_info >> 8
                    r_type = r_info & 0xFF

                    # Patch R_68K_PC32 at offset 2 (the displacement field)
                    if r_offset == 2 and r_type == R_68K_PC32:
                        # Change to R_68K_32 (absolute)
                        new_info = (r_sym << 8) | R_68K_32
                        struct.pack_into(">I", data, r_off + 4, new_info)
                        # Adjust addend: PC-relative had implicit -2 for PC offset.
                        # For absolute, we need addend = 0 (target address directly).
                        struct.pack_into(">i", data, r_off + 8, 0)
                        patched += 1
                        print(f"  {sec_name}: bra.l → jmp abs.l (R_68K_PC32 → R_68K_32)")
                        break
                else:
                    # No matching relocation found, just patch opcode
                    patched += 1
                    print(f"  {sec_name}: bra.l → jmp abs.l (no reloc to fix)")
            else:
                patched += 1
                print(f"  {sec_name}: bra.l → jmp abs.l (no rela section)")

    if patched > 0:
        with open(filepath, 'wb') as f:
            f.write(data)

    return patched


def main():
    if len(sys.argv) < 2:
        print(f"Usage: {sys.argv[0]} <file.o> [file2.o ...]", file=sys.stderr)
        sys.exit(1)

    total = 0
    for path in sys.argv[1:]:
        count = patch_object(path)
        if count > 0:
            print(f"  → Patched {count} instruction(s) in {path}")
        total += count

    print(f"\nTotal: {total} bra.l → jmp abs.l patches across {len(sys.argv)-1} file(s)")


if __name__ == "__main__":
    main()
