//! Windows backend: ICMP helper API.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ptr;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, Sender, unbounded};
use windows_sys::Win32::Foundation::{
    ERROR_IO_PENDING, ERROR_NO_SYSTEM_RESOURCES, ERROR_NOT_ENOUGH_MEMORY, ERROR_OPERATION_ABORTED,
    GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, ICMPV6_ECHO_REPLY_LH, IP_DEST_HOST_UNREACHABLE, IP_DEST_NET_UNREACHABLE,
    IP_DEST_PORT_UNREACHABLE, IP_DEST_PROT_UNREACHABLE, IP_DEST_UNREACHABLE, IP_FLAG_DF,
    IP_NO_RESOURCES, IP_OPTION_INFORMATION, IP_PACKET_TOO_BIG, IP_REQ_TIMED_OUT, IP_SUCCESS,
    IP_TTL_EXPIRED_REASSEM, IP_TTL_EXPIRED_TRANSIT, Icmp6CreateFile, Icmp6ParseReplies,
    Icmp6SendEcho2, IcmpCloseHandle, IcmpCreateFile, IcmpParseReplies, IcmpSendEcho2Ex,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET6, IN6_ADDR, IN6_ADDR_0, SOCKADDR_IN6};
use windows_sys::Win32::System::IO::{CancelIoEx, IO_STATUS_BLOCK};
use windows_sys::Win32::System::Threading::SleepEx;

use super::{
    Backend, BackendEvent, BackendInfo, SendOutcome, SendRequest, SocketMode, StartError, Timing,
};
use crate::packet::{ICMP_HEADER_LEN, Token, append_echo_payload};

struct IcmpHandle(HANDLE);

// SAFETY: An owned Win32 handle can move to the engine thread. All requests and APCs
// for the handle then run on that thread.
unsafe impl Send for IcmpHandle {}

impl IcmpHandle {
    fn open(create: unsafe extern "system" fn() -> HANDLE) -> io::Result<Self> {
        // SAFETY: The ICMP create functions take no arguments.
        let handle = unsafe { create() };
        if handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for IcmpHandle {
    fn drop(&mut self) {
        // SAFETY: This is the live handle owned by this wrapper.
        unsafe { IcmpCloseHandle(self.0) };
    }
}

/// How long a request that already has its result stays in the pending map after its
/// receive window. The API can still queue an APC for it, and that APC uses the buffers.
const APC_GRACE: Duration = Duration::from_secs(10);

struct Completion {
    id: u64,
    /// Sends the request id and the number of bytes that the API wrote.
    queue: Sender<(u64, usize)>,
}

unsafe extern "system" fn echo_completed(
    context: *mut c_void,
    status: *mut IO_STATUS_BLOCK,
    _reserved: u32,
) {
    // SAFETY: The pending map keeps the request and its Arc until this APC has run.
    let completion = unsafe { &*context.cast::<Completion>() };
    // SAFETY: The API gives the status block of this request, or null.
    let written = unsafe { status.as_ref() }.map_or(0, |status| status.Information);
    let _ = completion.queue.send((completion.id, written));
}

struct PendingEcho {
    addr: IpAddr,
    seq: u16,
    request: Vec<u8>,
    // The API writes native reply structs here. Allocate with at least their alignment.
    reply: Vec<u64>,
    completion: Arc<Completion>,
    /// The result was already given at the send. The APC only frees the buffers.
    reported: bool,
}

impl PendingEcho {
    /// Makes the event of a finished request. `written` is the number of bytes that the
    /// API wrote into the reply buffer, or `None` for a result at the send.
    fn event(&mut self, parse: bool, written: Option<usize>) -> Option<BackendEvent> {
        let bytes = self.reply.len() * size_of::<u64>();
        let buffer = self.reply.as_mut_ptr().cast::<c_void>();
        if parse {
            // SAFETY: The APC reports that the operation has finished. The reply buffer is
            // still live, correctly aligned, and as large as the length supplied below.
            let count = unsafe {
                if self.addr.is_ipv4() {
                    IcmpParseReplies(buffer, bytes as u32)
                } else {
                    Icmp6ParseReplies(buffer, bytes as u32)
                }
            };
            if count == 0 {
                // SAFETY: GetLastError reads the parser's status on this thread.
                return self.error(unsafe { GetLastError() }, None);
            }
        }

        // SAFETY: After completion the allocation may be read. All words were initialized
        // before submission, and the buffer includes space for either reply header.
        let reply = unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), bytes) };
        let (src, status, rtt, ttl, payload) = if self.addr.is_ipv4() {
            // SAFETY: The API wrote the native IPv4 header into the aligned buffer.
            let header = unsafe { &*buffer.cast::<ICMP_ECHO_REPLY>() };
            let addr = Ipv4Addr::from(header.Address.to_ne_bytes());
            let size = usize::from(header.DataSize);
            let payload = (header.Data as usize)
                .checked_sub(buffer as usize)
                .and_then(|offset| reply.get(offset..offset.saturating_add(size)))
                .unwrap_or_default();
            (
                IpAddr::from(addr),
                header.Status,
                header.RoundTripTime,
                Some(header.Options.Ttl),
                payload,
            )
        } else {
            // SAFETY: The API wrote the IPv6 header followed by the echoed data.
            let header = unsafe { &*buffer.cast::<ICMPV6_ECHO_REPLY_LH>() };
            let mut addr = [0; 16];
            for (bytes, word) in addr
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(header.Address.sin6_addr)
            {
                *bytes = word.to_ne_bytes();
            }
            // The IPv6 header has no data size. The echoed data is the rest of what the
            // API wrote.
            let offset = size_of::<ICMPV6_ECHO_REPLY_LH>();
            let size = written.map_or(self.request.len(), |n| n.saturating_sub(offset));
            let payload = reply
                .get(offset..offset.saturating_add(size))
                .unwrap_or_default();
            (
                IpAddr::from(Ipv6Addr::from(addr)),
                header.Status,
                header.RoundTripTime,
                None,
                payload,
            )
        };
        if status != IP_SUCCESS {
            return self.error(status, Some(src).filter(|addr| !addr.is_unspecified()));
        }
        Some(BackendEvent::Reply {
            src,
            seq: self.seq,
            token: Token::parse(payload),
            payload_len: payload.len(),
            ttl,
            timing: Timing::Rtt(rtt.saturating_mul(1000)),
        })
    }

    fn error(&self, status: u32, from: Option<IpAddr>) -> Option<BackendEvent> {
        // The shared engine records the user timeout once, while the API keeps receiving
        // through the late-reply window. Its final timeout adds no second result.
        if matches!(
            status,
            IP_SUCCESS | IP_REQ_TIMED_OUT | ERROR_OPERATION_ABORTED
        ) {
            return None;
        }
        Some(BackendEvent::Error {
            dst: self.addr,
            seq: self.seq,
            from,
            text: status_text(status, self.addr),
        })
    }
}

