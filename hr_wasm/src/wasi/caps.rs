//! Per-instance WASI descriptor capability table and IPv4 network allow-policy.

use super::{ERRNO_INVAL, ERRNO_NOTCAPABLE};

pub(super) const STDIN_GUEST_FD: usize = 0;
pub(super) const STDOUT_GUEST_FD: usize = 1;
pub(super) const STDERR_GUEST_FD: usize = 2;
pub(super) const PREOPEN_GUEST_FD: usize = 3;
pub(super) const FIRST_DYNAMIC_GUEST_FD: usize = 4;

/// Maximum virtual descriptors per [`super::WasiCtx`] capability table.
pub const MAX_WASI_FDS: usize = 64;

const WASI_FILETYPE_CHARACTER_DEVICE: u8 = 2;
const WASI_FILETYPE_DIRECTORY: u8 = 3;
const WASI_FILETYPE_REGULAR_FILE: u8 = 4;
const WASI_FILETYPE_SOCKET_STREAM: u8 = 6;

const WASI_P1_RIGHT_FD_DATASYNC: u64 = 1 << 0;
const WASI_P1_RIGHT_FD_READ: u64 = 1 << 1;
const WASI_P1_RIGHT_FD_SEEK: u64 = 1 << 2;
const WASI_P1_RIGHT_FD_SYNC: u64 = 1 << 4;
const WASI_P1_RIGHT_FD_TELL: u64 = 1 << 5;
const WASI_P1_RIGHT_FD_WRITE: u64 = 1 << 6;
const WASI_P1_RIGHT_PATH_OPEN: u64 = 1 << 13;
const WASI_P1_RIGHT_FD_FILESTAT_GET: u64 = 1 << 21;

const MIN_TCP_PORT: i32 = 1;
const MAX_TCP_PORT: i32 = 65_535;
const IPV4_LOOPBACK_LOCALHOST: u32 = 0x7F00_0001;

/// Virtual descriptor resource kind tracked in [`super::WasiCtx`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WasiFdKind {
    Closed = 0,
    Stdin = 1,
    Stdout = 2,
    Stderr = 3,
    PreopenDir = 4,
    RegularFile = 5,
    TcpSocket = 6,
}

impl WasiFdKind {
    #[inline]
    pub(super) const fn wasi_filetype(self) -> u8 {
        match self {
            Self::Closed => 0,
            Self::Stdin | Self::Stdout | Self::Stderr => WASI_FILETYPE_CHARACTER_DEVICE,
            Self::PreopenDir => WASI_FILETYPE_DIRECTORY,
            Self::RegularFile => WASI_FILETYPE_REGULAR_FILE,
            Self::TcpSocket => WASI_FILETYPE_SOCKET_STREAM,
        }
    }
}

/// Bitmask of capability rights attached to a virtual descriptor in [`super::WasiCtx`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct WasiFdRights(pub u32);

impl WasiFdRights {
    pub const NONE: Self = Self(0);
    pub const READ: Self = Self(1 << 0);
    pub const WRITE: Self = Self(1 << 1);
    pub const SEEK: Self = Self(1 << 2);
    pub const STAT: Self = Self(1 << 3);
    pub const SYNC: Self = Self(1 << 4);
    pub const PATH_OPEN: Self = Self(1 << 5);
    pub const CLOSE: Self = Self(1 << 6);
    pub const SOCK_BIND: Self = Self(1 << 7);
    pub const SOCK_LISTEN: Self = Self(1 << 8);
    pub const SOCK_ACCEPT: Self = Self(1 << 9);
    pub const SOCK_CONNECT: Self = Self(1 << 10);
    pub const SOCK_SEND: Self = Self(1 << 11);
    pub const SOCK_RECV: Self = Self(1 << 12);

