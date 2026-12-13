//! Unified Syscall ABI Definitions and Error Codes for HR-OS.

/// Read bytes from a file descriptor (`SYS_READ`).
pub const SYS_READ: i64 = 0;
/// Write bytes to a file descriptor (`SYS_WRITE`).
pub const SYS_WRITE: i64 = 1;
/// Fork the calling process (`SYS_FORK`).
pub const SYS_FORK: i64 = 4;
/// Replace the current process image from RamFS (`SYS_EXEC`).
pub const SYS_EXEC: i64 = 5;
/// Terminate the calling process with an exit code (`SYS_EXIT`).
pub const SYS_EXIT: i64 = 6;
/// Wait for a child process to change state (`SYS_WAIT`).
pub const SYS_WAIT: i64 = 7;
/// Return the calling process identifier (`SYS_GETPID`).
pub const SYS_GETPID: i64 = 8;
/// Deliver a signal to a target process (`SYS_KILL`).
pub const SYS_KILL: i64 = 9;
/// Adjust the process program break (`SYS_BRK`).
pub const SYS_BRK: i64 = 10;
/// Create an anonymous unidirectional pipe (`SYS_PIPE`).
pub const SYS_PIPE: i64 = 11;
/// Close a file, socket, or epoll descriptor (`SYS_CLOSE`).
pub const SYS_CLOSE: i64 = 12;
/// Duplicate a file descriptor onto a target slot (`SYS_DUP2`).
pub const SYS_DUP2: i64 = 13;
/// Allocate a shared memory segment (`SYS_SHMGET`).
pub const SYS_SHMGET: i64 = 14;
/// Attach a shared memory segment into user address space (`SYS_SHMAT`).
pub const SYS_SHMAT: i64 = 15;
/// Register a process signal disposition (`SYS_SIGNAL`).
pub const SYS_SIGNAL: i64 = 16;
/// Create a network socket descriptor (`SYS_SOCKET`).
pub const SYS_SOCKET: i64 = 20;
/// Bind a socket descriptor to a local port (`SYS_BIND`).
pub const SYS_BIND: i64 = 21;
/// Mark a bound socket descriptor as listening (`SYS_LISTEN`).
pub const SYS_LISTEN: i64 = 22;
/// Accept an incoming connection on a listening socket (`SYS_ACCEPT`).
pub const SYS_ACCEPT: i64 = 23;
/// Initiate a connection on a socket descriptor (`SYS_CONNECT`).
pub const SYS_CONNECT: i64 = 24;
/// Transmit data on a connected socket (`SYS_SEND`).
pub const SYS_SEND: i64 = 25;
/// Receive data from a connected socket (`SYS_RECV`).
pub const SYS_RECV: i64 = 26;
/// Open a file by path (`SYS_OPEN`).
pub const SYS_OPEN: i64 = 30;
/// Query file metadata (`SYS_STAT`).
pub const SYS_STAT: i64 = 31;
/// Reposition a file descriptor offset (`SYS_SEEK`).
pub const SYS_SEEK: i64 = 32;
/// Enumerate active processes (`SYS_PS`).
pub const SYS_PS: i64 = 38;
/// Voluntarily yield the current CPU timeslice (`SYS_YIELD`).
pub const SYS_YIELD: i64 = 39;
/// Query live microkernel system telemetry (`SYS_SYSINFO`).
pub const SYS_SYSINFO: i64 = 40;
/// Clear the VGA text console (`SYS_VGA_CLEAR`).
pub const SYS_VGA_CLEAR: i64 = 41;
/// Spawn a new thread within the current process (`SYS_THREAD_CREATE`).
pub const SYS_THREAD_CREATE: i64 = 50;
/// Wait for a sibling thread to exit (`SYS_THREAD_JOIN`).
pub const SYS_THREAD_JOIN: i64 = 51;
/// Send a capability-authorized IPC message to a port (`SYS_PORT_SEND`).
pub const SYS_PORT_SEND: i64 = 52;
/// Receive an IPC message from an owned port (`SYS_PORT_RECV`).
pub const SYS_PORT_RECV: i64 = 53;
/// Create a kernel-tracked mutex (`SYS_MUTEX_CREATE`).
pub const SYS_MUTEX_CREATE: i64 = 54;
/// Acquire a kernel-tracked mutex (`SYS_MUTEX_LOCK`).
pub const SYS_MUTEX_LOCK: i64 = 55;
/// Release a kernel-tracked mutex (`SYS_MUTEX_UNLOCK`).
pub const SYS_MUTEX_UNLOCK: i64 = 56;
/// Create a new IPC port owned by the caller (`SYS_PORT_CREATE`).
pub const SYS_PORT_CREATE: i64 = 57;
/// Query the caller's capability token for an IPC port (`SYS_PORT_GET_CAP`).
pub const SYS_PORT_GET_CAP: i64 = 58;
/// Query display geometry without exposing raw VRAM addresses (`SYS_GUI_INFO`).
pub const SYS_GUI_INFO: i64 = 59;
/// Destroy an owned IPC port and revoke its capabilities (`SYS_PORT_DESTROY`).
pub const SYS_PORT_DESTROY: i64 = 60;
/// Grant a derived or badged IPC capability to another process (`SYS_PORT_GRANT`).
pub const SYS_PORT_GRANT: i64 = 61;
/// Revoke a previously granted IPC capability subtree (`SYS_PORT_REVOKE`).
pub const SYS_PORT_REVOKE: i64 = 62;
/// Exit the calling thread (`SYS_THREAD_EXIT`).
pub const SYS_THREAD_EXIT: i64 = 63;
/// Fast userspace mutex wait/wake/PI operation (`SYS_FUTEX`).
pub const SYS_FUTEX: i64 = 64;
/// Loan a VMO read/write window to another process (`SYS_VMO_LOAN`).
pub const SYS_VMO_LOAN: i64 = 65;
/// Reclaim a previously loaned VMO window (`SYS_VMO_RECLAIM`).
pub const SYS_VMO_RECLAIM: i64 = 66;
/// Unmap a VMO from the calling process address space (`SYS_VMO_UNMAP`).
pub const SYS_VMO_UNMAP: i64 = 67;
/// Transfer ownership of a VMO to another process (`SYS_VMO_TRANSFER`).
pub const SYS_VMO_TRANSFER: i64 = 68;
/// Create an epoll event-multiplexing instance (`SYS_EPOLL_CREATE`).
pub const SYS_EPOLL_CREATE: i64 = 69;
/// Add, modify, or remove an entry in an epoll set (`SYS_EPOLL_CTL`).
pub const SYS_EPOLL_CTL: i64 = 70;
/// Wait for readiness events on an epoll instance (`SYS_EPOLL_WAIT`).
pub const SYS_EPOLL_WAIT: i64 = 71;
/// Configure a lockless `io_uring` submission/completion ring pair (`SYS_IORING_SETUP`).
pub const SYS_IORING_SETUP: i64 = 72;
/// Submit SQEs and optionally reap CQEs on an `io_uring` instance (`SYS_IORING_ENTER`).
pub const SYS_IORING_ENTER: i64 = 73;
/// Register buffers or IRQ bindings on an `io_uring` instance (`SYS_IORING_REGISTER`).
pub const SYS_IORING_REGISTER: i64 = 74;
/// Bind a hardware IRQ line to a userspace driver IPC port (`SYS_IRQ_ATTACH`).
pub const SYS_IRQ_ATTACH: i64 = 75;
/// Block until an attached hardware IRQ fires (`SYS_IRQ_WAIT`).
pub const SYS_IRQ_WAIT: i64 = 76;
/// Acknowledge and unmask a serviced hardware IRQ (`SYS_IRQ_ACK`).
pub const SYS_IRQ_ACK: i64 = 77;
/// Synchronous IPC call rendezvous (`SYS_CALL`).
pub const SYS_CALL: i64 = 78;
/// Atomic IPC reply-and-receive server loop primitive (`SYS_REPLY_RECV`).
pub const SYS_REPLY_RECV: i64 = 79;
/// Allocate a new Virtual Memory Object (`SYS_VMO_CREATE`).
pub const SYS_VMO_CREATE: i64 = 80;
/// Map a Virtual Memory Object into the caller's address space (`SYS_VMO_MAP`).
pub const SYS_VMO_MAP: i64 = 81;
/// Install a monotonic 128-bit syscall allowlist sandbox (`SYS_SANDBOX_ENTER`).
pub const SYS_SANDBOX_ENTER: i64 = 82;
/// Register a userspace external pager for a virtual address range (`SYS_PAGER_REGISTER`).
pub const SYS_PAGER_REGISTER: i64 = 83;
/// Supply a backing physical page frame from a userspace pager (`SYS_PAGER_SUPPLY`).
pub const SYS_PAGER_SUPPLY: i64 = 84;
/// Evict a pager-backed page from a client address space (`SYS_PAGER_EVICT`).
pub const SYS_PAGER_EVICT: i64 = 85;
/// Create a hierarchical resource-limited job container (`SYS_JOB_CREATE`).
pub const SYS_JOB_CREATE: i64 = 86;
/// Configure memory, process-count, and CPU limits on a job (`SYS_JOB_SET_LIMITS`).
pub const SYS_JOB_SET_LIMITS: i64 = 87;
/// Attach a process to a resource-limited job (`SYS_JOB_ATTACH_PID`).
pub const SYS_JOB_ATTACH_PID: i64 = 88;
/// Recursively terminate a job and all descendant jobs/processes (`SYS_JOB_KILL`).
pub const SYS_JOB_KILL: i64 = 89;
/// Create a copy-on-write clone of a VMO (`SYS_VMO_CLONE`).
pub const SYS_VMO_CLONE: i64 = 90;
/// Destroy an owned VMO (`SYS_VMO_DESTROY`).
pub const SYS_VMO_DESTROY: i64 = 91;
/// Discover a well-known microkernel service port with capability badging (`SYS_PORT_LOOKUP`).
pub const SYS_PORT_LOOKUP: i64 = 92;
/// Get or set user-space FS/GS segment base registers (`SYS_ARCH_PRCTL`).
pub const SYS_ARCH_PRCTL: i64 = 158;

