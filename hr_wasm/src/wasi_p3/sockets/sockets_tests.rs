#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn test_ip_socket_address_ipv4_construction() {
        let addr = IpSocketAddress::ipv4(192, 168, 1, 42, 443);
        assert_eq!(addr.port(), 443);
        match addr {
            IpSocketAddress::Ipv4(v4) => {
                assert_eq!(v4.address, (192, 168, 1, 42));
                assert_eq!(v4.port, 443);
            }
            _ => panic!("expected IPv4"),
        }
    }

    #[test]
    fn test_ip_address_family_values() {
        assert_eq!(IpAddressFamily::Ipv4 as u8, 0);
        assert_eq!(IpAddressFamily::Ipv6 as u8, 1);
        assert_ne!(IpAddressFamily::Ipv4, IpAddressFamily::Ipv6);
    }

    // ── New tests for Task 2 ────────────────────────────────────────────

    #[test]
    fn test_ipv4_to_u32_loopback() {
        assert_eq!(ipv4_to_u32((127, 0, 0, 1)), 0x7F_00_00_01);
    }

    #[test]
    fn test_ipv4_to_u32_broadcast() {
        assert_eq!(ipv4_to_u32((255, 255, 255, 255)), 0xFF_FF_FF_FF);
    }

    #[test]
    fn test_ipv4_to_u32_zeros() {
        assert_eq!(ipv4_to_u32((0, 0, 0, 0)), 0);
    }

    #[test]
    fn test_ipv4_to_u32_private_network() {
        assert_eq!(ipv4_to_u32((192, 168, 1, 100)), 0xC0A8_0164);
    }

    #[test]
    fn test_extract_ipv4_success() {
        let addr = IpSocketAddress::ipv4(10, 0, 0, 1, 8080);
        let (ip, port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0x0A_00_00_01);
        assert_eq!(port, 8080);
    }

    #[test]
    fn test_extract_ipv4_rejects_ipv6() {
        let addr = IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: 80,
            flow_info: 0,
            address: (0, 0, 0, 0, 0, 0, 0, 1),
            scope_id: 0,
        });
        assert_eq!(extract_ipv4(addr), Err(ErrorCode::NotSup));
    }

    #[test]
    fn test_tcp_socket_option_defaults() {
        // We can't create a real socket (test stubs return -1), so we test
        // the constants directly.
        assert_eq!(DEFAULT_KEEP_ALIVE_IDLE_NS, 7_200_000_000_000);
        assert_eq!(DEFAULT_KEEP_ALIVE_INTERVAL_NS, 75_000_000_000);
        assert_eq!(DEFAULT_KEEP_ALIVE_COUNT, 9);
        assert_eq!(DEFAULT_HOP_LIMIT, 64);
        assert_eq!(DEFAULT_RECV_BUFFER_SIZE, 65_536);
        assert_eq!(DEFAULT_SEND_BUFFER_SIZE, 65_536);
    }

    #[test]
    fn test_datagram_struct_fields() {
        let datagram = Datagram {
            data: alloc::vec![1, 2, 3, 4],
            remote_address: IpSocketAddress::ipv4(10, 0, 0, 1, 53),
        };
        assert_eq!(datagram.data.len(), 4);
        assert_eq!(datagram.remote_address.port(), 53);
    }

    #[test]
    fn test_ipv6_socket_address_construction() {
        let addr = Ipv6SocketAddress {
            port: 443,
            flow_info: 0,
            address: (0x2001, 0x0db8, 0, 0, 0, 0, 0, 1),
            scope_id: 0,
        };
        assert_eq!(addr.port, 443);
        assert_eq!(addr.address.0, 0x2001);
    }

    #[test]
    fn test_ip_socket_address_port_ipv6() {
        let addr = IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: 9090,
            flow_info: 0,
            address: (0, 0, 0, 0, 0, 0, 0, 1),
            scope_id: 0,
        });
        assert_eq!(addr.port(), 9090);
    }

    // ── Comprehensive socket tests ──────────────────────────────────────

    #[test]
    fn test_extract_ipv4_zeros_address() {
        let addr = IpSocketAddress::ipv4(0, 0, 0, 0, 0);
        let (ip, port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0x00_00_00_00);
        assert_eq!(port, 0);
    }

    #[test]
    fn test_extract_ipv4_broadcast_address() {
        let addr = IpSocketAddress::ipv4(255, 255, 255, 255, 65535);
        let (ip, port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0xFF_FF_FF_FF);
        assert_eq!(port, 65535);
    }

    #[test]
    fn test_extract_ipv4_multicast_address() {
        let addr = IpSocketAddress::ipv4(224, 0, 0, 1, 5353);
        let (ip, port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0xE0_00_00_01); // 224.0.0.1
        assert_eq!(port, 5353);
    }

    #[test]
    fn test_ipv6_socket_address_with_flow_info_and_scope() {
        let addr = Ipv6SocketAddress {
            port: 80,
            flow_info: 42,
            address: (0xfe80, 0, 0, 0, 0, 0, 0, 1), // link-local
            scope_id: 5,
        };
        assert_eq!(addr.port, 80);
        assert_eq!(addr.flow_info, 42);
        assert_eq!(addr.scope_id, 5);
        assert_eq!(addr.address.0, 0xfe80);
        assert_eq!(addr.address.7, 1);
    }

    #[test]
    fn test_ipv6_loopback_through_ip_socket_address() {
        let addr = IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: 8080,
            flow_info: 0,
            address: (0, 0, 0, 0, 0, 0, 0, 1), // ::1
            scope_id: 0,
        });
        assert_eq!(addr.port(), 8080);
        // extract_ipv4 should reject IPv6
        assert_eq!(extract_ipv4(addr), Err(ErrorCode::NotSup));
    }

    #[test]
    fn test_datagram_with_different_remote_addresses() {
        let dg1 = Datagram {
            data: alloc::vec![0xDE, 0xAD],
            remote_address: IpSocketAddress::ipv4(192, 168, 0, 1, 1234),
        };
        let dg2 = Datagram {
            data: alloc::vec![0xBE, 0xEF],
            remote_address: IpSocketAddress::ipv4(10, 10, 10, 10, 5678),
        };
        assert_eq!(dg1.remote_address.port(), 1234);
        assert_eq!(dg2.remote_address.port(), 5678);
        assert_eq!(dg1.data, alloc::vec![0xDE, 0xAD]);
        assert_eq!(dg2.data, alloc::vec![0xBE, 0xEF]);
    }

    #[test]
    fn test_datagram_empty_data() {
        let dg = Datagram {
            data: Vec::new(),
            remote_address: IpSocketAddress::ipv4(127, 0, 0, 1, 80),
        };
        assert!(dg.data.is_empty());
    }

    #[test]
    fn test_ip_address_ipv4_variant() {
        let addr = IpAddress::Ipv4((10, 20, 30, 40));
        match addr {
            IpAddress::Ipv4(a) => assert_eq!(a, (10, 20, 30, 40)),
            _ => panic!("expected IPv4"),
        }
    }

    #[test]
    fn test_ip_address_ipv6_variant() {
        let addr = IpAddress::Ipv6((0x2001, 0x0db8, 0, 0, 0, 0, 0, 1));
        match addr {
            IpAddress::Ipv6(a) => {
                assert_eq!(a.0, 0x2001);
                assert_eq!(a.1, 0x0db8);
                assert_eq!(a.7, 1);
            }
            _ => panic!("expected IPv6"),
        }
    }

    #[test]
    fn test_ipv4_to_u32_class_b_network() {
        // 172.16.0.1 — Class B private network
        assert_eq!(ipv4_to_u32((172, 16, 0, 1)), 0xAC_10_00_01);
    }

    #[test]
    fn test_ip_address_family_copy_semantics() {
        let f1 = IpAddressFamily::Ipv4;
        let f2 = f1; // Copy
        assert_eq!(f1, f2);
    }

    #[test]
    fn test_ip_socket_address_ipv4_port_zero() {
        let addr = IpSocketAddress::ipv4(127, 0, 0, 1, 0);
        assert_eq!(addr.port(), 0);
    }

    // ── TCP socket state lifecycle (without kernel) ─────────────────────

    #[test]
    fn test_tcp_socket_struct_initial_state() {
        // Manually construct a TcpSocket to test state fields without
        // requiring kernel calls (which return -1 in test stubs).
        let sock = TcpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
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
        };
        assert!(!sock.get_is_listening());
        assert_eq!(sock.get_address_family(), IpAddressFamily::Ipv4);
        assert!(sock.get_local_address().is_err());
        assert!(sock.get_remote_address().is_err());
        assert!(!sock.get_keep_alive_enabled());
        assert_eq!(sock.get_keep_alive_idle_time(), DEFAULT_KEEP_ALIVE_IDLE_NS);
        assert_eq!(
            sock.get_keep_alive_interval(),
            DEFAULT_KEEP_ALIVE_INTERVAL_NS
        );
        assert_eq!(sock.get_keep_alive_count(), DEFAULT_KEEP_ALIVE_COUNT);
        assert_eq!(sock.get_hop_limit(), DEFAULT_HOP_LIMIT);
        assert_eq!(sock.get_receive_buffer_size(), DEFAULT_RECV_BUFFER_SIZE);
        assert_eq!(sock.get_send_buffer_size(), DEFAULT_SEND_BUFFER_SIZE);
        // Prevent Drop from calling tcp_close on our fake handle.
        core::mem::forget(sock);
    }

    #[test]
    fn test_tcp_socket_set_keep_alive_and_buffers() {
        let mut sock = TcpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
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
        };

        sock.set_keep_alive_enabled(true);
        assert!(sock.get_keep_alive_enabled());

        sock.set_keep_alive_idle_time(3_600_000_000_000); // 1 hour
        assert_eq!(sock.get_keep_alive_idle_time(), 3_600_000_000_000);

        sock.set_keep_alive_interval(30_000_000_000); // 30 seconds
        assert_eq!(sock.get_keep_alive_interval(), 30_000_000_000);

        sock.set_keep_alive_count(5);
        assert_eq!(sock.get_keep_alive_count(), 5);

        sock.set_receive_buffer_size(131_072);
        assert_eq!(sock.get_receive_buffer_size(), 131_072);

        sock.set_send_buffer_size(262_144);
        assert_eq!(sock.get_send_buffer_size(), 262_144);

        core::mem::forget(sock);
    }

    #[test]
    fn test_tcp_socket_hop_limit_set_and_get() {
        let mut sock = TcpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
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
        };
        assert_eq!(sock.get_hop_limit(), 64);
        sock.set_hop_limit(128);
        assert_eq!(sock.get_hop_limit(), 128);
        sock.set_hop_limit(1);
        assert_eq!(sock.get_hop_limit(), 1);
        sock.set_hop_limit(255);
        assert_eq!(sock.get_hop_limit(), 255);
        core::mem::forget(sock);
    }

    #[test]
    fn test_tcp_socket_listening_state_prevents_backlog_change() {
        let mut sock = TcpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
            listening: true, // Already listening
            local_addr: None,
            remote_addr: None,
            keep_alive_enabled: false,
            keep_alive_idle_time: DEFAULT_KEEP_ALIVE_IDLE_NS,
            keep_alive_interval: DEFAULT_KEEP_ALIVE_INTERVAL_NS,
            keep_alive_count: DEFAULT_KEEP_ALIVE_COUNT,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        };
        // Changing backlog after listen should fail
        let result = sock.set_listen_backlog_size(32);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), ErrorCode::Inval);
        core::mem::forget(sock);
    }

    #[test]
    fn test_tcp_socket_not_listening_allows_backlog_change() {
        let mut sock = TcpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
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
        };
        let result = sock.set_listen_backlog_size(32);
        assert!(result.is_ok());
        core::mem::forget(sock);
    }

    #[test]
    fn test_tcp_socket_ipv6_family() {
        let sock = TcpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv6,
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
        };
        assert_eq!(sock.get_address_family(), IpAddressFamily::Ipv6);
        core::mem::forget(sock);
    }

    // ── UDP large payload datagram ──────────────────────────────────────

    #[test]
    fn test_datagram_large_payload() {
        let large_data = alloc::vec![0xCC; 65507]; // Max UDP payload
        let dg = Datagram {
            data: large_data.clone(),
            remote_address: IpSocketAddress::ipv4(192, 168, 1, 1, 9999),
        };
        assert_eq!(dg.data.len(), 65507);
        assert_eq!(dg.data[0], 0xCC);
        assert_eq!(dg.data[65506], 0xCC);
    }

    #[test]
    fn test_datagram_with_structured_payload() {
        // Simulate a DNS-like payload
        let mut payload = Vec::new();
        payload.extend_from_slice(&[0x12, 0x34]); // Transaction ID
        payload.extend_from_slice(&[0x01, 0x00]); // Flags
        payload.extend_from_slice(&[0x00, 0x01]); // Questions
        let dg = Datagram {
            data: payload,
            remote_address: IpSocketAddress::ipv4(8, 8, 8, 8, 53),
        };
        assert_eq!(dg.data.len(), 6);
        assert_eq!(dg.remote_address.port(), 53);
    }

    // ── Socket address for special IPs ──────────────────────────────────

    #[test]
    fn test_socket_address_loopback() {
        let addr = IpSocketAddress::ipv4(127, 0, 0, 1, 8080);
        let (ip, port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0x7F_00_00_01);
        assert_eq!(port, 8080);
    }

    #[test]
    fn test_socket_address_broadcast() {
        let addr = IpSocketAddress::ipv4(255, 255, 255, 255, 12345);
        let (ip, port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0xFF_FF_FF_FF);
        assert_eq!(port, 12345);
    }

    #[test]
    fn test_socket_address_unspecified() {
        let addr = IpSocketAddress::ipv4(0, 0, 0, 0, 8080);
        let (ip, port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0x00_00_00_00);
        assert_eq!(port, 8080);
    }

    #[test]
    fn test_socket_address_link_local() {
        // 169.254.x.x — link-local
        let addr = IpSocketAddress::ipv4(169, 254, 1, 1, 80);
        let (ip, _port) = extract_ipv4(addr).unwrap();
        assert_eq!(ip, 0xA9_FE_01_01);
    }

    // ── IPv6 address family handling ────────────────────────────────────

    #[test]
    fn test_ipv6_unspecified_address() {
        let addr = IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: 80,
            flow_info: 0,
            address: (0, 0, 0, 0, 0, 0, 0, 0), // ::
            scope_id: 0,
        });
        assert_eq!(addr.port(), 80);
        assert_eq!(extract_ipv4(addr), Err(ErrorCode::NotSup));
    }

    #[test]
    fn test_ipv6_multicast_address() {
        let addr = IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: 5353,
            flow_info: 0,
            address: (0xff02, 0, 0, 0, 0, 0, 0, 0xfb), // ff02::fb
            scope_id: 0,
        });
        assert_eq!(addr.port(), 5353);
        match addr {
            IpSocketAddress::Ipv6(v6) => {
                assert_eq!(v6.address.0, 0xff02);
                assert_eq!(v6.address.7, 0xfb);
            }
            _ => panic!("expected IPv6"),
        }
    }

    #[test]
    fn test_ip_address_family_ipv4_vs_ipv6() {
        let v4 = IpAddressFamily::Ipv4;
        let v6 = IpAddressFamily::Ipv6;
        assert_ne!(v4, v6);
        assert_eq!(v4 as u8, 0);
        assert_eq!(v6 as u8, 1);
    }

    // ── UDP socket struct fields ────────────────────────────────────────

    #[test]
    fn test_udp_socket_struct_initial_state() {
        let sock = UdpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
            local_addr: None,
            remote_addr: None,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        };
        assert_eq!(sock.get_address_family(), IpAddressFamily::Ipv4);
        assert!(sock.get_local_address().is_err());
        assert!(sock.get_remote_address().is_err());
        assert_eq!(sock.get_unicast_hop_limit(), DEFAULT_HOP_LIMIT);
        assert_eq!(sock.get_receive_buffer_size(), DEFAULT_RECV_BUFFER_SIZE);
        assert_eq!(sock.get_send_buffer_size(), DEFAULT_SEND_BUFFER_SIZE);
        core::mem::forget(sock);
    }

    #[test]
    fn test_udp_socket_set_hop_limit_and_buffers() {
        let mut sock = UdpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
            local_addr: None,
            remote_addr: None,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        };
        sock.set_unicast_hop_limit(128);
        assert_eq!(sock.get_unicast_hop_limit(), 128);

        sock.set_receive_buffer_size(1_048_576);
        assert_eq!(sock.get_receive_buffer_size(), 1_048_576);

        sock.set_send_buffer_size(2_097_152);
        assert_eq!(sock.get_send_buffer_size(), 2_097_152);
        core::mem::forget(sock);
    }

    #[test]
    fn test_udp_socket_disconnect_clears_remote() {
        let mut sock = UdpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
            local_addr: None,
            remote_addr: Some(IpSocketAddress::ipv4(10, 0, 0, 1, 53)),
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        };
        assert!(sock.get_remote_address().is_ok());
        sock.disconnect().unwrap();
        assert!(sock.get_remote_address().is_err());
        core::mem::forget(sock);
    }

    #[test]
    fn test_udp_socket_connect_sets_remote() {
        let _guard = crate::platform::test_stubs::MockPlatformGuard::acquire();
        let mut sock = UdpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
            local_addr: None,
            remote_addr: None,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        };
        let priv_addr = IpSocketAddress::ipv4(192, 168, 1, 1, 5000);
        // Default DENY_ALL blocks UDP connect.
        assert_eq!(sock.connect(priv_addr).err(), Some(ErrorCode::Perm));
        // Explicit policy allowing private networks permits connect and records remote_addr.
        let mut mem = [0u8; 64];
        let mut ctx = crate::wasi::WasiCtx::with_net_policy(
            mem.as_mut_ptr() as u64,
            mem.len() as u64,
            crate::wasi::WasiNetPolicy {
                allow_bind: false,
                allow_loopback: false,
                allow_private: true,
                allow_public: false,
            },
        );
        unsafe {
            crate::wasi::set_wasi_ctx(&mut ctx as *mut crate::wasi::WasiCtx);
        }
        sock.connect(priv_addr).unwrap();
        let remote = sock.get_remote_address().unwrap();
        assert_eq!(remote.port(), 5000);
        unsafe {
            crate::wasi::set_wasi_ctx(core::ptr::null_mut());
        }
        core::mem::forget(sock);
    }

    #[test]
    fn test_udp_socket_connect_rejects_ipv6() {
        let mut sock = UdpSocket {
            handle: 99,
            family: IpAddressFamily::Ipv4,
            local_addr: None,
            remote_addr: None,
            hop_limit: DEFAULT_HOP_LIMIT,
            recv_buffer_size: DEFAULT_RECV_BUFFER_SIZE,
            send_buffer_size: DEFAULT_SEND_BUFFER_SIZE,
        };
        let v6_addr = IpSocketAddress::Ipv6(Ipv6SocketAddress {
            port: 80,
            flow_info: 0,
            address: (0, 0, 0, 0, 0, 0, 0, 1),
            scope_id: 0,
        });
        assert_eq!(sock.connect(v6_addr), Err(ErrorCode::NotSup));
        core::mem::forget(sock);
    }

    #[test]
    fn test_dns_label_bounds_txid_randomization_and_truncated_slice_clamp() {
        let mut qbuf = alloc::vec::Vec::new();
        assert_eq!(
            ip_name_lookup::encode_qname("", &mut qbuf),
            Err(ErrorCode::Inval)
        );
        assert_eq!(
            ip_name_lookup::encode_qname("bad..domain.com", &mut qbuf),
            Err(ErrorCode::Inval)
        );
        assert_eq!(
            ip_name_lookup::encode_qname(".leading.com", &mut qbuf),
            Err(ErrorCode::Inval)
        );
        let over_63 = alloc::format!("{}.com", "a".repeat(64));
        assert_eq!(
            ip_name_lookup::encode_qname(&over_63, &mut qbuf),
            Err(ErrorCode::Inval)
        );

        let (id1, _) = ip_name_lookup::build_dns_query("alpha.test").unwrap();
        let (id2, _) = ip_name_lookup::build_dns_query("beta.test").unwrap();
        assert_ne!(id1, 0x1234);
        assert_ne!(id1, id2);

        // Place a valid DNS response in a 512-byte buffer, then pass `len = 16` (truncated mid-question):
        // `parse_dns_response` must clamp to `&buf[..16]` and fail instead of reading trailing A record!
        let mut full_buf = [0u8; 512];
        let crafted = [
            0xAB, 0xCD, 0x81, 0x80, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, // hdr
            0x04, b't', b'e', b's', b't', 0x00, 0x00, 0x01, 0x00, 0x01, // question (10B)
            0xC0, 0x0C, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x04, 9, 9, 9, 9,
        ];
        full_buf[..crafted.len()].copy_from_slice(&crafted);
        assert!(
            ip_name_lookup::parse_dns_response(&full_buf, 16).is_err(),
            "parse_dns_response must not read past received length"
        );
        let parsed =
            ip_name_lookup::parse_dns_response(&full_buf[..crafted.len()], crafted.len()).unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(matches!(parsed[0], IpAddress::Ipv4((9, 9, 9, 9))));
    }
}
