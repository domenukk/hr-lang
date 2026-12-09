//! Userspace platform backend with strict compile-time separation between:
//! - `#[cfg(target_os = "none")]`: HR-OS Ring-3 microkernel syscalls (`libhr_common::syscall::*`)
//! - `#[cfg(target_os = "linux")]`: native Linux `x86_64` / `aarch64` syscall numbers & structs

use core::{
    arch::asm,
    sync::atomic::{AtomicU64, Ordering},
};

// ── HR-OS microkernel syscall numbers (`target_os = "none"`) ────────────────

#[cfg(target_os = "none")]
mod os_nr {
    pub const SYS_READ: u64 = libhr_common::syscall::SYS_READ as u64;
    pub const SYS_WRITE: u64 = libhr_common::syscall::SYS_WRITE as u64;
    pub const SYS_EXIT: u64 = libhr_common::syscall::SYS_EXIT as u64;
    pub const SYS_CLOSE: u64 = libhr_common::syscall::SYS_CLOSE as u64;
    pub const SYS_SOCKET: u64 = libhr_common::syscall::SYS_SOCKET as u64;
    pub const SYS_BIND: u64 = libhr_common::syscall::SYS_BIND as u64;
    pub const SYS_LISTEN: u64 = libhr_common::syscall::SYS_LISTEN as u64;
    pub const SYS_ACCEPT: u64 = libhr_common::syscall::SYS_ACCEPT as u64;
    pub const SYS_CONNECT: u64 = libhr_common::syscall::SYS_CONNECT as u64;
    pub const SYS_SEND: u64 = libhr_common::syscall::SYS_SEND as u64;
    pub const SYS_RECV: u64 = libhr_common::syscall::SYS_RECV as u64;
    pub const SYS_OPEN: u64 = libhr_common::syscall::SYS_OPEN as u64;
    pub const SYS_STAT: u64 = libhr_common::syscall::SYS_STAT as u64;
    pub const SYS_SEEK: u64 = libhr_common::syscall::SYS_SEEK as u64;
}

