//! Userspace global allocator using the `brk` syscall directly.
//!
//! This module provides a `#[global_allocator]` for hr_wasm in userspace mode.
//! It manages heap memory via the HR-OS `brk` syscall, implementing a
//! free-list allocator with block splitting and coalescing-free deallocation.
//!
//! # Design
//!
//! - **8-byte header** per allocation storing the usable block size.
//! - **16-byte minimum block** size (header + at least 8 bytes of payload).
//! - **Free-list** with first-fit search and block splitting.
//! - **Heap growth** via `brk` in 64 KiB increments.
//! - **Alignment** handled by over-allocating and adjusting the returned pointer,
//!   storing the original block pointer just before the aligned payload.

use core::{
    alloc::{GlobalAlloc, Layout},
    arch::asm,
    ptr,
    sync::atomic::{AtomicUsize, Ordering},
};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Syscall number for `brk` (HR-OS microkernel on `target_os = "none"`, Linux ABI on Linux).
#[cfg(not(target_os = "linux"))]
const SYS_BRK: usize = libhr_common::syscall::SYS_BRK as usize;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const SYS_BRK: usize = 12;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const SYS_BRK: usize = 214;

/// Size of the block header in bytes.
const HEADER_SIZE: usize = 8;

/// Minimum block size: header (8) + minimum payload (8) = 16 bytes.
const MIN_BLOCK_SIZE: usize = 16;

/// Heap growth increment (64 KiB).
const HEAP_GROW_INCREMENT: usize = 64 * 1024;

/// Default alignment guaranteed by this allocator.
const DEFAULT_ALIGN: usize = 8;

// ---------------------------------------------------------------------------
// Global mutable state (single-threaded WASM userspace)
// ---------------------------------------------------------------------------

/// Head of the free-list. Each free block stores a pointer to the next free
/// block in the first 8 bytes of its payload region.
static mut FREE_LIST: *mut FreeBlock = ptr::null_mut();

/// Current program break (top of the heap).
static mut CURRENT_BRK: usize = 0;

/// Tracks total bytes currently allocated (payload bytes, not including headers).
static HEAP_USED: AtomicUsize = AtomicUsize::new(0);

// ---------------------------------------------------------------------------
// Block structures
// ---------------------------------------------------------------------------

/// Header stored immediately before every allocated block.
/// `size` is the usable payload size (not including the header itself).
#[repr(C)]
struct BlockHeader {
    size: usize,
}

/// A free block in the free-list. Overlaid on the payload region of a free block.
#[repr(C)]
struct FreeBlock {
    /// Total size of this free block (header + payload).
    total_size: usize,
    /// Pointer to the next free block, or null.
    next: *mut FreeBlock,
}

// ---------------------------------------------------------------------------
// brk syscall wrapper
// ---------------------------------------------------------------------------

/// Invoke the `brk` syscall.
///
/// - `addr == 0`: queries the current program break.
/// - `addr != 0`: requests the kernel to set the program break to `addr`.
///
/// Returns the resulting program break on success, or the unchanged break on
/// failure (the kernel never returns an error code for brk; it simply does not
/// move the break if the request is invalid).
#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sys_brk(addr: usize) -> usize {
    let result: usize;
    asm!(
        "syscall",
        in("rax") SYS_BRK,
        in("rdi") addr,
        lateout("rax") result,
        // syscall clobbers rcx and r11
        out("rcx") _,
        out("r11") _,
        options(nostack, preserves_flags),
    );
    result
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sys_brk(addr: usize) -> usize {
    let result: usize;
    asm!(
        "svc #0",
        in("x8") SYS_BRK,
        inlateout("x0") addr => result,
        options(nostack, preserves_flags),
    );
    result
}

// ---------------------------------------------------------------------------
// Heap helpers
// ---------------------------------------------------------------------------

/// Initialise `CURRENT_BRK` if it hasn't been set yet.
unsafe fn ensure_brk_initialised() {
    if CURRENT_BRK == 0 {
        CURRENT_BRK = sys_brk(0);
    }
}

/// Grow the heap by at least `min_bytes`, in multiples of `HEAP_GROW_INCREMENT`.
/// Returns the start address of the newly allocated region and its actual size.
unsafe fn grow_heap(min_bytes: usize) -> Option<(usize, usize)> {
    ensure_brk_initialised();

    // Round up to the next multiple of HEAP_GROW_INCREMENT without overflow.
    let grow = checked_align_up(min_bytes, HEAP_GROW_INCREMENT)?;
    let old_brk = CURRENT_BRK;
    let new_brk = old_brk.checked_add(grow)?;
    let result = sys_brk(new_brk);

    if result < new_brk {
        // The kernel refused to grow (or didn't grow enough).
        return None;
    }

    CURRENT_BRK = result;
    Some((old_brk, result - old_brk))
}

