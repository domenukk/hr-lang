//! Single Source of Truth (SSOT) physical memory addresses, table capacities,
//! and struct field offsets for the HR-OS Microkernel and network stack.
//!
//! Verified 1-to-1 against `boot/src/kernel/constants.hr` and `boot/src/net/constants.hr`
//! by `crates/libhr_common/src/tests.rs`.

/// Start of the fixed kernel table physical memory window (`8 MiB`).
pub const KERNEL_TABLE_WINDOW_START: usize = 8_388_608;
/// Exclusive end of the fixed kernel table physical memory window (`26 MiB`).
pub const KERNEL_TABLE_WINDOW_END: usize = 27_262_976;
/// Virtual/physical base address of the kernel ELF loader staging area (`0x6E00_0000`).
pub const LOADER_CODE_BASE: usize = 1_845_493_760;
/// Base address of the WebAssembly linear memory arena (`0x6E80_0000`).
pub const MEM_WASM_LINEAR: usize = 1_853_882_368;

// ─── SMP CPU Local Storage Layout ────────────────────────────────────────────
/// Physical address of the discovered SMP CPU count (`u32`).
pub const MEM_CPU_COUNT: usize = 10_600_000;
/// Physical base address of the per-CPU local descriptor table.
pub const MEM_CPU_LOCAL_TABLE: usize = 12_058_624;
/// Byte stride of each entry in `MEM_CPU_LOCAL_TABLE`.
pub const CPU_LOCAL_ENTRY_SIZE: usize = 64;

// ─── Process Table Layout (`MEM_PROC_TABLE`, 64 bytes/entry) ─────────────────
/// Physical base address of the kernel process table (`64 × 64 B`).
pub const MEM_PROC_TABLE: usize = 10_506_240;
/// Physical address of the active process count (`u32`).
pub const MEM_PROC_COUNT: usize = 10_510_336;
/// Physical address of the next monotonically assigned PID (`u32`).
pub const MEM_NEXT_PID: usize = 10_510_340;
/// Physical base address of the PID-to-table-slot lookup array.
pub const MEM_PID_SLOT_MAP: usize = 11_998_600;
/// Size in bytes of each process table entry.
pub const PROC_ENTRY_SIZE: usize = 64;
/// Maximum process table slot count (`64`).
pub const PROC_MAX_COUNT: usize = 64;
/// Maximum concurrent processes supported by the microkernel (`64`).
pub const MAX_PROCS: usize = 64;

/// Process entry byte offset: process identifier (`u32`).
pub const PROC_OFF_PID: usize = 0;
/// Process entry byte offset: lifecycle state (`PROC_STATE_*`, `u32`).
pub const PROC_OFF_STATE: usize = 4;
/// Process entry byte offset: 32-byte process name buffer.
pub const PROC_OFF_NAME: usize = 8;
/// Process entry byte offset: initial program break base (`u32`).
pub const PROC_OFF_BRK_BASE: usize = 40;
/// Process entry byte offset: recorded exit status code (`i32`).
pub const PROC_OFF_EXIT_CODE: usize = 44;
/// Process entry byte offset: current program break cursor (`u32`).
pub const PROC_OFF_BRK_CUR: usize = 48;
/// Process entry byte offset: allocated user PML4 pool slot (`u32`).
pub const PROC_OFF_PML4_SLOT: usize = 52;
/// Process entry byte offset: primary IPC port identifier (`u32`).
pub const PROC_OFF_PORT_ID: usize = 56;
/// Process entry byte offset: parent process identifier (`u32`).
pub const PROC_OFF_PARENT_PID: usize = 60;

/// Process state: free/unallocated process table slot.
pub const PROC_STATE_UNUSED: u32 = 0;
/// Process state: currently executing on a CPU.
pub const PROC_STATE_RUNNING: u32 = 1;
/// Process state: runnable and queued in a scheduler runqueue.
pub const PROC_STATE_READY: u32 = 2;
/// Process state: exited and reaped.
pub const PROC_STATE_DONE: u32 = 3;
/// Process state: blocked waiting on a hardware IRQ.
pub const PROC_STATE_BLOCKED_IRQ: u32 = 4;
/// Process state: blocked inside `SYS_EPOLL_WAIT`.
pub const PROC_STATE_BLOCKED_EPOLL: u32 = 5;
/// Process state: sleeping until a timer deadline.
pub const PROC_STATE_SLEEPING: u32 = 6;
/// Process state: blocked on an IPC or futex wait channel.
pub const PROC_STATE_BLOCKED_CHAN: u32 = 7;
/// Process state: exited and awaiting parent `SYS_WAIT` reap.
pub const PROC_STATE_ZOMBIE: u32 = 8;

