//! Virtual Memory Object (VMO) & Zero-Copy Leasing Protocol (MK-06 & M2).

/// Physical base address of the kernel VMO descriptor table (`MEM_VMO_TABLE`).
pub const MEM_VMO_TABLE: usize = 10_750_000;
/// Size in bytes of each entry in `MEM_VMO_TABLE`.
pub const VMO_ENTRY_SIZE: usize = 32;
/// Maximum concurrent VMO descriptors supported by the kernel.
pub const MAX_VMOS: usize = 256;
/// Physical address of the active VMO counter (`u32`).
pub const MEM_VMO_COUNT: usize = 10_758_208;

/// Physical base address of the per-process VMO mapping table.
pub const MEM_VMO_MAP_TABLE: usize = 10_760_000;
/// Size in bytes of each [`VmoMapEntry`].
pub const VMO_MAP_ENTRY_SIZE: usize = 16;
/// Maximum number of VMO-to-process mappings tracked simultaneously.
pub const MAX_VMO_MAP_ENTRIES: usize = 1_024;
/// Total size in bytes of `MEM_VMO_MAP_TABLE` (`16,384` bytes).
pub const VMO_MAP_TABLE_SIZE: usize = MAX_VMO_MAP_ENTRIES * VMO_MAP_ENTRY_SIZE;

/// Physical base address of `MEM_VMO_LOAN_TABLE` at 4 KiB-aligned `0x00A4_7000` (`10,776,576`),
/// strictly above `MEM_VMO_MAP_TABLE + VMO_MAP_TABLE_SIZE` (`10,776,384`).
pub const MEM_VMO_LOAN_TABLE: usize = 10_776_576;
/// Maximum active zero-copy VMO lease records.
pub const MAX_VMO_LOANS: usize = 256;
/// Size in bytes of each [`VmoLeaseRecord`].
pub const VMO_LOAN_ENTRY_SIZE: usize = 48;
/// Total size in bytes of `MEM_VMO_LOAN_TABLE` (`12,288` bytes).
pub const VMO_LOAN_TABLE_SIZE: usize = MAX_VMO_LOANS * VMO_LOAN_ENTRY_SIZE;

/// Physical address of the active VMO loan counter (`u32`).
pub const MEM_VMO_LOAN_COUNT: usize = 10_788_864;
/// Physical address of the monotonic next VMO loan ID generator (`u32`).
pub const MEM_NEXT_LOAN_ID: usize = 10_788_868;

/// Virtual base for zero-copy VMO loan windows (`0x5000_0000 .. 0x6000_0000`, 256 MiB across
/// 128 active loan slots), strictly disjoint from `[0x3000_0000..0x4000_0000)` standalone user
/// code/stack/brk, `[0x4F00_0000..0x4F80_0000)` framebuffers, and `[0x6000_0000..0x7000_0000)`
/// `servo_user` / loader / Wasm arena.
pub const VMO_LOAN_VADDR_BASE: usize = 0x5000_0000;
/// Virtual address stride per VMO loan slot (`2 MiB`).
pub const VMO_LOAN_STRIDE: usize = 2 * 1024 * 1024;
/// Total number of 2 MiB virtual loan slots (`128`).
pub const VMO_LOAN_VADDR_SLOTS: usize = 128;
/// Exclusive upper bound of the VMO loan virtual address aperture (`0x6000_0000`).
pub const VMO_LOAN_VADDR_END: usize = VMO_LOAN_VADDR_BASE + VMO_LOAN_VADDR_SLOTS * VMO_LOAN_STRIDE;

const MMAP_RESERVED_ARENA_START: usize = 0x6000_0000;
const MMAP_RESERVED_ARENA_END: usize = 0x7000_0000;

const _: () = {
    assert!(VMO_MAP_TABLE_SIZE == 16_384);
    assert!(MEM_VMO_TABLE + MAX_VMOS * VMO_ENTRY_SIZE <= MEM_VMO_COUNT);
    assert!(MEM_VMO_COUNT + 4 <= MEM_VMO_MAP_TABLE);
    assert!(MEM_VMO_MAP_TABLE + VMO_MAP_TABLE_SIZE <= MEM_VMO_LOAN_TABLE);
    assert!(MEM_VMO_LOAN_TABLE.is_multiple_of(64));
    assert!(MEM_VMO_LOAN_TABLE + VMO_LOAN_TABLE_SIZE <= MEM_VMO_LOAN_COUNT);
    assert!(MEM_VMO_LOAN_COUNT + 4 <= MEM_NEXT_LOAN_ID);
    assert!(MEM_NEXT_LOAN_ID + 4 <= crate::kernel_layout::MEM_IPC_QUEUE);
    assert!(
        VMO_LOAN_VADDR_END <= MMAP_RESERVED_ARENA_START
            || VMO_LOAN_VADDR_BASE >= MMAP_RESERVED_ARENA_END
    );
    assert!(VMO_LOAN_VADDR_END <= 0x6000_0000);
};

/// VMO permission flag: readable mapping.
pub const VMO_FLAG_READ: u32 = 1;
/// VMO permission flag: writable mapping.
pub const VMO_FLAG_WRITABLE: u32 = 2;
/// VMO attribute flag: shared across multiple mappings.
pub const VMO_FLAG_SHARED: u32 = 4;
/// VMO attribute flag: backing physical frames are DMA-pinned.
pub const VMO_FLAG_PINNED: u32 = 8;
/// VMO attribute flag: currently loaned out to a peer process.
pub const VMO_FLAG_LOANED: u32 = 16;

/// IPC message type for granting access to a VMO.
pub const MSG_TYPE_VMO_GRANT: u32 = 4;
/// IPC message type for transferring VMO ownership.
pub const MSG_TYPE_VMO_TRANSFER: u32 = 5;
/// IPC message type for initiating a zero-copy VMO loan.
pub const MSG_TYPE_VMO_LOAN: u32 = 6;
/// IPC message type for reclaiming an active VMO loan.
pub const MSG_TYPE_VMO_RECLAIM: u32 = 7;

/// Describes a lease record in `MEM_VMO_LOAN_TABLE`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VmoLeaseRecord {
    /// Unique monotonic lease identifier.
    pub loan_id: u32,
    /// Identifier of the loaned VMO.
    pub vmo_id: u32,
    /// Process ID that originated the loan.
    pub sender_pid: u32,
    /// Process ID currently holding the loaned mapping.
    pub receiver_pid: u32,
    /// Virtual address of the mapping in the sender's address space.
    pub sender_vaddr: u64,
    /// Virtual address of the loaned window in the receiver's address space.
    pub receiver_vaddr: u64,
    /// Granted permission bits (`VMO_FLAG_*`).
    pub perms: u32,
    /// Lease lifecycle state (`0` inactive, `1` active).
    pub state: u32,
    /// Saved sender PTE/VMA flags restored upon reclaim.
    pub sender_map_flags: u32,
    /// Reserved alignment padding.
    pub reserved: u32,
}

/// Describes a process mapping entry in `MEM_VMO_MAP_TABLE`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VmoMapEntry {
    /// Base virtual address where the VMO is mapped.
    pub target_vaddr: u64,
    /// Effective mapping permission flags.
    pub map_flags: u32,
    /// Owning process identifier.
    pub target_pid: u32,
}
