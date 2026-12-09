/* mem_intrinsics.c — Memory intrinsics for freestanding M68k environment
 *
 * The LLVM C runtime requires memcpy, memset, memmove, and memcmp.
 * In a freestanding environment (-ffreestanding -nostdlib), these are
 * not provided, so we implement them here.
 *
 * IMPORTANT: These functions use standard C types (unsigned long, etc.)
 * matching the GCC/Clang M68K ABI. Even though HR-Lang's LLVM codegen
 * declares them with i64 types in IR, LLVM's M68K backend optimizes
 * the i64 down to i32 in practice (since sizes always fit in 32 bits),
 * passing and returning values in d0 (32-bit). Using long long here
 * would break the ABI because Clang puts the low word in d1, but
 * LLVM reads d0 for optimized i64 values.
 *
 * WORKAROUND: Entire file compiled with optnone. The Clang M68K backend
 * has a codegen bug where instruction scheduling inserts data-movement
 * instructions (movel) between comparison (cmpib) and conditional
 * branch (bne/beq) instructions, clobbering the condition codes.
 * This causes infinite loops in strlen, and likely corrupts other
 * loop-based functions at -O1/-O2/-Os.
 */
#pragma clang optimize off

void *memcpy(void *dst, const void *src, unsigned long len)
{
    char *d = dst;
    const char *s = src;

    while (len > 0) {
        *d = *s;
        d++;
        s++;
        len--;
    }
    return dst;
}

void *memset(void *dst, int fill, unsigned long len)
{
    char *d = dst;

    while (len > 0) {
        *d = (char)fill;
        d++;
        len--;
    }
    return dst;
}

void *memmove(void *dst, const void *src, unsigned long len)
{
    char *d = dst;
    const char *s = src;

    if (d < s) {
        /* Forward copy — no overlap risk */
        while (len > 0) {
            *d = *s;
            d++;
            s++;
            len--;
        }
    } else if (d > s) {
        /* Backward copy — handles overlapping regions */
        d += len;
        s += len;
        while (len > 0) {
            d--;
            s--;
            *d = *s;
            len--;
        }
    }
    return dst;
}

int memcmp(const void *a, const void *b, unsigned long len)
{
    const unsigned char *pa = a;
    const unsigned char *pb = b;

    while (len > 0) {
        if (*pa < *pb) {
            return -1;
        }
        if (*pa > *pb) {
            return 1;
        }
        pa++;
        pb++;
        len--;
    }
    return 0;
}

/* abort() — loop forever in freestanding Mega Drive environment. */
void abort(void)
{
    for (;;) {}
}

/* strlen() — returns the length of a NUL-terminated string.
 *
 * WORKAROUND: Clang's M68K backend at -O2 generates a buggy strlen
 * loop where `movel %d0,%d1` between `cmpib` and `bne` clobbers the
 * Z flag from the comparison, causing an infinite loop.
 *
 * We use a simple byte-by-byte implementation with explicit comparison
 * that doesn't trigger the buggy optimization pattern.
 */
unsigned long __attribute__((optnone)) strlen(const char *s)
{
    unsigned long len = 0;
    while (s[len] != '\0') {
        len++;
    }
    return len;
}

/* strcmp() — needed for string comparisons. */
int strcmp(const char *a, const char *b)
{
    while (*a && (*a == *b)) {
        a++;
        b++;
    }
    return (unsigned char)*a - (unsigned char)*b;
}

/* malloc, realloc, free are provided by alloc.S (assembly)
 * to avoid LLVM M68K R_68K_PC16 relocation issues with .data/.bss */

/* ================================================================
 * Compiler-rt integer arithmetic helpers for M68000.
 *
 * The plain 68000 has 16-bit multiply (MULU/MULS) and 32÷16→16 DIVU.
 * LLVM needs 32-bit routines for generic code.
 * ================================================================ */

static unsigned long mulu16(unsigned short x, unsigned short y)
{
    unsigned long acc = (unsigned long)x;
    __asm__ volatile (
        "mulu %1, %0"
        : "+d" (acc)
        : "d" (y)
    );
    return acc;
}

unsigned long __mulsi3(unsigned long a, unsigned long b)
{
    unsigned short a_lo = (unsigned short)a;
    unsigned short a_hi = (unsigned short)(a >> 16);
    unsigned short b_lo = (unsigned short)b;
    unsigned short b_hi = (unsigned short)(b >> 16);

    unsigned long result = mulu16(a_lo, b_lo);
    result += mulu16(a_lo, b_hi) << 16;
    result += mulu16(a_hi, b_lo) << 16;
    return result;
}