// ─── Preemption TrapFrame Layout (`MEM_TRAPFRAME_TABLE`, 768 bytes/entry) ────
/// Physical base address of the per-process preemption trapframe table (`64 × 768 B`).
pub const MEM_TRAPFRAME_TABLE: usize = 12_700_000;
/// Size in bytes of each aligned preemption trapframe (`768`).
pub const TRAPFRAME_SIZE: usize = 768;

/// TrapFrame byte offset: saved `RAX` register.
pub const TF_OFF_RAX: usize = 0;
/// TrapFrame byte offset: saved `RBX` register.
pub const TF_OFF_RBX: usize = 8;
/// TrapFrame byte offset: saved `RCX` register.
pub const TF_OFF_RCX: usize = 16;
/// TrapFrame byte offset: saved `RDX` register.
pub const TF_OFF_RDX: usize = 24;
/// TrapFrame byte offset: saved `RSI` register.
pub const TF_OFF_RSI: usize = 32;
/// TrapFrame byte offset: saved `RDI` register.
pub const TF_OFF_RDI: usize = 40;
/// TrapFrame byte offset: saved `RBP` register.
pub const TF_OFF_RBP: usize = 48;
/// TrapFrame byte offset: saved `RSP` register.
pub const TF_OFF_RSP: usize = 56;
/// TrapFrame byte offset: saved `RIP` instruction pointer.
pub const TF_OFF_RIP: usize = 64;
/// TrapFrame byte offset: saved `RFLAGS` register.
pub const TF_OFF_RFLAGS: usize = 72;
/// TrapFrame byte offset: saved `CS` code segment selector.
pub const TF_OFF_CS: usize = 80;
/// TrapFrame byte offset: saved `SS` stack segment selector.
pub const TF_OFF_SS: usize = 88;
/// TrapFrame byte offset: saved `R8` register.
pub const TF_OFF_R8: usize = 96;
/// TrapFrame byte offset: saved `R9` register.
pub const TF_OFF_R9: usize = 104;
/// TrapFrame byte offset: saved `R10` register.
pub const TF_OFF_R10: usize = 112;
/// TrapFrame byte offset: saved `R11` register.
pub const TF_OFF_R11: usize = 120;
/// TrapFrame byte offset: saved `R12` register.
pub const TF_OFF_R12: usize = 128;
/// TrapFrame byte offset: saved `R13` register.
pub const TF_OFF_R13: usize = 136;
/// TrapFrame byte offset: saved `R14` register.
pub const TF_OFF_R14: usize = 144;
/// TrapFrame byte offset: saved `R15` register.
pub const TF_OFF_R15: usize = 152;
/// TrapFrame byte offset: saved user `FS_BASE` MSR.
pub const TF_OFF_FS_BASE: usize = 160;
/// TrapFrame byte offset: saved user `GS_BASE` MSR.
pub const TF_OFF_GS_BASE: usize = 168;
/// TrapFrame byte offset: saved page-table root `CR3`.
pub const TF_OFF_CR3: usize = 176;
/// TrapFrame byte offset: saved exception error code.
pub const TF_OFF_ERR_CODE: usize = 184;
/// TrapFrame byte offset: 512-byte `FXSAVE` FPU/SSE state region.
pub const TF_OFF_FXSAVE: usize = 192;
/// Byte size of the `FXSAVE` state area (`512`).
pub const FXSAVE_SIZE: usize = 512;
/// TrapFrame byte offset: static scheduler priority class.
pub const TF_OFF_PRIO_CLASS: usize = 704;
/// TrapFrame byte offset: dynamic scheduler priority boost.
pub const TF_OFF_PRIO_DYNAMIC: usize = 708;
/// TrapFrame byte offset: assigned timeslice quantum in ticks.
pub const TF_OFF_QUANTUM: usize = 712;
/// TrapFrame byte offset: remaining ticks in the active timeslice.
pub const TF_OFF_TICKS_LEFT: usize = 716;
/// TrapFrame byte offset: wakeup tick deadline for sleeping tasks.
pub const TF_OFF_SLEEP_DEADLINE: usize = 720;
/// TrapFrame byte offset: wait-channel key for blocked tasks.
pub const TF_OFF_WAIT_CHAN: usize = 728;
/// TrapFrame byte offset: starvation-prevention aging counter.
pub const TF_OFF_AGE_TICKS: usize = 736;
/// TrapFrame byte offset: non-zero when the saved context is valid.
pub const TF_OFF_VALID: usize = 740;
/// TrapFrame byte offset: cumulative CPU ticks consumed.
pub const TF_OFF_TOTAL_RUN: usize = 744;
/// TrapFrame byte offset: per-process Ring-0 kernel stack top (`TSS.RSP0`).
pub const TF_OFF_KERNEL_RSP0: usize = 752;
/// TrapFrame byte offset: reserved trailing alignment slot.
pub const TF_OFF_RESERVED: usize = 760;

