//! `wasi:sockets@0.3.0` — TCP and UDP socket support.
//!
//! Socket resources wrap the HR-OS kernel's TCP/UDP stack. In P3, sockets
//! use `stream<T>` and `async func` for I/O — we implement these as
//! synchronous blocking operations.
//!
//! The kernel provides `hr_tcp_*` / `hr_udp_*` FFI functions compiled from
//! HR-Lang. We call these through the platform HAL or directly via extern "C"
//! declarations.

use alloc::vec::Vec;

use super::{ByteStream, ErrorCode, Future, WasiResult};

// ── Types from wasi:sockets/types@0.3.0 ─────────────────────────────────────

/// IP address family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum IpAddressFamily {
    Ipv4 = 0,
    Ipv6 = 1,
}

/// IPv4 address as 4 bytes.
pub type Ipv4Address = (u8, u8, u8, u8);

/// IPv6 address as 8 u16 segments.
pub type Ipv6Address = (u16, u16, u16, u16, u16, u16, u16, u16);

/// IP address (v4 or v6).
#[derive(Debug, Clone, Copy)]
pub enum IpAddress {
    Ipv4(Ipv4Address),
    Ipv6(Ipv6Address),
}

/// IPv4 socket address (port + address).
#[derive(Debug, Clone, Copy)]
pub struct Ipv4SocketAddress {
    pub port: u16,
    pub address: Ipv4Address,
}

/// IPv6 socket address.
#[derive(Debug, Clone, Copy)]
pub struct Ipv6SocketAddress {
    pub port: u16,
    pub flow_info: u32,
    pub address: Ipv6Address,
    pub scope_id: u32,
}

/// IP socket address (v4 or v6).
#[derive(Debug, Clone, Copy)]
pub enum IpSocketAddress {
    Ipv4(Ipv4SocketAddress),
    Ipv6(Ipv6SocketAddress),
}

impl IpSocketAddress {
    /// Get the port number.
    pub fn port(&self) -> u16 {
        match self {
            IpSocketAddress::Ipv4(a) => a.port,
            IpSocketAddress::Ipv6(a) => a.port,
        }
    }

    /// Create a simple IPv4 address.
    pub fn ipv4(a: u8, b: u8, c: u8, d: u8, port: u16) -> Self {
        IpSocketAddress::Ipv4(Ipv4SocketAddress {
            port,
            address: (a, b, c, d),
        })
    }
}

/// A UDP datagram with sender address.
pub struct Datagram {
    pub data: Vec<u8>,
    pub remote_address: IpSocketAddress,
}

// ── Shared helpers ──────────────────────────────────────────────────────────

/// Convert an IPv4 address tuple to a big-endian u32.
fn ipv4_to_u32(addr: Ipv4Address) -> u32 {
    ((addr.0 as u32) << 24) | ((addr.1 as u32) << 16) | ((addr.2 as u32) << 8) | (addr.3 as u32)
}

/// Extract IPv4 address and port from an IpSocketAddress, returning NotSup for IPv6.
fn extract_ipv4(addr: IpSocketAddress) -> WasiResult<(u32, u16)> {
    match addr {
        IpSocketAddress::Ipv4(a) => Ok((ipv4_to_u32(a.address), a.port)),
        IpSocketAddress::Ipv6(_) => Err(ErrorCode::NotSup),
    }
}

// ── TCP Socket resource ─────────────────────────────────────────────────────

/// Kernel TCP socket FFI routed through the platform HAL.
mod kernel {
    use crate::platform;

    pub unsafe fn tcp_create() -> i64 {
        platform::tcp_socket_create()
    }
    pub unsafe fn tcp_bind(sock: i64, addr: u32, port: u16) -> i64 {
        platform::tcp_bind(sock as i32, addr, port)
    }
    pub unsafe fn tcp_listen(sock: i64, backlog: u32) -> i64 {
        platform::tcp_listen(sock as i32, backlog as i32)
    }
    pub unsafe fn tcp_accept(sock: i64) -> i64 {
        platform::tcp_accept(sock as i32)
    }
    pub unsafe fn tcp_connect(sock: i64, addr: u32, port: u16) -> i64 {
        platform::tcp_connect(sock as i32, addr, port)
    }
    pub unsafe fn tcp_send(sock: i64, buf: *const u8, len: usize) -> i64 {
        platform::tcp_send(sock as i32, core::slice::from_raw_parts(buf, len))
    }
    pub unsafe fn tcp_close(sock: i64) -> i64 {
        platform::fd_close(sock as i32)
    }
}

