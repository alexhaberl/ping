//! ICMP send and receive code shared by Linux and Darwin.
use std::io;
use std::mem;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::fd::AsRawFd;
use std::ptr;

use socket2::{SockAddr, Socket};

use super::{BackendEvent, SendOutcome, SendRequest, StartError, Timing};
use crate::packet::{self, Message, Proto, Token};

pub(super) fn is_permission(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(libc::EACCES | libc::EPERM))
}

/// Returns the start result for the open results of the two families.
///
/// The backend starts if one family has a socket. If no family has a socket and one cause
/// is a missing permission, the error is [`StartError::NoIcmpPermission`].
pub(super) fn start_result<T>(v4: &io::Result<T>, v6: &io::Result<T>) -> Result<(), StartError> {
    match (v4, v6) {
        (Ok(_), _) | (_, Ok(_)) => Ok(()),
        (Err(a), Err(b)) => {
            if is_permission(a) {
                Err(StartError::NoIcmpPermission {
                    detail: a.to_string(),
                })
            } else if is_permission(b) {
                Err(StartError::NoIcmpPermission {
                    detail: b.to_string(),
                })
            } else {
                Err(StartError::Socket(a.to_string()))
            }
        }
    }
}

pub(super) fn set_int(
    socket: &Socket,
    level: libc::c_int,
    name: libc::c_int,
    value: libc::c_int,
) -> io::Result<()> {
    // SAFETY: The pointer and the length are those of `value`, which lives for the call.
    let result = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            level,
            name,
            ptr::from_ref(&value).cast(),
            mem::size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn realtime_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid timespec. CLOCK_REALTIME is always available.
    unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

/// The metadata of one received message.
pub(super) struct Received {
    pub(super) len: usize,
    pub(super) src: Option<IpAddr>,
    /// Kernel receive time in nanoseconds since the Unix epoch.
    pub(super) at_ns: Option<u64>,
    pub(super) ttl: Option<u8>,
}

/// Space for the control messages of one `recvmsg` call, with the alignment of `cmsghdr`.
#[repr(C, align(8))]
pub(super) struct ControlBuf(pub(super) [u8; 256]);

/// Receives one message. Returns `None` if the socket has no data.
pub(super) fn recv(socket: &Socket, buf: &mut [u8]) -> io::Result<Option<Received>> {
    // SAFETY: All-zero bytes are a valid sockaddr_storage and a valid msghdr.
    let mut name: libc::sockaddr_storage = unsafe { mem::zeroed() };
    let mut msg: libc::msghdr = unsafe { mem::zeroed() };
    let mut control = ControlBuf([0; 256]);
    let mut iov = libc::iovec {
        iov_base: buf.as_mut_ptr().cast(),
        iov_len: buf.len(),
    };
    msg.msg_name = ptr::from_mut(&mut name).cast();
    msg.msg_namelen = mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.0.as_mut_ptr().cast();
    msg.msg_controllen = control.0.len() as _;

    // SAFETY: `msg` points to `name`, `iov`, and `control`, which live for the call. The
    // kernel writes at most the given lengths.
    let n = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut msg, 0) };
    if n < 0 {
        let err = io::Error::last_os_error();
        return match err.kind() {
            io::ErrorKind::WouldBlock => Ok(None),
            io::ErrorKind::Interrupted => Ok(None),
            _ => Err(err),
        };
    }

    let mut received = Received {
        len: n as usize,
        src: source(&name),
        at_ns: None,
        ttl: None,
    };
    // SAFETY: The CMSG macros read the control buffer that the kernel filled. They stay in
    // `msg_controllen` bytes. CMSG_DATA is not aligned, so the code reads it unaligned.
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
        while !cmsg.is_null() {
            let data = libc::CMSG_DATA(cmsg);
            match ((*cmsg).cmsg_level, (*cmsg).cmsg_type) {
                #[cfg(target_os = "macos")]
                (libc::SOL_SOCKET, libc::SCM_TIMESTAMP) => {
                    let ts: libc::timeval = ptr::read_unaligned(data.cast());
                    received.at_ns =
                        Some(ts.tv_sec as u64 * 1_000_000_000 + ts.tv_usec as u64 * 1000);
                }
                #[cfg(target_os = "linux")]
                (libc::SOL_SOCKET, libc::SCM_TIMESTAMPNS) => {
                    let ts: libc::timespec = ptr::read_unaligned(data.cast());
                    received.at_ns = Some(ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64);
                }
                (libc::IPPROTO_IPV6, libc::IPV6_HOPLIMIT) => {
                    let value: libc::c_int = ptr::read_unaligned(data.cast());
                    received.ttl = u8::try_from(value).ok();
                }
                #[cfg(target_os = "linux")]
                (libc::IPPROTO_IP, libc::IP_TTL) => {
                    let value: libc::c_int = ptr::read_unaligned(data.cast());
                    received.ttl = u8::try_from(value).ok();
                }
                _ => {}
            }
            cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
        }
    }
    Ok(Some(received))
}