// ─── Capability Table (`MEM_CAP_TABLE`, 64 bytes/entry) ──────────────────────
/// Physical base address of the capability derivation tree table (`4096 × 64 B`).
pub const MEM_CAP_TABLE: usize = 21_500_000;
/// Physical address of the active capability count (`u32`).
pub const MEM_CAP_COUNT: usize = 10_709_000;
/// Maximum concurrent capability descriptors (`4,096`).
pub const MAX_CAPS: usize = 4_096;
/// Size in bytes of each capability table entry (`64`).
pub const CAP_ENTRY_SIZE: usize = 64;

/// Capability entry byte offset: capability identifier (`u32`).
pub const CAP_OFF_ID: usize = 0;
/// Capability entry byte offset: target IPC port identifier (`u32`).
pub const CAP_OFF_PORT_ID: usize = 4;
/// Capability entry byte offset: unforgeable 64-bit Feistel-PRF token.
pub const CAP_OFF_TOKEN: usize = 8;
/// Capability entry byte offset: parent capability ID in derivation tree (`u32`).
pub const CAP_OFF_PARENT_ID: usize = 16;
/// Capability entry byte offset: first child capability ID (`u32`).
pub const CAP_OFF_FIRST_CHILD_ID: usize = 20;
/// Capability entry byte offset: next sibling capability ID (`u32`).
pub const CAP_OFF_NEXT_SIBLING_ID: usize = 24;
/// Capability entry byte offset: previous sibling capability ID (`u32`).
pub const CAP_OFF_PREV_SIBLING_ID: usize = 28;
/// Capability entry byte offset: holder process identifier (`u32`).
pub const CAP_OFF_PID: usize = 32;
/// Capability entry byte offset: granted rights bitmask (`u32`).
pub const CAP_OFF_RIGHTS: usize = 36;
/// Capability entry byte offset: derivation tree depth (`u32`).
pub const CAP_OFF_DEPTH: usize = 40;
/// Capability entry byte offset: status and revocation flags (`u32`).
pub const CAP_OFF_FLAGS: usize = 44;
/// Capability entry byte offset: immutable 64-bit kernel-stamped badge value.
pub const CAP_OFF_BADGE: usize = 48;
/// Capability entry byte offset: badge validity and policy flags (`u64`).
pub const CAP_OFF_BADGE_FLAGS: usize = 56;

// ─── 128-Bit Syscall Sandbox Table (`MEM_SANDBOX_TABLE`, 64 bytes/entry) ─────
/// Physical base address of the per-PID 128-bit syscall sandbox table.
pub const MEM_SANDBOX_TABLE: usize = 14_217_216;
/// Maximum concurrent syscall sandbox descriptors (`64`).
pub const MAX_SANDBOXES: usize = 64;
/// Size in bytes of each syscall sandbox entry (`64`).
pub const SANDBOX_ENTRY_SIZE: usize = 64;

/// Sandbox entry byte offset: sandboxed process ID (`u32`).
pub const SANDBOX_OFF_PID: usize = 0;
/// Sandbox entry byte offset: syscall allowlist bitmask word 0 (`0..31`).
pub const SANDBOX_OFF_MASK_LO: usize = 4;
/// Sandbox entry byte offset: syscall allowlist bitmask word 1 (`32..63`).
pub const SANDBOX_OFF_MASK_HI: usize = 8;
/// Sandbox entry byte offset: policy action on denied syscall.
pub const SANDBOX_OFF_DENIED: usize = 12;
/// Sandbox entry byte offset: permitted IPC port bitmask low word.
pub const SANDBOX_OFF_PORTS_LO: usize = 16;
/// Sandbox entry byte offset: permitted IPC port bitmask high word.
pub const SANDBOX_OFF_PORTS_HI: usize = 20;
/// Sandbox entry byte offset: active/strict sandbox flags.
pub const SANDBOX_OFF_FLAGS: usize = 24;
/// Sandbox entry byte offset: syscall allowlist bitmask word 2 (`64..95`).
pub const SANDBOX_OFF_MASK_W2: usize = 28;
/// Sandbox entry byte offset: syscall allowlist bitmask word 3 (`96..127`).
pub const SANDBOX_OFF_MASK_W3: usize = 32;

// ─── IPC Port Table & Subsystem Daemons ──────────────────────────────────────
/// Physical base address of the IPC port table (`32 × 48 B`).
pub const MEM_PORT_TABLE: usize = 11_837_440;
/// Physical address of the allocated IPC port counter (`u32`).
pub const MEM_PORT_COUNT: usize = 11_841_536;
/// Physical base address of the IPC port subtable allocation pool.
pub const MEM_PORT_SUBTABLE_POOL: usize = 24_117_248;
/// Maximum concurrent IPC ports (`32`).
pub const MAX_PORTS: usize = 32;
/// Size in bytes of each IPC port table descriptor (`48`).
pub const PORT_ENTRY_SIZE: usize = 48;

