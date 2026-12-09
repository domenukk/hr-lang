/* entry.S — Sega Mega Drive entry point for HR-Lang
 *
 * Vector table (64 long words) at offset 0x000, ROM header at 0x100,
 * startup code that initializes .bss, copies .data, and calls main().
 *
 * LLVM M68k assembler workarounds applied:
 *   - No .align — manual padding used
 *   - No tst — use cmpi.b #0 instead
 *   - No cmpa — use cmp.l %aN, %dN pattern
 *   - No clr with indirect/postinc — use move.l #0, (%aN)
 *   - No add.l #imm, %aN — use adda.l or lea
 *   - No absolute long addressing (addr).l — use register indirect
 *   - move.w #imm, %sr — encoded manually as .short 0x46FC + .short imm
 */

    .text

/* ===================================================================
 * Vector Table (64 long words = 256 bytes at offset 0x000)
 * =================================================================== */

    .long   0x01000000          /* 0x000: Initial SSP (top of 68000 address space) */
    .long   _start              /* 0x004: Reset vector */
    .long   _int                /* 0x008: Bus Error */
    .long   _int                /* 0x00C: Address Error */
    .long   _int                /* 0x010: Illegal Instruction */
    .long   _int                /* 0x014: Zero Divide */
    .long   _int                /* 0x018: CHK Instruction */
    .long   _int                /* 0x01C: TRAPV */
    .long   _int                /* 0x020: Privilege Violation */
    .long   _int                /* 0x024: Trace */
    .long   _int                /* 0x028: Line 1010 Emulator */
    .long   _int                /* 0x02C: Line 1111 Emulator */
    .long   _int                /* 0x030: Reserved */
    .long   _int                /* 0x034: Reserved */
    .long   _int                /* 0x038: Reserved */
    .long   _int                /* 0x03C: Uninitialized Interrupt */
    .long   _int                /* 0x040: Reserved */
    .long   _int                /* 0x044: Reserved */
    .long   _int                /* 0x048: Reserved */
    .long   _int                /* 0x04C: Reserved */
    .long   _int                /* 0x050: Reserved */
    .long   _int                /* 0x054: Reserved */
    .long   _int                /* 0x058: Reserved */
    .long   _int                /* 0x05C: Reserved */
    .long   _int                /* 0x060: Spurious Interrupt */
    .long   _int                /* 0x064: Level 1 Autovector */
    .long   _int                /* 0x068: Level 2 (External) */
    .long   _int                /* 0x06C: Level 3 */
    .long   _int                /* 0x070: Level 4 (HBlank) */
    .long   _int                /* 0x074: Level 5 */
    .long   _int                /* 0x078: Level 6 (VBlank) */
    .long   _int                /* 0x07C: Level 7 (NMI) */
    .long   _int                /* 0x080: TRAP #0 */
    .long   _int                /* 0x084: TRAP #1 */
    .long   _int                /* 0x088: TRAP #2 */
    .long   _int                /* 0x08C: TRAP #3 */
    .long   _int                /* 0x090: TRAP #4 */
    .long   _int                /* 0x094: TRAP #5 */
    .long   _int                /* 0x098: TRAP #6 */
    .long   _int                /* 0x09C: TRAP #7 */
    .long   _int                /* 0x0A0: TRAP #8 */
    .long   _int                /* 0x0A4: TRAP #9 */
    .long   _int                /* 0x0A8: TRAP #10 */
    .long   _int                /* 0x0AC: TRAP #11 */
    .long   _int                /* 0x0B0: TRAP #12 */
    .long   _int                /* 0x0B4: TRAP #13 */
    .long   _int                /* 0x0B8: TRAP #14 */
    .long   _int                /* 0x0BC: TRAP #15 */
    .long   _int                /* 0x0C0: Reserved */
    .long   _int                /* 0x0C4: Reserved */
    .long   _int                /* 0x0C8: Reserved */
    .long   _int                /* 0x0CC: Reserved */
    .long   _int                /* 0x0D0: Reserved */
    .long   _int                /* 0x0D4: Reserved */
    .long   _int                /* 0x0D8: Reserved */
    .long   _int                /* 0x0DC: Reserved */
    .long   _int                /* 0x0E0: Reserved */
    .long   _int                /* 0x0E4: Reserved */
    .long   _int                /* 0x0E8: Reserved */
    .long   _int                /* 0x0EC: Reserved */
    .long   _int                /* 0x0F0: Reserved */
    .long   _int                /* 0x0F4: Reserved */
    .long   _int                /* 0x0F8: Reserved */
    .long   _int                /* 0x0FC: Reserved */

/* ===================================================================
 * ROM Header (offset 0x100, 256 bytes)
 * Standard Mega Drive header format.
 * =================================================================== */

    .ascii  "SEGA MEGADRIVE  "      /* Console name (16 bytes) */
    .ascii  "(C)2026.JUN     "      /* Copyright/date (16 bytes) */
    .ascii  "HR-LANG ROM     "      /* Domestic name (48 bytes) */
    .ascii  "                "
    .ascii  "                "
    .ascii  "HR-LANG ROM     "      /* Overseas name (48 bytes) */
    .ascii  "                "
    .ascii  "                "
    .ascii  "GM HR-0001 -00"        /* Serial/version (14 bytes) */
    .short  0x0000                  /* Checksum (2 bytes) */
    .ascii  "J6              "      /* I/O support (16 bytes) */
    .long   0x00000000, 0x0007FFFF  /* ROM start/end addresses */
    .long   0x00FF0000, 0x00FFFFFF  /* RAM start/end addresses */
    .ascii  "            "          /* SRAM info (12 bytes) */
    .ascii  "    "                  /* Modem info (4 bytes) */
    .ascii  "        "              /* Memo (8 bytes) */
    .ascii  "        "              /* Memo continued (8 bytes) */
    .ascii  "                "      /* Country codes (16 bytes) */
    .ascii  "                "      /* Padding (16 bytes) */
    .ascii  "F               "      /* Country (16 bytes) */