fn status_text(status: u32, addr: IpAddr) -> Arc<str> {
    match status {
        IP_DEST_NET_UNREACHABLE => "Destination Net Unreachable".into(),
        IP_DEST_HOST_UNREACHABLE => "Destination Host Unreachable".into(),
        IP_DEST_PROT_UNREACHABLE if addr.is_ipv6() => "Packet filtered".into(),
        IP_DEST_PROT_UNREACHABLE => "Destination Protocol Unreachable".into(),
        IP_DEST_PORT_UNREACHABLE => "Destination Port Unreachable".into(),
        IP_DEST_UNREACHABLE => "Destination Unreachable".into(),
        IP_PACKET_TOO_BIG if addr.is_ipv4() => "Frag needed and DF set".into(),
        IP_PACKET_TOO_BIG => "Packet too big".into(),
        IP_TTL_EXPIRED_TRANSIT => "Time to live exceeded".into(),
        IP_TTL_EXPIRED_REASSEM => "Frag reassembly time exceeded".into(),
        _ => io::Error::from_raw_os_error(status as i32)
            .to_string()
            .into(),
    }
}

fn sockaddr_v6(addr: Ipv6Addr) -> SOCKADDR_IN6 {
    SOCKADDR_IN6 {
        sin6_family: AF_INET6,
        sin6_addr: IN6_ADDR {
            u: IN6_ADDR_0 {
                Byte: addr.octets(),
            },
        },
        ..Default::default()
    }
}

pub struct WindowsBackend {
    v4: Option<IcmpHandle>,
    v6: Option<IcmpHandle>,
    info: BackendInfo,
    next_id: u64,
    pending: HashMap<u64, PendingEcho>,
    /// Requests with a result at the send, in send order, with the time to drop them.
    reported: VecDeque<(Instant, u64)>,
    completed: Receiver<(u64, usize)>,
    completion_queue: Sender<(u64, usize)>,
    ready: Vec<BackendEvent>,
}