/// Returns the address in a socket address that the kernel wrote.
pub(super) fn source(name: &libc::sockaddr_storage) -> Option<IpAddr> {
    match libc::c_int::from(name.ss_family) {
        libc::AF_INET => {
            // SAFETY: The family is AF_INET, so the storage holds a sockaddr_in.
            let addr = unsafe { &*ptr::from_ref(name).cast::<libc::sockaddr_in>() };
            Some(Ipv4Addr::from(addr.sin_addr.s_addr.to_ne_bytes()).into())
        }
        libc::AF_INET6 => {
            // SAFETY: The family is AF_INET6, so the storage holds a sockaddr_in6.
            let addr = unsafe { &*ptr::from_ref(name).cast::<libc::sockaddr_in6>() };
            Some(Ipv6Addr::from(addr.sin6_addr.s6_addr).into())
        }
        _ => None,
    }
}

/// Parses a received message. Returns `None` for a message that the engine does not use.
pub(super) fn to_event(
    proto: Proto,
    ident: Option<u16>,
    data: &[u8],
    received: &Received,
) -> Option<BackendEvent> {
    let mut ttl = received.ttl;
    let mut src = received.src;
    // Darwin and Linux raw IPv4 sockets include the IP header. Linux ping sockets omit it.
    let icmp = if ident.is_some() && proto == Proto::V4 {
        let (ip, rest) = packet::parse_ipv4_header(data).ok()?;
        ttl = Some(ip.ttl);
        src = src.or(Some(ip.src.into()));
        rest
    } else {
        data
    };
    match packet::parse_icmp(proto, icmp).ok()? {
        Message::EchoReply {
            ident: reply_ident,
            seq,
            payload,
        } => {
            // A socket with a user-supplied identifier receives the ICMP traffic of all processes.
            if ident.is_some_and(|id| id != reply_ident) {
                return None;
            }
            Some(BackendEvent::Reply {
                src: src?,
                seq,
                token: Token::parse(payload),
                payload_len: payload.len(),
                ttl,
                timing: Timing::ReceivedAt(received.at_ns.unwrap_or_else(realtime_ns)),
            })
        }
        Message::Error(error) => {
            // A socket with a user-supplied identifier receives the errors for the echo requests of all processes.
            if ident.is_some_and(|id| id != error.ident) {
                return None;
            }
            Some(BackendEvent::Error {
                dst: error.dst,
                seq: error.seq,
                from: src,
                text: packet::error_text(proto, error.kind, error.code).into(),
            })
        }
        Message::Other => None,
    }
}