// ---------------------------------------------------------------------------
// Free-list helpers
// ---------------------------------------------------------------------------

/// Align `value` up to the next multiple of `align`, returning `None` on overflow.
/// `align` must be a power of two.
#[inline(always)]
const fn checked_align_up(value: usize, align: usize) -> Option<usize> {
    if !align.is_power_of_two() {
        return None;
    }
    match value.checked_add(align - 1) {
        Some(v) => Some(v & !(align - 1)),
        None => None,
    }
}

/// Search the free-list for a block with at least `needed_total` bytes
/// (header + payload). Returns a pointer to the block and removes it from
/// the list. If the block is significantly larger, it is split.
unsafe fn find_free_block(needed_total: usize) -> *mut u8 {
    let mut prev: *mut *mut FreeBlock = &raw mut FREE_LIST;
    let mut current = FREE_LIST;

    while !current.is_null() {
        let block = &mut *current;

        if block.total_size >= needed_total {
            let remainder = block.total_size - needed_total;

            if remainder >= MIN_BLOCK_SIZE {
                // Split: carve out `needed_total` from the front, leave the
                // remainder as a smaller free block.
                let Some(new_free_addr) = (current as usize).checked_add(needed_total) else {
                    return ptr::null_mut();
                };
                let new_free = new_free_addr as *mut FreeBlock;
                (*new_free).total_size = remainder;
                (*new_free).next = block.next;
                *prev = new_free;

                // Write the header for the allocated block.
                let header = current as *mut BlockHeader;
                (*header).size = needed_total - HEADER_SIZE;

                return (current as usize + HEADER_SIZE) as *mut u8;
            } else {
                // Use the entire block (no split).
                *prev = block.next;

                let header = current as *mut BlockHeader;
                (*header).size = block.total_size - HEADER_SIZE;

                return (current as usize + HEADER_SIZE) as *mut u8;
            }
        }

        prev = &raw mut (*current).next;
        current = block.next;
    }

    ptr::null_mut()
}

/// Add a region back to the free-list, rejecting null, undersized, or duplicate
/// free-list blocks so double-frees can never construct a self-loop cycle.
unsafe fn add_to_free_list(addr: usize, total_size: usize) -> bool {
    let block = addr as *mut FreeBlock;
    if block.is_null() || total_size < MIN_BLOCK_SIZE {
        return false;
    }
    let mut existing = FREE_LIST;
    while !existing.is_null() {
        if existing == block {
            return false;
        }
        existing = (*existing).next;
    }
    (*block).total_size = total_size;
    (*block).next = FREE_LIST;
    FREE_LIST = block;
    true
}

// ---------------------------------------------------------------------------
// GlobalAlloc implementation
// ---------------------------------------------------------------------------

/// Userspace allocator backed by the Linux `brk` syscall.
///
/// This is intended for single-threaded hr_wasm userspace programs. The
/// allocator maintains a simple free-list of variable-sized blocks and grows
/// the heap in 64 KiB increments as needed.
pub struct UserAlloc;