/* ===================================================================
 * Entry Point (_start) — starts at offset 0x200
 * =================================================================== */

    .global _start
_start:
    /* Set stack pointer */
    move.l  #0x01000000, %sp

    /* Disable interrupts: move.w #$2700, SR
     * Encoded manually due to LLVM assembler bug with move.w #imm, %sr. */
    .short  0x46FC, 0x2700

    /* ---------------------------------------------------------
     * Clear .bss section
     *
     * _bss_start and _bss_end are defined in the linker script.
     * We zero-fill in 4-byte chunks.
     *
     * Cannot use cmpa.l or clr.l (%aN)+ — LLVM M68k bugs.
     * Instead: load addresses into d regs for comparison,
     *          use move.l #0, (%aN) + lea for increment.
     * --------------------------------------------------------- */
    move.l  #_bss_start, %a0
    move.l  #_bss_end, %d1

.Lbss_loop:
    cmp.l   %a0, %d1            /* Compare: d1 (end) - a0 (current) */
    ble     .Lbss_done          /* If end <= current, done */
    move.l  #0, (%a0)           /* Clear 4 bytes at current position */
    lea     4(%a0), %a0         /* Advance pointer by 4 */
    bra     .Lbss_loop

.Lbss_done:
    /* ---------------------------------------------------------
     * Copy .data from ROM to RAM (if needed)
     *
     * _data_src  = ROM load address of .data section
     * _data_start = RAM destination
     * _data_end   = RAM end of .data
     * --------------------------------------------------------- */
    move.l  #_data_src, %a0     /* Source: ROM */
    move.l  #_data_start, %a1   /* Dest: RAM */
    move.l  #_data_end, %d1     /* End marker */

.Ldata_loop:
    cmp.l   %a1, %d1            /* Compare: d1 (end) - a1 (dest current) */
    ble     .Ldata_done         /* If end <= current, done */
    move.l  (%a0)+, (%a1)+      /* Copy 4 bytes, advance both pointers */
    bra     .Ldata_loop

.Ldata_done:

    /* ---------------------------------------------------------
     * Call main() — the C-linkage entry point emitted by
     * the HR-Lang codegen backend.
     * --------------------------------------------------------- */
    jsr     _hr_heap_init
    jsr     main

    /* Infinite loop after main returns */
.Lhalt:
    bra     .Lhalt

/* ===================================================================
 * Exception stub — return from exception
 * =================================================================== */

    .global _int
_int:
    rte

/* ===================================================================
 * serial_puts — assembly fallback
 *
 * Writes a null-terminated string to the expansion port serial
 * register at $A1001A. Kept as assembly to avoid any compiler
 * flag-clobbering issues in the tight loop.
 * =================================================================== */

    .global serial_puts
serial_puts:
    move.l  4(%sp), %a0
    move.l  #0x00A1001A, %a1
.Lputs_loop:
    move.b  (%a0)+, %d0
    beq     .Lputs_done
    move.b  %d0, (%a1)
    bra     .Lputs_loop
.Lputs_done:
    rts

    .global wait_for_interrupt
wait_for_interrupt:
    .short  0x4E72, 0x2000
    rts

/* ===================================================================
 * hr_asm_strlen / hr_memcpy / hr_oob_panic — M68000 assembly helpers.
 * Standard C mem/math intrinsics (strlen, memcpy, memset, __mulsi3,
 * __udivsi3, __divsi3, __modsi3, __umodsi3, __muldi3, __udivdi3,
 * __divdi3, __moddi3, __umoddi3) are provided by mem_intrinsics.c.
 * =================================================================== */
    .global hr_asm_strlen
hr_asm_strlen:
    move.l  4(%sp), %a0
    moveq   #0, %d0
.Lstrlen_loop:
    move.b  (%a0)+, %d1
    beq     .Lstrlen_done
    add.l   #1, %d0
    bra     .Lstrlen_loop
.Lstrlen_done:
    rts

    .global hr_memcpy
hr_memcpy:
    move.l  4(%sp), %a0       /* dest */
    move.l  8(%sp), %a1       /* src */
    move.l  12(%sp), %d0      /* count */
    move.l  %a0, %d1          /* save dest for return */
    move.l  %d0, %d0
    beq     .Lmemcpy_done
.Lmemcpy_loop:
    move.b  (%a1)+, (%a0)+
    sub.l   #1, %d0
    bne     .Lmemcpy_loop
.Lmemcpy_done:
    move.l  %d1, %d0          /* return dest */
    rts

    .global hr_oob_panic
    .type   hr_oob_panic, @function
hr_oob_panic:
    bra     hr_oob_panic