// Ring-3 POSIX-compat HR-OS extension syscalls (disjoint from Linux x86_64/AArch64 numbers)

/// Query Ring-3 framebuffer geometry (`HROS_SYS_FB_INFO`).
pub const HROS_SYS_FB_INFO: i64 = 0x1000;
/// Present a full backbuffer frame to the framebuffer (`HROS_SYS_FB_PRESENT`).
pub const HROS_SYS_FB_PRESENT: i64 = 0x1001;
/// Poll the next queued keyboard/mouse/wheel/resize HID event (`HROS_SYS_HID_POLL`).
pub const HROS_SYS_HID_POLL: i64 = 0x1002;
/// Read monotonic kernel tick counter (`HROS_SYS_TICKS`).
pub const HROS_SYS_TICKS: i64 = 0x1003;
/// Transmit a raw Ethernet frame (`HROS_SYS_NET_SEND`).
pub const HROS_SYS_NET_SEND: i64 = 0x1004;
/// Receive a raw Ethernet frame (`HROS_SYS_NET_RECV`).
pub const HROS_SYS_NET_RECV: i64 = 0x1005;
/// Dispatch boot-compatibility ExFAT filesystem operations (`HROS_SYS_EXFAT_OP`).
pub const HROS_SYS_EXFAT_OP: i64 = 0x1006;
/// Query active GPU backend capabilities (`HROS_SYS_GPU_INFO`).
pub const HROS_SYS_GPU_INFO: i64 = 0x1007;
/// Create an isolated per-PID VirtIO-GPU 3D context (`HROS_SYS_GPU_CREATE_CTX`).
pub const HROS_SYS_GPU_CREATE_CTX: i64 = 0x1008;
/// Pin and import a user memory buffer into a VirtIO-GPU resource (`HROS_SYS_GPU_IMPORT_VMO`).
pub const HROS_SYS_GPU_IMPORT_VMO: i64 = 0x1009;
/// Submit a 2D flush, 3D command stream, page flip, or cursor update (`HROS_SYS_GPU_SUBMIT`).
pub const HROS_SYS_GPU_SUBMIT: i64 = 0x100A;
/// Wait for a VirtIO-GPU fence to complete (`HROS_SYS_GPU_WAIT_FENCE`).
pub const HROS_SYS_GPU_WAIT_FENCE: i64 = 0x100B;
/// Destroy an owned VirtIO-GPU context or resource (`HROS_SYS_GPU_DESTROY`).
pub const HROS_SYS_GPU_DESTROY: i64 = 0x100C;
/// Transfer pixel/buffer data between guest and host GPU resources (`HROS_SYS_GPU_TRANSFER`).
pub const HROS_SYS_GPU_TRANSFER: i64 = 0x100D;
/// Query VirtIO-GPU capset metadata and binary blob (`HROS_SYS_GPU_CAPSET`).
pub const HROS_SYS_GPU_CAPSET: i64 = 0x100E;
/// Present a dirty sub-rectangle from a user backbuffer (`HROS_SYS_FB_PRESENT_RECT`).
pub const HROS_SYS_FB_PRESENT_RECT: i64 = 0x100F;
/// Perform a host-bridged HTTP/HTTPS fetch over `virtio-vsock` on AVF (`HROS_SYS_AVF_HTTP_FETCH`).
pub const HROS_SYS_AVF_HTTP_FETCH: i64 = 0x1010;
/// Mediated raw block sector I/O for userspace filesystem drivers (`HROS_SYS_BLK_OP`).
pub const HROS_SYS_BLK_OP: i64 = 0x1011;
/// Snapshot live microkernel and userspace driver telemetry (`HROS_SYS_DRV_INFO`).
pub const HROS_SYS_DRV_INFO: i64 = 0x1012;
/// Map PCI device BAR MMIO pages into an IOMMU-isolated userspace driver (`HROS_SYS_DEV_MAP`).
pub const HROS_SYS_DEV_MAP: i64 = 0x1013;
/// Allocate a physically contiguous pinned DMA buffer for an IOMMU-isolated driver (`HROS_SYS_DMA_ALLOC`).
pub const HROS_SYS_DMA_ALLOC: i64 = 0x1014;
/// Map an owned `HOST3D` VirtIO-GPU blob resource into a Ring-3 `PTE_USER` VMA (`HROS_SYS_GPU_MAP_BLOB`).
pub const HROS_SYS_GPU_MAP_BLOB: i64 = 0x1015;
/// Unmap an owned `HOST3D` VirtIO-GPU blob resource from the Ring-3 VMA and PCI SHM BAR (`HROS_SYS_GPU_UNMAP_BLOB`).
pub const HROS_SYS_GPU_UNMAP_BLOB: i64 = 0x1016;

