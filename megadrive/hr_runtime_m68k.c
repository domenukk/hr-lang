/* hr_runtime_m68k.c — HR-Lang runtime for Sega Mega Drive (M68000)
 *
 * Provides C implementations of the runtime functions that the HR-Lang
 * codegen backend emits calls to. On the Mega Drive, all output goes
 * through the expansion port serial interface, and I/O is memory-mapped.
 *
 * NOTE: Keep `#pragma clang optimize off` enabled for Clang's experimental
 * M68000 backend: at -O1/-O2 Clang schedules `movel %d4,%d2` (%d4 == 0)
 * between `cmpil #0,%d6` and `beqs` in `hr_str_concat`, clobbering CCR.Z.
 */
#pragma clang optimize off

#include "serial.h"

/* -----------------------------------------------------------------
 * Print functions — called by HR-Lang print statements
 * ----------------------------------------------------------------- */

void hr_print_int(long long val)
{
    serial_print_dec(val);
}

void hr_print_str(const char *s)
{
    serial_puts(s);
}

void hr_print_newline(void)
{
    serial_putc('\n');
}

void hr_print_bool(long long val)
{
    if (val) {
        serial_puts("love");
    } else {
        serial_puts("nah");
    }
}

void hr_print_float(long long val)
{
    /* Stub: M68000 has no FPU; float support not yet implemented */
    serial_puts("<float:");
    serial_print_dec(val);
    serial_putc('>');
}

/* -----------------------------------------------------------------
 * Runtime lifecycle — no-ops on bare-metal Mega Drive
 * ----------------------------------------------------------------- */

void hr_runtime_init(void)
{
    /* No-op on Mega Drive: hardware is initialized by entry.S */
}

void hr_runtime_cleanup(void)
{
    /* No-op on Mega Drive */
}

/* -----------------------------------------------------------------
 * Memory access — direct memory-mapped read/write
 *
 * The M68000 uses a unified memory map; these functions provide
 * HR-Lang programs with raw hardware access (VDP registers,
 * controller ports, etc.).
 * ----------------------------------------------------------------- */

void hr_memory_write_u8(long long addr, long long val)
{
    volatile unsigned char *ptr = (volatile unsigned char *)(unsigned long)addr;
    *ptr = (unsigned char)val;
}

long long hr_memory_read_u8(long long addr)
{
    volatile unsigned char *ptr = (volatile unsigned char *)(unsigned long)addr;
    return (long long)*ptr;
}

void hr_memory_write_u16(long long addr, long long val)
{
    volatile unsigned short *ptr = (volatile unsigned short *)(unsigned long)addr;
    *ptr = (unsigned short)val;
}

long long hr_memory_read_u16(long long addr)
{
    volatile unsigned short *ptr = (volatile unsigned short *)(unsigned long)addr;
    return (long long)*ptr;
}

/* -----------------------------------------------------------------
 * I/O port access — on Mega Drive, I/O is memory-mapped
 *
 * Unlike x86 with separate I/O ports, the M68000 uses memory-mapped
 * I/O. These functions simply access the address directly.
 * ----------------------------------------------------------------- */

void hr_io_write_u8(long long port, long long val)
{
    volatile unsigned char *ptr = (volatile unsigned char *)(unsigned long)port;
    *ptr = (unsigned char)val;
}

long long hr_io_read_u8(long long port)
{
    volatile unsigned char *ptr = (volatile unsigned char *)(unsigned long)port;
    return (long long)*ptr;
}

/* -----------------------------------------------------------------
 * String utilities — called by HR-Lang string operations
 * ----------------------------------------------------------------- */

extern unsigned long strlen(const char *s);
extern void *malloc(unsigned long size);
extern void *memcpy(void *dst, const void *src, unsigned long len);
extern void free(void *ptr);
extern int strcmp(const char *a, const char *b);

