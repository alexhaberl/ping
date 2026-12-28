//! Host statistics: counters, ring buffer, jitter, loss window.
//!
//! The functions do not read a clock. The caller gives the time.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Number of probe results that the history of a host holds.
pub const HISTORY_LEN: usize = 600;

/// Number of probe results for the average 10.
pub const AVG10_LEN: usize = 10;

/// One completed probe in the history. A completed probe is a reply or a timeout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Wall-clock time of the result, in milliseconds since the Unix epoch.
    pub at_ms: u64,
    /// RTT in microseconds. `None` is a lost probe.
    pub rtt_us: Option<u32>,
}

impl Sample {
    /// Returns the wall-clock time of the result.
    pub fn at(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(self.at_ms)
    }
}

/// The measured values of one host since the last reset.
#[derive(Clone, Debug, Default)]
pub struct HostStats {
    /// Number of probes that the engine sent.
    pub sent: u64,
    /// Number of replies that arrived before the timeout.
    pub received: u64,
    /// Number of probes without a reply before the timeout.
    pub lost: u64,
    /// Number of replies that arrived after the timeout. A late reply stays a lost probe.
    pub late: u64,
    /// Number of lost probes since the last reply.
    pub consecutive_lost: u32,
    /// Number of replies since the last lost probe.
    pub consecutive_ok: u32,
    /// RTT of the last reply in microseconds.
    pub last_rtt_us: Option<u32>,
    /// Smallest RTT in microseconds.
    pub min_us: Option<u32>,
    /// Largest RTT in microseconds.
    pub max_us: Option<u32>,
    /// Sum of all RTTs in microseconds, for the average.
    pub sum_us: u64,
    /// TTL or hop limit of the last reply.
    pub reply_ttl: Option<u8>,
    /// Wall-clock time of the last reply, in milliseconds since the Unix epoch.
    pub last_reply_at_ms: Option<u64>,
    /// The last ICMP error, for example "Destination Host Unreachable from 192.0.2.1".
    pub last_error: Option<Arc<str>>,
    /// Jitter estimate in microseconds. See [`HostStats::jitter_us`].
    jitter: f64,
    /// Number of RTT differences in the jitter estimate.
    jitter_samples: u64,
    history: VecDeque<Sample>,
}

impl HostStats {
    /// Returns statistics with all counters at zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets all counters to zero and removes the history.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Counts a probe that the engine sent.
    pub fn record_sent(&mut self) {
        self.sent += 1;
    }

    /// Records a reply that arrived before the timeout.
    pub fn record_reply(&mut self, rtt_us: u32, at_ms: u64, ttl: Option<u8>) {
        self.received += 1;
        self.consecutive_ok = self.consecutive_ok.saturating_add(1);
        self.consecutive_lost = 0;
        if let Some(previous) = self.last_rtt_us {
            // RFC 3550 section 6.4.1: J += (|D| - J) / 16.
            let d = f64::from(rtt_us.abs_diff(previous));
            self.jitter += (d - self.jitter) / 16.0;
            self.jitter_samples += 1;
        }
        self.last_rtt_us = Some(rtt_us);
        self.min_us = Some(self.min_us.map_or(rtt_us, |min| min.min(rtt_us)));
        self.max_us = Some(self.max_us.map_or(rtt_us, |max| max.max(rtt_us)));
        self.sum_us += u64::from(rtt_us);
        self.reply_ttl = ttl.or(self.reply_ttl);
        self.last_reply_at_ms = Some(at_ms);
        self.push(Sample {
            at_ms,
            rtt_us: Some(rtt_us),
        });
    }

    /// Records a probe that got no reply before the timeout, or that got an ICMP error.
    pub fn record_lost(&mut self, at_ms: u64, error: Option<Arc<str>>) {
        self.lost += 1;
        self.consecutive_lost = self.consecutive_lost.saturating_add(1);
        self.consecutive_ok = 0;
        if error.is_some() {
            self.last_error = error;
        }
        self.push(Sample {
            at_ms,
            rtt_us: None,
        });
    }

    /// Counts a reply that arrived after its timeout. The probe stays lost.
    pub fn record_late(&mut self) {
        self.late += 1;
    }

    fn push(&mut self, sample: Sample) {
        if self.history.len() == HISTORY_LEN {
            self.history.pop_front();
        }
        self.history.push_back(sample);
    }