/// Default TCP keep-alive idle time in nanoseconds (2 hours).
const DEFAULT_KEEP_ALIVE_IDLE_NS: u64 = 7_200_000_000_000;
/// Default TCP keep-alive interval in nanoseconds (75 seconds).
const DEFAULT_KEEP_ALIVE_INTERVAL_NS: u64 = 75_000_000_000;
/// Default TCP keep-alive probe count.
const DEFAULT_KEEP_ALIVE_COUNT: u32 = 9;
/// Default IP hop limit (TTL).
const DEFAULT_HOP_LIMIT: u8 = 64;
/// Default receive buffer size in bytes (64 KiB).
const DEFAULT_RECV_BUFFER_SIZE: u64 = 65_536;
/// Default send buffer size in bytes (64 KiB).
const DEFAULT_SEND_BUFFER_SIZE: u64 = 65_536;

/// A TCP socket resource.
///
/// In P3, `listen()` returns `stream<tcp-socket>` (accepted connections as
/// a stream). We implement this as blocking accept-per-call.
pub struct TcpSocket {
    /// Kernel socket handle (-1 = not created).
    handle: i64,
    /// Address family.
    family: IpAddressFamily,
    /// Whether the socket is listening.
    listening: bool,
    /// Local address (set after bind).
    local_addr: Option<IpSocketAddress>,
    /// Remote address (set after connect/accept).
    remote_addr: Option<IpSocketAddress>,
    /// Whether TCP keep-alive is enabled.
    keep_alive_enabled: bool,
    /// Keep-alive idle time in nanoseconds.
    keep_alive_idle_time: u64,
    /// Keep-alive interval in nanoseconds.
    keep_alive_interval: u64,
    /// Keep-alive probe count.
    keep_alive_count: u32,
    /// IP hop limit (TTL).
    hop_limit: u8,
    /// Receive buffer size in bytes.
    recv_buffer_size: u64,
    /// Send buffer size in bytes.
    send_buffer_size: u64,
}

#[inline]
fn check_socket_create_policy() -> WasiResult<()> {
    if crate::wasi::active_net_policy().allows_any_network() {
        Ok(())
    } else {
        Err(ErrorCode::Perm)
    }
}

#[inline]
fn check_bind_policy(ip_u32: u32) -> WasiResult<u32> {
    crate::wasi::validate_tcp_bind_addr(crate::wasi::active_net_policy(), ip_u32).map_err(|errno| {
        let msg = alloc::format!("[P3-SOCK] bind rejected by net policy (errno={errno})\n");
        crate::platform::debug(msg.as_bytes());
        ErrorCode::Perm
    })
}

#[inline]
fn check_connect_policy(ip_u32: u32, port: u16) -> WasiResult<()> {
    if port == 0 {
        return Err(ErrorCode::Inval);
    }
    crate::wasi::validate_tcp_connect_addr(crate::wasi::active_net_policy(), ip_u32).map_err(
        |errno| {
            let msg = alloc::format!("[P3-SOCK] connect rejected by net policy (errno={errno})\n");
            crate::platform::debug(msg.as_bytes());
            ErrorCode::Perm
        },
    )
}

impl TcpSocket {
    /// `create(address-family) -> result<tcp-socket, error-code>`
    pub fn create(family: IpAddressFamily) -> WasiResult<Self> {
        check_socket_create_policy()?;
        let handle = unsafe { kernel::tcp_create() };
        if handle < 0 {
            crate::platform::debug(b"[P3-SOCK] tcp_create failed\n");
            return Err(ErrorCode::Io);
        }
        Ok(TcpSocket {
            handle,
            family,
            listening: false,
            local_addr: None,
            remote_addr: None,
            keep_alive_enabled: false,
            keep_alive_idle_time: DEFAULT_KEEP_ALIVE_IDLE_NS,
            keep_alive_interval: DEFAULT_KEEP_ALIVE_INTERVAL_NS,
            keep_alive_count: DEFAULT_KEEP_ALIVE_COUNT,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        })
    }

