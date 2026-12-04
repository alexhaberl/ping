//! Linux backend: datagram and raw ICMP sockets, `ppoll`, `recvmsg`.

use std::io;
use std::mem;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::os::fd::AsRawFd;
use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, SockAddr, Socket, Type};

use super::{
    Backend, BackendEvent, BackendInfo, SendOutcome, SendRequest, SocketMode, StartError, Timing,
};
use crate::packet::{self, Message, Proto, Token};

const RECV_BUFFER: usize = 4 * 1024 * 1024;
const SEND_BUFFER: usize = 1024 * 1024;
/// Largest ICMP message with its IPv4 header.
const PACKET_MAX: usize = 65_536;

/// A socket of a TTL and DF group closes after this time without a send. The time is
/// longer than the largest timeout and the time for late replies.
const IDLE_CLOSE: Duration = Duration::from_secs(60);

/// The TTL and the DF flag of the first socket of each family.
const BASE_TTL: u8 = 64;

/// One ICMP socket and the options that the backend set on it.
struct Sock {
    socket: Socket,
    proto: Proto,
    mode: SocketMode,
    ttl: u8,
    /// IPv4 only. Always false for IPv6.
    dont_fragment: bool,
    /// The first socket of the family. It stays open.
    base: bool,
    last_send: Instant,
}

/// Sets the TTL and the DF flag of `sock`, if they are different.
fn configure(sock: &mut Sock, ttl: u8, dont_fragment: bool) -> io::Result<()> {
    if sock.ttl != ttl {
        let (level, name) = match sock.proto {
            Proto::V4 => (libc::IPPROTO_IP, libc::IP_TTL),
            Proto::V6 => (libc::IPPROTO_IPV6, libc::IPV6_UNICAST_HOPS),
        };
        set_int(&sock.socket, level, name, ttl.into())?;
        sock.ttl = ttl;
    }
    if sock.proto == Proto::V4 && sock.dont_fragment != dont_fragment {
        let value = if dont_fragment {
            libc::IP_PMTUDISC_DO
        } else {
            libc::IP_PMTUDISC_DONT
        };
        set_int(&sock.socket, libc::IPPROTO_IP, libc::IP_MTU_DISCOVER, value)?;
        sock.dont_fragment = dont_fragment;
    }
    Ok(())
}

/// Makes a socket with the options of `open_socket` and the given TTL and DF flag.
fn new_sock(
    proto: Proto,
    mode: SocketMode,
    socket: Socket,
    ttl: u8,
    dont_fragment: bool,
    base: bool,
) -> io::Result<Sock> {
    // Set both options once, so that the socket does not depend on the defaults of the kernel.
    let mut sock = Sock {
        socket,
        proto,
        mode,
        ttl: 0,
        dont_fragment: !dont_fragment,
        base,
        last_send: Instant::now(),
    };
    configure(&mut sock, ttl, dont_fragment && proto == Proto::V4)?;
    if proto == Proto::V6 {
        sock.dont_fragment = false;
    }
    Ok(sock)
}

/// The Linux backend.
///
/// With datagram sockets, the backend has one socket for each combination of family, TTL,
/// and DF flag that a host uses. The kernel gives each datagram socket its own identifier,
/// so the replies come on the socket of the request.
///
/// With raw sockets, the backend has one socket for each family and changes its options.
/// Each raw socket gets all ICMP messages, so two raw sockets would give each reply twice.
pub struct LinuxBackend {
    socks: Vec<Sock>,
    info: BackendInfo,
    /// Identifier of the echo requests on raw sockets.
    ident: u16,
    send_buf: Vec<u8>,
    recv_buf: Vec<u8>,
    fds: Vec<libc::pollfd>,
    last_cleanup: Instant,
}

/// Opens a socket with `open`: first a datagram socket, then a raw socket if the operating
/// system did not permit the datagram socket.
fn select<T>(mut open: impl FnMut(SocketMode) -> io::Result<T>) -> io::Result<(T, SocketMode)> {
    match open(SocketMode::Datagram) {
        Ok(socket) => Ok((socket, SocketMode::Datagram)),
        Err(err) if is_permission(&err) => {
            let socket = open(SocketMode::Raw)?;
            Ok((socket, SocketMode::Raw))
        }
        Err(err) => Err(err),
    }
}

fn is_permission(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(libc::EACCES | libc::EPERM))
}