    /// Returns the number of completed probes.
    pub fn completed(&self) -> u64 {
        self.received + self.lost
    }

    /// Returns the average RTT of all replies in microseconds.
    pub fn avg_us(&self) -> Option<u32> {
        (self.received > 0).then(|| (self.sum_us / self.received) as u32)
    }

    /// Returns the average RTT of the replies in the last 10 completed probes.
    ///
    /// Returns `None` if these probes have no reply.
    pub fn avg10_us(&self) -> Option<u32> {
        let (sum, count) = self
            .recent(AVG10_LEN)
            .filter_map(|sample| sample.rtt_us)
            .fold((0u64, 0u64), |(sum, count), rtt| {
                (sum + u64::from(rtt), count + 1)
            });
        (count > 0).then(|| (sum / count) as u32)
    }

    /// Returns the lost probes in the last `window` completed probes, in percent.
    ///
    /// Returns `None` if no probe is completed.
    pub fn loss_pct(&self, window: u32) -> Option<f32> {
        let mut completed = 0u32;
        let mut lost = 0u32;
        for sample in self.recent(window as usize) {
            completed += 1;
            lost += u32::from(sample.rtt_us.is_none());
        }
        if completed == 0 {
            return None;
        }
        Some(lost as f32 * 100.0 / completed as f32)
    }

    /// Returns the jitter estimate of RFC 3550 in microseconds.
    ///
    /// Returns `None` before the second reply.
    pub fn jitter_us(&self) -> Option<u32> {
        (self.jitter_samples > 0).then(|| self.jitter.round() as u32)
    }

    /// Returns the last `n` completed probes, the oldest first.
    pub fn recent(&self, n: usize) -> impl Iterator<Item = &Sample> {
        self.history
            .iter()
            .skip(self.history.len().saturating_sub(n))
    }