/// Device kind selector for PCI `virtio-blk` in [`HROS_SYS_DEV_MAP`].
pub const DEV_KIND_VIRTIO_BLK: i64 = 1;

/// Capability-mapped PCI VirtIO device MMIO descriptor returned by [`HROS_SYS_DEV_MAP`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3VirtioDevInfo {
    /// Mapped user VA of VirtIO common configuration capability.
    pub common_va: u64,
    /// Mapped user VA of VirtIO queue notification capability.
    pub notify_va: u64,
    /// Mapped user VA of VirtIO ISR status capability (`0` if absent).
    pub isr_va: u64,
    /// Mapped user VA of VirtIO device-specific configuration capability.
    pub device_va: u64,
    /// Block device capacity in 512-byte sectors.
    pub capacity_sectors: u64,
    /// VirtIO notify offset multiplier (`notify_off_multiplier`).
    pub notify_off_mult: u32,
    /// PCI vendor ID (`0x1AF4`).
    pub vendor_id: u16,
    /// PCI device ID (`0x1042` for `virtio-blk`).
    pub device_id: u16,
    /// Capability/device feature flags.
    pub flags: u32,
    /// Explicit struct alignment padding.
    pub _pad: u32,
    /// Mapped byte length of `common_va`.
    pub common_len: u32,
    /// Mapped byte length of `notify_va`.
    pub notify_len: u32,
}

