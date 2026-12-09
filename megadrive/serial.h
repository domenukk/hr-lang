/* serial.h — Sega Mega Drive serial I/O via expansion port
 *
 * Provides character, string, and numeric output through the expansion
 * port at $A1001A, captured by MAME's Lua serial-capture tap.
 *
 * NOTE: Integer args are `long long` to match HR-Lang's i64 ABI.
 * On M68K (32-bit), i64 passes as two 32-bit words on the stack.
 */

#ifndef SERIAL_H
#define SERIAL_H

/* Write a single byte to the expansion port serial transmit register. */
void serial_putc(long long c);

/* Write a null-terminated string to serial. */
void serial_puts(const char *s);

/* Print a 32-bit unsigned value as 8 hex digits (uppercase). */
void serial_print_hex(unsigned long long val);

/* Print a signed decimal value. */
void serial_print_dec(long long val);

/* Print an unsigned decimal value (used internally by serial_print_dec). */
void serial_print_dec_unsigned(unsigned long long uval);

#endif /* SERIAL_H */