/// Physical base address of the userspace filesystem server state block.
pub const MEM_FS_SERVER: usize = 8_587_264;
/// FS server state byte offset: running status flag (`u32`).
pub const FS_SERVER_OFF_RUNNING: usize = 0;
/// FS server state byte offset: registered IPC service port ID (`u32`).
pub const FS_SERVER_OFF_PORT: usize = 4;
/// FS server state byte offset: root service capability token (`u64`).
pub const FS_SERVER_OFF_CAP: usize = 8;
/// FS server state byte offset: server daemon PID (`u32`).
pub const FS_SERVER_OFF_PID: usize = 16;
/// FS server state byte offset: total processed request counter (`u32`).
pub const FS_SERVER_OFF_REQ_COUNT: usize = 20;
/// FS server state byte offset: total error response counter (`u32`).
pub const FS_SERVER_OFF_ERR_COUNT: usize = 24;

// ─── FS Server IPC Message Opcodes (`boot/src/userspace/fs/fs_server.hr`) ────
/// FS IPC opcode: open a file path.
pub const FS_MSG_OPEN: i64 = 101;
/// FS IPC opcode: read from an open file handle.
pub const FS_MSG_READ: i64 = 102;
/// FS IPC opcode: write to an open file handle.
pub const FS_MSG_WRITE: i64 = 103;
/// FS IPC opcode: close an open file handle.
pub const FS_MSG_CLOSE: i64 = 104;
/// FS IPC opcode: query metadata by path.
pub const FS_MSG_STAT: i64 = 105;
/// FS IPC opcode: seek an open file handle offset.
pub const FS_MSG_SEEK: i64 = 106;
/// FS IPC opcode: flush dirty filesystem buffers to storage.
pub const FS_MSG_SYNC: i64 = 107;
/// FS IPC opcode: unlink a file or empty directory.
pub const FS_MSG_DELETE: i64 = 108;
/// FS IPC opcode: resize a file to a specified length.
pub const FS_MSG_TRUNCATE: i64 = 109;
/// FS IPC opcode: retrieve buffer-cache hit/miss telemetry.
pub const FS_MSG_CACHE_STATS: i64 = 110;
/// FS IPC opcode: create a directory.
pub const FS_MSG_MKDIR: i64 = 111;
/// FS IPC opcode: enumerate directory entries.
pub const FS_MSG_READDIR: i64 = 112;
/// FS IPC opcode: zero-copy VMO-backed file read.
pub const FS_MSG_VMO_READ: i64 = 113;
/// FS IPC opcode: zero-copy VMO-backed file write.
pub const FS_MSG_VMO_WRITE: i64 = 114;
/// FS IPC opcode: mount a block-backed filesystem volume.
pub const FS_MSG_MOUNT: i64 = 115;
/// FS IPC opcode: unmount an active filesystem volume.
pub const FS_MSG_UNMOUNT: i64 = 116;
/// FS IPC opcode: query metadata by open file handle.
pub const FS_MSG_FSTAT: i64 = 117;

/// Physical address of the HR Studio debugger state block.
pub const MEM_VS6_DBG_STATE: usize = 8_488_256;
/// Alias for [`MEM_VS6_DBG_STATE`].
pub const MEM_VS6_DEBUG_STATE: usize = 8_488_256;
/// Physical address of the USB mass-storage driver state block.
pub const MEM_USB_DRV_STATE: usize = 8_487_500;
/// Physical address of the userspace service supervisor state block.
pub const MEM_SUPERVISOR_STATE: usize = 11_862_528;
/// Physical address of the VirtIO sound driver state block.
pub const MEM_VIRTIO_SND_STATE: usize = 11_880_000;
/// Physical address of the host loopback network bridge state block.
pub const MEM_HOST_NET_STATE: usize = 11_680_800;
/// Physical address storing the active E1000 MMIO BAR base address.
pub const MEM_NET_MMIO_BASE: usize = 11_680_768;
/// Physical base address of the anonymous pipe descriptor table.
pub const MEM_PIPE_TABLE: usize = 11_987_000;
/// Physical base address of the anonymous pipe ring buffers.
pub const MEM_PIPE_BUFFERS: usize = 11_988_000;