    /// `bind(local-address) -> result<_, error-code>`
    pub fn bind(&mut self, addr: IpSocketAddress) -> WasiResult<()> {
        let (ip_u32, port) = extract_ipv4(addr)?;
        let effective_ip = check_bind_policy(ip_u32)?;
        let result = unsafe { kernel::tcp_bind(self.handle, effective_ip, port) };
        if result < 0 {
            crate::platform::debug(b"[P3-SOCK] tcp_bind failed\n");
            return Err(ErrorCode::Access);
        }
        let eff_bytes = effective_ip.to_be_bytes();
        self.local_addr = Some(IpSocketAddress::ipv4(
            eff_bytes[0],
            eff_bytes[1],
            eff_bytes[2],
            eff_bytes[3],
            port,
        ));
        Ok(())
    }

    /// `listen() -> result<stream<tcp-socket>, error-code>`
    pub fn listen(&mut self) -> WasiResult<()> {
        if !crate::wasi::active_net_policy().allow_bind {
            return Err(ErrorCode::Perm);
        }
        let result = unsafe { kernel::tcp_listen(self.handle, 16) };
        if result < 0 {
            crate::platform::debug(b"[P3-SOCK] tcp_listen failed\n");
            return Err(ErrorCode::Access);
        }
        self.listening = true;
        Ok(())
    }

    /// Accept a connection (blocking). Returns a new TcpSocket for the client.
    /// This is the blocking implementation of iterating `stream<tcp-socket>`.
    pub fn accept(&self) -> WasiResult<TcpSocket> {
        if !crate::wasi::active_net_policy().allow_bind {
            return Err(ErrorCode::Perm);
        }
        if !self.listening {
            return Err(ErrorCode::Inval);
        }
        let client = unsafe { kernel::tcp_accept(self.handle) };
        if client < 0 {
            crate::platform::debug(b"[P3-SOCK] tcp_accept failed\n");
            return Err(ErrorCode::Io);
        }
        Ok(TcpSocket {
            handle: client,
            family: self.family,
            listening: false,
            local_addr: self.local_addr,
            remote_addr: None,
            keep_alive_enabled: false,
            keep_alive_idle_time: DEFAULT_KEEP_ALIVE_IDLE_NS,
            keep_alive_interval: DEFAULT_KEEP_ALIVE_INTERVAL_NS,
            keep_alive_count: DEFAULT_KEEP_ALIVE_COUNT,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        })
    }

    /// `connect(remote-address) -> result<_, error-code>` (async in P3, blocking here)
    pub fn connect(&mut self, addr: IpSocketAddress) -> WasiResult<()> {
        let (ip_u32, port) = extract_ipv4(addr)?;
        check_connect_policy(ip_u32, port)?;
        let result = unsafe { kernel::tcp_connect(self.handle, ip_u32, port) };
        if result < 0 {
            crate::platform::debug(b"[P3-SOCK] tcp_connect failed\n");
            return Err(ErrorCode::Io);
        }
        self.remote_addr = Some(addr);
        Ok(())
    }

    /// `send(data: stream<u8>) -> future<result<_, error-code>>`
    ///
    /// Sends data over the connection. Blocking.
    pub fn send(&self, data: &[u8]) -> Future<WasiResult<()>> {
        let result = unsafe { kernel::tcp_send(self.handle, data.as_ptr(), data.len()) };
        if result < 0 {
            Future::ready(Err(ErrorCode::Io))
        } else {
            Future::ready(Ok(()))
        }
    }

    /// `receive() -> (stream<u8>, future<result<_, error-code>>)`
    ///
    /// Returns a stream for reading data from the connection.
    pub fn receive(&self) -> (ByteStream, Future<WasiResult<()>>) {
        // ByteStream backed by the socket fd
        (
            ByteStream::from_fd(self.handle as i32),
            Future::ready(Ok(())),
        )
    }

    /// `get-local-address() -> result<ip-socket-address, error-code>`
    pub fn get_local_address(&self) -> WasiResult<IpSocketAddress> {
        self.local_addr.ok_or(ErrorCode::Inval)
    }

