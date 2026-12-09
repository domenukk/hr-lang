//! `wasi:sockets/ip-name-lookup@0.3.0` — RFC 1035 / RFC 5452 hardened DNS A-record resolver.
//!
//! Enforces active [`crate::wasi::WasiNetPolicy`], CSPRNG transaction IDs, strict UDP sender
//! verification (`src_ip == resolver_ip && src_port == 53`), header invariants (`QR == 1`,
//! `OPCODE == 0`, `TC == 0`, `RCODE == 0`, `QDCOUNT == 1`), case-insensitive echoed `QNAME`
//! + `QTYPE == A` + `QCLASS == IN` verification, bounded backward-only compression pointers,
//! and post-resolution `WasiNetPolicy` filtering against DNS rebinding.

use alloc::vec::Vec;

use super::{ErrorCode, IpAddress, IpAddressFamily, IpSocketAddress, UdpSocket, WasiResult};

/// DNS header size in bytes.
const DNS_HEADER_SIZE: usize = 12;
/// DNS query type A (IPv4 address).
const DNS_TYPE_A: u16 = 1;
/// DNS class IN (Internet).
const DNS_CLASS_IN: u16 = 1;
/// DNS resolver address: `8.8.8.8` in big-endian `u32`.
pub(crate) const DNS_RESOLVER_ADDR: u32 = 0x0808_0808;
/// DNS resolver UDP port.
pub(crate) const DNS_RESOLVER_PORT: u16 = 53;
/// Maximum DNS response buffer size.
const DNS_BUF_SIZE: usize = 512;
/// Maximum RFC 1035 DNS label length in octets.
const DNS_MAX_LABEL_LEN: usize = 63;
/// Maximum RFC 1035 wire QNAME length in octets (including length octets + root `0`).
const DNS_MAX_QNAME_WIRE_LEN: usize = 255;
/// Maximum compression-pointer hops allowed while decoding any DNS domain name.
const DNS_MAX_POINTER_HOPS: usize = 16;

const DNS_FLAG1_QR: u8 = 0x80;
const DNS_FLAG1_OPCODE_MASK: u8 = 0x78;
const DNS_FLAG1_TC: u8 = 0x02;
const DNS_FLAG2_RCODE_MASK: u8 = 0x0F;

static DNS_TXID_SEQ: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(1);

