//! ICMP and ICMPv6 echo packets: build and parse.
//!
//! The functions do not allocate, and they do not panic on a truncated buffer.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use thiserror::Error;

use crate::model::HostId;

/// Size of the ICMP and ICMPv6 echo header in bytes.
pub const ICMP_HEADER_LEN: usize = 8;
/// Size of the full token in bytes.
pub const TOKEN_LEN: usize = 28;
/// The first four bytes of a token.
pub const TOKEN_MAGIC: [u8; 4] = *b"PTL1";

const V4_ECHO_REPLY: u8 = 0;
const V4_DEST_UNREACHABLE: u8 = 3;
const V4_ECHO_REQUEST: u8 = 8;
const V4_TIME_EXCEEDED: u8 = 11;
const V6_DEST_UNREACHABLE: u8 = 1;
const V6_PACKET_TOO_BIG: u8 = 2;
const V6_TIME_EXCEEDED: u8 = 3;
const V6_ECHO_REQUEST: u8 = 128;
const V6_ECHO_REPLY: u8 = 129;
const IPV6_HEADER_LEN: usize = 40;
const IPPROTO_ICMP: u8 = 1;
const IPPROTO_ICMPV6: u8 = 58;

/// The IP version of a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Proto {
    /// IPv4 with ICMP.
    V4,
    /// IPv6 with ICMPv6.
    V6,
}

impl Proto {
    /// Returns the IP version of `addr`.
    pub fn of(addr: &IpAddr) -> Self {
        match addr {
            IpAddr::V4(_) => Proto::V4,
            IpAddr::V6(_) => Proto::V6,
        }
    }
}

/// A buffer is too short for the data that its header announces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("The packet was truncated.")]
pub struct Truncated;

/// The token at the start of the echo payload. It ties a reply to one probe of one engine run.
///
/// Layout, all numbers big-endian: magic (4 bytes), nonce (4), host (8), epoch (4),
/// send time (8). A byte pattern `0x00, 0x01, ...` fills the rest of the payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    /// Random number from the start of the engine.
    pub nonce: u32,
    /// The host of the probe.
    pub host: HostId,
    /// The epoch of the host when the engine sent the probe.
    pub epoch: u32,
    /// Send time, `CLOCK_REALTIME` in nanoseconds.
    pub sent_ns: u64,
}

impl Token {
    /// Returns the 28 bytes of the token.
    pub fn to_bytes(&self) -> [u8; TOKEN_LEN] {
        let mut bytes = [0u8; TOKEN_LEN];
        bytes[0..4].copy_from_slice(&TOKEN_MAGIC);
        bytes[4..8].copy_from_slice(&self.nonce.to_be_bytes());
        bytes[8..16].copy_from_slice(&self.host.0.to_be_bytes());
        bytes[16..20].copy_from_slice(&self.epoch.to_be_bytes());
        bytes[20..28].copy_from_slice(&self.sent_ns.to_be_bytes());
        bytes
    }

    /// Returns the token at the start of `payload`.
    ///
    /// Returns `None` if the payload is shorter than [`TOKEN_LEN`] or does not start with
    /// [`TOKEN_MAGIC`].
    pub fn parse(payload: &[u8]) -> Option<Token> {
        let bytes: &[u8; TOKEN_LEN] = payload.get(..TOKEN_LEN)?.try_into().ok()?;
        if bytes[0..4] != TOKEN_MAGIC {
            return None;
        }
        Some(Token {
            nonce: u32::from_be_bytes(bytes[4..8].try_into().ok()?),
            host: HostId(u64::from_be_bytes(bytes[8..16].try_into().ok()?)),
            epoch: u32::from_be_bytes(bytes[16..20].try_into().ok()?),
            sent_ns: u64::from_be_bytes(bytes[20..28].try_into().ok()?),
        })
    }
}

