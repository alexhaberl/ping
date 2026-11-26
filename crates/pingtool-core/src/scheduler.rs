//! Scheduler: min-heaps for the next send and for probe timeouts.
//!
//! The scheduler never searches a heap. An entry that is not valid stays in the heap until
//! its time comes, and the scheduler or the caller drops it then.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use crate::model::HostId;

/// A probe that the engine must send now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DueSend {
    /// The host of the probe.
    pub id: HostId,
    /// The epoch of the host.
    pub epoch: u32,
    /// The time for which the scheduler planned the send.
    pub planned: Instant,
}

/// The timeout of an outstanding probe. The key of the probe is `(addr, seq)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DueTimeout {
    /// The time at which the probe is lost.
    pub deadline: Instant,
    /// Destination address of the probe.
    pub addr: IpAddr,
    /// Sequence number of the probe.
    pub seq: u16,
}

/// The plan of all sends and timeouts.
#[derive(Debug, Default)]
pub struct Scheduler {
    sends: BinaryHeap<Reverse<(Instant, HostId, u32)>>,
    timeouts: BinaryHeap<Reverse<DueTimeout>>,
    skipped: u64,
}

impl Scheduler {
    /// Returns a scheduler without entries.
    pub fn new() -> Self {
        Self::default()
    }

    /// Plans the first send of each host of a batch.
    ///
    /// Each item is `(id, epoch, interval)`. The host at position `i` of `n` starts at
    /// `now + i * interval / n`, so the sends of the batch do not come at the same time.
    pub fn add_batch(&mut self, now: Instant, hosts: &[(HostId, u32, Duration)]) {
        let n = hosts.len() as u32;
        for (i, (id, epoch, interval)) in hosts.iter().enumerate() {
            let start = now + *interval * i as u32 / n;
            self.add(start, *id, *epoch);
        }
    }

    /// Plans the next send of one host at `at`.
    pub fn add(&mut self, at: Instant, id: HostId, epoch: u32) {
        self.sends.push(Reverse((at, id, epoch)));
    }

    /// Returns the time of the first planned send. The entry is possibly not valid anymore.
    pub fn next_send(&self) -> Option<Instant> {
        self.sends.peek().map(|Reverse((at, _, _))| *at)
    }

    /// Moves all sends that are due at `now + horizon` or before into `out`, and plans the
    /// next send of each of these hosts.
    ///
    /// `lookup` returns the current epoch and interval of a host, or `None` if the host has
    /// no planned sends (it was removed, or it is paused). The scheduler drops an entry whose
    /// epoch is not the current epoch.
    ///
    /// The next send is the planned time plus the interval, not `now` plus the interval. If
    /// `now` is later than the planned time by more than one interval, the scheduler does not
    /// send the missed probes. It counts them, see [`Scheduler::take_skipped`].
    pub fn due_sends(
        &mut self,
        now: Instant,
        horizon: Duration,
        lookup: impl Fn(HostId) -> Option<(u32, Duration)>,
        out: &mut Vec<DueSend>,
    ) {
        let limit = now + horizon;
        while let Some(Reverse((planned, id, epoch))) = self.sends.peek().copied() {
            if planned > limit {
                break;
            }
            self.sends.pop();
            let Some((current_epoch, interval)) = lookup(id) else {
                continue;
            };
            if current_epoch != epoch {
                continue;
            }
            out.push(DueSend { id, epoch, planned });

            let interval = interval.max(Duration::from_millis(1));
            let late = now.saturating_duration_since(planned);
            let missed = (late.as_nanos() / interval.as_nanos()) as u32;
            self.skipped += u64::from(missed);
            self.sends
                .push(Reverse((planned + interval * (missed + 1), id, epoch)));
        }
    }

    /// Returns the number of sends that the scheduler did not do since the last call.
    pub fn take_skipped(&mut self) -> u64 {
        std::mem::take(&mut self.skipped)
    }

    /// Adds the timeout of an outstanding probe.
    pub fn add_timeout(&mut self, deadline: Instant, addr: IpAddr, seq: u16) {
        self.timeouts.push(Reverse(DueTimeout {
            deadline,
            addr,
            seq,
        }));
    }

    /// Returns the time of the first timeout. The probe is possibly completed already.
    pub fn next_timeout(&self) -> Option<Instant> {
        self.timeouts.peek().map(|Reverse(t)| t.deadline)
    }

