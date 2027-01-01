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
/// The engine publishes a new snapshot at each `ui.publish_ms()`, from `ui.update_rate`, and only if something changed.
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

/// Number of buckets in [`Diag::send_dev`].
pub const SEND_DEV_BUCKETS: usize = 64;
/// Width of one bucket of [`Diag::send_dev`] in microseconds.
pub const SEND_DEV_BUCKET_US: u64 = 100;

/// What a histogram bucket tells us about a send time difference, in microseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendDeviation {
    /// Upper bound of a regular bucket.
    AtMost(u64),
    /// Lower bound of the open-ended last bucket.
    AtLeast(u64),
}

/// Diagnostic values of the engine.
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// Requests that have neither completed nor timed out.
    pub active: u32,
    /// Largest number of requests active at the same time.
    pub peak_active: u32,
    /// Largest number of expired requests retained to recognize late replies.
    pub peak_retained: u32,
    /// Requests that the operating system did not accept.
    pub send_errors: u64,
    /// Histogram of the difference between the send time and the planned time, since the
    /// start of the engine. Bucket `i` counts the sends with a difference from `i * 100 us`
    /// to less than `(i + 1) * 100 us`. The last bucket also counts all larger differences.
    pub send_dev: [u64; SEND_DEV_BUCKETS],
}

impl Default for Diag {
    fn default() -> Self {
        Self {
            sends_per_s: 0.0,
            replies_per_s: 0.0,
            foreign: 0,
            skipped: 0,
            clock_step: 0,
            send_again: 0,
            outstanding: 0,
            active: 0,
            peak_active: 0,
            peak_retained: 0,
            send_errors: 0,
            send_dev: [0; SEND_DEV_BUCKETS],
        }
    }
}

impl Diag {
    /// Returns a bound for percentile `p` (0 to 100) of the send time differences.
    /// Returns `None` before the first send.
    pub fn send_dev_percentile_us(&self, p: f64) -> Option<SendDeviation> {
        let total: u64 = self.send_dev.iter().sum();
        if total == 0 {
            return None;
        }
        let rank = ((p / 100.0) * total as f64).ceil().max(1.0) as u64;
        let mut seen = 0;
        let last = SEND_DEV_BUCKETS - 1;
        for (i, count) in self.send_dev[..last].iter().enumerate() {
            seen += count;
            if seen >= rank {
                return Some(SendDeviation::AtMost((i as u64 + 1) * SEND_DEV_BUCKET_US));
            }
        }
        Some(SendDeviation::AtLeast(last as u64 * SEND_DEV_BUCKET_US))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_dev_percentiles() {
        use SendDeviation::{AtLeast, AtMost};

        let mut diag = Diag::default();
        assert_eq!(diag.send_dev_percentile_us(50.0), None);
        diag.send_dev[0] = 98;
        diag.send_dev[3] = 1;
        diag.send_dev[SEND_DEV_BUCKETS - 1] = 1;
        assert_eq!(diag.send_dev_percentile_us(50.0), Some(AtMost(100)));
        assert_eq!(diag.send_dev_percentile_us(98.0), Some(AtMost(100)));
        assert_eq!(diag.send_dev_percentile_us(99.0), Some(AtMost(400)));
        assert_eq!(diag.send_dev_percentile_us(100.0), Some(AtLeast(6300)));
    }
}