// ─── Paging, Buddy Metadata, Frame Refcounts & PFNDB ─────────────────────────
/// Physical base address of the buddy frame allocator metadata bitmap.
pub const MEM_BUDDY_METADATA: usize = 12_386_304;
/// Physical base address of the 4 KiB-aligned user PML4 page-table pool (`16 × 4 KiB`).
pub const MEM_USER_PML4_POOL: usize = 12_582_912;
/// Maximum simultaneously allocated user PML4 root tables (`16`).
pub const MAX_USER_PML4: usize = 16;
/// Sentinel value (`u32::MAX`) indicating no user PML4 slot is assigned.
pub const NO_PML4_SLOT_U32: u32 = 4_294_967_295;
/// Physical address of x86 nested-virtualization state block.
pub const MEM_X86_NV_STATE: usize = 3_170_893_824;
/// Physical address of x86 L0 EPT root page table.
pub const MEM_X86_NV_L0_EPT_ROOT: usize = 3_170_897_920;
/// Physical address of x86 L1 EPT root page table.
pub const MEM_X86_NV_L1_EPT_ROOT: usize = 3_170_902_016;
/// Physical address of x86 shadow EPT root page table.
pub const MEM_X86_NV_SHADOW_ROOT: usize = 3_170_906_112;
/// Physical base address of x86 nested-virtualization page pool.
pub const MEM_X86_NV_PAGE_POOL: usize = 3_170_910_208;
/// Physical address of ARM nested-virtualization state block.
pub const MEM_ARM_NV_STATE: usize = 3_177_250_816;
/// Physical address of ARM L0 Stage-2 translation root.
pub const MEM_ARM_NV_L0_S2_ROOT: usize = 3_177_254_912;
/// Physical address of ARM L1 Stage-2 translation root.
pub const MEM_ARM_NV_L1_S2_ROOT: usize = 3_177_259_008;
/// Physical address of ARM shadow Stage-2 translation root.
pub const MEM_ARM_NV_SHADOW_ROOT: usize = 3_177_263_104;
/// Physical base address of ARM nested-virtualization page pool.
pub const MEM_ARM_NV_PAGE_POOL: usize = 3_177_267_200;
/// Physical base address of the atomic per-frame reference count array.
pub const MEM_FRAME_REFCOUNT: usize = 13_107_200;
/// Total byte size of the `MEM_FRAME_REFCOUNT` array (`940,000` bytes).
pub const MEM_FRAME_REFCOUNT_SIZE: usize = 940_000;
/// Byte size of each frame reference count slot (`AtomicU32`, `4` bytes).
pub const FRAME_REFCOUNT_ENTRY_SIZE: usize = 4;
/// Maximum number of tracked frame refcount entries (`235,000`).
pub const FRAME_REFCOUNT_MAX_ENTRIES: usize = 235_000;
/// Lowest physical address tracked by `MEM_FRAME_REFCOUNT` (`0x7000_0000`).
pub const FRAME_REFCOUNT_MIN_PHYS: usize = 1_879_048_192;
/// Highest exclusive physical address tracked by `MEM_FRAME_REFCOUNT` (`0x9000_0000`).
pub const FRAME_REFCOUNT_MAX_PHYS: usize = 2_415_919_104;
/// Lowest physical frame address permitted for userspace pager supply.
pub const PAGER_MIN_USER_PHYS: usize = 1_879_048_192;
/// Highest exclusive physical frame address permitted for userspace pager supply.
pub const PAGER_MAX_USER_PHYS: usize = 2_415_919_104;
/// Maximum byte length of a single VMO allocation (`4 MiB`).
pub const VMO_MAX_SIZE_BYTES: usize = 4_194_304;
/// Physical base address of the per-process VMA descriptor table.
pub const MEM_VMA_TABLE: usize = 14_200_832;
/// Physical address of the active VMA descriptor counter (`u32`).
pub const MEM_VMA_COUNT: usize = 14_204_928;
/// Physical base address of the external userspace pager registration table.
pub const MEM_PAGER_TABLE: usize = 14_209_024;
/// Physical base address of the synchronous IPC rendezvous table.
pub const MEM_RENDEZVOUS_TABLE: usize = 14_213_120;
/// Physical base address of the hierarchical job container table.
pub const MEM_JOB_CONTAINER_TABLE: usize = 14_221_312;
/// Physical base address of the process-to-job membership map.
pub const MEM_PROC_JOB_MAP: usize = 14_225_408;
/// Physical base address of the VMO copy-on-write radix tree node pool.
pub const MEM_VMO_RADIX_POOL: usize = 14_229_504;
/// Physical address of the allocated VMO radix node counter (`u32`).
pub const MEM_VMO_RADIX_COUNT: usize = 14_245_888;
/// Maximum number of VMO radix tree nodes (`64`).
pub const MAX_RADIX_NODES: usize = 64;
/// Byte size of each VMO radix tree node (`256`).
pub const RADIX_NODE_SIZE: usize = 256;
/// Branching fanout per VMO radix tree node (`32`).
pub const RADIX_FANOUT: usize = 32;
/// Physical base address of the VMO clone descriptor table.
pub const MEM_VMO_CLONE_TABLE: usize = 14_245_952;
/// Byte size of each VMO clone descriptor (`24`).
pub const VMO_CLONE_ENTRY_SIZE: usize = 24;
/// VMO clone descriptor offset: parent VMO ID (`u64`).
pub const VMO_CLONE_OFF_PARENT_ID: usize = 0;
/// VMO clone descriptor offset: byte offset within parent VMO (`u64`).
pub const VMO_CLONE_OFF_PARENT_OFFSET: usize = 8;
/// VMO clone descriptor offset: root radix node index (`u32`).
pub const VMO_CLONE_OFF_RADIX_ROOT: usize = 16;
/// VMO clone descriptor offset: live child clone count (`u32`).
pub const VMO_CLONE_OFF_CHILD_COUNT: usize = 20;
/// Physical base address of the kernel IPC message ring queue.
pub const MEM_IPC_QUEUE: usize = 10_801_152;
/// Physical base address of the per-PID 64-byte syscall/IPC transfer staging slots (`64 × 64 B`).
pub const MEM_IPC_TRANSFER_SLOTS: usize = 14_520_320;
/// Physical base address of the WebAssembly JIT code buffer.
pub const MEM_WASM_CODE: usize = 15_007_744;
/// Maximum byte capacity of the WebAssembly JIT code buffer (`4 MiB`).
pub const MEM_WASM_CODE_MAX: usize = 4_194_304;
/// 2 MiB-aligned region (`0xBDE0_0000 .. 0xBE00_0000`) holding 64 × 32 KiB per-PID Ring-0 kernel
/// stacks, placed strictly above `HRAPP_HTML_BUF` (`0xBDD2_1000`) and below `MAIN_STACK` (`0xBE00_0000`).
pub const MEM_KERNEL_STACK_BASE: usize = 0xBDE0_0000;
/// Size in bytes of each per-process Ring-0 kernel stack (`32 KiB`).
pub const KERNEL_STACK_SIZE: usize = 32_768;
/// Size in bytes of the unmapped stack overflow guard page (`4 KiB`).
pub const KERNEL_STACK_GUARD_SIZE: usize = 4_096;
/// Physical base address of the page-frame database (`PFNDB`).
pub const MEM_PFNDB_BASE: usize = 21_889_024;
/// Maximum page frames indexed by `PFNDB` (`32,768`).
pub const PFNDB_MAX_FRAMES: usize = 32_768;
/// Byte size of each `PFNDB` entry (`32`).
pub const PFN_ENTRY_SIZE: usize = 32;
/// Physical base address of the reverse-mapping (`rmap`) node pool.
pub const MEM_RMAP_POOL: usize = 9_453_568;
/// Physical base address of the in-memory RamFS file data pool.
pub const MEM_FS_DATA: usize = 8_892_416;
/// Physical base address of the POSIX shared memory region table.
pub const MEM_SHM_TABLE: usize = 10_610_000;
/// Physical address of the active shared memory region count (`u32`).
pub const MEM_SHM_COUNT: usize = 10_610_512;
/// Physical address of the next shared memory identifier (`u32`).
pub const MEM_NEXT_SHM_ID: usize = 10_610_516;
/// Physical base address of the kernel TLS 1.3 session table.
pub const MEM_TLS_SESSION_TABLE: usize = 8_671_232;
/// Physical base address of the kernel epoll instance table.
pub const MEM_EPOLL_TABLE: usize = 8_675_328;
/// Physical base address of the HTTP/2 connection state table.
pub const MEM_H2_CONN_TABLE: usize = 8_691_712;
/// Physical base address of the `io_uring` submission queue table.
pub const MEM_IORING_SQ_TABLE: usize = 12_108_288;
/// Physical base address of the `io_uring` completion queue table.
pub const MEM_IORING_CQ_TABLE: usize = 12_181_504;
/// Physical base address of the `io_uring` registered buffer table.
pub const MEM_IORING_BUF_TABLE: usize = 12_255_232;
/// Physical address of the registered `io_uring` buffer counter (`u32`).
pub const MEM_IORING_BUF_COUNT: usize = 12_257_280;
/// Physical address of the `io_uring` atomic fence word (`u32`).
pub const MEM_IORING_FENCE_WORD: usize = 12_257_284;
/// Physical base address of the xHCI USB host controller state block.
pub const MEM_XHCI_STATE: usize = 23_630_000;
/// Physical base address of the xHCI HID report staging buffer.
pub const MEM_XHCI_HID_REPORT: usize = 23_631_000;