unsigned long __udivsi3(unsigned long a, unsigned long b)
{
    /* Use M68000 hardware DIVU only when divisor fits in 16 bits AND
     * quotient is guaranteed <= 0xFFFF ((a >> 16) < b); otherwise DIVU
     * sets V=1 and leaves the destination operand unmodified. */
    if (b == 0) return 0;

    if (b <= 0xFFFFUL && (a >> 16) < b) {
        __asm__ volatile (
            "divu %1, %0"
            : "+d" (a)     /* in/out: d register */
            : "d" ((unsigned short)b)
        );
        /* After DIVU: low 16 bits = quotient, high 16 bits = remainder */
        return a & 0xFFFFUL;
    }

    /* Full 32-bit binary shift-subtract division for quotients > 0xFFFF or b > 0xFFFF */
    unsigned long q = 0;
    unsigned long r = 0;
    int i;
    for (i = 31; i >= 0; i--) {
        r = (r << 1) | ((a >> i) & 1UL);
        if (r >= b) {
            r -= b;
            q |= (1UL << i);
        }
    }
    return q;
}

unsigned long __umodsi3(unsigned long a, unsigned long b)
{
    if (b == 0) return 0;

    if (b <= 0xFFFFUL && (a >> 16) < b) {
        __asm__ volatile (
            "divu %1, %0"
            : "+d" (a)
            : "d" ((unsigned short)b)
        );
        /* After DIVU: high 16 bits = remainder */
        return (a >> 16) & 0xFFFFUL;
    }

    unsigned long r = 0;
    int i;
    for (i = 31; i >= 0; i--) {
        r = (r << 1) | ((a >> i) & 1UL);
        if (r >= b) {
            r -= b;
        }
    }
    return r;
}

long __divsi3(long a, long b)
{
    int neg = 0;
    if (a < 0) { a = -a; neg = !neg; }
    if (b < 0) { b = -b; neg = !neg; }
    long q = (long)__udivsi3((unsigned long)a, (unsigned long)b);
    return neg ? -q : q;
}

long __modsi3(long a, long b)
{
    return a - __divsi3(a, b) * b;
}

/* ================================================================
 * 64-bit arithmetic helpers for M68000.
 *
 * LLVM generates i64 operations (HR-Lang uses i64 for all integers).
 * The M68000 is a 32-bit CPU, so LLVM splits 64-bit ops into pairs
 * of 32-bit ops but still needs these intrinsics for multiply/divide.
 * ================================================================ */

typedef union {
    unsigned long long u64;
    long long s64;
    struct {
        unsigned long hi;
        unsigned long lo;
    } w;
} M68kU64;

static unsigned long long pack_u64(unsigned long hi, unsigned long lo)
{
    M68kU64 v;
    v.w.hi = hi;
    v.w.lo = lo;
    return v.u64;
}

static void udivmod64_parts(
    unsigned long long a,
    unsigned long long b,
    unsigned long long *quot_out,
    unsigned long long *rem_out
)
{
    if (b == 0ULL) {
        if (quot_out) *quot_out = 0ULL;
        if (rem_out) *rem_out = 0ULL;
        return;
    }
    M68kU64 va;
    M68kU64 vb;
    va.u64 = a;
    vb.u64 = b;

    unsigned long a_hi = va.w.hi;
    unsigned long a_lo = va.w.lo;
    unsigned long b_hi = vb.w.hi;
    unsigned long b_lo = vb.w.lo;

    unsigned long q_hi = 0UL;
    unsigned long q_lo = 0UL;
    unsigned long r_hi = 0UL;
    unsigned long r_lo = 0UL;
    int step;

    for (step = 0; step < 64; step++) {
        unsigned long msb_a = (a_hi >> 31) & 1UL;
        a_hi = (a_hi << 1) | ((a_lo >> 31) & 1UL);
        a_lo = a_lo << 1;

        r_hi = (r_hi << 1) | ((r_lo >> 31) & 1UL);
        r_lo = (r_lo << 1) | msb_a;

        q_hi = (q_hi << 1) | ((q_lo >> 31) & 1UL);
        q_lo = q_lo << 1;

        if (r_hi > b_hi || (r_hi == b_hi && r_lo >= b_lo)) {
            unsigned long borrow = (r_lo < b_lo) ? 1UL : 0UL;
            r_lo -= b_lo;
            r_hi = r_hi - b_hi - borrow;
            q_lo |= 1UL;
        }
    }

    if (quot_out) {
        *quot_out = pack_u64(q_hi, q_lo);
    }
    if (rem_out) {
        *rem_out = pack_u64(r_hi, r_lo);
    }
}