    /// `get-remote-address() -> result<ip-socket-address, error-code>`
    pub fn get_remote_address(&self) -> WasiResult<IpSocketAddress> {
        self.remote_addr.ok_or(ErrorCode::Inval)
    }

    /// `get-is-listening() -> bool`
    pub fn get_is_listening(&self) -> bool {
        self.listening
    }

    /// `get-address-family() -> ip-address-family`
    pub fn get_address_family(&self) -> IpAddressFamily {
        self.family
    }

    /// `set-listen-backlog-size(value) -> result<_, error-code>`
    ///
    /// Sets the backlog size. Only meaningful before `listen()` is called;
    /// this is a software-side setting with no kernel call.
    pub fn set_listen_backlog_size(&mut self, _value: u64) -> WasiResult<()> {
        if self.listening {
            crate::platform::debug(b"[P3-SOCK] set_listen_backlog_size after listen\n");
            return Err(ErrorCode::Inval);
        }
        Ok(())
    }

    /// `shutdown(how) -> result<_, error-code>`
    ///
    /// Shuts down the socket by closing its kernel handle.
    pub fn shutdown(&mut self) -> WasiResult<()> {
        if self.handle < 0 {
            crate::platform::debug(b"[P3-SOCK] shutdown on invalid handle\n");
            return Err(ErrorCode::BadF);
        }
        unsafe {
            kernel::tcp_close(self.handle);
        }
        self.handle = -1;
        Ok(())
    }

    /// `get-keep-alive-enabled() -> bool`
    pub fn get_keep_alive_enabled(&self) -> bool {
        self.keep_alive_enabled
    }

    /// `set-keep-alive-enabled(value)`
    pub fn set_keep_alive_enabled(&mut self, value: bool) {
        self.keep_alive_enabled = value;
    }

    /// `get-keep-alive-idle-time() -> u64` (nanoseconds)
    pub fn get_keep_alive_idle_time(&self) -> u64 {
        self.keep_alive_idle_time
    }

    /// `set-keep-alive-idle-time(value)` (nanoseconds)
    pub fn set_keep_alive_idle_time(&mut self, value: u64) {
        self.keep_alive_idle_time = value;
    }

    /// `get-keep-alive-interval() -> u64` (nanoseconds)
    pub fn get_keep_alive_interval(&self) -> u64 {
        self.keep_alive_interval
    }

    /// `set-keep-alive-interval(value)` (nanoseconds)
    pub fn set_keep_alive_interval(&mut self, value: u64) {
        self.keep_alive_interval = value;
    }

    /// `get-keep-alive-count() -> u32`
    pub fn get_keep_alive_count(&self) -> u32 {
        self.keep_alive_count
    }

    /// `set-keep-alive-count(value)`
    pub fn set_keep_alive_count(&mut self, value: u32) {
        self.keep_alive_count = value;
    }

    /// `get-hop-limit() -> u8`
    pub fn get_hop_limit(&self) -> u8 {
        self.hop_limit
    }

    /// `set-hop-limit(value)`
    pub fn set_hop_limit(&mut self, value: u8) {
        self.hop_limit = value;
    }

    /// `get-receive-buffer-size() -> u64`
    pub fn get_receive_buffer_size(&self) -> u64 {
        self.recv_buffer_size
    }

    /// `set-receive-buffer-size(value)`
    pub fn set_receive_buffer_size(&mut self, value: u64) {
        self.recv_buffer_size = value;
    }

    /// `get-send-buffer-size() -> u64`
    pub fn get_send_buffer_size(&self) -> u64 {
        self.send_buffer_size
    }

    /// `set-send-buffer-size(value)`
    pub fn set_send_buffer_size(&mut self, value: u64) {
        self.send_buffer_size = value;
    }
}

impl Drop for TcpSocket {
    fn drop(&mut self) {
        if self.handle >= 0 {
            unsafe {
                kernel::tcp_close(self.handle);
            }
            self.handle = -1;
        }
    }
}

// ── UDP Socket resource ─────────────────────────────────────────────────────

/// Kernel UDP socket FFI routed through the platform HAL.
mod udp_kernel {
    use crate::platform;