// ─── E1000 DMA Rings & Network Daemon State ──────────────────────────────────
/// Physical base address of the E1000 receive descriptor ring.
pub const NET_RX_DESC_BASE: usize = 10_809_344;
/// Physical base address of the E1000 receive packet buffers (`256 × 2 KiB`).
pub const NET_RX_BUF_BASE: usize = 10_813_440;
/// Physical base address of the userspace network driver daemon state.
pub const MEM_NET_DRV_STATE: usize = 11_864_576;
/// Physical base address of the userspace network server daemon state.
pub const MEM_NET_SRV_STATE: usize = 11_864_640;

// ─── Socket Table & TCP Connection State ─────────────────────────────────────
/// Physical base address of the kernel socket descriptor table (`16 × 16 B`).
pub const MEM_SOCKET_TABLE: usize = 11_796_480;
/// Physical address of the allocated socket counter (`u32`).
pub const MEM_SOCKET_COUNT: usize = 11_797_504;
/// Size in bytes of each socket table entry (`16`).
pub const SOCKET_ENTRY_SIZE: usize = 16;
/// Maximum concurrent kernel sockets (`16`).
pub const MAX_SOCKETS: usize = 16;
/// Starting file descriptor number for kernel sockets (`100`).
pub const SOCKET_FD_BASE: i64 = 100;
/// Physical base address of per-socket TCP connection state (`16 × 48 B`).
pub const MEM_SOCKET_CONN_STATE: usize = 11_798_528;
/// Size in bytes of each TCP connection state slot (`48`).
pub const SOCKET_CONN_SIZE: usize = 48;
/// Physical base address of per-socket TCP receive buffers (`16 × 2 KiB`).
pub const MEM_SOCKET_RX_BUF: usize = 11_800_576;
/// Capacity in bytes of each per-socket TCP receive buffer (`2,048`).
pub const SOCKET_RX_BUF_SIZE: usize = 2_048;
/// Physical base address of per-socket buffered RX byte lengths (`16 × 4 B`).
pub const MEM_SOCKET_RX_LEN: usize = 11_833_344;
/// Physical base address of saved peer packet headers per socket (`16 × 128 B`).
pub const MEM_SOCKET_PKT_HDR: usize = 11_833_408;
/// Byte size of each saved packet header slot (`128`).
pub const SOCKET_PKT_HDR_SIZE: usize = 128;