    pub const STDIN_DEFAULT: Self =
        Self(Self::READ.0 | Self::STAT.0 | Self::SYNC.0 | Self::CLOSE.0);
    pub const STDOUT_DEFAULT: Self =
        Self(Self::WRITE.0 | Self::STAT.0 | Self::SYNC.0 | Self::CLOSE.0);
    pub const PREOPEN_DEFAULT: Self =
        Self(Self::STAT.0 | Self::SYNC.0 | Self::PATH_OPEN.0 | Self::CLOSE.0);
    pub const FILE_DEFAULT: Self = Self(
        Self::READ.0 | Self::WRITE.0 | Self::SEEK.0 | Self::STAT.0 | Self::SYNC.0 | Self::CLOSE.0,
    );
    pub const TCP_SOCKET_DEFAULT: Self = Self(
        Self::READ.0
            | Self::WRITE.0
            | Self::STAT.0
            | Self::SYNC.0
            | Self::CLOSE.0
            | Self::SOCK_BIND.0
            | Self::SOCK_LISTEN.0
            | Self::SOCK_ACCEPT.0
            | Self::SOCK_CONNECT.0
            | Self::SOCK_SEND.0
            | Self::SOCK_RECV.0,
    );
    pub const TCP_STREAM_DEFAULT: Self = Self(
        Self::READ.0
            | Self::WRITE.0
            | Self::STAT.0
            | Self::SYNC.0
            | Self::CLOSE.0
            | Self::SOCK_SEND.0
            | Self::SOCK_RECV.0,
    );

    #[inline]
    pub const fn contains(self, required: Self) -> bool {
        (self.0 & required.0) == required.0
    }

    #[inline]
    pub const fn intersect(self, allowed: Self) -> Self {
        Self(self.0 & allowed.0)
    }

    pub(super) const fn to_wasi_p1_rights(self) -> u64 {
        let mut mask = 0u64;
        if self.contains(Self::READ) {
            mask |= WASI_P1_RIGHT_FD_READ;
        }
        if self.contains(Self::WRITE) {
            mask |= WASI_P1_RIGHT_FD_WRITE;
        }
        if self.contains(Self::SEEK) {
            mask |= WASI_P1_RIGHT_FD_SEEK | WASI_P1_RIGHT_FD_TELL;
        }
        if self.contains(Self::SYNC) {
            mask |= WASI_P1_RIGHT_FD_SYNC | WASI_P1_RIGHT_FD_DATASYNC;
        }
        if self.contains(Self::PATH_OPEN) {
            mask |= WASI_P1_RIGHT_PATH_OPEN;
        }
        if self.contains(Self::STAT) {
            mask |= WASI_P1_RIGHT_FD_FILESTAT_GET;
        }
        mask
    }

    /// Translate raw WASI P1 right bits and intersect strictly with `parent_inheriting` so a child
    /// descriptor opened via `path_open` can NEVER gain rights missing from its parent directory.
    pub(super) fn from_wasi_p1_file_rights_clamped(raw: i64, parent_inheriting: Self) -> Self {
        let bits = raw as u64;
        let mut requested = Self::CLOSE.0;
        if (bits & WASI_P1_RIGHT_FD_READ) != 0 {
            requested |= Self::READ.0;
        }
        if (bits & WASI_P1_RIGHT_FD_WRITE) != 0 {
            requested |= Self::WRITE.0;
        }
        if (bits & (WASI_P1_RIGHT_FD_SEEK | WASI_P1_RIGHT_FD_TELL)) != 0 {
            requested |= Self::SEEK.0;
        }
        if (bits & (WASI_P1_RIGHT_FD_SYNC | WASI_P1_RIGHT_FD_DATASYNC)) != 0 {
            requested |= Self::SYNC.0;
        }
        if (bits & WASI_P1_RIGHT_PATH_OPEN) != 0 {
            requested |= Self::PATH_OPEN.0;
        }
        if (bits & WASI_P1_RIGHT_FD_FILESTAT_GET) != 0 {
            requested |= Self::STAT.0;
        }
        Self(requested).intersect(Self(parent_inheriting.0 | Self::CLOSE.0))
    }
}

/// Single slot in a [`super::WasiCtx`] virtual file descriptor capability table.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct WasiFdEntry {
    pub host_fd: i32,
    pub rights: WasiFdRights,
    pub inheriting_rights: WasiFdRights,
    pub kind: WasiFdKind,
    pub owned_host_fd: bool,
}

impl WasiFdEntry {
    pub const CLOSED: Self = Self {
        host_fd: -1,
        rights: WasiFdRights::NONE,
        inheriting_rights: WasiFdRights::NONE,
        kind: WasiFdKind::Closed,
        owned_host_fd: false,
    };
}

/// Configurable IPv4 network capability policy attached to a [`super::WasiCtx`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct WasiNetPolicy {
    /// Permit binding local listening sockets.
    pub allow_bind: bool,
    /// Permit connecting/binding to IPv4 loopback (`127.0.0.0/8`).
    pub allow_loopback: bool,
    /// Permit connecting/binding to RFC 1918 private networks (`10/8`, `172.16/12`, `192.168/16`).
    pub allow_private: bool,
    /// Permit connecting/binding to globally routable unicast IPv4 addresses.
    pub allow_public: bool,
}