long long __muldi3(long long a, long long b)
{
    M68kU64 va;
    M68kU64 vb;
    va.s64 = a;
    vb.s64 = b;

    unsigned long ua_lo = va.w.lo;
    unsigned long ua_hi = va.w.hi;
    unsigned long ub_lo = vb.w.lo;
    unsigned long ub_hi = vb.w.hi;

    unsigned short a0 = (unsigned short)ua_lo;
    unsigned short a1 = (unsigned short)(ua_lo >> 16);
    unsigned short b0 = (unsigned short)ub_lo;
    unsigned short b1 = (unsigned short)(ub_lo >> 16);

    unsigned long p00 = mulu16(a0, b0);
    unsigned long p01 = mulu16(a0, b1);
    unsigned long p10 = mulu16(a1, b0);
    unsigned long p11 = mulu16(a1, b1);

    unsigned long mid = (p00 >> 16) + (p01 & 0xFFFFUL) + (p10 & 0xFFFFUL);
    unsigned long res_lo = (p00 & 0xFFFFUL) | (mid << 16);
    unsigned long res_hi = p11 + (p01 >> 16) + (p10 >> 16) + (mid >> 16);
    res_hi += __mulsi3(ua_lo, ub_hi) + __mulsi3(ua_hi, ub_lo);

    M68kU64 out;
    out.w.hi = res_hi;
    out.w.lo = res_lo;
    return out.s64;
}

unsigned long long __udivdi3(unsigned long long a, unsigned long long b)
{
    unsigned long long q = 0ULL;
    udivmod64_parts(a, b, &q, (unsigned long long *)0);
    return q;
}

unsigned long long __umoddi3(unsigned long long a, unsigned long long b)
{
    unsigned long long r = 0ULL;
    udivmod64_parts(a, b, (unsigned long long *)0, &r);
    return r;
}

long long __divdi3(long long a, long long b)
{
    int neg = 0;
    unsigned long long ua, ub;
    if (a < 0) { ua = (unsigned long long)(-(a + 1)) + 1; neg = !neg; }
    else { ua = (unsigned long long)a; }
    if (b < 0) { ub = (unsigned long long)(-(b + 1)) + 1; neg = !neg; }
    else { ub = (unsigned long long)b; }
    long long q = (long long)__udivdi3(ua, ub);
    return neg ? -q : q;
}

long long __moddi3(long long a, long long b)
{
    int neg = (a < 0);
    unsigned long long ua = (a < 0) ? ((unsigned long long)(-(a + 1)) + 1ULL) : (unsigned long long)a;
    unsigned long long ub = (b < 0) ? ((unsigned long long)(-(b + 1)) + 1ULL) : (unsigned long long)b;
    long long r = (long long)__umoddi3(ua, ub);
    return neg ? -r : r;
}

/* 64-bit shifts (big-endian M68000 word layout, zero recursive 64-bit shifts) */
unsigned long long __lshrdi3(unsigned long long a, int b)
{
    if (b <= 0) return a;
    if (b >= 64) return 0ULL;
    M68kU64 v;
    v.u64 = a;
    if (b >= 32) {
        return pack_u64(0UL, v.w.hi >> (b - 32));
    }
    return pack_u64(v.w.hi >> b, (v.w.lo >> b) | (v.w.hi << (32 - b)));
}

long long __ashrdi3(long long a, int b)
{
    if (b <= 0) return a;
    M68kU64 v;
    v.s64 = a;
    long shi = (long)v.w.hi;
    if (b >= 64) {
        unsigned long sign_fill = (shi < 0) ? 0xFFFFFFFFUL : 0UL;
        M68kU64 out;
        out.w.hi = sign_fill;
        out.w.lo = sign_fill;
        return out.s64;
    }
    if (b >= 32) {
        unsigned long sign_fill = (shi < 0) ? 0xFFFFFFFFUL : 0UL;
        unsigned long lo = (unsigned long)(shi >> (b - 32));
        M68kU64 out;
        out.w.hi = sign_fill;
        out.w.lo = lo;
        return out.s64;
    }
    M68kU64 out;
    out.w.hi = (unsigned long)(shi >> b);
    out.w.lo = (v.w.lo >> b) | (v.w.hi << (32 - b));
    return out.s64;
}

unsigned long long __ashldi3(unsigned long long a, int b)
{
    if (b <= 0) return a;
    if (b >= 64) return 0ULL;
    M68kU64 v;
    v.u64 = a;
    if (b >= 32) {
        return pack_u64(v.w.lo << (b - 32), 0UL);
    }
    return pack_u64((v.w.hi << b) | (v.w.lo >> (32 - b)), v.w.lo << b);
}
