#!/usr/bin/env python3
"""Host M68000 QEMU verification suite for megadrive/{alloc.S,mem_intrinsics.c,hr_runtime_m68k.c}."""

from __future__ import annotations

import pathlib
import shutil
import subprocess
import sys

sys.dont_write_bytecode = True

import tempfile

HARNESS_C = r"""
#pragma clang optimize off
extern void *malloc(unsigned long size);
extern unsigned long strlen(const char *s);
extern int strcmp(const char *a, const char *b);
extern unsigned long __udivsi3(unsigned long a, unsigned long b);
extern unsigned long __umodsi3(unsigned long a, unsigned long b);
extern char *hr_int_to_str(long long val);
extern char *hr_str_concat(const char *a, const char *b);

/* Stub serial symbols referenced by hr_runtime_m68k.c */
void serial_putc(long long c) { (void)c; }
void serial_puts(const char *s) { (void)s; }
void serial_print_hex(unsigned long long val) { (void)val; }
void serial_print_dec(long long val) { (void)val; }
void serial_print_dec_unsigned(unsigned long long uval) { (void)uval; }

static void sys_exit(long code) {
    register long d0 __asm__("d0") = 1; /* __NR_exit on m68k Linux */
    register long d1 __asm__("d1") = code;
    __asm__ volatile ("trap #0" : "+d"(d0) : "d"(d1) : "memory");
    for (;;) {}
}

void _start(void) {
    /* 1. Verify __udivsi3 / __umodsi3 when quotient > 0xFFFF (divu overflow guard) */
    if (__udivsi3(100000UL, 1UL) != 100000UL) sys_exit(10);
    if (__umodsi3(100000UL, 1UL) != 0UL) sys_exit(11);
    if (__udivsi3(100000UL, 3UL) != 33333UL) sys_exit(12);
    if (__umodsi3(100000UL, 3UL) != 1UL) sys_exit(13);
    if (__udivsi3(0xFFFFFFFFUL, 1UL) != 0xFFFFFFFFUL) sys_exit(14);
    if (__umodsi3(0xFFFFFFFFUL, 2UL) != 1UL) sys_exit(15);
    if (__udivsi3(70000UL, 70000UL) != 1UL) sys_exit(16);
    if (__udivsi3(500UL, 10UL) != 50UL) sys_exit(17);

    /* 2. Verify alloc.S unsigned carry (bcs) and unsigned upper bound (bls) */
    if (malloc(0x80000000UL) != (void *)0) sys_exit(20);
    if (malloc(0xFFFF0000UL) != (void *)0) sys_exit(21);
    if (malloc(0x01000000UL) != (void *)0) sys_exit(22);

    unsigned char *guard = (unsigned char *)malloc(4UL);
    if (guard != (unsigned char *)0x00FF0004UL) sys_exit(23);
    guard[0] = 0xA5;
    guard[1] = 0x5A;
    guard[2] = 0xC3;
    guard[3] = 0x3C;

    unsigned long cursor_before = *(volatile unsigned long *)0x00FF0000UL;

    /* 3. Verify hr_int_to_str(INT64_MIN) uses 24-byte stack buffer (no underflow or leak) */
    long long min_i64 = (-9223372036854775807LL) - 1LL;
    char *min_str = hr_int_to_str(min_i64);
    if (!min_str) sys_exit(30);
    if (strcmp(min_str, "-9223372036854775808") != 0) sys_exit(31);
    if (strlen(min_str) != 20UL) sys_exit(32);

    /* Guard canary immediately preceding min_str must be intact */
    if (guard[0] != 0xA5 || guard[1] != 0x5A || guard[2] != 0xC3 || guard[3] != 0x3C) {
        sys_exit(33);
    }

    /* Only 1 heap allocation (21 bytes -> 21 unaligned cursor advance) should occur, never 16 + 21 */
    unsigned long cursor_after = *(volatile unsigned long *)0x00FF0000UL;
    unsigned long delta = cursor_after - cursor_before;
    if (delta > 24UL) sys_exit(34);

    char *zero_str = hr_int_to_str(0LL);
    if (!zero_str || strcmp(zero_str, "0") != 0) sys_exit(35);

    char *max_str = hr_int_to_str(9223372036854775807LL);
    if (!max_str || strcmp(max_str, "9223372036854775807") != 0) sys_exit(36);

    /* 4. Verify 32-bit extern ABI on hr_str_concat */
    char *joined = hr_str_concat("mega-", "drive-68000");
    if (!joined || strcmp(joined, "mega-drive-68000") != 0) sys_exit(40);

    sys_exit(0);
}
"""