pub(super) fn send_echo(
    socket: &Socket,
    buf: &mut Vec<u8>,
    ident: u16,
    request: &SendRequest,
) -> SendOutcome {
    let proto = Proto::of(&request.addr);
    packet::build_echo_request(
        buf,
        proto,
        ident,
        request.seq,
        &request.token,
        request.payload_len.into(),
    );
    let dest = SockAddr::from(SocketAddr::new(request.addr, 0));
    let sent_ns = realtime_ns();
    packet::set_send_time(buf, proto, sent_ns);
    match socket.send_to(buf, &dest) {
        Ok(_) => SendOutcome::Sent { sent_ns },
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => SendOutcome::Again,
        // The kernel knows a smaller path MTU for the destination from an earlier error.
        Err(err) if err.raw_os_error() == Some(libc::EMSGSIZE) && request.dont_fragment => {
            SendOutcome::Failed("Frag needed and DF set (local)".into())
        }
        Err(err) => SendOutcome::Failed(err.to_string().into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HostId;

    #[test]
    fn quoted_ipv4_request_matches_only_the_original_identifier() {
        let ident = 0x5054;
        // Outer IPv4 header from the router 192.0.2.254, then ICMP type 11, then the original
        // IPv4 header and the first 8 bytes of the echo request.
        let mut original = vec![
            0x45, 0, 0, 60, 0, 0, 0, 0, 1, 1, 0, 0, 192, 0, 2, 99, 198, 51, 100, 7,
        ];
        let mut request = Vec::new();
        let token = Token {
            nonce: 0,
            host: HostId(1),
            epoch: 0,
            sent_ns: 0,
        };
        packet::build_echo_request(&mut request, Proto::V4, ident, 31, &token, 32);
        original.extend_from_slice(&request[..8]);
        let mut icmp = vec![11, 0, 0, 0, 0, 0, 0, 0];
        icmp.extend(original);
        let mut packet_bytes = vec![
            0x45, 0, 0, 0, 0, 0, 0, 0, 250, 1, 0, 0, 192, 0, 2, 254, 192, 0, 2, 99,
        ];
        packet_bytes.extend(icmp);
        let received = Received {
            len: packet_bytes.len(),
            src: Some("192.0.2.254".parse().unwrap()),
            at_ns: Some(1),
            ttl: None,
        };
        let event = to_event(Proto::V4, Some(ident), &packet_bytes, &received);
        assert_eq!(
            event,
            Some(BackendEvent::Error {
                dst: "198.51.100.7".parse().unwrap(),
                seq: 31,
                from: Some("192.0.2.254".parse().unwrap()),
                text: "Time to live exceeded".into(),
            })
        );
        // The error for the echo request of another process is ignored.
        assert_eq!(
            to_event(Proto::V4, Some(ident + 1), &packet_bytes, &received),
            None
        );
    }

    #[test]
    fn quoted_ipv6_request_matches_only_the_original_identifier() {
        let dst = "2001:db8::7".parse::<Ipv6Addr>().unwrap();
        let router = "2001:db8::1".parse::<IpAddr>().unwrap();
        let mut bytes = vec![0; 8 + 40 + 8];
        bytes[0] = 1; // Destination unreachable.
        bytes[1] = 3; // Address unreachable.
        bytes[8] = 0x60;
        bytes[14] = 58;
        bytes[32..48].copy_from_slice(&dst.octets());
        bytes[48] = 128; // Quoted echo request.
        bytes[52..56].copy_from_slice(&[0x12, 0x34, 0, 7]);
        let msg = Received {
            len: bytes.len(),
            src: Some(router),
            at_ns: None,
            ttl: Some(64),
        };
        assert_eq!(
            to_event(Proto::V6, Some(0x1234), &bytes, &msg),
            Some(BackendEvent::Error {
                dst: dst.into(),
                seq: 7,
                from: Some(router),
                text: "Destination Host Unreachable".into()
            })
        );
        assert_eq!(to_event(Proto::V6, Some(0x4321), &bytes, &msg), None);
        assert_eq!(to_event(Proto::V6, Some(0x1234), &bytes[..55], &msg), None);
    }
}