/// Physically contiguous DMA buffer descriptor returned by [`HROS_SYS_DMA_ALLOC`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3DmaBufInfo {
    /// User-space virtual address of the RW-NX mapped DMA buffer.
    pub user_va: u64,
    /// Contiguous physical base address of the DMA buffer.
    pub phys_addr: u64,
    /// Allocated buffer length in bytes (power-of-two pages).
    pub byte_len: u64,
}

/// Ring-3 I/O capability bit granting framebuffer presentation and GPU operations.
pub const RING3_IO_CAP_DISPLAY: u32 = 1 << 0;
/// Ring-3 I/O capability bit granting keyboard/mouse/wheel/resize HID polling.
pub const RING3_IO_CAP_HID: u32 = 1 << 1;
/// Ring-3 I/O capability bit granting raw network frame I/O and AVF HTTP fetch.
pub const RING3_IO_CAP_NET: u32 = 1 << 2;
/// Ring-3 I/O capability bit granting boot-compatibility ExFAT syscalls.
pub const RING3_IO_CAP_FS: u32 = 1 << 3;
/// Ring-3 I/O capability bit granting mediated sector block I/O (`HROS_SYS_BLK_OP`).
pub const RING3_IO_CAP_BLK: u32 = 1 << 4;
/// Dedicated Ring-3 capability bit granting raw PCI BAR MMIO mapping (`HROS_SYS_DEV_MAP`) and
/// physical DMA buffer allocation (`HROS_SYS_DMA_ALLOC`); intentionally excluded from
/// [`RING3_IO_CAP_DESKTOP_ALL`].
pub const RING3_IO_CAP_DEV_DMA: u32 = 1 << 5;
/// Desktop browser capability bundle (`0x1F`): mediated display, HID, net, FS, and block I/O
/// without raw PCI DMA (`RING3_IO_CAP_DEV_DMA`).
pub const RING3_IO_CAP_DESKTOP_ALL: u32 =
    RING3_IO_CAP_DISPLAY | RING3_IO_CAP_HID | RING3_IO_CAP_NET | RING3_IO_CAP_FS | RING3_IO_CAP_BLK;