    /// Moves all timeouts with a deadline at `now` or before into `out`.
    ///
    /// The caller must make sure that the probe is outstanding and has this deadline. A probe
    /// that got a reply leaves its entry in the heap.
    pub fn due_timeouts(&mut self, now: Instant, out: &mut Vec<DueTimeout>) {
        while let Some(Reverse(timeout)) = self.timeouts.peek().copied() {
            if timeout.deadline > now {
                break;
            }
            self.timeouts.pop();
            out.push(timeout);
        }
    }

    /// Returns the number of entries in the two heaps, for diagnostics.
    pub fn len(&self) -> (usize, usize) {
        (self.sends.len(), self.timeouts.len())
    }

    /// Reports whether the scheduler has no entries.
    pub fn is_empty(&self) -> bool {
        self.sends.is_empty() && self.timeouts.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::clock::{Clock, FakeClock};

    const SECOND: Duration = Duration::from_secs(1);
    const HORIZON: Duration = Duration::from_millis(1);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// Hosts with their epoch and interval, as the engine keeps them.
    #[derive(Default)]
    struct Hosts(HashMap<HostId, (u32, Duration)>);

    impl Hosts {
        fn batch(n: u64, interval: Duration) -> (Self, Vec<(HostId, u32, Duration)>) {
            let batch: Vec<_> = (0..n).map(|i| (HostId(i), 0, interval)).collect();
            let map = batch.iter().map(|(id, e, i)| (*id, (*e, *i))).collect();
            (Hosts(map), batch)
        }

        fn due(&self, s: &mut Scheduler, now: Instant) -> Vec<DueSend> {
            let mut out = Vec::new();
            s.due_sends(now, HORIZON, |id| self.0.get(&id).copied(), &mut out);
            out
        }
    }

    fn ids(due: &[DueSend]) -> Vec<u64> {
        due.iter().map(|d| d.id.0).collect()
    }

    #[test]
    fn start_times_spread_over_the_interval() {
        let clock = FakeClock::new();
        let start = clock.now();
        let (hosts, batch) = Hosts::batch(4, SECOND);
        let mut s = Scheduler::new();
        s.add_batch(start, &batch);
        assert_eq!(s.next_send(), Some(start));

        assert_eq!(ids(&hosts.due(&mut s, clock.now())), [0]);
        for expected in 1..4 {
            // The horizon is 1 ms, so a send is due 1 ms before its planned time.
            clock.advance(ms(248));
            assert_eq!(ids(&hosts.due(&mut s, clock.now())), [], "before the slot");
            clock.advance(ms(2));
            let due = hosts.due(&mut s, clock.now());
            assert_eq!(ids(&due), [expected]);
            assert_eq!(due[0].planned, start + ms(250) * expected as u32);
        }
    }

    #[test]
    fn spread_of_2000_hosts_has_no_two_sends_at_the_same_time() {
        let clock = FakeClock::new();
        let (hosts, batch) = Hosts::batch(2000, SECOND);
        let mut s = Scheduler::new();
        s.add_batch(clock.now(), &batch);
        // 2000 hosts in 1 s: one send for each 500 us. A pass with a 1 ms horizon gets three.
        assert_eq!(hosts.due(&mut s, clock.now()).len(), 3);
        clock.advance(ms(500));
        assert_eq!(hosts.due(&mut s, clock.now()).len(), 1000);
    }

    #[test]
    fn a_new_batch_spreads_over_its_own_interval() {
        let clock = FakeClock::new();
        let start = clock.now();
        let mut s = Scheduler::new();
        let batch: Vec<_> = (0..2).map(|i| (HostId(i), 0, ms(500))).collect();
        s.add_batch(start, &batch);
        let hosts = Hosts(batch.iter().map(|(id, e, i)| (*id, (*e, *i))).collect());
        clock.advance(ms(250));
        let due = hosts.due(&mut s, clock.now());
        assert_eq!(due[1].planned, start + ms(250));
    }

    #[test]
    fn next_send_is_the_planned_time_plus_the_interval() {
        let clock = FakeClock::new();
        let start = clock.now();
        let (hosts, batch) = Hosts::batch(1, SECOND);
        let mut s = Scheduler::new();
        s.add_batch(start, &batch);

        // The loop is 300 ms late. The next send stays at start + 1 s.
        clock.advance(ms(300));
        assert_eq!(hosts.due(&mut s, clock.now())[0].planned, start);
        assert_eq!(s.next_send(), Some(start + SECOND));
        assert_eq!(s.take_skipped(), 0);
    }

    #[test]
    fn sends_within_the_horizon_come_in_one_pass() {
        let clock = FakeClock::new();
        let now = clock.now();
        let (hosts, _) = Hosts::batch(3, SECOND);
        let mut s = Scheduler::new();
        s.add(now + Duration::from_micros(400), HostId(0), 0);
        s.add(now + Duration::from_micros(1000), HostId(1), 0);
        s.add(now + Duration::from_micros(1001), HostId(2), 0);
        assert_eq!(ids(&hosts.due(&mut s, now)), [0, 1]);
    }

    #[test]
    fn old_epoch_is_dropped() {
        let clock = FakeClock::new();
        let (mut hosts, batch) = Hosts::batch(2, SECOND);
        let mut s = Scheduler::new();
        s.add_batch(clock.now(), &batch);

        // An edit of host 0 gives a new epoch and a new entry. The old entry stays in the heap.
        hosts.0.insert(HostId(0), (1, SECOND));
        s.add(clock.now() + ms(100), HostId(0), 1);
        assert_eq!(s.len().0, 3);

        assert_eq!(ids(&hosts.due(&mut s, clock.now())), []);
        clock.advance(ms(100));
        let due = hosts.due(&mut s, clock.now());
        assert_eq!(ids(&due), [0]);
        assert_eq!(due[0].epoch, 1);
        // The dropped entry did not plan a next send: one entry for each host.
        clock.advance(ms(400));
        assert_eq!(ids(&hosts.due(&mut s, clock.now())), [1]);
        assert_eq!(s.len().0, 2);
    }

    #[test]
    fn removed_or_paused_host_is_dropped() {
        let clock = FakeClock::new();
        let (mut hosts, batch) = Hosts::batch(1, SECOND);
        let mut s = Scheduler::new();
        s.add_batch(clock.now(), &batch);
        hosts.0.clear();
        assert_eq!(ids(&hosts.due(&mut s, clock.now())), []);
        assert!(s.is_empty());
    }

    #[test]
    fn late_loop_skips_the_missed_sends() {
        let clock = FakeClock::new();
        let start = clock.now();
        let (hosts, batch) = Hosts::batch(1, SECOND);
        let mut s = Scheduler::new();
        s.add_batch(start, &batch);
        hosts.due(&mut s, clock.now());

        // The loop stops for 3.5 s. The sends planned at 1 s, 2 s, and 3 s are due.
        clock.advance(ms(3500));
        let due = hosts.due(&mut s, clock.now());
        assert_eq!(due.len(), 1, "one probe, not three");
        assert_eq!(due[0].planned, start + SECOND);
        assert_eq!(s.take_skipped(), 2);
        assert_eq!(s.take_skipped(), 0, "take_skipped sets the count to zero");
        // The plan keeps its phase.
        assert_eq!(s.next_send(), Some(start + SECOND * 4));
    }

    #[test]
    fn late_by_less_than_one_interval_skips_nothing() {
        let clock = FakeClock::new();
        let start = clock.now();
        let (hosts, batch) = Hosts::batch(1, SECOND);
        let mut s = Scheduler::new();
        s.add_batch(start, &batch);
        clock.advance(ms(900));
        assert_eq!(hosts.due(&mut s, clock.now()).len(), 1);
        assert_eq!(s.take_skipped(), 0);
        assert_eq!(s.next_send(), Some(start + SECOND));
    }

    #[test]
    fn timeouts_come_in_the_order_of_their_deadline() {
        let clock = FakeClock::new();
        let now = clock.now();
        let a: IpAddr = "192.0.2.1".parse().unwrap();
        let b: IpAddr = "2001:db8::1".parse().unwrap();
        let mut s = Scheduler::new();
        s.add_timeout(now + ms(300), a, 7);
        s.add_timeout(now + ms(100), b, 1);
        s.add_timeout(now + ms(200), a, 6);
        assert_eq!(s.next_timeout(), Some(now + ms(100)));

        let mut out = Vec::new();
        s.due_timeouts(now + ms(99), &mut out);
        assert!(out.is_empty());
        s.due_timeouts(now + ms(200), &mut out);
        let keys: Vec<_> = out.iter().map(|t| (t.addr, t.seq)).collect();
        assert_eq!(keys, [(b, 1), (a, 6)]);
        assert_eq!(s.next_timeout(), Some(now + ms(300)));
        assert_eq!(s.len(), (0, 1));
    }

    #[test]
    fn empty_scheduler() {
        let mut s = Scheduler::new();
        assert!(s.is_empty());
        assert_eq!(s.next_send(), None);
        assert_eq!(s.next_timeout(), None);
        s.add_batch(Instant::now(), &[]);
        assert!(s.is_empty());
    }
}