impl WindowsBackend {
    pub fn open() -> Result<Self, StartError> {
        let v4 = IcmpHandle::open(IcmpCreateFile);
        let v6 = IcmpHandle::open(Icmp6CreateFile);
        let info = BackendInfo {
            v4: v4.as_ref().ok().map(|_| SocketMode::IcmpApi),
            v6: v6.as_ref().ok().map(|_| SocketMode::IcmpApi),
            v4_error: v4.as_ref().err().map(|err| err.to_string().into()),
            v6_error: v6.as_ref().err().map(|err| err.to_string().into()),
        };
        if let (Err(v4), Err(v6)) = (&v4, &v6) {
            return Err(StartError::Socket(format!(
                "Windows ICMP helper API: IPv4: {v4}; IPv6: {v6}"
            )));
        }
        let (completion_queue, completed) = unbounded();
        Ok(Self {
            v4: v4.ok(),
            v6: v6.ok(),
            info,
            next_id: 0,
            pending: HashMap::new(),
            reported: VecDeque::new(),
            completed,
            completion_queue,
            ready: Vec::new(),
        })
    }

    fn collect(&mut self) {
        for (id, written) in self.completed.try_iter() {
            if let Some(mut pending) = self.pending.remove(&id)
                && !pending.reported
            {
                self.ready.extend(pending.event(true, Some(written)));
            }
        }
        // After its receive window and APC_GRACE, the API has finished a request. If no
        // APC came for a request with a result at the send, no APC will come.
        let now = Instant::now();
        while let Some(&(expires, id)) = self.reported.front()
            && expires <= now
        {
            self.reported.pop_front();
            self.pending.remove(&id);
        }
    }
}

impl Backend for WindowsBackend {
    fn wait(&mut self, timeout: Duration, events: &mut Vec<BackendEvent>) {
        let ms = if self.ready.is_empty() {
            timeout
                .as_nanos()
                .div_ceil(1_000_000)
                .min(u128::from(u32::MAX - 1)) as u32
        } else {
            0
        };
        // SAFETY: An alertable wait dispatches completions on the submitting thread.
        unsafe { SleepEx(ms, 1) };
        self.collect();
        events.append(&mut self.ready);
    }

    fn send(&mut self, request: &SendRequest) -> SendOutcome {
        let handle = if request.addr.is_ipv4() {
            &self.v4
        } else {
            &self.v6
        };
        let Some(handle) = handle else {
            return SendOutcome::Failed(
                self.info
                    .unavailable(&request.addr)
                    .unwrap_or_else(|| "No ICMP handle".into()),
            );
        };
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        let sent_ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        let mut token = request.token;
        token.sent_ns = sent_ns;
        let len = usize::from(request.payload_len);
        let mut payload = Vec::with_capacity(len);
        append_echo_payload(&mut payload, &token, len);
        let reply_words = (size_of::<ICMP_ECHO_REPLY>().max(size_of::<ICMPV6_ECHO_REPLY_LH>())
            + len
            + ICMP_HEADER_LEN
            + size_of::<IO_STATUS_BLOCK>())
        .div_ceil(size_of::<u64>());
        let mut pending = PendingEcho {
            addr: request.addr,
            seq: request.seq,
            request: payload,
            reply: vec![0; reply_words],
            completion: Arc::new(Completion {
                id,
                queue: self.completion_queue.clone(),
            }),
            reported: false,
        };
        let options = IP_OPTION_INFORMATION {
            Ttl: request.ttl,
            Flags: if request.addr.is_ipv4() && request.dont_fragment {
                IP_FLAG_DF as u8
            } else {
                0
            },
            ..Default::default()
        };
        let context = Arc::as_ptr(&pending.completion).cast::<c_void>();
        let data = pending.request.as_ptr().cast::<c_void>();
        let reply = pending.reply.as_mut_ptr().cast::<c_void>();
        let reply_bytes = (reply_words * size_of::<u64>()) as u32;
        let timeout = request
            .receive_window
            .as_millis()
            .min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: The handle is live and the API copies the address and options during
        // submission. The request, reply and completion context stay live until the APC.
        let count = unsafe {
            match request.addr {
                IpAddr::V4(addr) => IcmpSendEcho2Ex(
                    handle.0,
                    ptr::null_mut(),
                    Some(echo_completed),
                    context,
                    0,
                    u32::from_ne_bytes(addr.octets()),
                    data,
                    request.payload_len,
                    &options,
                    reply,
                    reply_bytes,
                    timeout,
                ),
                IpAddr::V6(addr) => Icmp6SendEcho2(
                    handle.0,
                    ptr::null_mut(),
                    Some(echo_completed),
                    context,
                    &sockaddr_v6(Ipv6Addr::UNSPECIFIED),
                    &sockaddr_v6(addr),
                    data,
                    request.payload_len,
                    &options,
                    reply,
                    reply_bytes,
                    timeout,
                ),
            }
        };
        if count != 0 {
            self.ready.extend(pending.event(false, None));
            self.keep_reported(id, pending, request.receive_window);
            return SendOutcome::Sent { sent_ns };
        }
        // SAFETY: This reads the failure code from the ICMP call above.
        match unsafe { GetLastError() } {
            ERROR_IO_PENDING => {
                self.pending.insert(id, pending);
                SendOutcome::Sent { sent_ns }
            }
            IP_REQ_TIMED_OUT => {
                self.keep_reported(id, pending, request.receive_window);
                SendOutcome::Sent { sent_ns }
            }
            ERROR_NOT_ENOUGH_MEMORY | ERROR_NO_SYSTEM_RESOURCES | IP_NO_RESOURCES => {
                SendOutcome::Again
            }
            status => SendOutcome::Failed(status_text(status, request.addr)),
        }
    }