/// Bitmask of all valid Ring-3 hardware-I/O capability bits (`0x3F`).
pub const RING3_IO_CAP_ALL_VALID: u32 = RING3_IO_CAP_DESKTOP_ALL | RING3_IO_CAP_DEV_DMA;

/// Sub-operation querying block device geometry and stats via [`HROS_SYS_BLK_OP`].
pub const BLK_OP_INFO: i64 = 1;
/// Sub-operation reading contiguous 512-byte sectors via [`HROS_SYS_BLK_OP`].
pub const BLK_OP_READ_SECTORS: i64 = 2;
/// Sub-operation writing contiguous 512-byte sectors via [`HROS_SYS_BLK_OP`].
pub const BLK_OP_WRITE_SECTORS: i64 = 3;
/// Sub-operation flushing volatile device write caches via [`HROS_SYS_BLK_OP`].
pub const BLK_OP_FLUSH: i64 = 4;
/// Standard logical block sector size in bytes (`512`).
pub const BLK_SECTOR_BYTES: usize = 512;
/// Maximum sectors permitted in a single [`HROS_SYS_BLK_OP`] transfer (`128 KiB`).
pub const MAX_RING3_BLK_SECTORS: usize = 256;

/// Raw block device geometry and counters returned by `HROS_SYS_BLK_OP(BLK_OP_INFO, &mut info)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3BlkInfo {
    /// Bytes per sector (`512`).
    pub sector_bytes: u32,
    /// Block device capability flags (writable, PCI VirtIO).
    pub flags: u32,
    /// Total number of addressable sectors.
    pub capacity_sectors: u64,
    /// Cumulative sector read operations completed.
    pub read_ops: u64,
    /// Cumulative sector write operations completed.
    pub write_ops: u64,
    /// Cumulative sectors read.
    pub read_sectors: u64,
    /// Cumulative sectors written.
    pub write_sectors: u64,
}