LINKER_SCRIPT = """
OUTPUT_FORMAT("elf32-m68k")
ENTRY(_start)
SECTIONS
{
    . = 0x00100000;
    .text : { *(.text .text.*) }
    .rodata : { *(.rodata .rodata.*) }
    .data : { *(.data .data.*) }
    . = 0x00FF0000;
    .mdram (NOLOAD) : {
        . = . + 0x10000;
    }
}
"""


def find_required_tool(candidates: tuple[str, ...]) -> str:
    for name in candidates:
        resolved = shutil.which(name)
        if resolved:
            return resolved
    raise RuntimeError(f"Missing required M68k tool from {candidates}")


def main() -> int:
    md_dir = pathlib.Path(__file__).resolve().parent
    clang = find_required_tool(("clang",))
    m68k_as = find_required_tool(("m68k-linux-gnu-as", "m68k-elf-as"))
    m68k_ld = find_required_tool(("m68k-linux-gnu-ld.bfd", "m68k-linux-gnu-ld", "m68k-elf-ld"))
    qemu_m68k = find_required_tool(("qemu-m68k",))

    with tempfile.TemporaryDirectory(prefix="hr_m68k_verify_") as tmp:
        build = pathlib.Path(tmp)
        harness_c = build / "harness.c"
        linker_ld = build / "test_m68k.ld"
        harness_c.write_text(HARNESS_C, encoding="utf-8")
        linker_ld.write_text(LINKER_SCRIPT, encoding="utf-8")

        alloc_o = build / "alloc.o"
        mem_o = build / "mem_intrinsics.o"
        rt_o = build / "hr_runtime_m68k.o"
        har_o = build / "harness.o"
        elf_bin = build / "test_m68k.elf"

        subprocess.run(
            [m68k_as, "-m68000", str(md_dir / "alloc.S"), "-o", str(alloc_o)],
            check=True,
        )

        common_cflags = [
            clang,
            "--target=m68k-unknown-elf",
            "-mcpu=M68000",
            "-ffreestanding",
            "-nostdlib",
            "-fno-builtin",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-O2",
            f"-I{md_dir}",
        ]
        subprocess.run(
            [*common_cflags, "-c", str(md_dir / "mem_intrinsics.c"), "-o", str(mem_o)],
            check=True,
        )
        subprocess.run(
            [*common_cflags, "-c", str(md_dir / "hr_runtime_m68k.c"), "-o", str(rt_o)],
            check=True,
        )
        subprocess.run(
            [*common_cflags, "-c", str(harness_c), "-o", str(har_o)],
            check=True,
        )

        subprocess.run(
            [
                m68k_ld,
                "-T",
                str(linker_ld),
                str(har_o),
                str(rt_o),
                str(mem_o),
                str(alloc_o),
                "-o",
                str(elf_bin),
            ],
            check=True,
        )

        res = subprocess.run(
            [qemu_m68k, "-cpu", "m68000", str(elf_bin)],
            check=False,
        )
        if res.returncode != 0:
            print(
                f"[M68K-FAIL] qemu-m68k exited with failure code {res.returncode}",
                file=sys.stderr,
            )
            return res.returncode

    print("[M68K-OK] alloc.S, mem_intrinsics.c, and hr_runtime_m68k.c verified under qemu-m68k")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