/// Generate an unpredictable 16-bit DNS transaction ID from the SHA-256 CSPRNG.
pub(crate) fn next_dns_txid() -> u16 {
    let seq = DNS_TXID_SEQ.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mut rand_bytes = [0u8; 8];
    crate::wasi_p3::random::fill_csprng_bytes(&mut rand_bytes);
    let raw = u64::from_le_bytes(rand_bytes) ^ ((seq as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let folded = ((raw >> 48) as u16) ^ ((raw >> 16) as u16) ^ seq.rotate_left(5);
    if folded == 0 || folded == 0x1234 {
        folded.wrapping_add(0x2711)
    } else {
        folded
    }
}

/// Encode a domain name as DNS QNAME labels, rejecting empty (`0`), control, or `> 63`-byte labels.
pub(crate) fn encode_qname(name: &str, buf: &mut Vec<u8>) -> WasiResult<()> {
    let trimmed = match name.strip_suffix('.') {
        Some(stripped) => stripped,
        None => name,
    };
    if trimmed.is_empty() {
        return Err(ErrorCode::Inval);
    }
    let start_len = buf.len();
    for label in trimmed.split('.') {
        if label.is_empty()
            || label.len() > DNS_MAX_LABEL_LEN
            || label.bytes().any(|b| b <= b' ' || b == 0x7F)
        {
            buf.truncate(start_len);
            return Err(ErrorCode::Inval);
        }
        buf.push(label.len() as u8);
        buf.extend_from_slice(label.as_bytes());
    }
    buf.push(0);
    if buf.len() - start_len > DNS_MAX_QNAME_WIRE_LEN {
        buf.truncate(start_len);
        return Err(ErrorCode::Inval);
    }
    Ok(())
}

/// Build a DNS query packet for an A record lookup with a CSPRNG transaction ID.
pub(crate) fn build_dns_query(name: &str) -> WasiResult<(u16, Vec<u8>)> {
    let txid = next_dns_txid();
    let mut pkt = Vec::new();
    pkt.extend_from_slice(&txid.to_be_bytes());
    pkt.extend_from_slice(&[0x01, 0x00]); // RD = 1
    pkt.extend_from_slice(&[0x00, 0x01]); // QDCOUNT = 1
    pkt.extend_from_slice(&[0x00, 0x00]); // ANCOUNT = 0
    pkt.extend_from_slice(&[0x00, 0x00]); // NSCOUNT = 0
    pkt.extend_from_slice(&[0x00, 0x00]); // ARCOUNT = 0
    encode_qname(name, &mut pkt)?;
    pkt.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
    pkt.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    Ok((txid, pkt))
}

/// Decode a DNS domain name into canonical uncompressed wire format while returning the offset
/// immediately following the name in `pkt`. Rejects loops, forward pointers, truncated labels,
/// and reserved RFC 1035 label type bits (`0x40` / `0x80`).
fn decode_dns_wire_name(
    pkt: &[u8],
    start_offset: usize,
    wire_out: &mut [u8; DNS_MAX_QNAME_WIRE_LEN],
) -> WasiResult<(usize, usize)> {
    let mut pos = start_offset;
    let mut after_name: Option<usize> = None;
    let mut out_len = 0usize;
    let mut hops = 0usize;

    loop {
        if pos >= pkt.len() {
            return Err(ErrorCode::Io);
        }
        let tag = pkt[pos];
        if tag == 0 {
            if out_len >= wire_out.len() {
                return Err(ErrorCode::Io);
            }
            wire_out[out_len] = 0;
            out_len += 1;
            let end_off = match after_name {
                Some(off) => off,
                None => pos + 1,
            };
            return Ok((end_off, out_len));
        }
        match tag & 0xC0 {
            0x00 => {
                let label_len = tag as usize;
                let label_end = pos
                    .checked_add(1 + label_len)
                    .filter(|&e| e <= pkt.len())
                    .ok_or(ErrorCode::Io)?;
                if out_len + 1 + label_len >= wire_out.len() {
                    return Err(ErrorCode::Io);
                }
                wire_out[out_len] = tag;
                wire_out[out_len + 1..out_len + 1 + label_len]
                    .copy_from_slice(&pkt[pos + 1..label_end]);
                out_len += 1 + label_len;
                pos = label_end;
            }
            0xC0 => {
                if pos + 1 >= pkt.len() || hops >= DNS_MAX_POINTER_HOPS {
                    return Err(ErrorCode::Io);
                }
                let target = (((tag & 0x3F) as usize) << 8) | (pkt[pos + 1] as usize);
                if target < DNS_HEADER_SIZE || target >= pos {
                    return Err(ErrorCode::Io);
                }
                if after_name.is_none() {
                    after_name = Some(pos + 2);
                }
                pos = target;
                hops += 1;
            }
            _ => return Err(ErrorCode::Io),
        }
    }
}

#[cfg(test)]
fn skip_dns_name(response: &[u8], mut offset: usize) -> usize {
    loop {
        if offset >= response.len() {
            break;
        }
        let len = response[offset] as usize;
        if len == 0 {
            offset += 1;
            break;
        }
        if len & 0xC0 == 0xC0 {
            offset = (offset + 2).min(response.len());
            break;
        }
        offset = offset.saturating_add(1 + len).min(response.len());
    }
    offset
}

fn wire_qnames_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .all(|(&x, &y)| x.eq_ignore_ascii_case(&y))
}

/// Validate a DNS wire response against header invariants (`QR==1`, `OPCODE==0`, `TC==0`,
/// `RCODE==0`, `QDCOUNT==1`), optional `(expected_txid, expected_qname)`, and optional peer
/// `(src_ip, src_port) == (expected_ip, expected_port)`.
pub(crate) fn validate_and_parse_dns_response(
    response: &[u8],
    len: usize,
    expected_query: Option<(u16, &str)>,
    peer_check: Option<((u32, u16), (u32, u16))>,
) -> WasiResult<Vec<IpAddress>> {
    if let Some(((src_ip, src_port), (exp_ip, exp_port))) = peer_check {
        if src_ip != exp_ip || src_port != exp_port {
            crate::platform::debug(b"[P3-DNS] rejected spoofed DNS responder IP/port\n");
            return Err(ErrorCode::Perm);
        }
    }
    let pkt = &response[..len.min(response.len())];
    if pkt.len() < DNS_HEADER_SIZE {
        return Err(ErrorCode::Io);
    }
    if let Some((exp_txid, _)) = expected_query {
        if u16::from_be_bytes([pkt[0], pkt[1]]) != exp_txid {
            crate::platform::debug(b"[P3-DNS] mismatched DNS transaction ID\n");
            return Err(ErrorCode::Io);
        }
    }
    let flags1 = pkt[2];
    let flags2 = pkt[3];
    // Require QR == 1 (response), OPCODE == 0 (QUERY), TC == 0 (not truncated).
    if (flags1 & DNS_FLAG1_QR) == 0
        || (flags1 & DNS_FLAG1_OPCODE_MASK) != 0
        || (flags1 & DNS_FLAG1_TC) != 0
    {
        return Err(ErrorCode::Io);
    }
    // Require RCODE == 0 (NOERROR).
    let rcode = flags2 & DNS_FLAG2_RCODE_MASK;
    if rcode != 0 {
        return Err(if rcode == 3 {
            ErrorCode::NoEnt
        } else {
            ErrorCode::Io
        });
    }
    // Require QDCOUNT == 1 and ANCOUNT >= 1.
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]);
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;
    if qdcount != 1 {
        return Err(ErrorCode::Io);
    }
    if ancount == 0 {
        return Err(ErrorCode::NoEnt);
    }

    let mut echoed_qname = [0u8; DNS_MAX_QNAME_WIRE_LEN];
    let (mut offset, echoed_len) = decode_dns_wire_name(pkt, DNS_HEADER_SIZE, &mut echoed_qname)?;
    if offset + 4 > pkt.len() {
        return Err(ErrorCode::Io);
    }
    let qtype = u16::from_be_bytes([pkt[offset], pkt[offset + 1]]);
    let qclass = u16::from_be_bytes([pkt[offset + 2], pkt[offset + 3]]);
    offset += 4;
    if qtype != DNS_TYPE_A || qclass != DNS_CLASS_IN {
        return Err(ErrorCode::Io);
    }
    if let Some((_, query_name)) = expected_query {
        let mut expected_wire = Vec::new();
        encode_qname(query_name, &mut expected_wire)?;
        if !wire_qnames_eq_ignore_case(&echoed_qname[..echoed_len], &expected_wire) {
            crate::platform::debug(b"[P3-DNS] echoed QNAME does not match query\n");
            return Err(ErrorCode::Io);
        }
    }

    let mut addresses = Vec::new();
    let mut owner_wire = [0u8; DNS_MAX_QNAME_WIRE_LEN];
    for _ in 0..ancount {
        let (after_owner, _owner_len) = decode_dns_wire_name(pkt, offset, &mut owner_wire)?;
        offset = after_owner;
        if offset + 10 > pkt.len() {
            return Err(ErrorCode::Io);
        }
        let rtype = u16::from_be_bytes([pkt[offset], pkt[offset + 1]]);
        let rclass = u16::from_be_bytes([pkt[offset + 2], pkt[offset + 3]]);
        let rdlength = u16::from_be_bytes([pkt[offset + 8], pkt[offset + 9]]) as usize;
        offset += 10;
        let rdata_end = offset
            .checked_add(rdlength)
            .filter(|&e| e <= pkt.len())
            .ok_or(ErrorCode::Io)?;
        if rtype == DNS_TYPE_A && rclass == DNS_CLASS_IN {
            if rdlength != 4 {
                return Err(ErrorCode::Io);
            }
            addresses.push(IpAddress::Ipv4((
                pkt[offset],
                pkt[offset + 1],
                pkt[offset + 2],
                pkt[offset + 3],
            )));
        }
        offset = rdata_end;
    }

    if addresses.is_empty() {
        return Err(ErrorCode::NoEnt);
    }
    Ok(addresses)
}