/// Raw sector I/O descriptor passed to `HROS_SYS_BLK_OP(BLK_OP_{READ,WRITE}_SECTORS, &req)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3BlkIoReq {
    /// Starting Logical Block Address.
    pub lba: u64,
    /// Number of consecutive sectors (`1..=MAX_RING3_BLK_SECTORS`).
    pub sector_count: u32,
    /// Reserved request flags (must be `0`).
    pub flags: u32,
    /// User-space buffer pointer for sector payload transfer.
    pub buf_ptr: u64,
}

/// Driver isolation ring identifier for a minimal kernel boot shim (`Ring 1` / `EL1`).
pub const DRV_RING_KERNEL_SHIM: u8 = 1;
/// Driver isolation ring identifier for an unprivileged userspace driver (`Ring 3` / `EL0t`).
pub const DRV_RING_USERSPACE: u8 = 3;
/// Driver status code indicating the driver is offline or unattached.
pub const DRV_STATUS_OFFLINE: u8 = 0;
/// Driver status code indicating the driver is active and serving requests.
pub const DRV_STATUS_ACTIVE: u8 = 1;
/// Maximum number of driver telemetry records returned by [`HROS_SYS_DRV_INFO`].
pub const MAX_RING3_DRIVER_ENTRIES: usize = 16;

/// Live microkernel driver telemetry record returned by [`HROS_SYS_DRV_INFO`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ring3DriverEntry {
    /// NUL-padded ASCII driver name.
    pub name: [u8; 24],
    /// NUL-padded ASCII transport description.
    pub transport: [u8; 24],
    /// Privilege ring ([`DRV_RING_KERNEL_SHIM`] or [`DRV_RING_USERSPACE`]).
    pub ring: u8,
    /// Liveness status ([`DRV_STATUS_OFFLINE`] or [`DRV_STATUS_ACTIVE`]).
    pub status: u8,
    /// Explicit struct alignment padding.
    pub _pad: u16,
    /// Active `RING3_IO_CAP_*` bitmask required by the driver.
    pub cap_mask: u32,
    /// Owning process identifier.
    pub pid: u32,
    /// Primary IPC service port identifier.
    pub ipc_port: u32,
    /// Cumulative driver operations executed.
    pub ops_count: u64,
    /// Cumulative bytes transferred by the driver.
    pub bytes_count: u64,
}

impl Default for Ring3DriverEntry {
    fn default() -> Self {
        Self {
            name: [0; 24],
            transport: [0; 24],
            ring: DRV_RING_USERSPACE,
            status: DRV_STATUS_OFFLINE,
            _pad: 0,
            cap_mask: 0,
            pid: 0,
            ipc_port: 0,
            ops_count: 0,
            bytes_count: 0,
        }
    }
}

/// Ring-3 HTTP/HTTPS fetch descriptor passed to [`HROS_SYS_AVF_HTTP_FETCH`] when running under
/// Android AVF / pKVM (`virtio-vsock` host Wi-Fi bridge).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3AvfHttpReq {
    /// User-space pointer to the UTF-8 URL byte slice.
    pub url_ptr: u64,
    /// Byte length of the URL (`7..=MAX_RING3_AVF_URL_BYTES`).
    pub url_len: u64,
    /// User-space output buffer pointer for the fetched response bytes.
    pub out_ptr: u64,
    /// Capacity in bytes of the user-space output buffer.
    pub out_cap: u64,
    /// Non-zero to return raw HTTP headers + body; `0` to strip headers.
    pub preserve_headers: u32,
    /// Populated by the kernel with the HTTP response status code.
    pub out_status_code: u32,
}