/// Socket lifecycle state: closed / unused.
pub const SOCK_STATE_CLOSED: u32 = 0;
/// Socket lifecycle state: created by `SYS_SOCKET`.
pub const SOCK_STATE_CREATED: u32 = 1;
/// Socket lifecycle state: bound to a local port by `SYS_BIND`.
pub const SOCK_STATE_BOUND: u32 = 2;
/// Socket lifecycle state: accepting connections via `SYS_LISTEN`.
pub const SOCK_STATE_LISTEN: u32 = 3;
/// Socket lifecycle state: active established TCP session.
pub const SOCK_STATE_ESTABLISHED: u32 = 4;

// ─── Ring-3 Microkernel Isolation, Syscall ABI Modes & Security Flags ────────
/// Syscall ABI mode for POSIX-compatible Ring-3 ELF processes (`servo_user.elf`).
pub const ABI_POSIX_COMPAT: i64 = 0;
/// Syscall ABI mode for native HR-OS microkernel processes (`syscall_dispatch`).
pub const ABI_HROS_MICROKERNEL: i64 = 1;

/// Default user virtual address for Ring-3 self-test code blobs (`0x40_0000_0000`).
pub const RING3_BLOB_CODE_BASE: u64 = 0x0000_0040_0000_0000;
/// Default user virtual address for Ring-3 self-test data pages (`0x40_0010_0000`).
pub const RING3_BLOB_DATA_BASE: u64 = 0x0000_0040_0010_0000;
/// Default user virtual address for Ring-3 self-test stack (`0x40_0020_0000`).
pub const RING3_BLOB_STACK_BASE: u64 = 0x0000_0040_0020_0000;
/// Stack size in bytes mapped for Ring-3 test blobs (`16 KiB`).
pub const RING3_BLOB_STACK_SIZE: usize = 16_384;
/// Kernel stack size in bytes provisioned for Ring-3 test blobs (`32 KiB`).
pub const RING3_BLOB_KSTACK_SIZE: usize = 32_768;