    /// Returns all completed probes in the history, the oldest first.
    pub fn history(&self) -> impl ExactSizeIterator<Item = &Sample> {
        self.history.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(results: &[Option<u32>]) -> HostStats {
        let mut s = HostStats::new();
        for (i, result) in results.iter().enumerate() {
            s.record_sent();
            match result {
                Some(rtt) => s.record_reply(*rtt, i as u64, Some(64)),
                None => s.record_lost(i as u64, None),
            }
        }
        s
    }

    #[test]
    fn new_stats_have_no_values() {
        let s = HostStats::new();
        assert_eq!(s.completed(), 0);
        assert_eq!(s.avg_us(), None);
        assert_eq!(s.avg10_us(), None);
        assert_eq!(s.loss_pct(100), None);
        assert_eq!(s.jitter_us(), None);
        assert_eq!(s.history().len(), 0);
    }

    #[test]
    fn counters_min_max_avg() {
        let s = stats(&[Some(300), None, Some(100), Some(200)]);
        assert_eq!((s.sent, s.received, s.lost, s.late), (4, 3, 1, 0));
        assert_eq!(s.completed(), 4);
        assert_eq!(s.last_rtt_us, Some(200));
        assert_eq!((s.min_us, s.max_us), (Some(100), Some(300)));
        assert_eq!(s.avg_us(), Some(200));
        assert_eq!(s.reply_ttl, Some(64));
        assert_eq!(s.last_reply_at_ms, Some(3));
    }

    #[test]
    fn consecutive_counters() {
        let mut s = stats(&[Some(1), Some(1), None]);
        assert_eq!((s.consecutive_ok, s.consecutive_lost), (0, 1));
        s.record_lost(0, None);
        assert_eq!((s.consecutive_ok, s.consecutive_lost), (0, 2));
        s.record_reply(1, 0, None);
        assert_eq!((s.consecutive_ok, s.consecutive_lost), (1, 0));
    }

    #[test]
    fn avg10_uses_the_replies_of_the_last_10_completed_probes() {
        // 5 old probes with a large RTT, then 10 probes: 8 replies of 100 and 2 lost.
        let mut results = vec![Some(9000); 5];
        results.extend([Some(100); 4]);
        results.extend([None; 2]);
        results.extend([Some(100); 4]);
        assert_eq!(stats(&results).avg10_us(), Some(100));

        assert_eq!(stats(&[Some(100), Some(301)]).avg10_us(), Some(200));
    }

    #[test]
    fn avg10_is_none_if_the_last_10_probes_are_lost() {
        let mut results = vec![Some(100); 3];
        results.extend([None; 10]);
        let s = stats(&results);
        assert_eq!(s.avg10_us(), None);
        assert_eq!(s.avg_us(), Some(100));
    }

    #[test]
    fn loss_window() {
        let s = stats(&[Some(1), None, Some(1), None]);
        assert_eq!(s.loss_pct(100), Some(50.0));
        assert_eq!(s.loss_pct(1), Some(100.0));
        assert_eq!(s.loss_pct(3), Some(200.0 / 3.0));

        // 100 lost probes go out of a window of 100 after 100 replies.
        let mut results = vec![None; 100];
        results.extend([Some(1); 95]);
        assert_eq!(stats(&results).loss_pct(100), Some(5.0));
        results.extend([Some(1); 5]);
        assert_eq!(stats(&results).loss_pct(100), Some(0.0));
    }

    #[test]
    fn jitter_is_the_rfc_3550_estimate() {
        let s = stats(&[Some(1000)]);
        assert_eq!(s.jitter_us(), None);
        // D = 1600: J = 0 + (1600 - 0) / 16 = 100.
        let mut s = stats(&[Some(1000), Some(2600)]);
        assert_eq!(s.jitter_us(), Some(100));
        // D = 0: J = 100 + (0 - 100) / 16 = 93.75.
        s.record_reply(2600, 0, None);
        assert_eq!(s.jitter_us(), Some(94));
        // A lost probe does not change the estimate. D uses the last reply.
        s.record_lost(0, None);
        assert_eq!(s.jitter_us(), Some(94));
        s.record_reply(1000, 0, None);
        // D = 1600: J = 93.75 + (1600 - 93.75) / 16 = 187.89.
        assert_eq!(s.jitter_us(), Some(188));
    }

    #[test]
    fn constant_rtt_has_zero_jitter() {
        assert_eq!(stats(&[Some(500); 50]).jitter_us(), Some(0));
    }

    #[test]
    fn late_reply_does_not_change_lost() {
        let mut s = stats(&[None]);
        s.record_late();
        assert_eq!((s.lost, s.late, s.received), (1, 1, 0));
        assert_eq!(s.consecutive_lost, 1);
        assert_eq!(s.loss_pct(100), Some(100.0));
        assert_eq!(s.last_rtt_us, None);
    }

    #[test]
    fn history_holds_the_last_600_results() {
        let results: Vec<_> = (0..700).map(Some).collect();
        let s = stats(&results);
        assert_eq!(s.history().len(), HISTORY_LEN);
        assert_eq!(s.history().next().unwrap().rtt_us, Some(100));
        assert_eq!(s.history().last().unwrap().rtt_us, Some(699));
        let recent: Vec<_> = s.recent(3).map(|x| x.rtt_us.unwrap()).collect();
        assert_eq!(recent, [697, 698, 699]);
        assert_eq!(s.recent(5000).count(), HISTORY_LEN);
        // min, max, and the counters are for all probes, not only for the history.
        assert_eq!(s.min_us, Some(0));
        assert_eq!(s.received, 700);
    }

    #[test]
    fn sample_time() {
        let sample = Sample {
            at_ms: 1500,
            rtt_us: None,
        };
        assert_eq!(sample.at(), UNIX_EPOCH + Duration::from_millis(1500));
    }

    #[test]
    fn last_error_stays_until_the_next_error() {
        let mut s = HostStats::new();
        s.record_lost(
            0,
            Some("Destination Host Unreachable from 192.0.2.1".into()),
        );
        s.record_lost(0, None);
        assert_eq!(
            s.last_error.as_deref(),
            Some("Destination Host Unreachable from 192.0.2.1")
        );
    }

    #[test]
    fn reset_sets_all_values_to_zero() {
        let mut s = stats(&[Some(300), None, Some(100)]);
        s.record_late();
        s.reset();
        assert_eq!((s.sent, s.received, s.lost, s.late), (0, 0, 0, 0));
        assert_eq!((s.consecutive_ok, s.consecutive_lost), (0, 0));
        assert_eq!((s.min_us, s.max_us, s.last_rtt_us), (None, None, None));
        assert_eq!(s.avg_us(), None);
        assert_eq!(s.jitter_us(), None);
        assert_eq!(s.loss_pct(100), None);
        assert_eq!(s.history().len(), 0);
    }
}
