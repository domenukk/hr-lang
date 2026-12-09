//! Lockless `io_uring` Definitions and Structures (MK-09 & M2).

/// SQE opcode: no-op completion probe.
pub const IORING_OP_NOP: u32 = 0;
/// SQE opcode: asynchronous descriptor read.
pub const IORING_OP_READ: u32 = 1;
/// SQE opcode: asynchronous descriptor write.
pub const IORING_OP_WRITE: u32 = 2;
/// SQE opcode: asynchronous readiness poll.
pub const IORING_OP_POLL: u32 = 3;
/// SQE opcode: map a VMO into caller address space.
pub const IORING_OP_VMO_MAP: u32 = 4;
/// SQE opcode: zero-copy VMO loan to peer process.
pub const IORING_OP_VMO_LOAN: u32 = 5;
/// SQE opcode: reclaim a previously loaned VMO.
pub const IORING_OP_VMO_RECLAIM: u32 = 6;
/// SQE opcode: flush dirty file metadata and data blocks.
pub const IORING_OP_FSYNC: u32 = 7;
/// SQE opcode: asynchronous Ethernet/socket transmit.
pub const IORING_OP_NET_SEND: u32 = 8;
/// SQE opcode: asynchronous Ethernet/socket receive.
pub const IORING_OP_NET_RECV: u32 = 9;
/// SQE opcode: asynchronous block device read.
pub const IORING_OP_BLK_READ: u32 = 10;
/// SQE opcode: asynchronous block device write.
pub const IORING_OP_BLK_WRITE: u32 = 11;
/// SQE opcode: asynchronous hardware IRQ wait.
pub const IORING_OP_IRQ_WAIT: u32 = 12;
/// SQE opcode: compositor dirty-rect surface blit.
pub const IORING_OP_COMPOSITE_BLIT: u32 = 16;

/// CQE flag indicating a registered buffer ID was selected.
pub const IORING_CQE_F_BUFFER: u32 = 1;
/// CQE flag indicating additional multishot completions will follow.
pub const IORING_CQE_F_MORE: u32 = 2;

/// SQ ring flag signaling that the kernel SQPOLL thread requires a wakeup.
pub const IORING_SQ_NEED_WAKEUP: u32 = 1;
/// SQ ring flag signaling that completion queue entries overflowed.
pub const IORING_SQ_CQ_OVERFLOW: u32 = 2;

/// Setup flag enabling kernel-side busy I/O completion polling.
pub const IORING_SETUP_IOPOLL: u32 = 1;
/// Setup flag enabling background submission-queue polling.
pub const IORING_SETUP_SQPOLL: u32 = 2;
/// Setup flag enabling multi-producer single-consumer submission locking.
pub const IORING_SETUP_MPSC: u32 = 4;
/// Setup flag enabling IRQ completion coalescing.
pub const IORING_SETUP_COALESCE: u32 = 8;

/// Enter flag requesting the kernel to reap completion events.
pub const IORING_ENTER_GETEVENTS: u32 = 1;

/// `SYS_IORING_REGISTER` opcode registering fixed DMA/user buffers.
pub const IORING_REGISTER_BUFFERS: i64 = 0;
/// `SYS_IORING_REGISTER` opcode unregistering fixed buffers.
pub const IORING_UNREGISTER_BUFFERS: i64 = 1;
/// `SYS_IORING_REGISTER` opcode binding an IRQ line to the completion ring.
pub const IORING_REGISTER_IRQ: i64 = 2;

/// Submission Queue Entry (64 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IoUringSqe {
    /// Operation code (`IORING_OP_*`).
    pub opcode: u32,
    /// Per-SQE submission flags.
    pub flags: u32,
    /// Target file descriptor, port ID, or VMO handle.
    pub fd: u32,
    /// Pre-registered buffer index when applicable.
    pub buf_id: u32,
    /// User-space buffer or target virtual address.
    pub addr: u64,
    /// Transfer byte length or count.
    pub len: u64,
    /// File/block byte or LBA offset.
    pub offset: u64,
    /// Opaque caller tag echoed verbatim into [`IoUringCqe::user_data`].
    pub user_data: u64,
    /// Reserved padding to maintain 64-byte cache-line alignment.
    pub _pad: [u64; 2],
}

/// Completion Queue Entry (32 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IoUringCqe {
    /// Caller tag copied from the completed [`IoUringSqe::user_data`].
    pub user_data: u64,
    /// Signed result byte count or negative POSIX errno.
    pub res_val: i64,
    /// Completion flags (`IORING_CQE_F_*`).
    pub flags: u32,
    /// Reserved alignment padding.
    pub reserved: u32,
    /// Reserved trailing padding to maintain 32-byte alignment.
    pub _pad: u64,
}