/// CPU security posture bit: `CR0.WP` supervisor write-protect enabled.
pub const CPU_SEC_WP: i64 = 1 << 0;
/// CPU security posture bit: `IA32_EFER.NXE` / hardware non-executable pages enabled.
pub const CPU_SEC_NXE: i64 = 1 << 1;
/// CPU security posture bit: `CR4.SMEP` / `PXN` supervisor execution prevention enabled.
pub const CPU_SEC_SMEP: i64 = 1 << 2;
/// CPU security posture bit: `CR4.SMAP` / `FEAT_PAN` supervisor access prevention enabled.
pub const CPU_SEC_SMAP: i64 = 1 << 3;
/// CPU security posture bit: `CR4.UMIP` user-mode instruction prevention enabled.
pub const CPU_SEC_UMIP: i64 = 1 << 4;
/// CPU security posture bit: `CR4.PGE` global TLB pages enabled.
pub const CPU_SEC_PGE: i64 = 1 << 5;
/// CPU security posture bit: TSS I/O permission bitmap denies Ring-3 port I/O.
pub const CPU_SEC_IOPB_LOCKED: i64 = 1 << 6;
/// CPU security posture bit: `SWAPGS` / kernel `GS_BASE` entry guard active.
pub const CPU_SEC_SWAPGS_GUARDED: i64 = 1 << 7;
/// CPU security posture bit: physical/virtual zero page unmapped to trap NULL derefs.
pub const CPU_SEC_NULL_UNMAPPED: i64 = 1 << 8;
/// CPU security posture bit: strict `W^X` audit verified zero `RWX` pages.
pub const CPU_SEC_WX_CLEAN: i64 = 1 << 9;
/// CPU security posture bit: `x86_64` KPTI shadow user `PML4` / `AArch64` split `TTBR1_EL1` (`EPD1 = 0`).
pub const CPU_SEC_KPTI_TTBR1: i64 = 1 << 10;

// ─── Compile-Time Non-Overlap & Alignment Verification ───────────────────────
const _: () = {
    assert!(KERNEL_TABLE_WINDOW_START == 8 * 1024 * 1024);
    assert!(KERNEL_TABLE_WINDOW_END == 26 * 1024 * 1024);
    assert!(KERNEL_STACK_SIZE == 32_768);
    assert!(MEM_KERNEL_STACK_BASE.is_multiple_of(4096));
    assert!(MEM_FS_SERVER >= KERNEL_TABLE_WINDOW_START);
    assert!(MEM_PROC_TABLE + MAX_PROCS * PROC_ENTRY_SIZE <= MEM_PROC_COUNT);
    assert!(MEM_SOCKET_TABLE + MAX_SOCKETS * SOCKET_ENTRY_SIZE <= MEM_SOCKET_COUNT);
    assert!(MEM_SOCKET_CONN_STATE + MAX_SOCKETS * SOCKET_CONN_SIZE <= MEM_SOCKET_RX_BUF);
    assert!(MEM_SOCKET_RX_BUF + MAX_SOCKETS * SOCKET_RX_BUF_SIZE <= MEM_SOCKET_RX_LEN);
    assert!(MEM_SOCKET_RX_LEN + MAX_SOCKETS * 4 <= MEM_SOCKET_PKT_HDR);
    assert!(MEM_SOCKET_PKT_HDR + MAX_SOCKETS * SOCKET_PKT_HDR_SIZE <= MEM_PORT_TABLE);
    assert!(MEM_PORT_TABLE + MAX_PORTS * PORT_ENTRY_SIZE <= MEM_PORT_COUNT);
    assert!(MEM_USER_PML4_POOL.is_multiple_of(4096));
    assert!(MEM_USER_PML4_POOL + MAX_USER_PML4 * 4096 <= MEM_TRAPFRAME_TABLE);
    assert!(MEM_TRAPFRAME_TABLE + MAX_PROCS * TRAPFRAME_SIZE <= MEM_FRAME_REFCOUNT);
    assert!(MEM_FRAME_REFCOUNT + MEM_FRAME_REFCOUNT_SIZE <= MEM_VMA_TABLE);
    assert!(MEM_SANDBOX_TABLE + MAX_SANDBOXES * SANDBOX_ENTRY_SIZE <= MEM_JOB_CONTAINER_TABLE);
    assert!(MEM_VMO_RADIX_POOL + MAX_RADIX_NODES * RADIX_NODE_SIZE <= MEM_VMO_RADIX_COUNT);
    assert!(
        MEM_VMO_CLONE_TABLE + crate::vmo::MAX_VMOS * VMO_CLONE_ENTRY_SIZE <= MEM_IPC_TRANSFER_SLOTS
    );
    assert!(MEM_IPC_TRANSFER_SLOTS + MAX_PROCS * 64 <= MEM_WASM_CODE);
    assert!(MEM_WASM_CODE + MEM_WASM_CODE_MAX <= MEM_CAP_TABLE);
    assert!(MEM_KERNEL_STACK_BASE >= 0xBDD2_1000);
    assert!(MEM_KERNEL_STACK_BASE + MAX_PROCS * KERNEL_STACK_SIZE <= 0xBE00_0000);
    assert!(MEM_CAP_TABLE + MAX_CAPS * CAP_ENTRY_SIZE <= MEM_PFNDB_BASE);
    assert!(MEM_PFNDB_BASE + PFNDB_MAX_FRAMES * PFN_ENTRY_SIZE <= MEM_XHCI_STATE);
    assert!(MEM_PORT_SUBTABLE_POOL < KERNEL_TABLE_WINDOW_END);
};