/// Returns the start result for the open results of the two families.
///
/// The backend starts if one family has a socket. If no family has a socket and one cause
/// is a missing permission, the error is [`StartError::NoIcmpPermission`].
fn start_result<T>(v4: &io::Result<T>, v6: &io::Result<T>) -> Result<(), StartError> {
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

fn set_int(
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

fn open_socket(proto: Proto, mode: SocketMode) -> io::Result<Socket> {
    let (domain, protocol) = match proto {
        Proto::V4 => (Domain::IPV4, Protocol::ICMPV4),
        Proto::V6 => (Domain::IPV6, Protocol::ICMPV6),
    };
    let kind = match mode {
        SocketMode::Raw => Type::RAW,
        _ => Type::DGRAM,
    };
    let socket = Socket::new(domain, kind, Some(protocol))?;
    socket.set_nonblocking(true)?;
    // The kernel limits the sizes to net.core.rmem_max and wmem_max. A smaller buffer is
    // not an error.
    let _ = socket.set_recv_buffer_size(RECV_BUFFER);
    let _ = socket.set_send_buffer_size(SEND_BUFFER);
    set_int(&socket, libc::SOL_SOCKET, libc::SO_TIMESTAMPNS, 1)?;
    match proto {
        Proto::V4 => set_int(&socket, libc::IPPROTO_IP, libc::IP_RECVTTL, 1)?,
        Proto::V6 => set_int(&socket, libc::IPPROTO_IPV6, libc::IPV6_RECVHOPLIMIT, 1)?,
    }
    // A datagram socket gets ICMP errors only on the error queue. A raw socket gets them as
    // ICMP messages, so the error queue would give each error twice.
    if mode == SocketMode::Datagram {
        match proto {
            Proto::V4 => set_int(&socket, libc::IPPROTO_IP, libc::IP_RECVERR, 1)?,
            Proto::V6 => set_int(&socket, libc::IPPROTO_IPV6, libc::IPV6_RECVERR, 1)?,
        }
    }
    Ok(socket)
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

impl LinuxBackend {
    /// Opens the ICMP sockets.
    ///
    /// `ident` is the identifier of the echo requests on raw sockets. Use a random number.
    pub fn open(ident: u16) -> Result<Self, StartError> {
        let v4 = select(|mode| open_socket(Proto::V4, mode));
        let v6 = select(|mode| open_socket(Proto::V6, mode));
        start_result(&v4, &v6)?;

        let mut info = BackendInfo::default();
        let mut sock = |result: io::Result<(Socket, SocketMode)>, proto| match result
            .and_then(|(socket, mode)| new_sock(proto, mode, socket, BASE_TTL, false, true))
        {
            Ok(sock) => {
                match proto {
                    Proto::V4 => info.v4 = Some(sock.mode),
                    Proto::V6 => info.v6 = Some(sock.mode),
                }
                Some(sock)
            }
            Err(err) => {
                let text: Arc<str> = err.to_string().into();
                tracing::warn!(?proto, error = %text, "The ICMP socket did not open");
                match proto {
                    Proto::V4 => info.v4_error = Some(text),
                    Proto::V6 => info.v6_error = Some(text),
                }
                None
            }
        };
        let socks = [sock(v4, Proto::V4), sock(v6, Proto::V6)]
            .into_iter()
            .flatten()
            .collect();
        Ok(Self {
            socks,
            info,
            ident,
            send_buf: Vec::with_capacity(2048),
            recv_buf: vec![0; PACKET_MAX],
            fds: Vec::new(),
            last_cleanup: Instant::now(),
        })
    }

    /// Returns the index of the socket for a request, and opens a new socket if necessary.
    fn socket_for(&mut self, proto: Proto, ttl: u8, dont_fragment: bool) -> io::Result<usize> {
        let dont_fragment = dont_fragment && proto == Proto::V4;
        let base = self
            .socks
            .iter()
            .position(|s| s.base && s.proto == proto)
            .ok_or_else(|| io::Error::from_raw_os_error(libc::EAFNOSUPPORT))?;
        if self.socks[base].mode == SocketMode::Raw {
            configure(&mut self.socks[base], ttl, dont_fragment)?;
            return Ok(base);
        }
        if let Some(index) = self
            .socks
            .iter()
            .position(|s| s.proto == proto && s.ttl == ttl && s.dont_fragment == dont_fragment)
        {
            return Ok(index);
        }
        let socket = open_socket(proto, SocketMode::Datagram)?;
        let sock = new_sock(
            proto,
            SocketMode::Datagram,
            socket,
            ttl,
            dont_fragment,
            false,
        )?;
        tracing::debug!(
            ?proto,
            ttl,
            dont_fragment,
            "Opened a socket for a TTL and DF group"
        );
        self.socks.push(sock);
        Ok(self.socks.len() - 1)
    }

    /// Closes the group sockets without a send in the last 60 s before `now`.
    pub fn close_idle(&mut self, now: Instant) {
        self.socks
            .retain(|s| s.base || now.saturating_duration_since(s.last_send) < IDLE_CLOSE);
    }

    /// Returns the number of open sockets.
    pub fn socket_count(&self) -> usize {
        self.socks.len()
    }

    /// Reads all messages of one socket until the socket has no more data.
    fn drain(sock: &Sock, ident: u16, buf: &mut [u8], events: &mut Vec<BackendEvent>) {
        loop {
            match recv(sock, buf) {
                Ok(Some(received)) => {
                    if let Some(event) = to_event(sock, ident, &buf[..received.len], &received) {
                        events.push(event);
                    }
                }
                Ok(None) => return,
                Err(err) => {
                    tracing::debug!(error = %err, "recvmsg failed");
                    return;
                }
            }
        }
    }
}

/// The metadata of one received message.
struct Received {
    len: usize,
    src: Option<IpAddr>,
    /// Kernel receive time in nanoseconds since the Unix epoch.
    at_ns: Option<u64>,
    ttl: Option<u8>,
}

/// Space for the control messages of one `recvmsg` call, with the alignment of `cmsghdr`.
#[repr(C, align(8))]
struct ControlBuf([u8; 256]);

/// Receives one message. Returns `None` if the socket has no data.
fn recv(sock: &Sock, buf: &mut [u8]) -> io::Result<Option<Received>> {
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
    let n = unsafe { libc::recvmsg(sock.socket.as_raw_fd(), &mut msg, 0) };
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
                (libc::SOL_SOCKET, libc::SCM_TIMESTAMPNS) => {
                    let ts: libc::timespec = ptr::read_unaligned(data.cast());
                    received.at_ns = Some(ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64);
                }
                (libc::IPPROTO_IP, libc::IP_TTL) | (libc::IPPROTO_IPV6, libc::IPV6_HOPLIMIT) => {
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
fn source(name: &libc::sockaddr_storage) -> Option<IpAddr> {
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
fn to_event(sock: &Sock, ident: u16, data: &[u8], received: &Received) -> Option<BackendEvent> {
    let raw = sock.mode == SocketMode::Raw;
    let mut ttl = received.ttl;
    let mut src = received.src;
    // A raw IPv4 socket gives the IP header first. All other sockets give the ICMP header.
    let icmp = if raw && sock.proto == Proto::V4 {
        let (ip, rest) = packet::parse_ipv4_header(data).ok()?;
        ttl = Some(ip.ttl);
        src = src.or(Some(ip.src.into()));
        rest
    } else {
        data
    };
    match packet::parse_icmp(sock.proto, icmp).ok()? {
        Message::EchoReply {
            ident: reply_ident,
            seq,
            payload,
        } => {
            // A raw socket receives the ICMP traffic of all processes.
            if raw && reply_ident != ident {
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
            // A raw socket receives the errors for the echo requests of all processes.
            if raw && error.ident != ident {
                return None;
            }
            Some(BackendEvent::Error {
                dst: error.dst,
                seq: error.seq,
                from: src,
                text: packet::error_text(sock.proto, error.kind, error.code).into(),
            })
        }
        Message::Other => None,
    }
}

/// One control message: level, type, and data.
type ControlMessage = (libc::c_int, libc::c_int, Vec<u8>);

/// One message of the error queue: the destination, the data length, and the control
/// messages.
type ErrorMessage = (Option<IpAddr>, usize, Vec<ControlMessage>);

/// Reads all messages of the error queue of one socket.
fn drain_errors(sock: &Sock, buf: &mut [u8], events: &mut Vec<BackendEvent>) {
    // An endless queue is not possible, but a limit makes the loop safe.
    for _ in 0..1024 {
        match recv_error(sock, buf) {
            Ok(Some((name, len, controls))) => {
                if let Some(event) = parse_error_queue(sock.proto, name, &buf[..len], &controls) {
                    events.push(event);
                }
            }
            Ok(None) => return,
            Err(err) => {
                tracing::debug!(error = %err, "recvmsg on the error queue failed");
                return;
            }
        }
    }
}

/// Receives one message of the error queue. Returns `None` if the queue is empty.
///
/// The data is the echo request that caused the error. The name is its destination.
fn recv_error(sock: &Sock, buf: &mut [u8]) -> io::Result<Option<ErrorMessage>> {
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
    // SAFETY: As in `recv`. MSG_ERRQUEUE reads the error queue and never waits.
    let n = unsafe {
        libc::recvmsg(
            sock.socket.as_raw_fd(),
            &mut msg,
            libc::MSG_ERRQUEUE | libc::MSG_DONTWAIT,
        )
    };
    if n < 0 {
        let err = io::Error::last_os_error();
        return match err.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => Ok(None),
            _ => Err(err),
        };
    }
    let mut controls = Vec::new();
    // SAFETY: The CMSG macros stay in `msg_controllen` bytes of the buffer that the kernel
    // filled. The data length comes from the header of each control message.
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
        while !cmsg.is_null() {
            let header = libc::CMSG_LEN(0) as usize;
            let len = ((*cmsg).cmsg_len as usize).saturating_sub(header);
            let data = std::slice::from_raw_parts(libc::CMSG_DATA(cmsg), len);
            controls.push(((*cmsg).cmsg_level, (*cmsg).cmsg_type, data.to_vec()));
            cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
        }
    }
    Ok(Some((source(&name), n as usize, controls)))
}

/// Returns the address of a socket address in `bytes`, or `None`.
fn address_in(bytes: &[u8]) -> Option<IpAddr> {
    let family = u16::from_ne_bytes(bytes.get(..2)?.try_into().ok()?);
    match libc::c_int::from(family) {
        libc::AF_INET => {
            let raw: [u8; 4] = bytes.get(4..8)?.try_into().ok()?;
            Some(Ipv4Addr::from(raw).into())
        }
        libc::AF_INET6 => {
            let raw: [u8; 16] = bytes.get(8..24)?.try_into().ok()?;
            Some(Ipv6Addr::from(raw).into())
        }
        _ => None,
    }
}

/// Parses one message of the error queue.
///
/// `dst` is the destination of the echo request, `data` is the echo request, and `controls`
/// has the control message with the `sock_extended_err`. The host that sent the ICMP error
/// follows the struct.
pub(crate) fn parse_error_queue(
    proto: Proto,
    dst: Option<IpAddr>,
    data: &[u8],
    controls: &[ControlMessage],
) -> Option<BackendEvent> {
    let (level, kind) = match proto {
        Proto::V4 => (libc::IPPROTO_IP, libc::IP_RECVERR),
        Proto::V6 => (libc::IPPROTO_IPV6, libc::IPV6_RECVERR),
    };
    let (_, _, bytes) = controls
        .iter()
        .find(|(l, t, _)| *l == level && *t == kind)?;
    let size = mem::size_of::<libc::sock_extended_err>();
    if bytes.len() < size {
        return None;
    }
    // SAFETY: `bytes` has at least the size of the struct. The read is unaligned.
    let ee: libc::sock_extended_err = unsafe { ptr::read_unaligned(bytes.as_ptr().cast()) };
    // The echo request starts with the ICMP header: type, code, checksum, identifier, seq.
    let seq = u16::from_be_bytes(data.get(6..8)?.try_into().ok()?);
    let from = address_in(&bytes[size..]);
    let text: Arc<str> = match ee.ee_origin {
        libc::SO_EE_ORIGIN_ICMP | libc::SO_EE_ORIGIN_ICMP6 => {
            packet::error_text(proto, ee.ee_type, ee.ee_code).into()
        }
        libc::SO_EE_ORIGIN_LOCAL if ee.ee_errno == libc::EMSGSIZE as u32 => {
            format!("Frag needed and DF set (local MTU {})", ee.ee_info).into()
        }
        libc::SO_EE_ORIGIN_LOCAL => io::Error::from_raw_os_error(ee.ee_errno as i32)
            .to_string()
            .into(),
        _ => return None,
    };
    Some(BackendEvent::Error {
        dst: dst?,
        seq,
        // A local error has no sender.
        from: (ee.ee_origin != libc::SO_EE_ORIGIN_LOCAL)
            .then_some(from)
            .flatten(),
        text,
    })
}

impl Backend for LinuxBackend {
    fn wait(&mut self, timeout: Duration, events: &mut Vec<BackendEvent>) {
        let now = Instant::now();
        if now.duration_since(self.last_cleanup) >= Duration::from_secs(1) {
            self.last_cleanup = now;
            self.close_idle(now);
        }
        self.fds.clear();
        self.fds.extend(self.socks.iter().map(|sock| libc::pollfd {
            fd: sock.socket.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }));
        let ts = libc::timespec {
            tv_sec: timeout.as_secs() as _,
            tv_nsec: timeout.subsec_nanos() as _,
        };
        // SAFETY: `fds` has one valid entry for each socket, and the length is its length.
        let ready = unsafe {
            libc::ppoll(
                self.fds.as_mut_ptr(),
                self.fds.len() as libc::nfds_t,
                &ts,
                ptr::null(),
            )
        };
        if ready <= 0 {
            return;
        }
        for (fd, sock) in self.fds.iter().zip(&self.socks) {
            if fd.revents & libc::POLLIN != 0 {
                Self::drain(sock, self.ident, &mut self.recv_buf, events);
            }
            if fd.revents & libc::POLLERR != 0 {
                drain_errors(sock, &mut self.recv_buf, events);
                // Read the pending error, or ppoll reports it again without an end.
                if let Ok(Some(err)) = sock.socket.take_error() {
                    tracing::debug!(error = %err, "Pending socket error");
                }
            }
        }
    }

    fn send(&mut self, request: &SendRequest) -> SendOutcome {
        let proto = Proto::of(&request.addr);
        if let Some(cause) = self.info.unavailable(&request.addr) {
            return SendOutcome::Failed(cause);
        }
        let fail = |err: io::Error| SendOutcome::Failed(err.to_string().into());
        let index = match self.socket_for(proto, request.ttl, request.dont_fragment) {
            Ok(index) => index,
            Err(err) => return fail(err),
        };
        let sock = &mut self.socks[index];
        sock.last_send = Instant::now();

        // On a datagram socket the kernel replaces the identifier with the local port.
        let ident = if sock.mode == SocketMode::Raw {
            self.ident
        } else {
            0
        };
        packet::build_echo_request(
            &mut self.send_buf,
            proto,
            ident,
            request.seq,
            &request.token,
            request.payload_len.into(),
        );
        let dest = SockAddr::from(SocketAddr::new(request.addr, 0));
        let sent_ns = realtime_ns();
        packet::set_send_time(&mut self.send_buf, proto, sent_ns);
        match sock.socket.send_to(&self.send_buf, &dest) {
            Ok(_) => SendOutcome::Sent { sent_ns },
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => SendOutcome::Again,
            // The kernel knows a smaller path MTU for the destination from an earlier error.
            Err(err) if err.raw_os_error() == Some(libc::EMSGSIZE) && request.dont_fragment => {
                SendOutcome::Failed("Frag needed and DF set (local)".into())
            }
            Err(err) => fail(err),
        }
    }

    fn info(&self) -> BackendInfo {
        self.info.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::model::HostId;

    fn os_error(code: i32) -> io::Error {
        io::Error::from_raw_os_error(code)
    }

    #[test]
    fn select_uses_the_datagram_socket_first() {
        let mut calls = Vec::new();
        let result = select(|mode| {
            calls.push(mode);
            Ok(())
        });
        assert_eq!(result.unwrap().1, SocketMode::Datagram);
        assert_eq!(calls, [SocketMode::Datagram]);
    }

    #[test]
    fn select_uses_the_raw_socket_after_a_permission_error() {
        for code in [libc::EACCES, libc::EPERM] {
            let result = select(|mode| match mode {
                SocketMode::Datagram => Err(os_error(code)),
                _ => Ok(()),
            });
            assert_eq!(result.unwrap().1, SocketMode::Raw);
        }
    }

    #[test]
    fn select_fails_if_no_socket_type_is_permitted() {
        let result: io::Result<((), _)> = select(|mode| match mode {
            SocketMode::Datagram => Err(os_error(libc::EACCES)),
            _ => Err(os_error(libc::EPERM)),
        });
        assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::EPERM));
    }

    #[test]
    fn select_does_not_try_raw_after_a_different_error() {
        let mut calls = 0;
        let result: io::Result<((), _)> = select(|_| {
            calls += 1;
            Err(os_error(libc::EAFNOSUPPORT))
        });
        assert_eq!(result.unwrap_err().raw_os_error(), Some(libc::EAFNOSUPPORT));
        assert_eq!(calls, 1);
    }

    #[test]
    fn start_fails_with_no_icmp_permission() {
        let denied = || -> io::Result<()> { Err(os_error(libc::EPERM)) };
        let unsupported = || -> io::Result<()> { Err(os_error(libc::EAFNOSUPPORT)) };
        assert!(matches!(
            start_result(&denied(), &denied()),
            Err(StartError::NoIcmpPermission { .. })
        ));
        assert!(matches!(
            start_result(&denied(), &unsupported()),
            Err(StartError::NoIcmpPermission { .. })
        ));
        assert!(matches!(
            start_result(&unsupported(), &unsupported()),
            Err(StartError::Socket(_))
        ));
    }

    #[test]
    fn start_continues_if_one_family_has_a_socket() {
        let denied = || -> io::Result<()> { Err(os_error(libc::EPERM)) };
        assert_eq!(start_result(&Ok(()), &denied()), Ok(()));
        assert_eq!(start_result(&denied(), &Ok(())), Ok(()));
    }

    #[test]
    fn permission_error_text_gives_the_fix() {
        let text = StartError::NoIcmpPermission {
            detail: "Permission denied (os error 13)".into(),
        }
        .to_string();
        assert!(text.contains("net.ipv4.ping_group_range"), "{text}");
        assert!(text.contains("cap_net_raw"), "{text}");
    }

    /// Opens the backend, or returns `None` if this machine does not permit ICMP sockets.
    fn backend() -> Option<LinuxBackend> {
        match LinuxBackend::open(0x5054) {
            Ok(backend) => Some(backend),
            Err(err) => {
                eprintln!("SKIPPED: {err}");
                None
            }
        }
    }

    fn ping(backend: &mut LinuxBackend, addr: &str, payload_len: u16) -> Option<BackendEvent> {
        ping_with(backend, addr, payload_len, 64, false)
    }

    fn ping_with(
        backend: &mut LinuxBackend,
        addr: &str,
        payload_len: u16,
        ttl: u8,
        dont_fragment: bool,
    ) -> Option<BackendEvent> {
        let token = Token {
            nonce: 0xDEAD_BEEF,
            host: HostId(5),
            epoch: 2,
            sent_ns: 0,
        };
        let request = SendRequest {
            addr: addr.parse().unwrap(),
            seq: 77,
            token,
            payload_len,
            ttl,
            dont_fragment,
            receive_window: Duration::from_secs(2),
        };
        let SendOutcome::Sent { sent_ns } = backend.send(&request) else {
            panic!("send to {addr} failed");
        };
        let mut events = Vec::new();
        let start = Instant::now();
        while events.is_empty() && start.elapsed() < Duration::from_secs(2) {
            backend.wait(Duration::from_millis(100), &mut events);
        }
        let event = events.pop()?;
        let BackendEvent::Reply { token, timing, .. } = &event else {
            panic!("{event:?}");
        };
        let Timing::ReceivedAt(at_ns) = timing else {
            panic!("{timing:?}");
        };
        let rtt_us = (at_ns - sent_ns) / 1000;
        assert!(rtt_us < 1000, "RTT on loopback was {rtt_us} us");
        if let Some(token) = token {
            assert_eq!(token.sent_ns, sent_ns);
        }
        Some(event)
    }

    #[test]
    fn loopback_reply_ipv4() {
        let Some(mut backend) = backend() else { return };
        if backend.info().v4.is_none() {
            eprintln!("SKIPPED: no IPv4 ICMP socket");
            return;
        }
        let event = ping(&mut backend, "127.0.0.1", 32).expect("no reply from 127.0.0.1");
        let BackendEvent::Reply {
            src,
            seq,
            token,
            payload_len,
            ttl,
            ..
        } = event
        else {
            unreachable!()
        };
        assert_eq!(src, "127.0.0.1".parse::<IpAddr>().unwrap());
        assert_eq!(seq, 77);
        assert_eq!(payload_len, 32);
        assert_eq!(ttl, Some(64));
        let token = token.unwrap();
        assert_eq!(
            (token.nonce, token.host, token.epoch),
            (0xDEAD_BEEF, HostId(5), 2)
        );
    }

    #[test]
    fn loopback_reply_ipv6() {
        let Some(mut backend) = backend() else { return };
        if backend.info().v6.is_none() {
            eprintln!("SKIPPED: no IPv6 ICMP socket");
            return;
        }
        let event = ping(&mut backend, "::1", 32).expect("no reply from ::1");
        let BackendEvent::Reply { src, seq, ttl, .. } = event else {
            unreachable!()
        };
        assert_eq!(src, "::1".parse::<IpAddr>().unwrap());
        assert_eq!(seq, 77);
        assert_eq!(ttl, Some(64));
    }

    #[test]
    fn loopback_reply_with_short_and_large_payload() {
        let Some(mut backend) = backend() else { return };
        if backend.info().v4.is_none() {
            return;
        }
        for len in [0, 8, 27, 1400, 9000] {
            let event = ping(&mut backend, "127.0.0.2", len).expect("no reply");
            let BackendEvent::Reply {
                token, payload_len, ..
            } = event
            else {
                unreachable!()
            };
            assert_eq!(payload_len, usize::from(len));
            assert_eq!(token.is_some(), len >= 28);
        }
    }

    /// Returns the bytes of a `sock_extended_err` and the socket address of the sender.
    fn extended_err(
        origin: u8,
        kind: u8,
        code: u8,
        errno: i32,
        info: u32,
        from: Option<SocketAddr>,
    ) -> Vec<u8> {
        let ee = libc::sock_extended_err {
            ee_errno: errno as u32,
            ee_origin: origin,
            ee_type: kind,
            ee_code: code,
            ee_pad: 0,
            ee_info: info,
            ee_data: 0,
        };
        // SAFETY: The struct has no padding bytes that are not set, and it lives for the read.
        let mut bytes = unsafe {
            std::slice::from_raw_parts(
                ptr::from_ref(&ee).cast::<u8>(),
                mem::size_of::<libc::sock_extended_err>(),
            )
        }
        .to_vec();
        if let Some(from) = from {
            let addr = SockAddr::from(from);
            // SAFETY: as_ptr points to `len` valid bytes of the socket address.
            bytes.extend_from_slice(unsafe {
                std::slice::from_raw_parts(addr.as_ptr().cast::<u8>(), addr.len() as usize)
            });
        }
        bytes
    }

    fn echo_request(proto: Proto, seq: u16) -> Vec<u8> {
        let token = Token {
            nonce: 1,
            host: HostId(1),
            epoch: 0,
            sent_ns: 0,
        };
        let mut buf = Vec::new();
        packet::build_echo_request(&mut buf, proto, 0x9999, seq, &token, 32);
        buf
    }

    #[test]
    fn error_queue_icmp_host_unreachable() {
        let from: SocketAddr = "192.0.2.254:0".parse().unwrap();
        let controls = vec![
            (libc::SOL_SOCKET, libc::SCM_TIMESTAMPNS, vec![0; 16]),
            (
                libc::IPPROTO_IP,
                libc::IP_RECVERR,
                extended_err(
                    libc::SO_EE_ORIGIN_ICMP,
                    3,
                    1,
                    libc::EHOSTUNREACH,
                    0,
                    Some(from),
                ),
            ),
        ];
        let dst = "198.51.100.7".parse().ok();
        let event = parse_error_queue(Proto::V4, dst, &echo_request(Proto::V4, 4242), &controls);
        assert_eq!(
            event,
            Some(BackendEvent::Error {
                dst: "198.51.100.7".parse().unwrap(),
                seq: 4242,
                from: Some("192.0.2.254".parse().unwrap()),
                text: "Destination Host Unreachable".into(),
            })
        );
    }

    #[test]
    fn error_queue_time_exceeded_and_ipv6() {
        let from: SocketAddr = "192.0.2.1:0".parse().unwrap();
        let controls = vec![(
            libc::IPPROTO_IP,
            libc::IP_RECVERR,
            extended_err(
                libc::SO_EE_ORIGIN_ICMP,
                11,
                0,
                libc::EHOSTUNREACH,
                0,
                Some(from),
            ),
        )];
        let Some(BackendEvent::Error { text, from, .. }) = parse_error_queue(
            Proto::V4,
            "198.51.100.1".parse().ok(),
            &echo_request(Proto::V4, 1),
            &controls,
        ) else {
            panic!()
        };
        assert_eq!(&*text, "Time to live exceeded");
        assert_eq!(from, Some("192.0.2.1".parse().unwrap()));

        let from6: SocketAddr = "[2001:db8::fe]:0".parse().unwrap();
        let controls = vec![(
            libc::IPPROTO_IPV6,
            libc::IPV6_RECVERR,
            extended_err(
                libc::SO_EE_ORIGIN_ICMP6,
                1,
                3,
                libc::EHOSTUNREACH,
                0,
                Some(from6),
            ),
        )];
        let event = parse_error_queue(
            Proto::V6,
            "2001:db8::7".parse().ok(),
            &echo_request(Proto::V6, 9),
            &controls,
        );
        assert_eq!(
            event,
            Some(BackendEvent::Error {
                dst: "2001:db8::7".parse().unwrap(),
                seq: 9,
                from: Some("2001:db8::fe".parse().unwrap()),
                text: "Destination Host Unreachable".into(),
            })
        );
    }

    #[test]
    fn error_queue_local_message_too_long() {
        let controls = vec![(
            libc::IPPROTO_IP,
            libc::IP_RECVERR,
            extended_err(libc::SO_EE_ORIGIN_LOCAL, 0, 0, libc::EMSGSIZE, 1500, None),
        )];
        let Some(BackendEvent::Error {
            text, from, seq, ..
        }) = parse_error_queue(
            Proto::V4,
            "192.0.2.1".parse().ok(),
            &echo_request(Proto::V4, 77),
            &controls,
        )
        else {
            panic!()
        };
        assert_eq!(&*text, "Frag needed and DF set (local MTU 1500)");
        assert_eq!((from, seq), (None, 77));
    }

    #[test]
    fn error_queue_without_the_struct_or_the_request_is_ignored() {
        let dst = "192.0.2.1".parse().ok();
        let good = (
            libc::IPPROTO_IP,
            libc::IP_RECVERR,
            extended_err(libc::SO_EE_ORIGIN_ICMP, 3, 1, 0, 0, None),
        );
        assert_eq!(
            parse_error_queue(Proto::V4, dst, &echo_request(Proto::V4, 1), &[]),
            None
        );
        assert_eq!(
            parse_error_queue(Proto::V4, dst, &[8, 0, 0], std::slice::from_ref(&good)),
            None
        );
        let short = (libc::IPPROTO_IP, libc::IP_RECVERR, vec![2; 4]);
        assert_eq!(
            parse_error_queue(Proto::V4, dst, &echo_request(Proto::V4, 1), &[short]),
            None
        );
        // The control message of the other family does not match.
        let v6 = (libc::IPPROTO_IPV6, libc::IPV6_RECVERR, good.2.clone());
        assert_eq!(
            parse_error_queue(Proto::V4, dst, &echo_request(Proto::V4, 1), &[v6]),
            None
        );
    }

    #[test]
    fn raw_ipv4_error_packet_gives_an_error_event() {
        let sock = Sock {
            socket: Socket::new(Domain::IPV4, Type::DGRAM, None).unwrap(),
            proto: Proto::V4,
            mode: SocketMode::Raw,
            ttl: 64,
            dont_fragment: false,
            base: true,
            last_send: Instant::now(),
        };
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
        let event = to_event(&sock, ident, &packet_bytes, &received);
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
        assert_eq!(to_event(&sock, ident + 1, &packet_bytes, &received), None);
    }

    #[test]
    fn wait_returns_after_the_timeout_without_traffic() {
        let Some(mut backend) = backend() else { return };
        let mut events = Vec::new();
        let start = Instant::now();
        backend.wait(Duration::from_millis(30), &mut events);
        assert!(events.is_empty());
        assert!(start.elapsed() >= Duration::from_millis(29));
        assert!(start.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn ttl_and_df_groups_open_and_close_sockets() {
        let Some(mut backend) = backend() else { return };
        if backend.info().v4 != Some(SocketMode::Datagram) {
            eprintln!("SKIPPED: no IPv4 datagram socket");
            return;
        }
        let start = backend.socket_count();
        ping_with(&mut backend, "127.0.0.1", 32, 64, false).expect("no reply");
        assert_eq!(
            backend.socket_count(),
            start,
            "TTL 64 without DF uses the first socket"
        );

        // A host with TTL 3 and DF gets a socket of its own. The reply comes on it.
        ping_with(&mut backend, "127.0.0.1", 32, 3, true).expect("no reply with TTL 3");
        assert_eq!(backend.socket_count(), start + 1);
        let group = backend
            .socks
            .iter()
            .find(|s| !s.base)
            .expect("the group socket");
        assert_eq!(
            (group.proto, group.ttl, group.dont_fragment),
            (Proto::V4, 3, true)
        );
        ping_with(&mut backend, "127.0.0.2", 32, 3, true).expect("no reply");
        assert_eq!(
            backend.socket_count(),
            start + 1,
            "the same group uses the same socket"
        );

        // A host that changes its TTL leaves the group socket without sends. It closes.
        backend.close_idle(Instant::now() + Duration::from_secs(59));
        assert_eq!(backend.socket_count(), start + 1);
        backend.close_idle(Instant::now() + IDLE_CLOSE);
        assert_eq!(
            backend.socket_count(),
            start,
            "the first socket of each family stays"
        );
        ping_with(&mut backend, "127.0.0.1", 32, 64, false).expect("no reply after the close");
    }

    #[test]
    fn ipv6_ignores_the_df_flag_for_the_groups() {
        let Some(mut backend) = backend() else { return };
        if backend.info().v6 != Some(SocketMode::Datagram) {
            eprintln!("SKIPPED: no IPv6 datagram socket");
            return;
        }
        let start = backend.socket_count();
        ping_with(&mut backend, "::1", 32, 64, true).expect("no reply");
        assert_eq!(backend.socket_count(), start, "DF is IPv4 only");
        ping_with(&mut backend, "::1", 32, 5, false).expect("no reply with hop limit 5");
        assert_eq!(backend.socket_count(), start + 1);
    }
}