/// Parse A records from a bounded DNS response packet slice after enforcing RFC 1035 header
/// invariants (`QR==1`, `OPCODE==0`, `RCODE==0`, `QDCOUNT==1`, `QTYPE==A`, `QCLASS==IN`).
#[cfg(test)]
pub(crate) fn parse_dns_response(response: &[u8], len: usize) -> WasiResult<Vec<IpAddress>> {
    validate_and_parse_dns_response(response, len, None, None)
}

/// `resolve-addresses(name: string) -> result<list<ip-address>, error-code>`
///
/// Enforces `WasiNetPolicy` both before contacting the resolver and on every returned A record,
/// and verifies sender `(src_ip, src_port) == (8.8.8.8, 53)`, TXID, `QR`, `RCODE`, `QDCOUNT`,
/// and echoed `QNAME`.
pub fn resolve_addresses(name: &str) -> WasiResult<Vec<IpAddress>> {
    let policy = crate::wasi::active_net_policy();
    if let Err(errno) = crate::wasi::validate_tcp_connect_addr(policy, DNS_RESOLVER_ADDR) {
        let msg = alloc::format!("[P3-DNS] resolver blocked by net policy (errno={errno})\n");
        crate::platform::debug(msg.as_bytes());
        return Err(ErrorCode::Perm);
    }
    let (txid, query) = build_dns_query(name)?;
    let sock = UdpSocket::create(IpAddressFamily::Ipv4)?;

    let resolver_ip = DNS_RESOLVER_ADDR.to_be_bytes();
    let resolver = IpSocketAddress::ipv4(
        resolver_ip[0],
        resolver_ip[1],
        resolver_ip[2],
        resolver_ip[3],
        DNS_RESOLVER_PORT,
    );
    sock.sendto(&query, resolver)?;

    let mut response = [0u8; DNS_BUF_SIZE];
    let (received, src_ip, src_port) = sock.recvfrom_with_peer(&mut response)?;
    if received < DNS_HEADER_SIZE || received > response.len() {
        crate::platform::debug(b"[P3-DNS] truncated DNS response\n");
        return Err(ErrorCode::Io);
    }

    let raw_addrs = validate_and_parse_dns_response(
        &response[..received],
        received,
        Some((txid, name)),
        Some(((src_ip, src_port), (DNS_RESOLVER_ADDR, DNS_RESOLVER_PORT))),
    )?;
    let mut allowed = Vec::with_capacity(raw_addrs.len());
    for addr in raw_addrs {
        if let IpAddress::Ipv4((a, b, c, d)) = addr {
            let ip_u32 = u32::from_be_bytes([a, b, c, d]);
            match crate::wasi::validate_tcp_connect_addr(policy, ip_u32) {
                Ok(()) => allowed.push(addr),
                Err(errno) => {
                    let msg = alloc::format!(
                        "[P3-DNS] filtered disallowed IPv4 answer (errno={errno})\n"
                    );
                    crate::platform::debug(msg.as_bytes());
                }
            }
        }
    }
    if allowed.is_empty() {
        return Err(ErrorCode::Perm);
    }
    Ok(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_qname_simple_domain() {
        let mut buf = Vec::new();
        encode_qname("example.com", &mut buf).unwrap();
        assert_eq!(buf[0], 7);
        assert_eq!(&buf[1..8], b"example");
        assert_eq!(buf[8], 3);
        assert_eq!(&buf[9..12], b"com");
        assert_eq!(buf[12], 0);
        assert_eq!(buf.len(), 13);
    }

    #[test]
    fn test_skip_dns_name_labels_and_pointer() {
        let name = b"\x03www\x07example\x03com\x00extra";
        assert_eq!(skip_dns_name(name, 0), 17);
        assert_eq!(skip_dns_name(b"\xC0\x0Crest", 0), 2);
        assert_eq!(skip_dns_name(&[], 0), 0);
    }

    #[test]
    fn test_build_dns_query_structure_and_distinct_txids() {
        let (txid, pkt) = build_dns_query("hr-os.dev").unwrap();
        assert!(pkt.len() > DNS_HEADER_SIZE);
        assert_ne!(txid, 0x1234);
        assert_eq!([pkt[0], pkt[1]], txid.to_be_bytes());
        assert_eq!(&pkt[2..6], &[0x01, 0x00, 0x00, 0x01]);
        assert_eq!(u16::from_be_bytes([pkt[6], pkt[7]]), 0);
        assert_eq!(pkt[12], 5);

        let (id2, pkt2) = build_dns_query("example.org").unwrap();
        assert_eq!(pkt2[12], 7);
        assert_ne!(txid, id2);
    }

    fn make_valid_dns_a_response(txid: u16, qname: &str, ip: [u8; 4]) -> Vec<u8> {
        let mut resp = Vec::new();
        resp.extend_from_slice(&txid.to_be_bytes());
        resp.extend_from_slice(&[0x81, 0x80]); // QR=1, RD=1, RA=1, RCODE=0
        resp.extend_from_slice(&[0x00, 0x01]); // QDCOUNT=1
        resp.extend_from_slice(&[0x00, 0x01]); // ANCOUNT=1
        resp.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
        encode_qname(qname, &mut resp).unwrap();
        resp.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
        resp.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
        resp.extend_from_slice(&[0xC0, 0x0C]);
        resp.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
        resp.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
        resp.extend_from_slice(&300u32.to_be_bytes());
        resp.extend_from_slice(&4u16.to_be_bytes());
        resp.extend_from_slice(&ip);
        resp
    }

    #[test]
    fn test_parse_dns_response_valid_multiple_cname_and_nxdomain() {
        let resp = make_valid_dns_a_response(0x4567, "test.example", [93, 184, 216, 34]);
        let parsed = validate_and_parse_dns_response(
            &resp,
            resp.len(),
            Some((0x4567, "TEST.EXAMPLE")),
            Some((
                (DNS_RESOLVER_ADDR, DNS_RESOLVER_PORT),
                (DNS_RESOLVER_ADDR, DNS_RESOLVER_PORT),
            )),
        )
        .unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(matches!(parsed[0], IpAddress::Ipv4((93, 184, 216, 34))));

        // Reject QR==0 (query reflected back as response).
        let mut qr0 = resp.clone();
        qr0[2] &= !DNS_FLAG1_QR;
        assert!(validate_and_parse_dns_response(
            &qr0,
            qr0.len(),
            Some((0x4567, "test.example")),
            None
        )
        .is_err());

        // Reject non-zero RCODE (SERVFAIL = 2, NXDOMAIN = 3) even if spoofed ANCOUNT=1 present!
        let mut rcode_bad = resp.clone();
        rcode_bad[3] = (rcode_bad[3] & 0xF0) | 2;
        assert!(validate_and_parse_dns_response(
            &rcode_bad,
            rcode_bad.len(),
            Some((0x4567, "test.example")),
            None
        )
        .is_err());
        rcode_bad[3] = (rcode_bad[3] & 0xF0) | 3;
        assert_eq!(
            validate_and_parse_dns_response(
                &rcode_bad,
                rcode_bad.len(),
                Some((0x4567, "test.example")),
                None
            )
            .err(),
            Some(ErrorCode::NoEnt)
        );

        // Reject QDCOUNT != 1 (0 or 2).
        let mut qd0 = resp.clone();
        qd0[4..6].copy_from_slice(&0u16.to_be_bytes());
        assert!(parse_dns_response(&qd0, qd0.len()).is_err());
        let mut qd2 = resp.clone();
        qd2[4..6].copy_from_slice(&2u16.to_be_bytes());
        assert!(parse_dns_response(&qd2, qd2.len()).is_err());

        // Reject mismatched echoed QNAME (cache-poisoning attempt).
        assert!(validate_and_parse_dns_response(
            &resp,
            resp.len(),
            Some((0x4567, "victim.example")),
            None,
        )
        .is_err());

        // Reject spoofed source IP or non-53 source port.
        assert_eq!(
            validate_and_parse_dns_response(
                &resp,
                resp.len(),
                Some((0x4567, "test.example")),
                Some((
                    (0x0101_0101, DNS_RESOLVER_PORT),
                    (DNS_RESOLVER_ADDR, DNS_RESOLVER_PORT)
                )),
            )
            .err(),
            Some(ErrorCode::Perm)
        );
        assert_eq!(
            validate_and_parse_dns_response(
                &resp,
                resp.len(),
                Some((0x4567, "test.example")),
                Some((
                    (DNS_RESOLVER_ADDR, 5353),
                    (DNS_RESOLVER_ADDR, DNS_RESOLVER_PORT)
                )),
            )
            .err(),
            Some(ErrorCode::Perm)
        );

        // Reject self-referential compression pointer loop.
        let mut ptr_loop = resp.clone();
        let ans_off = 12 + 14 + 4;
        ptr_loop[ans_off] = 0xC0;
        ptr_loop[ans_off + 1] = ans_off as u8;
        assert!(parse_dns_response(&ptr_loop, ptr_loop.len()).is_err());

        assert!(parse_dns_response(&[0u8; 4], 4).is_err());
    }

    #[test]
    fn test_parse_dns_response_multiple_a_and_cname_skip() {
        let mut resp = Vec::new();
        resp.extend_from_slice(&[0x12, 0x34, 0x81, 0x80, 0x00, 0x01, 0x00, 0x02, 0, 0, 0, 0]);
        resp.extend_from_slice(b"\x01x\x00");
        resp.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
        resp.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
        // CNAME -> "y"
        resp.extend_from_slice(&[
            0xC0, 0x0C, 0x00, 0x05, 0x00, 0x01, 0, 0, 1, 0x2C, 0, 3, 1, b'y', 0,
        ]);
        // A -> 172.16.0.42
        resp.extend_from_slice(&[
            0xC0, 0x0C, 0x00, 0x01, 0x00, 0x01, 0, 0, 0, 0x3C, 0, 4, 172, 16, 0, 42,
        ]);
        let out = parse_dns_response(&resp, resp.len()).unwrap();
        assert_eq!(out.len(), 1);
        assert!(matches!(out[0], IpAddress::Ipv4((172, 16, 0, 42))));
    }
}