// ── Linux x86_64 & aarch64 syscall numbers (`target_os = "linux"`) ──────────

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod os_nr {
    pub const SYS_READ: u64 = 0;
    pub const SYS_WRITE: u64 = 1;
    pub const SYS_CLOSE: u64 = 3;
    pub const SYS_FSTAT: u64 = 5;
    pub const SYS_LSEEK: u64 = 8;
    pub const SYS_SOCKET: u64 = 41;
    pub const SYS_CONNECT: u64 = 42;
    pub const SYS_ACCEPT: u64 = 43;
    pub const SYS_SENDTO: u64 = 44;
    pub const SYS_RECVFROM: u64 = 45;
    pub const SYS_BIND: u64 = 49;
    pub const SYS_LISTEN: u64 = 50;
    pub const SYS_CLOCK_GETTIME: u64 = 228;
    pub const SYS_EXIT_GROUP: u64 = 231;
    pub const SYS_OPENAT: u64 = 257;
    pub const SYS_GETRANDOM: u64 = 318;
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
mod os_nr {
    pub const SYS_OPENAT: u64 = 56;
    pub const SYS_CLOSE: u64 = 57;
    pub const SYS_LSEEK: u64 = 62;
    pub const SYS_READ: u64 = 63;
    pub const SYS_WRITE: u64 = 64;
    pub const SYS_FSTAT: u64 = 80;
    pub const SYS_EXIT_GROUP: u64 = 94;
    pub const SYS_CLOCK_GETTIME: u64 = 113;
    pub const SYS_SOCKET: u64 = 198;
    pub const SYS_BIND: u64 = 200;
    pub const SYS_LISTEN: u64 = 201;
    pub const SYS_ACCEPT: u64 = 202;
    pub const SYS_CONNECT: u64 = 203;
    pub const SYS_SENDTO: u64 = 206;
    pub const SYS_RECVFROM: u64 = 207;
    pub const SYS_GETRANDOM: u64 = 278;
}

#[cfg(target_os = "linux")]
const CLOCK_MONOTONIC: u64 = 1;
#[cfg(target_os = "linux")]
const NS_PER_SEC: u64 = 1_000_000_000;
#[cfg(target_os = "linux")]
const AT_FDCWD: u64 = (-100i64) as u64;
#[cfg(target_os = "linux")]
const O_RDONLY_NOFOLLOW_CLOEXEC: u64 = 0x80000 | 0x20000;
#[cfg(target_os = "linux")]
const AF_INET: u64 = 2;
#[cfg(target_os = "linux")]
const SOCK_STREAM: u64 = 1;
#[cfg(target_os = "linux")]
const SOCK_DGRAM: u64 = 2;
#[cfg(target_os = "linux")]
const SOCKADDR_IN_LEN: u64 = 16;
#[cfg(target_os = "none")]
const ENOSYS_NEG: i64 = -(libhr_common::syscall::ENOSYS);

// ── Standard file descriptors ───────────────────────────────────────────────

const STDIN_FD: u64 = 0;
const STDOUT_FD: u64 = 1;
const STDERR_FD: u64 = 2;

static RNG_FALLBACK_COUNTER: AtomicU64 = AtomicU64::new(1);

#[cfg(target_os = "linux")]
#[repr(C)]
struct KernelTimespec {
    tv_sec: i64,
    tv_nsec: i64,
}

#[cfg(target_os = "linux")]
#[repr(C)]
struct SockAddrIn {
    sin_family: u16,
    sin_port: u16,
    sin_addr: u32,
    sin_zero: [u8; 8],
}

#[cfg(target_os = "linux")]
impl SockAddrIn {
    #[inline]
    const fn from_ipv4(addr: u32, port: u16) -> Self {
        Self {
            sin_family: AF_INET as u16,
            sin_port: port.to_be(),
            sin_addr: addr.to_be(),
            sin_zero: [0; 8],
        }
    }
}

// ── Low-level syscall helpers ───────────────────────────────────────────────
//
// These are `#[inline(always)]` so the compiler can fold them directly into
// call sites, avoiding function-call overhead on the hot path.

#[cfg(all(target_os = "none", target_arch = "x86_64"))]
#[inline(always)]
unsafe fn syscall0(nr: u64) -> u64 {
    let ret: u64;
    asm!(
        "syscall",
        in("rax") nr,
        lateout("rax") ret,
        out("rcx") _,
        out("r11") _,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(all(target_os = "none", target_arch = "aarch64"))]
#[inline(always)]
unsafe fn syscall0(nr: u64) -> u64 {
    let ret: u64;
    asm!(
        "svc #0",
        in("x8") nr,
        lateout("x0") ret,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn syscall1(nr: u64, a1: u64) -> u64 {
    let ret: u64;
    asm!(
        "syscall",
        in("rax") nr,
        in("rdi") a1,
        lateout("rax") ret,
        out("rcx") _,
        out("r11") _,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn syscall1(nr: u64, a1: u64) -> u64 {
    let ret: u64;
    asm!(
        "svc #0",
        in("x8") nr,
        inlateout("x0") a1 => ret,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn syscall2(nr: u64, a1: u64, a2: u64) -> u64 {
    let ret: u64;
    asm!(
        "syscall",
        in("rax") nr,
        in("rdi") a1,
        in("rsi") a2,
        lateout("rax") ret,
        out("rcx") _,
        out("r11") _,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn syscall2(nr: u64, a1: u64, a2: u64) -> u64 {
    let ret: u64;
    asm!(
        "svc #0",
        in("x8") nr,
        inlateout("x0") a1 => ret,
        in("x1") a2,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn syscall3(nr: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let ret: u64;
    asm!(
        "syscall",
        in("rax") nr,
        in("rdi") a1,
        in("rsi") a2,
        in("rdx") a3,
        lateout("rax") ret,
        out("rcx") _,
        out("r11") _,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn syscall3(nr: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let ret: u64;
    asm!(
        "svc #0",
        in("x8") nr,
        inlateout("x0") a1 => ret,
        in("x1") a2,
        in("x2") a3,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[inline(always)]
unsafe fn syscall6(nr: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64) -> u64 {
    let ret: u64;
    asm!(
        "syscall",
        in("rax") nr,
        in("rdi") a1,
        in("rsi") a2,
        in("rdx") a3,
        in("r10") a4,
        in("r8") a5,
        in("r9") a6,
        lateout("rax") ret,
        out("rcx") _,
        out("r11") _,
        options(nostack, preserves_flags),
    );
    ret
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
#[inline(always)]
unsafe fn syscall6(nr: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64, a6: u64) -> u64 {
    let ret: u64;
    asm!(
        "svc #0",
        in("x8") nr,
        inlateout("x0") a1 => ret,
        in("x1") a2,
        in("x2") a3,
        in("x3") a4,
        in("x4") a5,
        in("x5") a6,
        options(nostack, preserves_flags),
    );
    ret
}

// ── Serial I/O (stdout / stdin) ─────────────────────────────────────────────

/// Write a byte slice to the serial console (stdout, fd 1).
pub fn serial_write(data: &[u8]) {
    unsafe {
        syscall3(
            os_nr::SYS_WRITE,
            STDOUT_FD,
            data.as_ptr() as u64,
            data.len() as u64,
        );
    }
}

/// Read bytes from serial input (stdin, fd 0) into `buf`.
pub fn serial_read(buf: &mut [u8]) -> usize {
    unsafe {
        syscall3(
            os_nr::SYS_READ,
            STDIN_FD,
            buf.as_mut_ptr() as u64,
            buf.len() as u64,
        ) as usize
    }
}

// ── File descriptor operations ──────────────────────────────────────────────

pub fn fd_write(fd: i32, data: &[u8]) -> i64 {
    unsafe {
        syscall3(
            os_nr::SYS_WRITE,
            fd as u64,
            data.as_ptr() as u64,
            data.len() as u64,
        ) as i64
    }
}

pub fn fd_read(fd: i32, buf: &mut [u8]) -> i64 {
    unsafe {
        syscall3(
            os_nr::SYS_READ,
            fd as u64,
            buf.as_mut_ptr() as u64,
            buf.len() as u64,
        ) as i64
    }
}

pub fn fd_close(fd: i32) -> i64 {
    unsafe { syscall1(os_nr::SYS_CLOSE, fd as u64) as i64 }
}

pub fn fd_seek(fd: i32, offset: i64, whence: i32) -> i64 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall3(os_nr::SYS_SEEK, fd as u64, offset as u64, whence as u64) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        syscall3(os_nr::SYS_LSEEK, fd as u64, offset as u64, whence as u64) as i64
    }
}

pub fn fd_filestat(fd: i32, size_out: &mut u64) -> i32 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall2(os_nr::SYS_STAT, fd as u64, size_out as *mut u64 as u64) as i32
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let mut st = [0u8; 144];
        let rc = syscall2(os_nr::SYS_FSTAT, fd as u64, st.as_mut_ptr() as u64) as i64;
        if rc == 0 {
            let st_size = core::ptr::read_unaligned(st.as_ptr().add(48).cast::<i64>());
            *size_out = st_size.max(0) as u64;
            0
        } else {
            rc as i32
        }
    }
}

pub fn path_open(path: &[u8]) -> i64 {
    if !path.contains(&0) {
        return -(libhr_common::syscall::EINVAL);
    }
    #[cfg(target_os = "none")]
    unsafe {
        syscall1(os_nr::SYS_OPEN, path.as_ptr() as u64) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        syscall6(
            os_nr::SYS_OPENAT,
            AT_FDCWD,
            path.as_ptr() as u64,
            O_RDONLY_NOFOLLOW_CLOEXEC,
            0,
            0,
            0,
        ) as i64
    }
}

// ── Clock ───────────────────────────────────────────────────────────────────

#[inline]
fn hw_cycle_counter() -> u64 {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        core::arch::x86_64::_rdtsc()
    }
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let cnt: u64;
        asm!("mrs {cnt}, cntvct_el0", cnt = out(reg) cnt, options(nomem, nostack, preserves_flags));
        cnt
    }
}

pub fn clock_monotonic_ns() -> u64 {
    #[cfg(target_os = "linux")]
    {
        let mut ts = KernelTimespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let rc = unsafe {
            syscall2(
                os_nr::SYS_CLOCK_GETTIME,
                CLOCK_MONOTONIC,
                core::ptr::addr_of_mut!(ts) as u64,
            ) as i64
        };
        if rc == 0 && ts.tv_sec >= 0 && ts.tv_nsec >= 0 {
            return (ts.tv_sec as u64)
                .saturating_mul(NS_PER_SEC)
                .saturating_add(ts.tv_nsec as u64);
        }
    }
    hw_cycle_counter()
}

// ── Cryptographic Hardware Entropy Fallback (zero address leakage) ──────────

#[cfg(target_arch = "x86_64")]
#[inline]
fn try_hw_rand_u64() -> Option<u64> {
    const CPUID_ECX_RDRAND: u32 = 1 << 30;
    if (core::arch::x86_64::__cpuid(1).ecx & CPUID_ECX_RDRAND) == 0 {
        return None;
    }
    let mut out = 0u64;
    for _ in 0..8 {
        if unsafe { core::arch::x86_64::_rdrand64_step(&mut out) } == 1 {
            return Some(out);
        }
    }
    None
}

#[cfg(not(target_arch = "x86_64"))]
#[inline]
fn try_hw_rand_u64() -> Option<u64> {
    None
}

#[inline]
fn hw_rand_u64_or_zero() -> u64 {
    let Some(v) = try_hw_rand_u64() else {
        return 0;
    };
    v
}

fn fill_sha256_hw_entropy(dst: &mut [u8]) {
    const DOMAIN: &[u8; 16] = b"HRWASM-USR-CSPR1";
    let mut offset = 0usize;
    while offset < dst.len() {
        let seq = RNG_FALLBACK_COUNTER.fetch_add(1, Ordering::Relaxed);
        let hw0 = hw_rand_u64_or_zero();
        let hw1 = hw_rand_u64_or_zero();
        let cyc = hw_cycle_counter();
        let mut seed_block = [0u8; 48];
        seed_block[0..16].copy_from_slice(DOMAIN);
        seed_block[16..24].copy_from_slice(&seq.to_le_bytes());
        seed_block[24..32].copy_from_slice(&hw0.to_le_bytes());
        seed_block[32..40].copy_from_slice(&hw1.to_le_bytes());
        seed_block[40..48].copy_from_slice(&cyc.to_le_bytes());
        let mut digest = crate::wasi_p3::pkg::sha256(&seed_block);
        crate::wasi_p3::random::wipe_secret_bytes(&mut seed_block);
        let take = (dst.len() - offset).min(digest.len());
        dst[offset..offset + take].copy_from_slice(&digest[..take]);
        crate::wasi_p3::random::wipe_secret_bytes(&mut digest);
        offset += take;
    }
}

/// Fill `buf` via Linux `SYS_getrandom` (on `target_os = "linux"`) or hardware-seeded SHA-256
/// CSPRNG (on `target_os = "none"`), never exposing raw stack addresses or unmixed counters.
pub fn random_fill(buf: &mut [u8]) -> usize {
    #[cfg(target_os = "linux")]
    {
        let mut filled = 0usize;
        while filled < buf.len() {
            let rem = &mut buf[filled..];
            let rc = unsafe {
                syscall3(
                    os_nr::SYS_GETRANDOM,
                    rem.as_mut_ptr() as u64,
                    rem.len() as u64,
                    0,
                ) as i64
            };
            if rc > 0 {
                filled = filled.saturating_add((rc as usize).min(rem.len()));
            } else {
                fill_sha256_hw_entropy(rem);
                return buf.len();
            }
        }
        filled
    }
    #[cfg(target_os = "none")]
    {
        fill_sha256_hw_entropy(buf);
        buf.len()
    }
}

// ── Process control & debug ─────────────────────────────────────────────────

pub fn exit(code: i32) -> ! {
    #[cfg(target_os = "none")]
    unsafe {
        syscall1(os_nr::SYS_EXIT, code as u64);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        syscall1(os_nr::SYS_EXIT_GROUP, code as u64);
    }
    loop {
        core::hint::spin_loop();
    }
}

pub fn debug(msg: &[u8]) {
    unsafe {
        syscall3(
            os_nr::SYS_WRITE,
            STDERR_FD,
            msg.as_ptr() as u64,
            msg.len() as u64,
        );
    }
}

pub fn debug_num(val: i64) {
    let mut buf = [0u8; 21];
    let mut pos = buf.len();
    let negative = val < 0;
    let mut abs = if negative {
        (val as u64).wrapping_neg()
    } else {
        val as u64
    };
    loop {
        pos -= 1;
        buf[pos] = b'0' + (abs % 10) as u8;
        abs /= 10;
        if abs == 0 {
            break;
        }
    }
    if negative {
        pos -= 1;
        buf[pos] = b'-';
    }
    debug(&buf[pos..]);
}

// ── TCP networking (OS-gated) ───────────────────────────────────────────────

pub fn tcp_socket_create() -> i64 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall0(os_nr::SYS_SOCKET) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        syscall3(os_nr::SYS_SOCKET, AF_INET, SOCK_STREAM, 0) as i64
    }
}

pub fn tcp_bind(fd: i32, addr: u32, port: u16) -> i64 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall3(os_nr::SYS_BIND, fd as u64, addr as u64, port as u64) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let sa = SockAddrIn::from_ipv4(addr, port);
        syscall3(
            os_nr::SYS_BIND,
            fd as u64,
            core::ptr::addr_of!(sa) as u64,
            SOCKADDR_IN_LEN,
        ) as i64
    }
}

pub fn tcp_listen(fd: i32, backlog: i32) -> i64 {
    unsafe { syscall2(os_nr::SYS_LISTEN, fd as u64, backlog as u64) as i64 }
}

pub fn tcp_accept(fd: i32) -> i64 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall1(os_nr::SYS_ACCEPT, fd as u64) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        syscall3(os_nr::SYS_ACCEPT, fd as u64, 0, 0) as i64
    }
}

pub fn tcp_connect(fd: i32, addr: u32, port: u16) -> i64 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall3(os_nr::SYS_CONNECT, fd as u64, addr as u64, port as u64) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let sa = SockAddrIn::from_ipv4(addr, port);
        syscall3(
            os_nr::SYS_CONNECT,
            fd as u64,
            core::ptr::addr_of!(sa) as u64,
            SOCKADDR_IN_LEN,
        ) as i64
    }
}

pub fn tcp_send(fd: i32, data: &[u8]) -> i64 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall3(
            os_nr::SYS_SEND,
            fd as u64,
            data.as_ptr() as u64,
            data.len() as u64,
        ) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        syscall6(
            os_nr::SYS_SENDTO,
            fd as u64,
            data.as_ptr() as u64,
            data.len() as u64,
            0,
            0,
            0,
        ) as i64
    }
}

pub fn tcp_recv(fd: i32, buf: &mut [u8]) -> i64 {
    #[cfg(target_os = "none")]
    unsafe {
        syscall3(
            os_nr::SYS_RECV,
            fd as u64,
            buf.as_mut_ptr() as u64,
            buf.len() as u64,
        ) as i64
    }
    #[cfg(target_os = "linux")]
    unsafe {
        syscall6(
            os_nr::SYS_RECVFROM,
            fd as u64,
            buf.as_mut_ptr() as u64,
            buf.len() as u64,
            0,
            0,
            0,
        ) as i64
    }
}

// ── UDP networking (Linux `AF_INET`/`SOCK_DGRAM`; `-ENOSYS` on `target_os = "none"`
//    so HR-OS Ring-3 never invokes unrelated microkernel syscall numbers like `SYS_VGA_CLEAR = 41`!) ──

pub fn udp_socket_create() -> i64 {
    #[cfg(target_os = "linux")]
    unsafe {
        syscall3(os_nr::SYS_SOCKET, AF_INET, SOCK_DGRAM, 0) as i64
    }
    #[cfg(target_os = "none")]
    {
        ENOSYS_NEG
    }
}

#[cfg(target_os = "linux")]
pub fn udp_bind(fd: i32, addr: u32, port: u16) -> i64 {
    unsafe {
        let sa = SockAddrIn::from_ipv4(addr, port);
        syscall3(
            os_nr::SYS_BIND,
            fd as u64,
            core::ptr::addr_of!(sa) as u64,
            SOCKADDR_IN_LEN,
        ) as i64
    }
}

#[cfg(target_os = "none")]
pub fn udp_bind(_fd: i32, _addr: u32, _port: u16) -> i64 {
    ENOSYS_NEG
}

#[cfg(target_os = "linux")]
pub fn udp_sendto(fd: i32, data: &[u8], addr: u32, port: u16) -> i64 {
    unsafe {
        let sa = SockAddrIn::from_ipv4(addr, port);
        syscall6(
            os_nr::SYS_SENDTO,
            fd as u64,
            data.as_ptr() as u64,
            data.len() as u64,
            0,
            core::ptr::addr_of!(sa) as u64,
            SOCKADDR_IN_LEN,
        ) as i64
    }
}

#[cfg(target_os = "none")]
pub fn udp_sendto(_fd: i32, _data: &[u8], _addr: u32, _port: u16) -> i64 {
    ENOSYS_NEG
}

pub fn udp_recvfrom(fd: i32, buf: &mut [u8]) -> i64 {
    match udp_recvfrom_addr(fd, buf) {
        Ok((n, _, _)) => n as i64,
        Err(e) => e,
    }
}

/// Receive a UDP datagram together with the kernel-reported `(src_ipv4_be, src_port)`.
#[cfg(target_os = "linux")]
pub fn udp_recvfrom_addr(fd: i32, buf: &mut [u8]) -> Result<(usize, u32, u16), i64> {
    unsafe {
        let mut peer = SockAddrIn::from_ipv4(0, 0);
        let mut peer_len: u32 = SOCKADDR_IN_LEN as u32;
        let rc = syscall6(
            os_nr::SYS_RECVFROM,
            fd as u64,
            buf.as_mut_ptr() as u64,
            buf.len() as u64,
            0,
            core::ptr::addr_of_mut!(peer) as u64,
            core::ptr::addr_of_mut!(peer_len) as u64,
        ) as i64;
        if rc < 0 {
            return Err(rc);
        }
        if peer_len < SOCKADDR_IN_LEN as u32 || peer.sin_family != AF_INET as u16 {
            return Ok((rc as usize, 0, 0));
        }
        Ok((
            rc as usize,
            u32::from_be(peer.sin_addr),
            u16::from_be(peer.sin_port),
        ))
    }
}

/// Receive a UDP datagram together with the kernel-reported `(src_ipv4_be, src_port)`.
#[cfg(target_os = "none")]
pub fn udp_recvfrom_addr(_fd: i32, _buf: &mut [u8]) -> Result<(usize, u32, u16), i64> {
    Err(ENOSYS_NEG)
}

// ── Heap tracking ───────────────────────────────────────────────────────────

pub fn heap_used() -> usize {
    crate::alloc_user::heap_used()
}
