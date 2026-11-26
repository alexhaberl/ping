//! A backend for tests. It sends nothing and receives what the test gives it.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Backend, BackendEvent, BackendInfo, SendOutcome, SendRequest, SocketMode};
use crate::clock::{Clock, FakeClock};

/// The data that a test and its [`FakeBackend`] share.
#[derive(Debug, Default)]
pub struct FakeState {
    /// All requests that the engine sent, with their send time.
    pub sent: Vec<(SendRequest, u64)>,
    /// Messages that the next call of `wait` returns.
    pub events: VecDeque<BackendEvent>,
    /// Results for the next calls of `send`. If the queue is empty, the result is `Sent`.
    pub outcomes: VecDeque<SendOutcome>,
    /// The value that `info` returns.
    pub info: BackendInfo,
}

/// A backend that records the requests and returns the messages of [`FakeState`].
#[derive(Clone, Debug)]
pub struct FakeBackend {
    /// Shared with the test.
    pub state: Arc<Mutex<FakeState>>,
    clock: FakeClock,
    /// Wait up to 1 ms in `wait`. An engine thread then does not use a full CPU core.
    sleep: bool,
}

impl FakeBackend {
    /// Returns a backend with datagram sockets for IPv4 and IPv6.
    pub fn new(clock: FakeClock) -> Self {
        let state = FakeState {
            info: BackendInfo {
                v4: Some(SocketMode::Datagram),
                v6: Some(SocketMode::Datagram),
                ..Default::default()
            },
            ..Default::default()
        };
        Self {
            state: Arc::new(Mutex::new(state)),
            clock,
            sleep: false,
        }
    }

    /// Returns a backend for an engine thread with the system clock. `wait` waits up to
    /// 1 ms if no message is queued.
    pub fn for_thread() -> Self {
        Self {
            sleep: true,
            ..Self::new(FakeClock::new())
        }
    }
}

impl Backend for FakeBackend {
    fn wait(&mut self, timeout: Duration, events: &mut Vec<BackendEvent>) {
        let before = events.len();
        events.extend(self.state.lock().unwrap().events.drain(..));
        if self.sleep && events.len() == before {
            std::thread::sleep(timeout.min(Duration::from_millis(1)));
        }
    }

    fn send(&mut self, request: &SendRequest) -> SendOutcome {
        let mut state = self.state.lock().unwrap();
        let sent_ns = self.clock.realtime_ns();
        let outcome = state
            .outcomes
            .pop_front()
            .unwrap_or(SendOutcome::Sent { sent_ns });
        if matches!(outcome, SendOutcome::Sent { .. }) {
            state.sent.push((*request, sent_ns));
        }
        outcome
    }

    fn info(&self) -> BackendInfo {
        self.state.lock().unwrap().info.clone()
    }
}