impl WasiNetPolicy {
    /// Deny all TCP bind and outbound connect operations.
    pub const DENY_ALL: Self = Self {
        allow_bind: false,
        allow_loopback: false,
        allow_private: false,
        allow_public: false,
    };

    /// Allow local loopback IPC/HTTP while blocking metadata, RFC 1918, multicast, and internet IPs.
    pub const LOOPBACK_ONLY: Self = Self {
        allow_bind: true,
        allow_loopback: true,
        allow_private: false,
        allow_public: false,
    };

    /// Allow outbound connections to public unicast hosts only (blocking loopback, RFC 1918, metadata).
    /// Allow outbound connections to public unicast hosts only (blocking loopback, RFC 1918, metadata).
    pub const PUBLIC_EGRESS_ONLY: Self = Self {
        allow_bind: false,
        allow_loopback: false,
        allow_private: false,
        allow_public: true,
    };

    /// Returns `true` when at least one network capability is enabled.
    #[inline]
    pub const fn allows_any_network(self) -> bool {
        self.allow_bind || self.allow_loopback || self.allow_private || self.allow_public
    }
}

/// Validate that a WASI TCP port argument fits strictly in `1..=65535` without `u16` truncation.
#[inline]
pub fn validate_tcp_port(port: i32) -> Result<u16, i32> {
    if !(MIN_TCP_PORT..=MAX_TCP_PORT).contains(&port) {
        return Err(ERRNO_INVAL);
    }
    Ok(port as u16)
}

/// Returns `true` for IPv4 addresses that are always prohibited as outbound connect targets:
/// `0.0.0.0/8`, link-local/cloud metadata `169.254.0.0/16`, CGNAT `100.64.0.0/10`,
/// IETF/TEST-NET/benchmark ranges, multicast `224.0.0.0/4`, and reserved/broadcast `240.0.0.0/4`.
#[inline]
pub const fn is_prohibited_ipv4(addr: u32) -> bool {
    let [a, b, c, _d] = addr.to_be_bytes();
    a == 0
        || (a == 169 && b == 254)
        || (a == 100 && (b & 0xC0) == 64)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
        || (a == 203 && b == 0 && c == 113)
        || a >= 224
}

#[inline]
const fn is_loopback_ipv4(addr: u32) -> bool {
    addr.to_be_bytes()[0] == 127
}

#[inline]
const fn is_private_rfc1918_ipv4(addr: u32) -> bool {
    let [a, b, _, _] = addr.to_be_bytes();
    a == 10 || (a == 172 && (b & 0xF0) == 16) || (a == 192 && b == 168)
}

/// Validate an outbound IPv4 connect destination against [`WasiNetPolicy`].
pub fn validate_tcp_connect_addr(policy: WasiNetPolicy, addr: u32) -> Result<(), i32> {
    if is_prohibited_ipv4(addr) {
        return Err(ERRNO_NOTCAPABLE);
    }
    if is_loopback_ipv4(addr) {
        return if policy.allow_loopback {
            Ok(())
        } else {
            Err(ERRNO_NOTCAPABLE)
        };
    }
    if is_private_rfc1918_ipv4(addr) {
        return if policy.allow_private {
            Ok(())
        } else {
            Err(ERRNO_NOTCAPABLE)
        };
    }
    if policy.allow_public {
        Ok(())
    } else {
        Err(ERRNO_NOTCAPABLE)
    }
}

/// Validate a local IPv4 bind address against [`WasiNetPolicy`].
///
/// Under loopback-only policy, wildcard `0.0.0.0` is narrowed to `127.0.0.1` so the guest
/// server cannot expose a non-loopback interface while preserving standard WASI server binds.
pub fn validate_tcp_bind_addr(policy: WasiNetPolicy, addr: u32) -> Result<u32, i32> {
    if !policy.allow_bind {
        return Err(ERRNO_NOTCAPABLE);
    }
    if addr == 0 {
        if policy.allow_private || policy.allow_public {
            return Ok(0);
        }
        if policy.allow_loopback {
            return Ok(IPV4_LOOPBACK_LOCALHOST);
        }
        return Err(ERRNO_NOTCAPABLE);
    }
    validate_tcp_connect_addr(policy, addr)?;
    Ok(addr)
}