    pub unsafe fn udp_create() -> i64 {
        platform::udp_socket_create()
    }
    pub unsafe fn udp_bind(sock: i64, addr: u32, port: u16) -> i64 {
        platform::udp_bind(sock as i32, addr, port)
    }
    pub unsafe fn udp_sendto(sock: i64, data: &[u8], addr: u32, port: u16) -> i64 {
        platform::udp_sendto(sock as i32, data, addr, port)
    }
    pub unsafe fn udp_recvfrom(sock: i64, buf: &mut [u8]) -> i64 {
        platform::udp_recvfrom(sock as i32, buf)
    }
    pub unsafe fn udp_recvfrom_addr(sock: i64, buf: &mut [u8]) -> Result<(usize, u32, u16), i64> {
        platform::udp_recvfrom_addr(sock as i32, buf)
    }
    pub unsafe fn udp_close(sock: i64) -> i64 {
        platform::fd_close(sock as i32)
    }
}

/// A UDP socket resource.
///
/// In P3, UDP uses `stream<datagram>` — we implement as blocking
/// sendto/recvfrom per call.
pub struct UdpSocket {
    /// Kernel socket handle (-1 = not created).
    handle: i64,
    /// Address family.
    family: IpAddressFamily,
    /// Local address (set after bind).
    local_addr: Option<IpSocketAddress>,
    /// Remote address (set after connect).
    remote_addr: Option<IpSocketAddress>,
    /// IP hop limit (TTL).
    hop_limit: u8,
    /// Receive buffer size in bytes.
    recv_buffer_size: u64,
    /// Send buffer size in bytes.
    send_buffer_size: u64,
}

impl UdpSocket {
    /// `create(address-family) -> result<udp-socket, error-code>`
    pub fn create(family: IpAddressFamily) -> WasiResult<Self> {
        check_socket_create_policy()?;
        let handle = unsafe { udp_kernel::udp_create() };
        if handle < 0 {
            crate::platform::debug(b"[P3-SOCK] udp_create failed\n");
            return Err(ErrorCode::Io);
        }
        Ok(UdpSocket {
            handle,
            family,
            local_addr: None,
            remote_addr: None,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        })
    }

    /// `bind(local-address) -> result<_, error-code>`
    pub fn bind(&mut self, addr: IpSocketAddress) -> WasiResult<()> {
        let (ip_u32, port) = extract_ipv4(addr)?;
        let effective_ip = check_bind_policy(ip_u32)?;
        let result = unsafe { udp_kernel::udp_bind(self.handle, effective_ip, port) };
        if result < 0 {
            crate::platform::debug(b"[P3-SOCK] udp_bind failed\n");
            return Err(ErrorCode::Access);
        }
        let eff_bytes = effective_ip.to_be_bytes();
        self.local_addr = Some(IpSocketAddress::ipv4(
            eff_bytes[0],
            eff_bytes[1],
            eff_bytes[2],
            eff_bytes[3],
            port,
        ));
        Ok(())
    }

    /// `connect(remote-address) -> result<_, error-code>`
    pub fn connect(&mut self, addr: IpSocketAddress) -> WasiResult<()> {
        let (ip_u32, port) = extract_ipv4(addr)?;
        check_connect_policy(ip_u32, port)?;
        self.remote_addr = Some(addr);
        Ok(())
    }

    /// `disconnect() -> result<_, error-code>`
    pub fn disconnect(&mut self) -> WasiResult<()> {
        self.remote_addr = None;
        Ok(())
    }

    /// Send data to a remote address via UDP (enforces active `WasiNetPolicy`).
    pub fn sendto(&self, data: &[u8], remote: IpSocketAddress) -> WasiResult<usize> {
        let (ip_u32, port) = extract_ipv4(remote)?;
        check_connect_policy(ip_u32, port)?;
        let result = unsafe { udp_kernel::udp_sendto(self.handle, data, ip_u32, port) };
        if result < 0 {
            crate::platform::debug(b"[P3-SOCK] udp_sendto failed\n");
            return Err(ErrorCode::Io);
        }
        Ok(result as usize)
    }