/// Sub-operation mounting the boot ExFAT volume via [`HROS_SYS_EXFAT_OP`].
pub const EXFAT_OP_MOUNT: i64 = 1;
/// Sub-operation locating a file in the boot ExFAT volume via [`HROS_SYS_EXFAT_OP`].
pub const EXFAT_OP_FIND: i64 = 2;
/// Sub-operation returning the last located file size via [`HROS_SYS_EXFAT_OP`].
pub const EXFAT_OP_FOUND_SIZE: i64 = 3;
/// Sub-operation reading file bytes via [`HROS_SYS_EXFAT_OP`].
pub const EXFAT_OP_READ: i64 = 4;
/// Sub-operation writing file bytes via [`HROS_SYS_EXFAT_OP`].
pub const EXFAT_OP_WRITE: i64 = 5;
/// Sub-operation flushing ExFAT block caches via [`HROS_SYS_EXFAT_OP`].
pub const EXFAT_OP_SYNC: i64 = 6;

/// Maximum Ethernet frame size in bytes accepted by [`HROS_SYS_NET_SEND`] / [`HROS_SYS_NET_RECV`].
pub const MAX_RING3_NET_FRAME_BYTES: usize = 2048;
/// Maximum URL byte length accepted by [`HROS_SYS_AVF_HTTP_FETCH`] (`64 KiB`).
pub const MAX_RING3_AVF_URL_BYTES: usize = 65_536;
/// Maximum ExFAT path length in bytes accepted by [`HROS_SYS_EXFAT_OP`].
pub const MAX_RING3_EXFAT_PATH_BYTES: usize = 256;
/// Maximum single ExFAT read/write payload in bytes (`16 MiB`).
pub const MAX_RING3_EXFAT_IO_BYTES: usize = 16 * 1024 * 1024;

/// Event discriminator indicating no pending HID event.
pub const HID_EVENT_NONE: u32 = 0;
/// Event discriminator for a keyboard scancode event.
pub const HID_EVENT_KEY: u32 = 1;
/// Event discriminator for a mouse motion/button event.
pub const HID_EVENT_MOUSE: u32 = 2;
/// Event discriminator for a scroll wheel delta event.
pub const HID_EVENT_WHEEL: u32 = 3;
/// Event discriminator for a host viewport resize event.
pub const HID_EVENT_RESIZE: u32 = 4;
/// Event discriminator for a direct Unicode/IME character event.
pub const HID_EVENT_CHAR: u32 = 5;
/// Event discriminator for a two-finger pinch-to-zoom delta event (`code_or_buttons` =
/// `scale_delta_milli`, `x` = `center_x`, `y` = `center_y`).
pub const HID_EVENT_PINCH_ZOOM: u32 = 6;

/// Neutral pinch-zoom scale factor in milli-units (`1000` = `1.0x`).
pub const PINCH_ZOOM_SCALE_NEUTRAL_MILLI: i32 = 1000;
/// Minimum allowed per-event pinch-zoom scale factor in milli-units (`0.25x`).
pub const PINCH_ZOOM_SCALE_MIN_MILLI: i32 = 250;
/// Maximum allowed per-event pinch-zoom scale factor in milli-units (`4.0x`).
pub const PINCH_ZOOM_SCALE_MAX_MILLI: i32 = 4000;

/// Ring-3 framebuffer geometry returned by [`HROS_SYS_FB_INFO`] (never exposes raw MMIO PA).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3FbInfo {
    /// Active framebuffer width in pixels.
    pub width: i64,
    /// Active framebuffer height in pixels.
    pub height: i64,
    /// Active framebuffer scanline stride in bytes.
    pub pitch: i64,
    /// Bits per pixel (`32`).
    pub bpp: i64,
}