    fn info(&self) -> BackendInfo {
        self.info.clone()
    }

    fn defer_cleanup(&self) -> bool {
        // Closing ICMP handles can wait for outstanding requests. Their buffers and
        // callbacks must stay on the issuing engine thread until cleanup completes.
        !self.pending.is_empty()
    }
}

impl WindowsBackend {
    /// Keeps a request that has its result already, because the API can still queue an
    /// APC that uses its buffers.
    fn keep_reported(&mut self, id: u64, mut pending: PendingEcho, receive_window: Duration) {
        pending.reported = true;
        self.pending.insert(id, pending);
        self.reported
            .push_back((Instant::now() + receive_window + APC_GRACE, id));
    }
}

impl Drop for WindowsBackend {
    fn drop(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        for handle in [&self.v4, &self.v6].into_iter().flatten() {
            // SAFETY: Cancel pending I/O on this backend's own live handle.
            unsafe { CancelIoEx(handle.0, ptr::null()) };
        }
        let deadline = Instant::now() + Duration::from_secs(1);
        while !self.pending.is_empty() && Instant::now() < deadline {
            // SAFETY: Cancellation completes asynchronously via the same issuing thread.
            unsafe { SleepEx(10, 1) };
            for (id, _) in self.completed.try_iter() {
                self.pending.remove(&id);
            }
        }
        if !self.pending.is_empty() {
            drop(self.v4.take());
            drop(self.v6.take());
            // SAFETY: Give any newly queued cancellation completions a chance to run.
            unsafe { SleepEx(0, 1) };
            for (id, _) in self.completed.try_iter() {
                self.pending.remove(&id);
            }
            if !self.pending.is_empty() {
                tracing::warn!(
                    pending = self.pending.len(),
                    "Windows ICMP cancellation did not complete"
                );
                // Keep buffers alive if the driver has not returned ownership. Freeing them
                // here could allow Windows to write into released memory after shutdown.
                std::mem::forget(std::mem::take(&mut self.pending));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::HostId;

    #[test]
    fn loopback_returns_the_sent_payload_for_each_family() {
        let mut backend = WindowsBackend::open().unwrap();
        let mut events = Vec::new();
        let token = Token {
            nonce: 42,
            host: HostId(7),
            epoch: 1,
            sent_ns: 0,
        };
        for addr in [
            IpAddr::from(Ipv4Addr::LOCALHOST),
            IpAddr::from(Ipv6Addr::LOCALHOST),
        ] {
            for payload_len in [0, 32, 4096] {
                let request = SendRequest {
                    addr,
                    seq: 1,
                    token,
                    payload_len,
                    ttl: 64,
                    dont_fragment: true,
                    receive_window: Duration::from_secs(2),
                };
                let outcome = backend.send(&request);
                let SendOutcome::Sent { sent_ns } = outcome else {
                    panic!("{outcome:?}")
                };
                let deadline = Instant::now() + Duration::from_secs(2);
                while events.is_empty() && Instant::now() < deadline {
                    backend.wait(Duration::from_millis(20), &mut events);
                }
                let event = events.pop();
                let Some(BackendEvent::Reply {
                    src,
                    seq,
                    token: actual,
                    payload_len: size,
                    ttl,
                    timing,
                }) = event
                else {
                    panic!("{addr}, {payload_len} bytes: {event:?}")
                };
                assert_eq!((src, seq, size), (addr, 1, usize::from(payload_len)));
                assert_eq!(
                    actual,
                    (payload_len != 0).then_some(Token { sent_ns, ..token })
                );
                assert_eq!(ttl.is_some(), addr.is_ipv4());
                assert!(matches!(timing, Timing::Rtt(_)));
            }
        }
    }
}