    /// `send(data, remote?) -> result<usize, error-code>` (P3 signature)
    ///
    /// Sends data via UDP. If `remote` is `None`, uses the connected
    /// remote address set by `connect()`.
    pub fn send(&self, data: &[u8], remote: Option<IpSocketAddress>) -> WasiResult<usize> {
        let target = match remote {
            Some(addr) => addr,
            None => self.remote_addr.ok_or_else(|| {
                crate::platform::debug(b"[P3-SOCK] udp send: no remote address\n");
                ErrorCode::Inval
            })?,
        };
        self.sendto(data, target)
    }

    /// `receive(buf) -> result<(usize, ip-socket-address), error-code>` (P3 signature)
    ///
    /// Receives data from the UDP socket. Returns bytes read and the
    /// sender address. Since the kernel recvfrom doesn't return the sender
    /// address, we use the connected remote or a zeroed address.
    pub fn receive(&self, buf: &mut [u8]) -> WasiResult<(usize, IpSocketAddress)> {
        let result = unsafe { udp_kernel::udp_recvfrom(self.handle, buf) };
        if result < 0 {
            crate::platform::debug(b"[P3-SOCK] udp_recvfrom failed\n");
            return Err(ErrorCode::Io);
        }
        let sender = self
            .remote_addr
            .unwrap_or_else(|| IpSocketAddress::ipv4(0, 0, 0, 0, 0));
        Ok((result as usize, sender))
    }

    /// Receive data from the UDP socket together with verified `(src_ipv4_be, src_port)`.
    pub(crate) fn recvfrom_with_peer(&self, buf: &mut [u8]) -> WasiResult<(usize, u32, u16)> {
        unsafe { udp_kernel::udp_recvfrom_addr(self.handle, buf) }.map_err(|rc| {
            let msg = alloc::format!("[P3-SOCK] udp_recvfrom_addr failed (rc={rc})\n");
            crate::platform::debug(msg.as_bytes());
            ErrorCode::Io
        })
    }

    /// Receive data from the UDP socket (legacy API without sender address).
    pub fn recvfrom(&self, buf: &mut [u8]) -> WasiResult<usize> {
        let result = unsafe { udp_kernel::udp_recvfrom(self.handle, buf) };
        if result < 0 {
            crate::platform::debug(b"[P3-SOCK] udp_recvfrom failed\n");
            return Err(ErrorCode::Io);
        }
        Ok(result as usize)
    }

    /// `get-local-address() -> result<ip-socket-address, error-code>`
    pub fn get_local_address(&self) -> WasiResult<IpSocketAddress> {
        self.local_addr.ok_or(ErrorCode::Inval)
    }

    /// `get-remote-address() -> result<ip-socket-address, error-code>`
    pub fn get_remote_address(&self) -> WasiResult<IpSocketAddress> {
        self.remote_addr.ok_or(ErrorCode::Inval)
    }

    /// Get the address family of this socket.
    pub fn get_address_family(&self) -> IpAddressFamily {
        self.family
    }

    /// `get-unicast-hop-limit() -> u8`
    pub fn get_unicast_hop_limit(&self) -> u8 {
        self.hop_limit
    }

    /// `set-unicast-hop-limit(value)`
    pub fn set_unicast_hop_limit(&mut self, value: u8) {
        self.hop_limit = value;
    }

    /// `get-receive-buffer-size() -> u64`
    pub fn get_receive_buffer_size(&self) -> u64 {
        self.recv_buffer_size
    }

    /// `set-receive-buffer-size(value)`
    pub fn set_receive_buffer_size(&mut self, value: u64) {
        self.recv_buffer_size = value;
    }

    /// `get-send-buffer-size() -> u64`
    pub fn get_send_buffer_size(&self) -> u64 {
        self.send_buffer_size
    }

    /// `set-send-buffer-size(value)`
    pub fn set_send_buffer_size(&mut self, value: u64) {
        self.send_buffer_size = value;
    }
}

impl Drop for UdpSocket {
    fn drop(&mut self) {
        if self.handle >= 0 {
            unsafe {
                udp_kernel::udp_close(self.handle);
            }
            self.handle = -1;
        }
    }
}

// ── DNS resolution ──────────────────────────────────────────────────────────

/// `wasi:sockets/ip-name-lookup@0.3.0`
pub mod ip_name_lookup;

#[cfg(test)]
mod sockets_tests;
