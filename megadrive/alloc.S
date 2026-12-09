/* alloc.S — Bump allocator for Mega Drive in M68K assembly
 *
 * Uses linker-defined `_heap_start` (placed after `.bss` in `megadrive.x`)
 * and `_stack_bottom` (`_stack_top - 0x4000`, 16 KiB stack) with weak
 * standalone fallbacks (`0x00FF0000` / `0x00FFC000`) for minimal test linkers.
 *
 * Heap layout (64KB RAM at 0xFF0000..0xFFFFFF):
 *   heap_ptr:   _heap_start                  (4 bytes: current heap cursor)
 *   usable:     (_heap_start + 4).._stack_bottom - 1 (heap data)
 *   stack:      _stack_bottom..0xFFFFFF      (16 KiB stack)
 */

    .weak   _heap_start
    .weak   _stack_bottom

    .set FALLBACK_HEAP_START, 0x00FF0000  /* fallback when test linker omits _heap_start */
    .set FALLBACK_HEAP_END,   0x00FFC000  /* fallback 16 KiB stack floor */

    .global _hr_heap_init
    .global hr_heap_init
    .type   _hr_heap_init, @function
_hr_heap_init:
hr_heap_init:
    move.l  #_heap_start, %d0
    cmp.l   #0, %d0
    bne     .Linit_have_start
    move.l  #FALLBACK_HEAP_START, %d0
.Linit_have_start:
    move.l  %d0, %a0
    lea     4(%a0), %a1
    move.l  %a1, (%a0)
    rts

/* ------------------------------------------------------------------
 * void *malloc(unsigned long size)
 *
 * LLVM's M68K backend optimizes i64 args to i32 when the high bits
 * are known zero, so the size ends up as 4 bytes at 4(%sp).
 * This matches the standard C unsigned long calling convention.
 *
 * Args:  4(%sp) = size (32-bit)
 * Returns: %d0/%a0 = pointer or 0 (NULL)
 * ------------------------------------------------------------------ */

    .global malloc
    .type   malloc, @function
malloc:
    movem.l %d2-%d3, -(%sp)       /* preserve M68K ABI callee-saved d2-d3 */
    move.l  12(%sp), %d1          /* d1 = size (4 + 8 bytes saved regs) */
    move.l  #_heap_start, %d2
    cmp.l   #0, %d2
    bne     .Lmalloc_have_start
    move.l  #FALLBACK_HEAP_START, %d2
.Lmalloc_have_start:
    move.l  %d2, %a0              /* a0 -> heap_ptr in RAM (_heap_start) */
    lea     4(%a0), %a1           /* a1 = _heap_start + 4 (first usable byte) */
    move.l  (%a0), %d0            /* d0 = current cursor */

    /* Initialize on first call (uninitialized/zeroed cursor < heap_data_start) */
    cmp.l   %a1, %d0              /* cursor < heap_data_start? (unsigned) */
    bhs     .Lmalloc_aligned
    move.l  %a1, %d0              /* initialize to heap_data_start */

.Lmalloc_aligned:
    /* Align to 4-byte boundary: (cursor + 3) & ~3 */
    move.l  %d0, %d2
    move.l  #3, %d3               /* can't addq.l #3,%d2 with data reg (reusing) */
    add.l   %d3, %d2
    bcs     .Lmalloc_oom
    move.l  #0xFFFFFFFC, %d3
    and.l   %d3, %d2              /* d2 = aligned cursor */

    /* new_cursor = aligned + size */
    move.l  %d2, %d0              /* d0 = result (aligned start) */
    add.l   %d1, %d2              /* d2 = new cursor after alloc */
    bcs     .Lmalloc_oom          /* reject unsigned 32-bit wraparound */

    /* Check overflow: if new_cursor <= _stack_bottom (unsigned), succeed */
    move.l  #_stack_bottom, %d3
    cmp.l   #0, %d3
    bne     .Lmalloc_have_end
    move.l  #FALLBACK_HEAP_END, %d3
.Lmalloc_have_end:
    move.l  %d3, %a1
    cmp.l   %a1, %d2
    bls     .Lmalloc_ok
.Lmalloc_oom:
    move.l  #0, %d0               /* out of memory */
    move.l  %d0, %a0              /* M68K ABI: pointer returns in %a0 too */
    movem.l (%sp)+, %d2-%d3
    rts

.Lmalloc_ok:
    move.l  %d2, (%a0)            /* store new cursor */
    move.l  %d0, %a0              /* M68K ABI: pointer returns in %a0 too */
    movem.l (%sp)+, %d2-%d3
    rts

/* ------------------------------------------------------------------
 * void *realloc(void *ptr, unsigned long new_size)
 *
 * Simple: allocate new block and copy. No old-size tracking.
 * ------------------------------------------------------------------ */

    .global realloc
    .type   realloc, @function
realloc:
    movem.l %d2-%d3/%a2, -(%sp)   /* preserve M68K ABI callee-saved regs (12 bytes) */
    /* Save arguments */
    move.l  16(%sp), %a2          /* a2 = old ptr */
    move.l  20(%sp), %d1          /* d1 = new_size */

    /* Allocate new block */
    move.l  %d1, -(%sp)           /* push size */
    jsr     malloc
    lea     4(%sp), %sp           /* pop */

    /* If malloc returned NULL or old ptr was NULL, done */
    move.l  %d0, %d2              /* save new ptr */
    cmp.l   #0, %d0
    beq     .Lrealloc_done
    cmp.l   #0, %a2
    beq     .Lrealloc_done

    /* Clamp copy length to min(new_size, _stack_bottom - (unsigned long)old_ptr) */
    move.l  #_stack_bottom, %d0
    cmp.l   #0, %d0
    bne     .Lrealloc_have_end
    move.l  #FALLBACK_HEAP_END, %d0
.Lrealloc_have_end:
    move.l  %a2, %d3              /* d3 = (unsigned long)old_ptr */
    sub.l   %d3, %d0              /* d0 = heap_end - old_ptr (C=1 if >, Z=1 if ==) */
    bls     .Lrealloc_done        /* unsigned old_ptr >= heap_end: nothing to copy */
    move.l  20(%sp), %d1          /* d1 = new_size */
    cmp.l   %d0, %d1              /* unsigned compare new_size vs avail */
    bls     .Lrealloc_len_ok      /* keep new_size when new_size <= avail */
    move.l  %d0, %d1              /* clamp copy length to avail */
.Lrealloc_len_ok:
    move.l  %d2, %a0              /* a0 = dest (new) */
    move.l  %a2, %a1              /* a1 = src (old) */
.Lrealloc_copy:
    cmp.l   #0, %d1
    beq     .Lrealloc_done
    move.b  (%a1)+, (%a0)+
    move.l  %d1, %d0
    move.l  #1, %d3
    sub.l   %d3, %d0
    move.l  %d0, %d1
    bra     .Lrealloc_copy

.Lrealloc_done:
    move.l  %d2, %d0              /* return new ptr */
    move.l  %d0, %a0              /* M68K ABI: pointer returns in %a0 too */
    movem.l (%sp)+, %d2-%d3/%a2
    rts

/* ------------------------------------------------------------------
 * void free(void *ptr)
 *
 * Bump allocator — free is a no-op.
 * ------------------------------------------------------------------ */

    .global free
    .type   free, @function
free:
    rts
