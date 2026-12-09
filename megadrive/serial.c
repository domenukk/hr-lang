/* serial.c — Sega Mega Drive serial I/O via expansion port
 *
 * Writes bytes to the expansion port serial transmit register at $A1001A.
 * On the 68000, a byte write to an even address places the byte on data
 * bus bits D8-D15. The MAME Lua tap reads (data >> 8) to extract it.
 *
 * 68000 only — compiled with -mcpu=m68000.
 *
 * NOTE: serial_puts() is implemented in entry.S as an assembly fallback
 * to avoid any compiler flag-clobbering issues in the tight loop.
 *
 * NOTE: Integer arguments are `long long` to match HR-Lang's i64 ABI.
 * On M68K (32-bit), i64 passes as two 32-bit words on the stack.
 * The C functions must use long long to read the correct stack offsets.
 */
#pragma clang optimize off

#include "serial.h"

/* Expansion port serial transmit register address */
#define SERIAL_PORT ((volatile unsigned char *)0x00A1001A)

void serial_putc(long long c)
{
    *SERIAL_PORT = (unsigned char)c;
}

void serial_print_hex(unsigned long long val)
{
    int i;
    serial_putc('0');
    serial_putc('x');
    for (i = 28; i >= 0; i -= 4) {
        unsigned char nibble = (val >> i) & 0xF;
        serial_putc(nibble < 10 ? '0' + nibble : 'A' + nibble - 10);
    }
}

void serial_print_dec(long long val)
{
    long lval = (long)val;  /* Truncate to 32-bit — fine for MD values */
    unsigned long uval;

    if (lval < 0) {
        serial_putc('-');
        uval = 0UL - (unsigned long)lval;
    } else {
        uval = (unsigned long)lval;
    }

    /* Special case: zero */
    if (uval == 0) {
        serial_putc('0');
        return;
    }

    /* Print digits recursively (32-bit — uses M68K DIVU if optimized) */
    serial_print_dec_unsigned(uval);
}

void serial_print_dec_unsigned(unsigned long long uval_64)
{
    /* Truncate to 32-bit to avoid 64-bit division (which triggers
     * heavy __udivdi3/__umoddi3 intrinsics that crash on M68K). */
    unsigned long uval = (unsigned long)uval_64;

    if (uval >= 10) {
        serial_print_dec_unsigned(uval / 10);
    }
    serial_putc('0' + (char)(uval % 10));
}

