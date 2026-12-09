/* hr_bridge.c — HR-Lang FFI bridge for megahx8
 *
 * Thin C wrappers providing HR-y function names that map to the
 * same hardware as the megahx8 Rust crate (serial via expansion port,
 * VDP via memory-mapped registers).
 *
 * This file exists only as a build-time bridge until the megahx8 Rust
 * crate's librom.a includes hr_bridge.rs natively. Once that happens,
 * this file can be deleted and HR-Lang links directly against librom.a.
 *
 * Function naming: HR-Lang vibe
 *   spill_*   → serial output (spill the tea)
 *   vdp_yell  → VDP control write
 *   vdp_feed  → VDP data write
 *   vdp_tweak → VDP register set
 *   slay_color      → set CRAM color (slay_color = style)
 *   poke_*    → raw memory write
 *   peep_*    → raw memory read
 */
#pragma clang optimize off

/* ── Serial output ──────────────────────────────────────────── */

/* Expansion port serial transmit register (same as megahx8 ports.rs) */
#define SERIAL_PORT ((volatile unsigned char *)0x00A1000F)

void spill_char(long long ch) {
    /* megahx8 uses ext().serial_write(b) which writes to IO_TX
     * at offset 0x0F from IO_BASE 0xA10000, via write_reg_6.
     * write_reg_6(IO_TX, 2, v) → base.offset(2*6=12) = 0xA1000C+12?
     * Actually: IO_TX = IO_BASE + 0xF = 0xA1000F, port index 2 →
     * write_reg_6(base=0xA1000F, idx=2, v) → base + 2*6 = 0xA1000F + 12 = 0xA1001B
     * Hmm, let me just use the same address as the existing serial.c */
    *((volatile unsigned char *)0x00A1001A) = (unsigned char)ch;
}

void spill(const char *msg) {
    if (!msg) return;
    while (*msg) {
        spill_char(*msg++);
    }
}

void spill_line(const char *msg) {
    spill(msg);
    spill_char(10);
}

static void spill_num_unsigned(unsigned long val) {
    if (val >= 10) {
        spill_num_unsigned(val / 10);
    }
    spill_char('0' + (char)(val % 10));
}

void spill_num(long long val) {
    long lval = (long)val;
    if (lval < 0) {
        spill_char('-');
        spill_num_unsigned(0UL - (unsigned long)lval);
    } else if (lval == 0) {
        spill_char('0');
    } else {
        spill_num_unsigned((unsigned long)lval);
    }
}

/* ── VDP control ────────────────────────────────────────────── */

#define VDP_CTRL ((volatile unsigned short *)0x00C00004)
#define VDP_DATA ((volatile unsigned short *)0x00C00000)

void vdp_yell(long long cmd) {
    *VDP_CTRL = (unsigned short)cmd;
}

void vdp_feed(long long data) {
    *VDP_DATA = (unsigned short)data;
}

void vdp_tweak(long long reg, long long val) {
    unsigned short cmd = 0x8000 | (((unsigned short)reg & 0x1F) << 8) | ((unsigned short)val & 0xFF);
    *VDP_CTRL = cmd;
}

/* ── CRAM colors ────────────────────────────────────────────── */

void slay_color(long long slot, long long color) {
    unsigned short byte_addr = ((unsigned short)slot & 63) * 2;
    unsigned short w1 = (byte_addr & 0x3FFF) | 0xC000;
    *VDP_CTRL = w1;
    *VDP_CTRL = 0;
    *VDP_DATA = (unsigned short)color;
}

/* ── Raw memory access ──────────────────────────────────────── */

void poke_byte(long long addr, long long val) {
    *((volatile unsigned char *)(unsigned long)addr) = (unsigned char)val;
}

long long peep_byte(long long addr) {
    return *((volatile unsigned char *)(unsigned long)addr);
}

void poke_word(long long addr, long long val) {
    *((volatile unsigned short *)(unsigned long)addr) = (unsigned short)val;
}

long long peep_word(long long addr) {
    return *((volatile unsigned short *)(unsigned long)addr);
}

/* HR-Lang runtime functions (hr_print_*, hr_memory_*, hr_str_*, etc.)
 * are provided by hr_runtime_m68k.c — no duplicates here. */

