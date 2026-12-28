//! Backend trait and backend events. A backend sends probes and receives replies.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use thiserror::Error;

use crate::packet::Token;

#[cfg(any(test, feature = "test-util"))]
pub mod fake;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(windows)]
pub mod windows;

/// One echo request that the backend must send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendRequest {
    /// Destination address.
    pub addr: IpAddr,
    /// Sequence number.
    pub seq: u16,
    /// Token for the payload. The backend sets `sent_ns`.
    pub token: Token,
    /// Size of the ICMP payload in bytes.
    pub payload_len: u16,
    /// TTL (IPv4) or hop limit (IPv6).
    pub ttl: u8,
    /// Set the DF flag. IPv4 only.
    pub dont_fragment: bool,
    /// How long the backend may receive a reply, including the late-reply window.
    pub receive_window: Duration,
}

/// The result of [`Backend::send`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    /// The backend gave the packet to the operating system.
    Sent {
        /// Send time, wall clock in nanoseconds since the Unix epoch.
        sent_ns: u64,
    },
    /// The send buffer was full. Send the probe again in the next loop pass.
    Again,
    /// The operating system did not accept the packet. The probe is lost with this reason.
    Failed(Arc<str>),
}

/// How the backend measured the time of a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    /// Receive time, wall clock in nanoseconds since the Unix epoch. The RTT is this time
    /// minus the send time.
    ReceivedAt(u64),
    /// RTT in microseconds, measured by the operating system.
    Rtt(u32),
}

/// A message that the backend received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendEvent {
    /// An echo reply.
    Reply {
        /// Source address of the reply.
        src: IpAddr,
        /// Sequence number.
        seq: u16,
        /// The token of the payload, if the payload has a full token.
        token: Option<Token>,
        /// Size of the ICMP payload in bytes.
        payload_len: usize,
        /// TTL or hop limit of the reply.
        ttl: Option<u8>,
        /// Receive time or RTT.
        timing: Timing,
    },
    /// An ICMP error for an echo request that this engine sent.
    Error {
        /// Destination address of the original echo request.
        dst: IpAddr,
        /// Sequence number of the original echo request.
        seq: u16,
        /// The host that sent the error.
        from: Option<IpAddr>,
        /// Error text, for example "Destination Host Unreachable".
        text: Arc<str>,
    },
}

/// The type of an ICMP socket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SocketMode {
    /// Unprivileged datagram ICMP socket.
    Datagram,
    /// Raw socket. Needs `CAP_NET_RAW` on Linux.
    Raw,
    /// ICMP helper API of Windows.
    IcmpApi,
}

/// What the backend uses, for the status bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendInfo {
    /// Socket type for IPv4. `None` if IPv4 is not available.
    pub v4: Option<SocketMode>,
    /// Socket type for IPv6. `None` if IPv6 is not available.
    pub v6: Option<SocketMode>,
    /// The cause for which IPv4 is not available.
    pub v4_error: Option<Arc<str>>,
    /// The cause for which IPv6 is not available.
    pub v6_error: Option<Arc<str>>,
}

impl BackendInfo {
    /// Returns the cause for which the family of `addr` is not available.
    pub fn unavailable(&self, addr: &IpAddr) -> Option<Arc<str>> {
        let (mode, error, family) = match addr {
            IpAddr::V4(_) => (self.v4, &self.v4_error, "IPv4"),
            IpAddr::V6(_) => (self.v6, &self.v6_error, "IPv6"),
        };
        if mode.is_some() {
            return None;
        }
        let cause = error.as_deref().unwrap_or("unknown cause");
        Some(format!("No {family} ICMP socket: {cause}").into())
    }
}

impl fmt::Display for BackendInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = |mode| match mode {
            SocketMode::Datagram => "ICMP datagram socket",
            SocketMode::Raw => "ICMP raw socket",
            SocketMode::IcmpApi => "ICMP helper API",
        };
        match (self.v4, self.v6) {
            (Some(a), Some(b)) if a == b => f.write_str(name(a)),
            (Some(a), Some(b)) => write!(f, "{} (IPv4), {} (IPv6)", name(a), name(b)),
            (Some(a), None) => write!(f, "{}, IPv4 only", name(a)),
            (None, Some(b)) => write!(f, "{}, IPv6 only", name(b)),
            (None, None) => f.write_str("no ICMP socket"),
        }
    }
}

/// The cause for which the engine did not start.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum StartError {
    /// The operating system did not permit an ICMP socket.
    #[cfg_attr(
        target_os = "linux",
        error(
            "pingtool cannot open an ICMP socket: {detail}. \
         Permit ping sockets with the sysctl net.ipv4.ping_group_range, \
         or give the binary the capability cap_net_raw."
        )
    )]
    #[cfg_attr(
        not(target_os = "linux"),
        error("pingtool cannot open an ICMP socket: {detail}.")
    )]
    NoIcmpPermission {
        /// The error of the operating system.
        detail: String,
    },
    /// An ICMP socket did not open for a different cause.
    #[error("pingtool cannot open an ICMP socket: {0}.")]
    Socket(String),
    /// The engine thread did not start.
    #[error("The engine thread did not start: {0}.")]
    Thread(String),
}

/// A backend sends echo requests and receives the replies.
///
/// The engine thread owns the backend and calls all methods from that thread.
pub trait Backend: Send + 'static {
    /// Waits until a message arrives or `timeout` ends, then adds all received messages to
    /// `events`.
    fn wait(&mut self, timeout: Duration, events: &mut Vec<BackendEvent>);

    /// Sends one echo request.
    fn send(&mut self, request: &SendRequest) -> SendOutcome;

    /// Returns what the backend uses.
    fn info(&self) -> BackendInfo;

    /// Allows the front end to stop waiting once the engine loop and its event writer
    /// have stopped. The backend is still dropped on the engine thread.
    fn defer_cleanup(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_text() {
        let both = BackendInfo {
            v4: Some(SocketMode::Datagram),
            v6: Some(SocketMode::Datagram),
            ..Default::default()
        };
        assert_eq!(both.to_string(), "ICMP datagram socket");
        let mixed = BackendInfo {
            v4: Some(SocketMode::Datagram),
            v6: Some(SocketMode::Raw),
            ..Default::default()
        };
        assert_eq!(
            mixed.to_string(),
            "ICMP datagram socket (IPv4), ICMP raw socket (IPv6)"
        );
        let v4_only = BackendInfo {
            v4: Some(SocketMode::Raw),
            v6_error: Some("Address family not supported by protocol".into()),
            ..Default::default()
        };
        assert_eq!(v4_only.to_string(), "ICMP raw socket, IPv4 only");
        assert_eq!(v4_only.unavailable(&"192.0.2.1".parse().unwrap()), None);
        assert_eq!(
            v4_only
                .unavailable(&"2001:db8::1".parse().unwrap())
                .as_deref(),
            Some("No IPv6 ICMP socket: Address family not supported by protocol")
        );
    }
}