char *hr_str_dup(const char *s)
{
    if (!s) return (char *)0;
    unsigned long len = strlen(s);
    if (len == 0xFFFFFFFFUL) return (char *)0;
    char *copy = (char *)malloc(len + 1UL);
    if (copy) {
        memcpy(copy, s, len + 1UL);
    }
    return copy;
}

char *hr_str_concat(const char *a, const char *b)
{
    unsigned long la = a ? strlen(a) : 0UL;
    unsigned long lb = b ? strlen(b) : 0UL;
    if (lb >= 0xFFFFFFFFUL || la > 0xFFFFFFFFUL - lb - 1UL) return (char *)0;
    char *result = (char *)malloc(la + lb + 1UL);
    if (!result) return (char *)0;
    if (a && la > 0UL) memcpy(result, a, la);
    if (b && lb > 0UL) memcpy(result + la, b, lb);
    result[la + lb] = '\0';
    return result;
}

long long hr_clone(long long val)
{
    return val; /* integers are value types — cloning is identity */
}

void hr_print_i64_smart(long long val)
{
    serial_print_dec(val);
}

void hr_str_free(const char *ptr)
{
    free((void *)ptr);
}

char *hr_int_to_str(long long val)
{
    /* Max signed 64-bit decimal: "-9223372036854775808\0" = 21 bytes; 24-byte stack buffer */
    char buf[24];
    char *p = buf + 23;
    *p = '\0';
    int neg = 0;
    unsigned long long uval;
    if (val < 0) {
        neg = 1;
        uval = (unsigned long long)(-(val + 1)) + 1ULL;
    } else {
        uval = (unsigned long long)val;
    }
    if (uval == 0ULL) {
        p--;
        *p = '0';
    } else {
        while (uval > 0ULL) {
            p--;
            *p = (char)('0' + (uval % 10ULL));
            uval /= 10ULL;
        }
    }
    if (neg) {
        p--;
        *p = '-';
    }
    unsigned long len = (unsigned long)((buf + 23) - p);
    char *out = (char *)malloc(len + 1UL);
    if (out) {
        memcpy(out, p, len + 1UL);
    }
    return out;
}

char *hr_bool_to_str(long long val)
{
    return hr_str_dup(val ? "love" : "nah");
}

long long hr_str_eq(const char *a, const char *b)
{
    if (!a && !b) return 1;
    if (!a || !b) return 0;
    return strcmp(a, b) == 0 ? 1 : 0;
}

long long hr_str_len(const char *s)
{
    return s ? (long long)strlen(s) : 0;
}

void hr_print_result(long long tag, long long payload)
{
    if (tag == 1) {
        serial_puts("nice(");
        serial_print_dec(payload);
        serial_putc(')');
    } else if (tag == 2) {
        const char *s = (const char *)(unsigned long)payload;
        serial_puts("nice(");
        serial_puts(s ? s : "(null)");
        serial_putc(')');
    } else {
        serial_puts("dang(");
        serial_print_dec(payload);
        serial_putc(')');
    }
}

void hr_eprint_int(long long val)
{
    serial_print_dec(val);
}

void hr_eprint_str(const char *s)
{
    if (s) serial_puts(s);
}

void hr_eprint_bool(long long val)
{
    serial_puts(val ? "love" : "nah");
}

void hr_eprint_float(long long val)
{
    serial_puts("<float:");
    serial_print_dec(val);
    serial_putc('>');
}

void hr_print_ref_int(long long val)
{
    serial_putc('&');
    serial_print_dec(val);
}

void hr_print_ref_str(const char *s)
{
    serial_putc('&');
    if (s) serial_puts(s);
}

/* Print an array — stub for M68K (just prints handle) */
void hr_print_array(long long handle)
{
    serial_puts("[array:");
    serial_print_dec(handle);
    serial_putc(']');
}

/* Thread/process stubs — not available on Mega Drive */
void hr_thread_sleep(long long ms) { (void)ms; }
void hr_process_exit(long long code) { (void)code; for(;;){} }