/// Ring-3 framebuffer presentation descriptor passed to [`HROS_SYS_FB_PRESENT`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3FbPresentReq {
    /// User-space pointer to the source `BGRA8888` pixel buffer.
    pub src_ptr: u64,
    /// Source scanline stride in bytes.
    pub src_pitch: i64,
    /// Frame width in pixels.
    pub width: i64,
    /// Frame height in pixels.
    pub height: i64,
}

/// Ring-3 keyboard/mouse event packet returned by [`HROS_SYS_HID_POLL`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ring3HidEvent {
    /// Event discriminator (`HID_EVENT_*`).
    pub kind: u32,
    /// Reserved alignment padding.
    pub reserved: u32,
    /// Scancode, character codepoint, mouse button bitmask, or pinch `scale_delta_milli`.
    pub code_or_buttons: i64,
    /// Pointer X coordinate, wheel dX, viewport width, or pinch focal X.
    pub x: i64,
    /// Pointer Y coordinate, wheel dY, viewport height, or pinch focal Y.
    pub y: i64,
}

/// Well-known [`SYS_PORT_LOOKUP`] service identifier for the userspace filesystem server.
pub const SERVICE_ID_FS: i64 = 1;
/// Well-known [`SYS_PORT_LOOKUP`] service identifier for the userspace network server.
pub const SERVICE_ID_NET: i64 = 2;
/// Well-known [`SYS_PORT_LOOKUP`] service identifier for the GUI compositor service.
pub const SERVICE_ID_GUI: i64 = 3;
/// Well-known [`SYS_PORT_LOOKUP`] service identifier for the VirtIO-GPU service.
pub const SERVICE_ID_GPU: i64 = 4;

/// Packed result written to user memory by `SYS_PORT_LOOKUP(service_id, out_ptr)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ServicePortCap {
    /// Resolved IPC port identifier.
    pub port_id: i64,
    /// Badged capability token minted for the calling process.
    pub cap_token: i64,
}

/// `arch_prctl` action code setting user `GS_BASE`.
pub const ARCH_SET_GS: i64 = 4097; // 0x1001
/// `arch_prctl` action code setting user `FS_BASE`.
pub const ARCH_SET_FS: i64 = 4098; // 0x1002
/// `arch_prctl` action code reading user `FS_BASE`.
pub const ARCH_GET_FS: i64 = 4099; // 0x1003
/// `arch_prctl` action code reading user `GS_BASE`.
pub const ARCH_GET_GS: i64 = 4100; // 0x1004
/// Alternate `arch_prctl` action code reading user `GS_BASE`.
pub const ARCH_GET_GS_ALT: i64 = 4101; // 0x1005

/// POSIX errno: Operation not permitted (`EPERM`).
pub const EPERM: i64 = 1;
/// POSIX errno: No such file or directory (`ENOENT`).
pub const ENOENT: i64 = 2;
/// POSIX errno: No such process (`ESRCH`).
pub const ESRCH: i64 = 3;
/// POSIX errno: Input/output error (`EIO`).
pub const EIO: i64 = 5;
/// POSIX errno: Bad file descriptor (`EBADF`).
pub const EBADF: i64 = 9;
/// POSIX errno: Out of memory (`ENOMEM`).
pub const ENOMEM: i64 = 12;
/// POSIX errno: Permission denied (`EACCES`).
pub const EACCES: i64 = 13;
/// POSIX errno: Bad address (`EFAULT`).
pub const EFAULT: i64 = 14;
/// POSIX errno: Device or resource busy (`EBUSY`).
pub const EBUSY: i64 = 16;
/// POSIX errno: File or object exists (`EEXIST`).
pub const EEXIST: i64 = 17;
/// POSIX errno: No such device (`ENODEV`).
pub const ENODEV: i64 = 19;
/// POSIX errno: Invalid argument (`EINVAL`).
pub const EINVAL: i64 = 22;
/// POSIX errno: Function not implemented (`ENOSYS`).
pub const ENOSYS: i64 = 38;
/// POSIX errno: Connection or operation timed out (`ETIMEDOUT`).
pub const ETIMEDOUT: i64 = 110;
