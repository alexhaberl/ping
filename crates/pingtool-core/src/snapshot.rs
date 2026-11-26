//! Snapshot types that the engine publishes: `RowSnapshot`, `DetailSnapshot`.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::SystemTime;

use crate::events::Event;
use crate::model::{Family, HostId};
use crate::state::State;

/// Number of probe results in the sparkline of a row.
pub const SPARK_LEN: usize = 30;

/// All data that a front end shows, at one point in time.
///
/// The engine publishes a new snapshot at each `ui.publish_ms`, and only if something changed.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Number of the snapshot. It increments at each publish.
    pub seq: u64,
    /// Wall-clock time of the publish.
    pub taken_at: SystemTime,
    /// One row for each host, in the order in which the hosts were added.
    pub rows: Vec<RowSnapshot>,
    /// The history of the selected host.
    pub detail: Option<DetailSnapshot>,
    /// Number of hosts in each state. The index is [`State::index`].
    pub counts: [u32; State::COUNT],
    /// Diagnostic values of the engine.
    pub diag: Diag,
    /// The newest state changes, the oldest first. At most 1000 events.
    pub events: Arc<Vec<Event>>,
}

impl Snapshot {
    /// Returns a snapshot without hosts.
    pub fn empty() -> Self {
        Self {
            seq: 0,
            taken_at: SystemTime::now(),
            rows: Vec::new(),
            detail: None,
            counts: [0; State::COUNT],
            diag: Diag::default(),
            events: Arc::new(Vec::new()),
        }
    }
}

/// Diagnostic values of the engine.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Diag {
    /// Echo requests for each second, measured since the last snapshot.
    pub sends_per_s: f32,
    /// Echo replies for each second, measured since the last snapshot.
    pub replies_per_s: f32,
    /// Replies that match no probe of this engine.
    pub foreign: u64,
    /// Sends that the scheduler did not do because the loop was late.
    pub skipped: u64,
    /// RTT samples that the engine dropped because the wall clock jumped.
    pub clock_step: u64,
    /// Sends that the engine did again because the send buffer was full.
    pub send_again: u64,
    /// Probes that wait for a reply or for the end of the time for late replies.
    pub outstanding: u32,
}

/// The values of one host for the table.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSnapshot {
    /// The identifier of the host.
    pub id: HostId,
    /// The target text.
    pub target: Arc<str>,
    /// The label.
    pub label: Option<Arc<str>>,
    /// The resolved address.
    pub addr: Option<IpAddr>,
    /// The reverse DNS name.
    pub rev_name: Option<Arc<str>>,
    /// The state.
    pub state: State,
    /// Wall-clock time of the last state change.
    pub state_since: SystemTime,
    /// The detail for the states `DOWN`, `UNRESOLVED`, and `STALE`.
    pub reason: Option<Arc<str>>,
    /// RTT of the last reply in microseconds.
    pub last_rtt_us: Option<u32>,
    /// Average RTT of the replies in the last 10 completed probes, in microseconds.
    pub avg10_us: Option<u32>,
    /// Smallest RTT in microseconds.
    pub min_us: Option<u32>,
    /// Largest RTT in microseconds.
    pub max_us: Option<u32>,
    /// Average RTT in microseconds.
    pub avg_us: Option<u32>,
    /// Jitter in microseconds.
    pub jitter_us: Option<u32>,
    /// Loss window in percent.
    pub loss_pct: Option<f32>,
    /// Number of sent probes.
    pub sent: u64,
    /// Number of replies.
    pub received: u64,
    /// Number of lost probes.
    pub lost: u64,
    /// Number of replies after the timeout.
    pub late: u64,
    /// TTL or hop limit of the last reply.
    pub reply_ttl: Option<u8>,
    /// The last results, the oldest first. `None` is a lost probe. Only the last
    /// `spark_len` cells have a result.
    pub spark: [Option<u32>; SPARK_LEN],
    /// Number of cells of `spark` that have a result.
    pub spark_len: u8,
    /// The configuration of the host.
    pub config: HostConfigView,
    /// Time since the last completed probe in milliseconds.
    pub last_result_age_ms: u32,
}

/// The configuration values of a host that the table shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct HostConfigView {
    pub interval_ms: u32,
    pub timeout_ms: u32,
    pub payload_len: u16,
    pub ttl: u8,
    pub dont_fragment: bool,
    pub paused: bool,
    pub family: Family,
}

/// The history of the selected host, for the RTT plot.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailSnapshot {
    /// The host.
    pub id: HostId,
    /// The last 600 completed probes, the oldest first. `None` is a lost probe.
    pub history: Vec<(SystemTime, Option<u32>)>,
}