unsafe impl GlobalAlloc for UserAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        let align = layout.align();
        if !align.is_power_of_two() {
            return ptr::null_mut();
        }

        if align <= DEFAULT_ALIGN {
            // Fast path: no extra alignment work needed.
            let Some(raw_total) = HEADER_SIZE.checked_add(size) else {
                return ptr::null_mut();
            };
            let Some(aligned_total) = checked_align_up(raw_total, DEFAULT_ALIGN) else {
                return ptr::null_mut();
            };
            let needed_total = aligned_total.max(MIN_BLOCK_SIZE);

            // Try the free-list first.
            let ptr = find_free_block(needed_total);
            if !ptr.is_null() {
                HEAP_USED.fetch_add(size, Ordering::Relaxed);
                return ptr;
            }

            // Grow the heap.
            let Some((region_start, region_size)) = grow_heap(needed_total) else {
                return ptr::null_mut();
            };

            // Use the front of the new region for this allocation.
            let header = region_start as *mut BlockHeader;
            (*header).size = needed_total - HEADER_SIZE;
            let result = (region_start + HEADER_SIZE) as *mut u8;

            // Put any leftover into the free-list.
            let leftover = region_size - needed_total;
            if leftover >= MIN_BLOCK_SIZE {
                let _inserted = add_to_free_list(region_start + needed_total, leftover);
            }

            HEAP_USED.fetch_add(size, Ordering::Relaxed);
            result
        } else {
            let Some(over_alloc) = HEADER_SIZE
                .checked_add(align - 1)
                .and_then(|v| v.checked_add(core::mem::size_of::<usize>()))
                .and_then(|v| v.checked_add(size))
            else {
                return ptr::null_mut();
            };
            let Some(aligned_total) = checked_align_up(over_alloc, DEFAULT_ALIGN) else {
                return ptr::null_mut();
            };
            let needed_total = aligned_total.max(MIN_BLOCK_SIZE);

            let raw = find_free_block(needed_total);
            let raw = if raw.is_null() {
                let Some((region_start, region_size)) = grow_heap(needed_total) else {
                    return ptr::null_mut();
                };
                let header = region_start as *mut BlockHeader;
                (*header).size = needed_total - HEADER_SIZE;

                let leftover = region_size - needed_total;
                if leftover >= MIN_BLOCK_SIZE {
                    let _inserted = add_to_free_list(region_start + needed_total, leftover);
                }

                (region_start + HEADER_SIZE) as *mut u8
            } else {
                raw
            };

            let raw_addr = raw as usize;
            let back_ptr_space = core::mem::size_of::<usize>();
            let Some(earliest) = raw_addr.checked_add(back_ptr_space) else {
                return ptr::null_mut();
            };
            let Some(aligned_addr) = checked_align_up(earliest, align) else {
                return ptr::null_mut();
            };

            let back_ptr_loc = (aligned_addr - back_ptr_space) as *mut usize;
            *back_ptr_loc = raw_addr;

            HEAP_USED.fetch_add(size, Ordering::Relaxed);
            aligned_addr as *mut u8
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() {
            return;
        }

        let size = layout.size();
        let align = layout.align();

        let real_payload = if align <= DEFAULT_ALIGN {
            ptr as usize
        } else {
            let Some(back_addr) = (ptr as usize).checked_sub(core::mem::size_of::<usize>()) else {
                return;
            };
            let raw_payload = *(back_addr as *const usize);
            let max_delta = match align.checked_add(core::mem::size_of::<usize>()) {
                Some(d) => d,
                None => return,
            };
            if raw_payload == 0
                || raw_payload > back_addr
                || (ptr as usize) - raw_payload > max_delta
            {
                return;
            }
            raw_payload
        };

        let Some(header_addr) = real_payload.checked_sub(HEADER_SIZE) else {
            return;
        };
        let header = header_addr as *const BlockHeader;
        let Some(block_total) = (*header).size.checked_add(HEADER_SIZE) else {
            return;
        };

        if add_to_free_list(header_addr, block_total) {
            let cur = HEAP_USED.load(Ordering::Relaxed);
            HEAP_USED.store(cur.saturating_sub(size), Ordering::Relaxed);
        }
    }
}

// ---------------------------------------------------------------------------
// Global allocator instance
// ---------------------------------------------------------------------------

#[cfg(all(feature = "userspace", target_os = "none", not(test)))]
#[global_allocator]
static ALLOCATOR: UserAlloc = UserAlloc;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Returns the current number of bytes allocated via this allocator.
///
/// This tracks the sum of `layout.size()` values for all live allocations,
/// not including internal overhead (headers, alignment padding, free-list
/// fragmentation).
pub fn heap_used() -> usize {
    HEAP_USED.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_alloc_user_checked_overflow_and_duplicate_freelist_guard() {
        assert_eq!(checked_align_up(usize::MAX, 8), None);
        assert_eq!(checked_align_up(usize::MAX - 4, 8), None);
        assert_eq!(checked_align_up(17, 8), Some(24));

        // Near-isize::MAX layout whose `HEADER_SIZE + align + size` or `brk + grow` overflows:
        let huge_layout = Layout::from_size_align(isize::MAX as usize - 63, 64)
            .expect("isize::MAX - (align - 1) must be a valid 64-byte-aligned Layout");
        // Even if grow_heap runs or overflows, `alloc` must never wrap to a tiny non-null block:
        unsafe {
            CURRENT_BRK = usize::MAX - 32;
            let p = UserAlloc.alloc(huge_layout);
            assert!(p.is_null(), "overflowing allocation must return null_mut()");
            CURRENT_BRK = 0;
        }

        // Verify duplicate free-list insertion is rejected and never creates a self-loop cycle:
        let mut backing = [0usize; 16];
        let block_addr = backing.as_mut_ptr() as usize;
        unsafe {
            FREE_LIST = ptr::null_mut();
            assert!(add_to_free_list(block_addr, 64));
            assert!(
                !add_to_free_list(block_addr, 64),
                "duplicate pointer insertion must be rejected"
            );
            let head = FREE_LIST;
            assert!(!head.is_null());
            assert!(
                (*head).next.is_null(),
                "free-list head must not point back to itself"
            );
            let carved = find_free_block(16);
            assert!(!carved.is_null());
            FREE_LIST = ptr::null_mut();
        }
    }
}