/// Returns the Internet checksum (RFC 1071) of `data`.
pub fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let (pairs, rest) = data.as_chunks::<2>();
    for pair in pairs {
        sum += u32::from(u16::from_be_bytes(*pair));
    }
    if let [last] = rest {
        sum += u32::from(*last) << 8;
    }
    while sum > 0xFFFF {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Writes an echo request into `buf`. The old content of `buf` is lost.
///
/// The payload has `payload_len` bytes: the token, then the byte pattern. If `payload_len` is
/// less than [`TOKEN_LEN`], the token is truncated.
///
/// For IPv4 the function sets the checksum. For IPv6 the checksum field is 0, because the
/// kernel computes it. On Linux datagram sockets the kernel replaces `ident`.
pub fn build_echo_request(
    buf: &mut Vec<u8>,
    proto: Proto,
    ident: u16,
    seq: u16,
    token: &Token,
    payload_len: usize,
) {
    buf.clear();
    buf.reserve(ICMP_HEADER_LEN + payload_len);
    let kind = match proto {
        Proto::V4 => V4_ECHO_REQUEST,
        Proto::V6 => V6_ECHO_REQUEST,
    };
    buf.extend_from_slice(&[kind, 0, 0, 0]);
    buf.extend_from_slice(&ident.to_be_bytes());
    buf.extend_from_slice(&seq.to_be_bytes());

    append_echo_payload(buf, token, payload_len);

    if proto == Proto::V4 {
        let sum = checksum(buf);
        buf[2..4].copy_from_slice(&sum.to_be_bytes());
    }
}

/// Appends the token and fill bytes shared by the wire and the Windows ICMP API.
pub(crate) fn append_echo_payload(buf: &mut Vec<u8>, token: &Token, payload_len: usize) {
    let token = token.to_bytes();
    buf.extend_from_slice(&token[..payload_len.min(TOKEN_LEN)]);
    let pattern_len = payload_len.saturating_sub(TOKEN_LEN);
    buf.extend((0..pattern_len).map(|i| i as u8));
}

/// Sets the time in the token of an echo request that [`build_echo_request`] wrote.
///
/// Call it directly before the send. It also sets the IPv4 checksum again. If the payload
/// has no space for the time, the function changes nothing.
pub fn set_send_time(buf: &mut [u8], proto: Proto, sent_ns: u64) {
    let Some(field) = buf.get_mut(ICMP_HEADER_LEN + 20..ICMP_HEADER_LEN + TOKEN_LEN) else {
        return;
    };
    field.copy_from_slice(&sent_ns.to_be_bytes());
    if proto == Proto::V4 {
        buf[2..4].copy_from_slice(&[0, 0]);
        let sum = checksum(buf);
        buf[2..4].copy_from_slice(&sum.to_be_bytes());
    }
}

/// An ICMP error message for an echo request that this host sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcmpError {
    /// ICMP or ICMPv6 type of the error message.
    pub kind: u8,
    /// ICMP or ICMPv6 code of the error message.
    pub code: u8,
    /// Destination address of the original echo request.
    pub dst: IpAddr,
    /// Identifier of the original echo request.
    pub ident: u16,
    /// Sequence number of the original echo request.
    pub seq: u16,
}

/// The content of a received ICMP or ICMPv6 message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    /// An echo reply.
    EchoReply {
        /// Identifier. On Linux datagram sockets this is the local port.
        ident: u16,
        /// Sequence number.
        seq: u16,
        /// The payload after the ICMP header.
        payload: &'a [u8],
    },
    /// An error message that contains an echo request.
    Error(IcmpError),
    /// A message that the engine does not use.
    Other,
}

