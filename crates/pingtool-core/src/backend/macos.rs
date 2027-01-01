//! Darwin delivers ICMP traffic to all matching datagram sockets. Keep one
//! socket per family and filter on the identifier, including in quoted errors.
use std::io;
use std::os::fd::AsRawFd;
use std::time::Duration;

use socket2::{Domain, Protocol, Socket, Type};

use super::unix::{recv, send_echo, set_int, start_result, to_event};
use super::{Backend, BackendEvent, BackendInfo, SendOutcome, SendRequest, SocketMode, StartError};
use crate::packet::Proto;

struct Endpoint {
    socket: Socket,
    proto: Proto,
    ttl: Option<u8>,
    df: bool,
}

impl Endpoint {
    fn open(proto: Proto) -> io::Result<Self> {
        let (domain, protocol) = match proto {
            Proto::V4 => (Domain::IPV4, Protocol::ICMPV4),
            Proto::V6 => (Domain::IPV6, Protocol::ICMPV6),
        };
        let socket = Socket::new(domain, Type::DGRAM, Some(protocol))?;
        socket.set_nonblocking(true)?;
        // Darwin can cap the receive buffer below this size.
        let _ = socket.set_recv_buffer_size(512 * 1024);
        set_int(&socket, libc::SOL_SOCKET, libc::SO_TIMESTAMP, 1)?;
        if proto == Proto::V6 {
            set_int(&socket, libc::IPPROTO_IPV6, libc::IPV6_RECVHOPLIMIT, 1)?;
        }
        Ok(Self {
            socket,
            proto,
            ttl: None,
            df: false,
        })
    }

    // The engine owns both sockets and serializes all sends. Cache the
    // options so the normal case needs no setsockopt in the send loop.
    fn configure(&mut self, ttl: u8, df: bool) -> io::Result<()> {
        if self.ttl != Some(ttl) {
            match self.proto {
                Proto::V4 => self.socket.set_ttl_v4(ttl.into())?,
                Proto::V6 => self.socket.set_unicast_hops_v6(ttl.into())?,
            }
            self.ttl = Some(ttl);
        }
        if self.proto == Proto::V4 && self.df != df {
            set_int(&self.socket, libc::IPPROTO_IP, libc::IP_DONTFRAG, df.into())?;
            self.df = df;
        }
        Ok(())
    }
}

pub struct MacBackend {
    sockets: Vec<Endpoint>,
    info: BackendInfo,
    ident: u16,
    send_buf: Vec<u8>,
    recv_buf: Vec<u8>,
}

impl MacBackend {
    pub fn open(ident: u16) -> Result<Self, StartError> {
        let v4 = Endpoint::open(Proto::V4);
        let v6 = Endpoint::open(Proto::V6);
        start_result(&v4, &v6)?;
        let info = BackendInfo {
            v4: v4.as_ref().ok().map(|_| SocketMode::Datagram),
            v6: v6.as_ref().ok().map(|_| SocketMode::Datagram),
            v4_error: v4.as_ref().err().map(|err| err.to_string().into()),
            v6_error: v6.as_ref().err().map(|err| err.to_string().into()),
        };
        Ok(Self {
            sockets: [v4, v6].into_iter().flatten().collect(),
            info,
            ident,
            send_buf: Vec::with_capacity(2048),
            recv_buf: vec![0; 65536],
        })
    }
}

impl Backend for MacBackend {
    fn wait(&mut self, timeout: Duration, events: &mut Vec<BackendEvent>) {
        let mut fds = [libc::pollfd {
            fd: -1,
            events: libc::POLLIN,
            revents: 0,
        }; 2];
        for (fd, sock) in fds.iter_mut().zip(&self.sockets) {
            fd.fd = sock.socket.as_raw_fd();
        }
        let ms = timeout.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as i32;
        // SAFETY: The first one or two entries correspond to live sockets.
        if unsafe { libc::poll(fds.as_mut_ptr(), self.sockets.len() as _, ms) } <= 0 {
            return;
        }
        for (fd, sock) in fds.iter().zip(&self.sockets) {
            if fd.revents == 0 {
                continue;
            }
            // Bound the drain so unrelated traffic cannot delay timeouts or shutdown.
            for _ in 0..256 {
                match recv(&sock.socket, &mut self.recv_buf) {
                    Ok(Some(msg)) => {
                        if let Some(event) = to_event(
                            sock.proto,
                            Some(self.ident),
                            &self.recv_buf[..msg.len],
                            &msg,
                        ) {
                            events.push(event);
                        }
                    }
                    Ok(None) => break,
                    Err(err) => {
                        tracing::debug!(error = %err, "recvmsg failed");
                        break;
                    }
                }
            }
        }
    }

    fn send(&mut self, request: &SendRequest) -> SendOutcome {
        let proto = Proto::of(&request.addr);
        let Some(sock) = self.sockets.iter_mut().find(|sock| sock.proto == proto) else {
            return SendOutcome::Failed(self.info.unavailable(&request.addr).unwrap());
        };
        if let Err(err) = sock.configure(request.ttl, request.dont_fragment) {
            return SendOutcome::Failed(err.to_string().into());
        }
        send_echo(&sock.socket, &mut self.send_buf, self.ident, request)
    }

    fn info(&self) -> BackendInfo {
        self.info.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::{model::HostId, packet::Token};

    #[test]
    fn loopback_options_payload_and_instance_isolation() {
        let ident = rand::random::<u16>();
        let mut backend = MacBackend::open(ident).unwrap();
        let mut other = MacBackend::open(!ident).unwrap();
        let mut events = Vec::new();
        for addr in ["127.0.0.1", "::1"] {
            for (seq, payload_len, ttl, df) in
                [(1, 0, 64, false), (2, 32, 3, true), (3, 4096, 42, false)]
            {
                let request = SendRequest {
                    addr: addr.parse().unwrap(),
                    seq,
                    token: Token {
                        nonce: 42,
                        host: HostId(7),
                        epoch: 1,
                        sent_ns: 0,
                    },
                    payload_len,
                    ttl,
                    dont_fragment: df,
                    receive_window: Duration::from_secs(2),
                };
                let result = backend.send(&request);
                let SendOutcome::Sent { sent_ns } = result else {
                    panic!("{addr}: {result:?}");
                };
                let sock = &backend
                    .sockets
                    .iter()
                    .find(|socket| socket.proto == Proto::of(&request.addr))
                    .unwrap()
                    .socket;
                let hops = if request.addr.is_ipv4() {
                    sock.ttl_v4().unwrap()
                } else {
                    sock.unicast_hops_v6().unwrap()
                };
                assert_eq!(hops, u32::from(ttl));
                let start = Instant::now();
                while events.is_empty() && start.elapsed() < Duration::from_secs(2) {
                    backend.wait(Duration::from_millis(50), &mut events);
                }
                let Some(BackendEvent::Reply {
                    src,
                    seq: reply_seq,
                    token,
                    payload_len: len,
                    ttl: hop,
                    ..
                }) = events.pop()
                else {
                    panic!("no echo from {addr}");
                };
                assert_eq!(
                    (src, reply_seq, len),
                    (request.addr, seq, payload_len as usize)
                );
                assert!(hop.is_some());
                assert_eq!(
                    token,
                    (payload_len >= 28).then_some(Token {
                        sent_ns,
                        ..request.token
                    })
                );
                other.wait(Duration::ZERO, &mut events);
                assert!(events.is_empty(), "duplicate or foreign reply: {events:?}");
            }
        }
    }
}