/// Parses a buffer that starts with the ICMP or ICMPv6 header.
///
/// Linux datagram sockets and all IPv6 sockets give such a buffer.
pub fn parse_icmp(proto: Proto, buf: &[u8]) -> Result<Message<'_>, Truncated> {
    let header = buf.get(..ICMP_HEADER_LEN).ok_or(Truncated)?;
    let (kind, code) = (header[0], header[1]);
    let body = &buf[ICMP_HEADER_LEN..];
    match (proto, kind) {
        (Proto::V4, V4_ECHO_REPLY) | (Proto::V6, V6_ECHO_REPLY) => Ok(Message::EchoReply {
            ident: u16::from_be_bytes([header[4], header[5]]),
            seq: u16::from_be_bytes([header[6], header[7]]),
            payload: body,
        }),
        (Proto::V4, V4_DEST_UNREACHABLE | V4_TIME_EXCEEDED) => {
            let (ip, inner) = parse_ipv4_header(body)?;
            let inner = inner.get(..ICMP_HEADER_LEN).ok_or(Truncated)?;
            if ip.protocol != IPPROTO_ICMP || inner[0] != V4_ECHO_REQUEST {
                return Ok(Message::Other);
            }
            Ok(Message::Error(IcmpError {
                kind,
                code,
                dst: ip.dst.into(),
                ident: u16::from_be_bytes([inner[4], inner[5]]),
                seq: u16::from_be_bytes([inner[6], inner[7]]),
            }))
        }
        (Proto::V6, V6_DEST_UNREACHABLE | V6_PACKET_TOO_BIG | V6_TIME_EXCEEDED) => {
            let ip = body.get(..IPV6_HEADER_LEN).ok_or(Truncated)?;
            let inner = body
                .get(IPV6_HEADER_LEN..IPV6_HEADER_LEN + ICMP_HEADER_LEN)
                .ok_or(Truncated)?;
            // An extension header in the original packet is not expected for an echo request.
            if ip[6] != IPPROTO_ICMPV6 || inner[0] != V6_ECHO_REQUEST {
                return Ok(Message::Other);
            }
            let dst: [u8; 16] = ip[24..40].try_into().map_err(|_| Truncated)?;
            Ok(Message::Error(IcmpError {
                kind,
                code,
                dst: Ipv6Addr::from(dst).into(),
                ident: u16::from_be_bytes([inner[4], inner[5]]),
                seq: u16::from_be_bytes([inner[6], inner[7]]),
            }))
        }
        _ => Ok(Message::Other),
    }
}

/// The fields of an IPv4 header that the engine uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv4Header {
    /// Source address.
    pub src: Ipv4Addr,
    /// Destination address.
    pub dst: Ipv4Addr,
    /// TTL.
    pub ttl: u8,
    /// Protocol number of the data after the header.
    pub protocol: u8,
}

/// Parses a buffer that starts with an IPv4 header. Returns the header and the data after it.
///
/// A raw IPv4 socket gives such a buffer. The function skips the IP options.
pub fn parse_ipv4_header(buf: &[u8]) -> Result<(Ipv4Header, &[u8]), Truncated> {
    let first = *buf.first().ok_or(Truncated)?;
    let header_len = usize::from(first & 0x0F) * 4;
    if first >> 4 != 4 || header_len < 20 {
        return Err(Truncated);
    }
    let header = buf.get(..header_len).ok_or(Truncated)?;
    let ip = Ipv4Header {
        src: Ipv4Addr::new(header[12], header[13], header[14], header[15]),
        dst: Ipv4Addr::new(header[16], header[17], header[18], header[19]),
        ttl: header[8],
        protocol: header[9],
    };
    Ok((ip, &buf[header_len..]))
}

/// Returns the text for an ICMP or ICMPv6 error. The texts are those of the `ping` command.
pub fn error_text(proto: Proto, kind: u8, code: u8) -> &'static str {
    match (proto, kind, code) {
        (Proto::V4, V4_DEST_UNREACHABLE, 0) => "Destination Net Unreachable",
        (Proto::V4, V4_DEST_UNREACHABLE, 1) => "Destination Host Unreachable",
        (Proto::V4, V4_DEST_UNREACHABLE, 2) => "Destination Protocol Unreachable",
        (Proto::V4, V4_DEST_UNREACHABLE, 3) => "Destination Port Unreachable",
        (Proto::V4, V4_DEST_UNREACHABLE, 4) => "Frag needed and DF set",
        (Proto::V4, V4_DEST_UNREACHABLE, 9 | 10 | 13) => "Packet filtered",
        (Proto::V4, V4_DEST_UNREACHABLE, _) => "Destination Unreachable",
        (Proto::V4, V4_TIME_EXCEEDED, 0) => "Time to live exceeded",
        (Proto::V4, V4_TIME_EXCEEDED, _) => "Frag reassembly time exceeded",
        (Proto::V6, V6_DEST_UNREACHABLE, 0) => "Destination Net Unreachable",
        (Proto::V6, V6_DEST_UNREACHABLE, 1) => "Packet filtered",
        (Proto::V6, V6_DEST_UNREACHABLE, 3) => "Destination Host Unreachable",
        (Proto::V6, V6_DEST_UNREACHABLE, 4) => "Destination Port Unreachable",
        (Proto::V6, V6_DEST_UNREACHABLE, _) => "Destination Unreachable",
        (Proto::V6, V6_PACKET_TOO_BIG, _) => "Packet too big",
        (Proto::V6, V6_TIME_EXCEEDED, 0) => "Time to live exceeded",
        (Proto::V6, V6_TIME_EXCEEDED, _) => "Frag reassembly time exceeded",
        _ => "ICMP error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: Token = Token {
        nonce: 0xA1B2_C3D4,
        host: HostId(0x0102_0304_0506_0708),
        epoch: 9,
        sent_ns: 1_800_000_000_123_456_789,
    };

    fn request(proto: Proto, payload_len: usize) -> Vec<u8> {
        let mut buf = Vec::new();
        build_echo_request(&mut buf, proto, 0x1234, 0x0042, &TOKEN, payload_len);
        buf
    }

    /// Returns `request` as the echo reply that a host sends for it.
    fn reply_for(proto: Proto, request: &[u8]) -> Vec<u8> {
        let mut reply = request.to_vec();
        reply[0] = match proto {
            Proto::V4 => V4_ECHO_REPLY,
            Proto::V6 => V6_ECHO_REPLY,
        };
        reply
    }

    fn ipv4_header(src: [u8; 4], dst: [u8; 4], ttl: u8, options: &[u8]) -> Vec<u8> {
        assert_eq!(options.len() % 4, 0);
        let ihl = 5 + options.len() / 4;
        let mut h = vec![
            0x40 | ihl as u8,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            ttl,
            IPPROTO_ICMP,
            0,
            0,
        ];
        h.extend_from_slice(&src);
        h.extend_from_slice(&dst);
        h.extend_from_slice(options);
        h
    }

    #[test]
    fn checksum_known_vectors() {
        // RFC 1071 section 3: the sum of these words is 0xddf2.
        assert_eq!(
            checksum(&[0x00, 0x01, 0xf2, 0x03, 0xf4, 0xf5, 0xf6, 0xf7]),
            !0xddf2
        );
        // Echo request, identifier 1, sequence 1, no payload.
        assert_eq!(checksum(&[8, 0, 0, 0, 0, 1, 0, 1]), 0xf7fd);
        assert_eq!(checksum(&[]), 0xFFFF);
        // Odd length: the last byte is the high byte of a word.
        assert_eq!(checksum(&[0x01]), !0x0100);
        assert_eq!(checksum(&[0xFF, 0xFF, 0x01]), !0x0100);
    }

    #[test]
    fn ipv4_request_has_a_valid_checksum() {
        for len in [0, 1, 27, 28, 32, 33, 1472] {
            let buf = request(Proto::V4, len);
            assert_eq!(buf.len(), ICMP_HEADER_LEN + len);
            assert_eq!(checksum(&buf), 0, "payload_len {len}");
        }
    }

    #[test]
    fn request_layout() {
        let buf = request(Proto::V4, 32);
        assert_eq!(buf[0], 8);
        assert_eq!(buf[1], 0);
        assert_eq!(&buf[4..8], &[0x12, 0x34, 0x00, 0x42]);
        assert_eq!(&buf[8..12], b"PTL1");
        assert_eq!(&buf[12..16], &[0xA1, 0xB2, 0xC3, 0xD4]);
        assert_eq!(&buf[16..24], &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(&buf[24..28], &[0, 0, 0, 9]);
        assert_eq!(&buf[28..36], &TOKEN.sent_ns.to_be_bytes());
        assert_eq!(&buf[36..40], &[0, 1, 2, 3]);

        let buf = request(Proto::V6, 32);
        assert_eq!(buf[0], 128);
        assert_eq!(
            &buf[2..4],
            &[0, 0],
            "the kernel computes the ICMPv6 checksum"
        );
    }

    #[test]
    fn pattern_wraps_after_255() {
        let buf = request(Proto::V6, TOKEN_LEN + 300);
        let pattern = &buf[ICMP_HEADER_LEN + TOKEN_LEN..];
        assert_eq!(pattern[255], 0xFF);
        assert_eq!(pattern[256], 0x00);
        assert_eq!(pattern[299], 43);
    }

    #[test]
    fn short_payload_truncates_the_token() {
        let buf = request(Proto::V4, 6);
        assert_eq!(
            &buf[ICMP_HEADER_LEN..],
            &[b'P', b'T', b'L', b'1', 0xA1, 0xB2]
        );
        assert_eq!(Token::parse(&buf[ICMP_HEADER_LEN..]), None);
        assert_eq!(request(Proto::V4, 0).len(), ICMP_HEADER_LEN);
    }

    #[test]
    fn build_uses_the_buffer_again() {
        let mut buf = request(Proto::V4, 1000);
        let capacity = buf.capacity();
        build_echo_request(&mut buf, Proto::V6, 1, 2, &TOKEN, 32);
        assert_eq!(buf.len(), ICMP_HEADER_LEN + 32);
        assert_eq!(buf.capacity(), capacity);
    }

    #[test]
    fn set_send_time_changes_the_token_and_the_checksum() {
        let mut buf = request(Proto::V4, 32);
        set_send_time(&mut buf, Proto::V4, 42);
        assert_eq!(checksum(&buf), 0);
        let token = Token::parse(&buf[ICMP_HEADER_LEN..]).unwrap();
        assert_eq!(
            token,
            Token {
                sent_ns: 42,
                ..TOKEN
            }
        );

        let mut short = request(Proto::V4, 27);
        let before = short.clone();
        set_send_time(&mut short, Proto::V4, 42);
        assert_eq!(short, before);
    }

    #[test]
    fn token_round_trip() {
        assert_eq!(Token::parse(&TOKEN.to_bytes()), Some(TOKEN));
        let mut bad = TOKEN.to_bytes();
        bad[0] = b'X';
        assert_eq!(Token::parse(&bad), None);
        assert_eq!(Token::parse(&TOKEN.to_bytes()[..27]), None);
    }

    #[test]
    fn parse_echo_reply() {
        for proto in [Proto::V4, Proto::V6] {
            let reply = reply_for(proto, &request(proto, 32));
            match parse_icmp(proto, &reply).unwrap() {
                Message::EchoReply {
                    ident,
                    seq,
                    payload,
                } => {
                    assert_eq!((ident, seq), (0x1234, 0x0042));
                    assert_eq!(payload.len(), 32);
                    assert_eq!(Token::parse(payload), Some(TOKEN));
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_request_and_the_wrong_version_are_other() {
        assert_eq!(
            parse_icmp(Proto::V4, &request(Proto::V4, 32)),
            Ok(Message::Other)
        );
        // Type 129 is an ICMPv6 echo reply, but not an ICMP message that the engine uses.
        let reply = reply_for(Proto::V6, &request(Proto::V6, 32));
        assert_eq!(parse_icmp(Proto::V4, &reply), Ok(Message::Other));
    }

    #[test]
    fn raw_ipv4_with_header_and_options() {
        let reply = reply_for(Proto::V4, &request(Proto::V4, 32));
        for options in [&[][..], &[1, 1, 1, 1, 1, 1, 1, 0][..]] {
            let mut packet = ipv4_header([192, 0, 2, 1], [192, 0, 2, 99], 57, options);
            packet.extend_from_slice(&reply);
            let (ip, icmp) = parse_ipv4_header(&packet).unwrap();
            assert_eq!(ip.src, Ipv4Addr::new(192, 0, 2, 1));
            assert_eq!(ip.dst, Ipv4Addr::new(192, 0, 2, 99));
            assert_eq!(ip.ttl, 57);
            assert_eq!(ip.protocol, IPPROTO_ICMP);
            assert_eq!(icmp, &reply[..]);
        }
    }

    #[test]
    fn truncated_buffers_do_not_panic() {
        let reply = reply_for(Proto::V4, &request(Proto::V4, 32));
        for len in 0..ICMP_HEADER_LEN {
            assert_eq!(parse_icmp(Proto::V4, &reply[..len]), Err(Truncated));
        }
        let mut packet = ipv4_header([192, 0, 2, 1], [192, 0, 2, 99], 64, &[0; 4]);
        packet.extend_from_slice(&reply);
        for len in 0..24 {
            assert_eq!(parse_ipv4_header(&packet[..len]), Err(Truncated), "{len}");
        }
        assert!(parse_ipv4_header(&packet[..24]).is_ok());
        // Not IPv4, and a header length below the minimum.
        assert_eq!(parse_ipv4_header(&[0x65; 40]), Err(Truncated));
        assert_eq!(parse_ipv4_header(&[0x44; 40]), Err(Truncated));
    }

    fn ipv4_error(kind: u8, code: u8, options: &[u8]) -> Vec<u8> {
        let mut msg = vec![kind, code, 0, 0, 0, 0, 0, 0];
        msg.extend(ipv4_header([192, 0, 2, 99], [198, 51, 100, 7], 1, options));
        // RFC 792: the error holds the first 8 bytes of the original data.
        msg.extend_from_slice(&request(Proto::V4, 32)[..8]);
        msg
    }

    #[test]
    fn ipv4_error_with_embedded_request() {
        for (kind, code, options) in [(3, 1, &[][..]), (11, 0, &[][..]), (3, 4, &[1, 1, 1, 0][..])]
        {
            let msg = ipv4_error(kind, code, options);
            assert_eq!(
                parse_icmp(Proto::V4, &msg),
                Ok(Message::Error(IcmpError {
                    kind,
                    code,
                    dst: "198.51.100.7".parse().unwrap(),
                    ident: 0x1234,
                    seq: 0x0042,
                }))
            );
        }
    }

    #[test]
    fn ipv4_error_truncated_or_for_other_traffic() {
        let msg = ipv4_error(3, 1, &[]);
        for len in ICMP_HEADER_LEN..msg.len() {
            assert_eq!(parse_icmp(Proto::V4, &msg[..len]), Err(Truncated), "{len}");
        }
        // The original packet was UDP.
        let mut udp = msg.clone();
        udp[ICMP_HEADER_LEN + 9] = 17;
        assert_eq!(parse_icmp(Proto::V4, &udp), Ok(Message::Other));
        // The original packet was an echo reply.
        let mut reply = msg;
        reply[ICMP_HEADER_LEN + 20] = V4_ECHO_REPLY;
        assert_eq!(parse_icmp(Proto::V4, &reply), Ok(Message::Other));
    }

    fn ipv6_error(kind: u8, code: u8) -> Vec<u8> {
        let mut msg = vec![kind, code, 0, 0, 0, 0, 0, 0];
        let mut ip = vec![0x60, 0, 0, 0, 0, 40, IPPROTO_ICMPV6, 64];
        ip.extend_from_slice(&"2001:db8::99".parse::<Ipv6Addr>().unwrap().octets());
        ip.extend_from_slice(&"2001:db8:1::7".parse::<Ipv6Addr>().unwrap().octets());
        msg.extend(ip);
        msg.extend(request(Proto::V6, 32));
        msg
    }

    #[test]
    fn ipv6_error_with_embedded_request() {
        for (kind, code) in [(1, 3), (2, 0), (3, 0)] {
            assert_eq!(
                parse_icmp(Proto::V6, &ipv6_error(kind, code)),
                Ok(Message::Error(IcmpError {
                    kind,
                    code,
                    dst: "2001:db8:1::7".parse().unwrap(),
                    ident: 0x1234,
                    seq: 0x0042,
                }))
            );
        }
        let msg = ipv6_error(1, 3);
        for len in ICMP_HEADER_LEN..ICMP_HEADER_LEN + IPV6_HEADER_LEN + ICMP_HEADER_LEN {
            assert_eq!(parse_icmp(Proto::V6, &msg[..len]), Err(Truncated), "{len}");
        }
        let mut tcp = msg;
        tcp[ICMP_HEADER_LEN + 6] = 6;
        assert_eq!(parse_icmp(Proto::V6, &tcp), Ok(Message::Other));
    }

    #[test]
    fn error_texts_are_those_of_ping() {
        assert_eq!(error_text(Proto::V4, 3, 0), "Destination Net Unreachable");
        assert_eq!(error_text(Proto::V4, 3, 1), "Destination Host Unreachable");
        assert_eq!(error_text(Proto::V4, 3, 3), "Destination Port Unreachable");
        assert_eq!(error_text(Proto::V4, 3, 4), "Frag needed and DF set");
        assert_eq!(error_text(Proto::V4, 3, 13), "Packet filtered");
        assert_eq!(error_text(Proto::V4, 11, 0), "Time to live exceeded");
        assert_eq!(error_text(Proto::V6, 1, 3), "Destination Host Unreachable");
        assert_eq!(error_text(Proto::V6, 1, 1), "Packet filtered");
        assert_eq!(error_text(Proto::V6, 3, 0), "Time to live exceeded");
        assert_eq!(error_text(Proto::V6, 200, 0), "ICMP error");
    }

    #[test]
    fn proto_of_address() {
        assert_eq!(Proto::of(&"192.0.2.1".parse().unwrap()), Proto::V4);
        assert_eq!(Proto::of(&"2001:db8::1".parse().unwrap()), Proto::V6);
    }
}
