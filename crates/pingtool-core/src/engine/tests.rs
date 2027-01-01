//! Tests of the engine with a fake backend and a fake clock. They open no socket, except the
//! last test.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use super::*;
use crate::backend::fake::{FakeBackend, FakeState};
use crate::clock::FakeClock;
use crate::resolver::Lookup;

const A: &str = "192.0.2.1";
const B: &str = "192.0.2.2";
const NAME: &str = "fw01.cyberdyne.example";

/// A lookup with a fixed table.
/// A lookup with a table that a test can change.
#[derive(Clone)]
struct Names(Arc<Mutex<HashMap<&'static str, &'static str>>>);

impl Names {
    fn set(&self, name: &'static str, addr: Option<&'static str>) {
        let mut table = self.0.lock().unwrap();
        match addr {
            Some(addr) => table.insert(name, addr),
            None => table.remove(name),
        };
    }
}

impl Lookup for Names {
    fn forward(&self, name: &str) -> Result<Vec<IpAddr>, String> {
        match self.0.lock().unwrap().get(name) {
            Some(addr) => Ok(vec![addr.parse().unwrap()]),
            None => Err("Name or service not known".to_owned()),
        }
    }

    fn reverse(&self, _addr: IpAddr) -> Option<String> {
        Some("rev.cyberdyne.example".to_owned())
    }
}

struct Rig {
    core: Core<FakeBackend, FakeClock>,
    clock: FakeClock,
    net: Arc<Mutex<FakeState>>,
    commands: Sender<Command>,
    repaints: Arc<AtomicUsize>,
    /// Number of sent requests that `reply_all` answered.
    answered: usize,
    /// The lookup table of the resolver.
    names: Names,
}

fn config(target: &str) -> HostConfigWithoutId {
    HostConfigWithoutId::new(target, &Settings::default().defaults)
}

fn rig(targets: &[&str]) -> Rig {
    let mut settings = Settings::default();
    settings.resolve.reverse = false;
    rig_with(targets, settings, |_| {})
}

fn rig_with(targets: &[&str], settings: Settings, net_setup: impl FnOnce(&mut FakeState)) -> Rig {
    let clock = FakeClock::new();
    let backend = FakeBackend::new(clock.clone());
    let net = backend.state.clone();
    net_setup(&mut net.lock().unwrap());
    let names = Names(Arc::new(Mutex::new(HashMap::from([
        (NAME, A),
        ("v6.cyberdyne.example", "2001:db8::6"),
    ]))));
    let resolver = Resolver::with_lookup(
        names.clone(),
        1,
        Duration::from_secs(settings.resolve.refresh_s.into()),
        Duration::from_secs(settings.resolve.retry_s.into()),
    )
    .unwrap();
    let (commands, receiver) = unbounded();
    let repaints = Arc::new(AtomicUsize::new(0));
    let counter = repaints.clone();
    let repaint = Box::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    let mut core = Core::new(
        backend,
        clock.clone(),
        resolver,
        settings,
        receiver,
        repaint,
    );
    core.add_hosts(targets.iter().map(|t| config(t)).collect());
    Rig {
        core,
        clock,
        net,
        commands,
        repaints,
        answered: 0,
        names,
    }
}

impl Rig {
    fn step(&mut self) {
        assert!(self.core.step());
    }

    /// Moves the clock by `ms` in passes of 10 ms.
    fn run(&mut self, ms: u64) {
        for _ in 0..ms / 10 {
            self.clock.advance(Duration::from_millis(10));
            self.step();
        }
    }

    /// Moves the clock by `ms` in passes of 10 ms. Each request gets a reply in the next pass.
    fn run_replying(&mut self, ms: u64, rtt_us: u64) {
        for _ in 0..ms / 10 {
            self.clock.advance(Duration::from_millis(10));
            self.reply_all(rtt_us);
            self.step();
        }
    }

    fn reply_all(&mut self, rtt_us: u64) {
        let count = self.sent().len();
        for index in self.answered..count {
            self.reply(index, rtt_us);
        }
        self.answered = count;
    }

    fn reply_event(&self, index: usize, rtt_us: u64) -> BackendEvent {
        let (request, sent_ns) = self.sent()[index];
        BackendEvent::Reply {
            src: request.addr,
            seq: request.seq,
            token: (usize::from(request.payload_len) >= TOKEN_LEN).then_some(Token {
                sent_ns,
                ..request.token
            }),
            payload_len: request.payload_len.into(),
            ttl: Some(57),
            timing: Timing::ReceivedAt(sent_ns + rtt_us * 1000),
        }
    }

    fn reply(&mut self, index: usize, rtt_us: u64) {
        let event = self.reply_event(index, rtt_us);
        self.push(event);
    }

    fn push(&mut self, event: BackendEvent) {
        self.net.lock().unwrap().events.push_back(event);
    }

    fn sent(&self) -> Vec<(SendRequest, u64)> {
        self.net.lock().unwrap().sent.clone()
    }

    fn send(&mut self, command: Command) {
        self.commands.send(command).unwrap();
        self.step();
    }

    /// Publishes and returns the snapshot.
    fn snap(&mut self) -> Arc<Snapshot> {
        self.core.next_publish = self.clock.now();
        self.step();
        self.core.shared.snapshot.load_full()
    }

    fn row(&mut self, index: usize) -> RowSnapshot {
        self.snap().rows[index].clone()
    }

    fn id(&mut self, index: usize) -> HostId {
        self.core.order[index]
    }

    /// Does loop passes without a clock change until `done` is true for the snapshot.
    /// The resolver threads need real time.
    fn settle(&mut self, done: impl Fn(&Snapshot) -> bool) -> Arc<Snapshot> {
        let start = Instant::now();
        loop {
            let snapshot = self.snap();
            if done(&snapshot) {
                return snapshot;
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{snapshot:?}");
            thread::sleep(Duration::from_millis(1));
        }
    }
}

fn transitions(snapshot: &Snapshot) -> Vec<(State, State)> {
    snapshot.events.iter().map(|e| (e.from, e.to)).collect()
}

#[test]
fn send_deviation_at_the_last_bucket_boundary() {
    use crate::snapshot::SendDeviation::{AtLeast, AtMost};

    for (delay_us, expected) in [
        (6_299, AtMost(6_300)),
        (6_300, AtLeast(6_300)),
        (50_000, AtLeast(6_300)),
    ] {
        let mut rig = rig(&[A]);
        rig.clock.advance(Duration::from_micros(delay_us));
        let diag = rig.snap().diag;
        assert_eq!(diag.send_dev_percentile_us(100.0), Some(expected));
    }
}

#[test]
fn add_and_first_reply() {
    let mut rig = rig(&[A]);
    let row = rig.row(0);
    assert_eq!(row.state, State::Pending);
    assert_eq!(row.target.as_ref(), A);
    assert_eq!(row.addr, Some(A.parse().unwrap()));
    assert_eq!((row.sent, row.received), (1, 0));
    assert_eq!(
        rig.sent().len(),
        1,
        "the first probe goes out in the first pass"
    );
    let (request, _) = rig.sent()[0];
    assert_eq!(
        (request.payload_len, request.ttl, request.dont_fragment),
        (32, 64, false)
    );

    rig.run_replying(10, 500);
    let snapshot = rig.snap();
    let row = &snapshot.rows[0];
    assert_eq!(row.state, State::Up);
    assert_eq!((row.sent, row.received, row.lost), (1, 1, 0));
    assert_eq!(row.last_rtt_us, Some(500));
    assert_eq!(row.avg10_us, Some(500));
    assert_eq!(row.loss_pct, Some(0.0));
    assert_eq!(row.reply_ttl, Some(57));
    assert_eq!(row.spark_len, 1);
    assert_eq!(row.spark[SPARK_LEN - 1], Some(500));
    assert_eq!(row.reason, None);
    assert_eq!(snapshot.counts[State::Up.index()], 1);
    assert_eq!(transitions(&snapshot), [(State::Pending, State::Up)]);
    assert_eq!(snapshot.events[0].seq, 1);
}

#[test]
fn one_probe_for_each_interval() {
    let mut rig = rig(&[A]);
    rig.run_replying(5000, 300);
    // Probes at 0 s, 1 s, 2 s, 3 s, 4 s, and 5 s.
    assert_eq!(rig.sent().len(), 6);
    let row = rig.row(0);
    assert_eq!((row.sent, row.received, row.lost), (6, 5, 0));
    let seqs: Vec<u16> = rig.sent().iter().map(|(r, _)| r.seq).collect();
    assert_eq!(seqs, [1, 2, 3, 4, 5, 6]);
}

#[test]
fn batch_starts_spread_over_the_interval() {
    let mut rig = rig(&[A, B, "192.0.2.3", "192.0.2.4"]);
    let mut counts = Vec::new();
    for _ in 0..4 {
        rig.step();
        counts.push(rig.sent().len());
        rig.run(250);
    }
    assert_eq!(counts, [1, 2, 3, 4]);
}

#[test]
fn timeouts_give_degraded_then_down() {
    let mut rig = rig(&[A]);
    rig.run(1500);
    let row = rig.row(0);
    assert_eq!((row.state, row.lost), (State::Degraded, 1));
    assert_eq!(row.loss_pct, Some(100.0));
    assert_eq!(row.last_rtt_us, None);

    rig.run(1600);
    let snapshot = rig.snap();
    let row = &snapshot.rows[0];
    assert_eq!((row.state, row.lost, row.received), (State::Down, 3, 0));
    assert_eq!(row.reason.as_deref(), Some("no reply"));
    assert_eq!(row.spark_len, 3);
    assert_eq!(&row.spark[SPARK_LEN - 3..], [None, None, None]);
    assert_eq!(snapshot.counts[State::Down.index()], 1);
    assert_eq!(
        transitions(&snapshot),
        [
            (State::Pending, State::Degraded),
            (State::Degraded, State::Down)
        ]
    );
    assert_eq!(snapshot.events[1].reason.as_deref(), Some("no reply"));
}

#[test]
fn down_host_recovers_with_a_reply() {
    let mut rig = rig(&[A]);
    rig.run(3100);
    assert_eq!(rig.row(0).state, State::Down);
    rig.answered = rig.sent().len();
    rig.run_replying(1000, 400);
    let row = rig.row(0);
    // The loss window has 3 lost probes, so the host is DEGRADED and not UP.
    assert_eq!(row.state, State::Degraded);
    assert_eq!(row.reason, None);
}

#[test]
fn late_reply_counts_as_late_and_stays_lost() {
    let mut rig = rig(&[A]);
    rig.run(1100);
    assert_eq!(rig.row(0).lost, 1);
    rig.reply(0, 1_100_000);
    rig.step();
    let snapshot = rig.snap();
    let row = &snapshot.rows[0];
    assert_eq!((row.lost, row.late, row.received), (1, 1, 0));
    assert_eq!(snapshot.diag.active, 1, "the second probe is still active");
    assert_eq!(snapshot.diag.peak_retained, 1);
    assert_eq!(row.last_rtt_us, None);
    assert_eq!(snapshot.diag.foreign, 0);

    // A second copy of the reply has no probe.
    rig.reply(0, 1_100_000);
    assert_eq!(rig.snap().diag.foreign, 1);
}

#[test]
fn probe_is_removed_after_the_time_for_late_replies() {
    let mut rig = rig(&[A]);
    rig.send(Command::PauseAll);
    assert_eq!(rig.core.probes.len(), 1);
    rig.run(1000 + LATE_GRACE.as_millis() as u64 + 20);
    assert_eq!(rig.core.probes.len(), 0);
    let diag = rig.snap().diag;
    assert_eq!((diag.active, diag.outstanding), (0, 0));
    assert_eq!((diag.peak_active, diag.peak_retained), (1, 1));
}

#[test]
fn pause_stops_the_probes_and_resume_starts_them() {
    let mut rig = rig(&[A, B]);
    rig.run_replying(1000, 300);
    let first = rig.id(0);
    let sent_before = rig.sent().len();

    rig.send(Command::Pause(vec![first]));
    let snapshot = rig.snap();
    assert_eq!(snapshot.rows[0].state, State::Paused);
    assert!(snapshot.rows[0].config.paused);
    assert_eq!(snapshot.rows[1].state, State::Up);
    assert_eq!(snapshot.counts[State::Paused.index()], 1);

    rig.run_replying(3000, 300);
    let sent: Vec<IpAddr> = rig.sent()[sent_before..]
        .iter()
        .map(|(r, _)| r.addr)
        .collect();
    assert!(
        sent.iter()
            .all(|addr| *addr == B.parse::<IpAddr>().unwrap()),
        "{sent:?}"
    );
    assert_eq!(sent.len(), 3);
    let received = rig.row(0).received;

    rig.send(Command::Resume(vec![first]));
    assert_eq!(rig.row(0).state, State::Up, "the state before the pause");
    rig.run_replying(1000, 300);
    assert!(rig.row(0).received > received);
    let snapshot = rig.snap();
    assert!(transitions(&snapshot).contains(&(State::Up, State::Paused)));
    assert!(transitions(&snapshot).contains(&(State::Paused, State::Up)));
}

#[test]
fn reply_for_a_probe_before_the_pause_is_dropped_without_a_count() {
    let mut rig = rig(&[A]);
    rig.step();
    rig.send(Command::PauseAll);
    rig.reply(0, 300);
    rig.step();
    let snapshot = rig.snap();
    assert_eq!(snapshot.rows[0].received, 0);
    assert_eq!(snapshot.rows[0].late, 0);
    assert_eq!(snapshot.diag.foreign, 0);

    // The timeout of that probe is not a lost probe.
    rig.send(Command::ResumeAll);
    rig.answered = rig.sent().len();
    rig.run(500);
    assert_eq!(rig.row(0).lost, 0);
}

#[test]
fn pause_all_and_resume_all() {
    let mut rig = rig(&[A, B]);
    rig.send(Command::PauseAll);
    assert_eq!(rig.snap().counts[State::Paused.index()], 2);
    let sent = rig.sent().len();
    rig.run(3000);
    assert_eq!(rig.sent().len(), sent);
    rig.send(Command::ResumeAll);
    rig.run(1000);
    assert!(rig.sent().len() >= sent + 2);
    assert_eq!(rig.snap().counts[State::Paused.index()], 0);
}

#[test]
fn reset_sets_the_counters_to_zero() {
    let mut rig = rig(&[A]);
    rig.run(3100);
    assert_eq!(rig.row(0).state, State::Down);
    let id = rig.id(0);
    rig.send(Command::Reset(vec![id]));
    let row = rig.row(0);
    assert_eq!(row.state, State::Pending);
    assert_eq!((row.received, row.lost, row.late), (0, 0, 0));
    assert_eq!(row.spark_len, 0);
    assert_eq!(row.reason, None);

    rig.answered = rig.sent().len() - 1;
    rig.run_replying(100, 250);
    let row = rig.row(0);
    assert_eq!((row.state, row.sent, row.received), (State::Up, 1, 1));
}

#[test]
fn remove_deletes_the_row_and_stops_the_probes() {
    let mut rig = rig(&[A, B]);
    rig.step();
    let first = rig.id(0);
    rig.send(Command::Select(Some(first)));
    rig.send(Command::Remove(vec![first]));
    let snapshot = rig.snap();
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].target.as_ref(), B);
    assert_eq!(snapshot.counts.iter().sum::<u32>(), 1);
    assert_eq!(snapshot.detail, None);

    // The reply for the removed host is dropped without a count.
    rig.reply(0, 300);
    rig.step();
    assert_eq!(rig.snap().diag.foreign, 0);

    let sent = rig.sent().len();
    rig.run(3000);
    let new: Vec<IpAddr> = rig.sent()[sent..].iter().map(|(r, _)| r.addr).collect();
    assert!(!new.is_empty());
    assert!(new.iter().all(|addr| *addr == B.parse::<IpAddr>().unwrap()));
}

#[test]
fn a_new_host_gets_a_new_id() {
    let mut rig = rig(&[A]);
    let first = rig.id(0);
    rig.send(Command::Remove(vec![first]));
    rig.send(Command::Add(vec![config(A)]));
    let snapshot = rig.snap();
    assert_eq!(snapshot.rows.len(), 1);
    assert_ne!(snapshot.rows[0].id, first);
    assert_eq!(snapshot.rows[0].received, 0, "new counters");
}

#[test]
fn add_skips_a_config_that_is_not_valid() {
    let mut rig = rig(&[]);
    let mut bad = config(A);
    bad.interval_ms = 5;
    rig.send(Command::Add(vec![bad, config(B)]));
    let snapshot = rig.snap();
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].target.as_ref(), B);
}

#[test]
fn update_of_the_interval_starts_a_new_epoch() {
    let mut rig = rig(&[A]);
    rig.step();
    let id = rig.id(0);
    let epoch = rig.sent()[0].0.token.epoch;
    let patch = HostPatch {
        interval_ms: Some(200),
        label: Some(Some("core".into())),
        ..Default::default()
    };
    rig.send(Command::Update(vec![id], patch));

    // The reply for the probe of the old epoch is dropped.
    rig.reply(0, 300);
    rig.step();
    rig.answered = 1;
    let row = rig.row(0);
    assert_eq!(row.received, 0);
    assert_eq!(row.config.interval_ms, 200);
    assert_eq!(row.label.as_deref(), Some("core"));

    let before = rig.sent().len();
    rig.run_replying(1000, 300);
    let new = &rig.sent()[before..];
    assert_eq!(new.len(), 5);
    assert!(new.iter().all(|(r, _)| r.token.epoch > epoch));
    assert_eq!(rig.row(0).state, State::Up);
}

#[test]
fn update_that_is_not_valid_changes_nothing() {
    let mut rig = rig(&[A]);
    let id = rig.id(0);
    let patch = HostPatch {
        timeout_ms: Some(1),
        ..Default::default()
    };
    rig.send(Command::Update(vec![id], patch));
    assert_eq!(rig.row(0).config.timeout_ms, 1000);
}

#[test]
fn update_of_the_target_resets_the_host() {
    let mut rig = rig(&[A]);
    rig.run_replying(1000, 300);
    let id = rig.id(0);
    let patch = HostPatch {
        target: Some(B.into()),
        ..Default::default()
    };
    rig.send(Command::Update(vec![id], patch));
    let row = rig.row(0);
    assert_eq!(row.target.as_ref(), B);
    assert_eq!(row.addr, Some(B.parse().unwrap()));
    assert_eq!((row.received, row.state), (0, State::Pending));
    rig.run_replying(100, 300);
    assert_eq!(
        rig.sent().last().unwrap().0.addr,
        B.parse::<IpAddr>().unwrap()
    );
}

#[test]
fn foreign_replies() {
    let mut rig = rig(&[A]);
    rig.step();
    let good = rig.reply_event(0, 300);
    let BackendEvent::Reply {
        seq, token, timing, ..
    } = good.clone()
    else {
        unreachable!()
    };
    let reply = |src: &str, seq, token| BackendEvent::Reply {
        src: src.parse().unwrap(),
        seq,
        token,
        payload_len: 32,
        ttl: None,
        timing,
    };
    let token = token.unwrap();
    // A different source address, a different sequence number, a different engine run, a
    // different host, a different epoch, and a payload without a token.
    rig.push(reply("192.0.2.99", seq, Some(token)));
    rig.push(reply(A, seq + 1, Some(token)));
    rig.push(reply(
        A,
        seq,
        Some(Token {
            nonce: token.nonce ^ 1,
            ..token
        }),
    ));
    rig.push(reply(
        A,
        seq,
        Some(Token {
            host: HostId(999),
            ..token
        }),
    ));
    rig.push(reply(
        A,
        seq,
        Some(Token {
            epoch: token.epoch + 1,
            ..token
        }),
    ));
    rig.push(reply(A, seq, None));
    rig.step();
    let snapshot = rig.snap();
    assert_eq!(snapshot.diag.foreign, 6);
    assert_eq!(snapshot.rows[0].received, 0);

    // The probe is still outstanding. The correct reply matches.
    rig.push(good);
    rig.step();
    assert_eq!(rig.row(0).received, 1);
}

#[test]
fn short_payload_matches_by_address_and_sequence_number() {
    let mut rig = rig(&[]);
    let mut short = config(A);
    short.payload_len = 8;
    rig.send(Command::Add(vec![short]));
    rig.step();
    assert_eq!(rig.sent()[0].0.payload_len, 8);
    let event = rig.reply_event(0, 300);
    assert!(matches!(event, BackendEvent::Reply { token: None, .. }));
    rig.push(event);
    rig.step();
    assert_eq!(rig.row(0).received, 1);
}

#[test]
fn two_hosts_with_the_same_address_do_not_collide() {
    let mut rig = rig(&[A, A]);
    rig.run_replying(1000, 300);
    let sent = rig.sent();
    let mut keys: Vec<_> = sent.iter().map(|(r, _)| (r.addr, r.seq)).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), sent.len(), "each probe has its own key");
    rig.run_replying(100, 300);
    let snapshot = rig.snap();
    assert!(snapshot.rows.iter().all(|row| row.received == row.sent));
    assert!(snapshot.rows.iter().all(|row| row.received >= 1));
}

#[test]
fn clock_step_drops_the_sample() {
    let mut rig = rig(&[A]);
    rig.step();
    let (request, sent_ns) = rig.sent()[0];
    for at_ns in [sent_ns - 1, sent_ns + 61_000_000_000] {
        rig.send(Command::Reset(vec![HostId(1)]));
        rig.step();
        let (request, _) = *rig.sent().last().unwrap();
        rig.push(BackendEvent::Reply {
            src: request.addr,
            seq: request.seq,
            token: Some(request.token),
            payload_len: 32,
            ttl: None,
            timing: Timing::ReceivedAt(at_ns),
        });
        rig.step();
    }
    let _ = request;
    let snapshot = rig.snap();
    assert_eq!(snapshot.diag.clock_step, 2);
    assert_eq!(snapshot.rows[0].received, 0);
    assert_eq!(snapshot.rows[0].last_rtt_us, None);
}

#[test]
fn rtt_from_the_operating_system() {
    let mut rig = rig(&[A]);
    rig.step();
    let (request, _) = rig.sent()[0];
    rig.push(BackendEvent::Reply {
        src: request.addr,
        seq: request.seq,
        token: Some(request.token),
        payload_len: 32,
        ttl: None,
        timing: Timing::Rtt(2000),
    });
    rig.step();
    assert_eq!(rig.row(0).last_rtt_us, Some(2000));
}

#[test]
fn full_send_buffer_sends_again_in_the_next_pass() {
    let mut rig = rig_with(&[A], Settings::default(), |net| {
        net.outcomes.push_back(SendOutcome::Again);
        net.outcomes.push_back(SendOutcome::Again);
    });
    rig.step();
    assert_eq!(rig.sent().len(), 0);
    rig.step();
    rig.step();
    assert_eq!(rig.sent().len(), 1);
    let snapshot = rig.snap();
    assert_eq!(snapshot.diag.send_again, 2);
    assert_eq!(snapshot.rows[0].sent, 1);
}

#[test]
fn send_error_is_a_lost_probe_with_the_reason() {
    let mut rig = rig_with(&[A], Settings::default(), |net| {
        net.outcomes.push_back(SendOutcome::Failed(
            "Network is unreachable (os error 101)".into(),
        ));
    });
    rig.step();
    let row = rig.row(0);
    assert_eq!((row.sent, row.lost), (1, 1));
    assert_eq!(row.state, State::Degraded);
    assert!(rig.core.probes.is_empty());
    assert_eq!(rig.core.diag.send_errors, 1);
    assert_eq!(rig.core.diag.peak_active, 0);
    let host = &rig.core.hosts[&HostId(1)];
    assert_eq!(
        host.stats.last_error.as_deref(),
        Some("Network is unreachable (os error 101)")
    );
}

#[test]
fn icmp_error_is_a_lost_probe_with_the_reason() {
    let mut settings = Settings::default();
    settings.state.down_after = 1;
    settings.resolve.reverse = false;
    let mut rig = rig_with(&[A], settings, |_| {});
    rig.step();
    let (request, _) = rig.sent()[0];
    rig.push(BackendEvent::Error {
        dst: request.addr,
        seq: request.seq,
        from: Some("192.0.2.254".parse().unwrap()),
        text: "Destination Host Unreachable".into(),
    });
    rig.step();
    let row = rig.row(0);
    assert_eq!((row.state, row.lost), (State::Down, 1));
    assert_eq!(
        row.reason.as_deref(),
        Some("Destination Host Unreachable from 192.0.2.254")
    );
    assert_eq!(rig.core.diag.active, 0);
    assert_eq!(rig.core.diag.peak_retained, 1);
    // The timeout of that probe does not count a second lost probe.
    rig.answered = rig.sent().len();
    rig.run(900);
    assert_eq!(rig.row(0).lost, 1);
}

#[test]
fn hostname_resolves_and_gets_probes() {
    let mut rig = rig(&[NAME]);
    // A hostname has no address before the lookup, so the engine sends nothing.
    assert_eq!(rig.core.hosts[&HostId(1)].resolve, Resolve::Pending);
    assert!(rig.sent().is_empty());
    let snapshot = rig.settle(|s| s.rows[0].addr.is_some());
    assert_eq!(snapshot.rows[0].addr, Some(A.parse().unwrap()));
    // The first probe goes out when the address arrives, not one interval later.
    rig.step();
    assert_eq!(rig.sent().len(), 1);
    rig.run_replying(100, 300);
    assert_eq!(rig.row(0).state, State::Up);
    rig.run_replying(2000, 300);
    assert_eq!(rig.sent().len(), 3, "one plan for the host, not two");
}

#[test]
fn reverse_name_shows_in_the_row() {
    let mut rig = rig_with(&[A], Settings::default(), |_| {});
    let snapshot = rig.settle(|s| s.rows[0].rev_name.is_some());
    assert_eq!(
        snapshot.rows[0].rev_name.as_deref(),
        Some("rev.cyberdyne.example")
    );
}

#[test]
fn failed_lookup_gives_unresolved_without_probes() {
    let mut rig = rig(&["nohost.cyberdyne.example"]);
    let snapshot = rig.settle(|s| s.rows[0].state == State::Unresolved);
    assert_eq!(
        snapshot.rows[0].reason.as_deref(),
        Some("Name or service not known")
    );
    assert_eq!(
        transitions(&snapshot),
        [(State::Pending, State::Unresolved)]
    );
    rig.run(3000);
    assert_eq!(rig.sent().len(), 0);
    let row = rig.row(0);
    assert_eq!((row.sent, row.lost, row.state), (0, 0, State::Unresolved));
}

#[test]
fn unresolved_counts_as_lost_if_the_setting_is_on() {
    let mut settings = Settings::default();
    settings.resolve.unresolved_counts_as_lost = true;
    let mut rig = rig_with(&["nohost.cyberdyne.example"], settings, |_| {});
    rig.settle(|s| s.rows[0].state == State::Unresolved);
    rig.run(3000);
    let row = rig.row(0);
    assert_eq!(row.sent, 0);
    assert!(row.lost >= 2, "{}", row.lost);
    assert_eq!(row.state, State::Unresolved);
}

#[test]
fn family_without_a_socket_gives_unresolved() {
    let no_v6 = |net: &mut FakeState| {
        net.info.v6 = None;
        net.info.v6_error = Some("Address family not supported by protocol".into());
    };
    let mut rig = rig_with(
        &["2001:db8::1", "v6.cyberdyne.example", A],
        Settings::default(),
        no_v6,
    );
    let snapshot = rig.settle(|s| s.rows[1].state == State::Unresolved);
    for row in &snapshot.rows[..2] {
        assert_eq!(row.state, State::Unresolved);
        assert_eq!(
            row.reason.as_deref(),
            Some("No IPv6 ICMP socket: Address family not supported by protocol")
        );
    }
    assert_eq!(snapshot.rows[2].state, State::Pending);
}

#[test]
fn host_without_results_goes_stale() {
    // The backend never accepts a packet. This is a fault that gives no result.
    let mut rig = rig(&[A]);
    for _ in 0..1000 {
        rig.net
            .lock()
            .unwrap()
            .outcomes
            .push_back(SendOutcome::Again);
    }
    rig.run(3900);
    assert_eq!(rig.row(0).state, State::Pending);
    // The limit is 3 * interval + timeout = 4 s.
    rig.run(200);
    let snapshot = rig.snap();
    assert_eq!(snapshot.rows[0].state, State::Stale);
    assert_eq!(
        snapshot.rows[0].reason.as_deref(),
        Some("no result from the engine")
    );
    assert!(snapshot.rows[0].last_result_age_ms >= 4000);

    rig.net.lock().unwrap().outcomes.clear();
    rig.run_replying(100, 300);
    assert_eq!(rig.row(0).state, State::Up);
}

#[test]
fn paused_host_is_not_stale() {
    let mut rig = rig(&[A]);
    rig.send(Command::PauseAll);
    rig.run(10_000);
    assert_eq!(rig.row(0).state, State::Paused);
}

#[test]
fn snapshot_at_each_publish_interval() {
    let mut rig = rig(&[A]);
    rig.step();
    let start = rig.repaints.load(Ordering::SeqCst);
    let seq = rig.core.shared.snapshot.load().seq;
    rig.run_replying(2000, 300);
    // Something changes in each second, but not in each 250 ms.
    let repaints = rig.repaints.load(Ordering::SeqCst) - start;
    assert!((2..=8).contains(&repaints), "{repaints}");
    assert_eq!(
        rig.core.shared.snapshot.load().seq - seq,
        repaints as u64,
        "one repaint for each snapshot"
    );
}

#[test]
fn no_snapshot_if_nothing_changed() {
    let mut rig = rig(&[A, B]);
    rig.send(Command::PauseAll);
    rig.run(1100 + LATE_GRACE.as_millis() as u64);
    let seq = rig.core.shared.snapshot.load().seq;
    let repaints = rig.repaints.load(Ordering::SeqCst);
    rig.run(5000);
    assert_eq!(rig.core.shared.snapshot.load().seq, seq);
    assert_eq!(rig.repaints.load(Ordering::SeqCst), repaints);
}

#[test]
fn diag_rates() {
    let mut rig = rig(&[A, B, "192.0.2.3", "192.0.2.4"]);
    rig.run_replying(3000, 300);
    rig.core.next_publish = rig.clock.now() + Duration::from_secs(1);
    rig.core.last_publish = rig.clock.now();
    rig.run_replying(1000, 300);
    rig.step();
    let diag = rig.core.shared.snapshot.load().diag;
    // 4 hosts at 1 s. A probe at the limit of the measured second is in or out.
    assert!((3.0..=5.0).contains(&diag.sends_per_s), "{diag:?}");
    assert!((3.0..=5.0).contains(&diag.replies_per_s), "{diag:?}");
    assert_eq!(diag.skipped, 0);
}

#[test]
fn late_loop_counts_skipped_sends() {
    let mut rig = rig(&[A]);
    rig.step();
    rig.clock.advance(Duration::from_millis(3500));
    rig.step();
    assert_eq!(rig.snap().diag.skipped, 2);
    assert_eq!(rig.sent().len(), 2);
}

#[test]
fn select_gives_the_history_of_one_host() {
    let mut rig = rig(&[A, B]);
    rig.run_replying(2500, 300);
    assert_eq!(rig.snap().detail, None);
    let second = rig.id(1);
    rig.send(Command::Select(Some(second)));
    let detail = rig.snap().detail.clone().unwrap();
    assert_eq!(detail.id, second);
    assert_eq!(detail.history.len(), 2);
    assert!(detail.history.iter().all(|(_, rtt)| *rtt == Some(300)));
    assert!(detail.history[0].0 < detail.history[1].0);

    rig.run_replying(1000, 300);
    assert_eq!(rig.snap().detail.as_ref().unwrap().history.len(), 3);
    rig.send(Command::Select(None));
    assert_eq!(rig.snap().detail, None);
    rig.send(Command::Select(Some(HostId(999))));
    assert_eq!(rig.snap().detail, None);
}

#[test]
fn set_settings_changes_the_thresholds() {
    let mut rig = rig(&[A]);
    rig.run(1100);
    assert_eq!(rig.row(0).state, State::Degraded);
    let mut settings = rig.core.settings.clone();
    settings.state.down_after = 1;
    rig.send(Command::SetSettings(settings.clone()));
    assert_eq!(rig.row(0).state, State::Down);

    settings.state.down_after = 0;
    rig.send(Command::SetSettings(settings));
    assert_eq!(rig.core.settings.state.down_after, 1, "not valid, not used");
}

#[test]
fn event_log_keeps_the_newest_1000_events() {
    let mut rig = rig(&[A]);
    for _ in 0..600 {
        rig.send(Command::PauseAll);
        rig.send(Command::ResumeAll);
    }
    let snapshot = rig.snap();
    assert_eq!(snapshot.events.len(), EVENTS_MAX);
    assert_eq!(snapshot.events.last().unwrap().seq, 1200);
    assert_eq!(snapshot.events[0].seq, 201);
    assert_eq!(snapshot.events[0].target.as_ref(), A);
}

#[test]
fn rows_keep_the_order_of_addition() {
    let mut rig = rig(&[A, B]);
    rig.send(Command::Add(vec![config("192.0.2.3")]));
    let first = rig.id(0);
    rig.send(Command::Remove(vec![first]));
    let targets: Vec<_> = rig
        .snap()
        .rows
        .iter()
        .map(|r| r.target.to_string())
        .collect();
    assert_eq!(targets, [B, "192.0.2.3"]);
}

#[test]
fn shutdown_ends_the_loop() {
    let mut rig = rig(&[A]);
    rig.commands.send(Command::Shutdown).unwrap();
    assert!(!rig.core.step());
}

#[test]
fn shutdown_drops_engine_state_before_deferred_backend_cleanup() {
    struct SlowCleanup {
        backend: FakeBackend,
        started: Sender<()>,
        release: Receiver<()>,
    }

    impl Backend for SlowCleanup {
        fn wait(&mut self, timeout: Duration, events: &mut Vec<BackendEvent>) {
            self.backend.wait(timeout, events);
        }

        fn send(&mut self, request: &SendRequest) -> SendOutcome {
            self.backend.send(request)
        }

        fn info(&self) -> BackendInfo {
            self.backend.info()
        }

        fn defer_cleanup(&self) -> bool {
            true
        }
    }

    impl Drop for SlowCleanup {
        fn drop(&mut self) {
            let _ = self.started.send(());
            let _ = self.release.recv_timeout(Duration::from_secs(10));
        }
    }

    let (started, cleanup_started) = bounded(1);
    let (release_cleanup, release) = bounded(1);
    let (repaint_guard, repaint_alive) = bounded::<()>(0);
    let engine = Engine::start_with(
        SlowCleanup {
            backend: FakeBackend::for_thread(),
            started,
            release,
        },
        SystemClock,
        Settings::default(),
        vec![],
        Box::new(move || {
            let _ = &repaint_guard;
        }),
    )
    .unwrap();
    let (stopped, shutdown_returned) = bounded(1);
    let caller = thread::spawn(move || {
        engine.shutdown();
        let _ = stopped.send(());
    });
    let deadline = Duration::from_secs(5);
    cleanup_started.recv_timeout(deadline).unwrap();
    shutdown_returned.recv_timeout(deadline).unwrap();
    assert_eq!(
        repaint_alive.try_recv(),
        Err(crossbeam_channel::TryRecvError::Disconnected)
    );
    release_cleanup.send(()).unwrap();
    caller.join().unwrap();
}

#[test]
fn first_snapshot_includes_initial_hosts_and_logs_immediate_transitions() {
    let dir = std::env::temp_dir().join(format!("pingtool-first-event-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for enabled in [false, true] {
        let backend = FakeBackend::for_thread();
        // The missing IPv6 socket changes the state while the host is being added.
        backend.state.lock().unwrap().info.v6 = None;
        let mut settings = Settings::default();
        settings.log.csv = enabled;
        settings.resolve.reverse = false;
        let (published, first) = bounded(1);
        let engine = Engine::launch(
            backend,
            FakeClock::new(),
            settings,
            vec![config(A), config("2001:db8::1")],
            Some(dir.clone()),
            Box::new(move || {
                let _ = published.try_send(());
            }),
        )
        .unwrap();
        // The clock never advances to the second publish deadline.
        first.recv_timeout(Duration::from_secs(5)).unwrap();
        let snapshot = engine.snapshot();
        engine.shutdown();
        assert_eq!(snapshot.seq, 1);
        assert_eq!(snapshot.rows.len(), 2);
        assert_eq!(
            transitions(&snapshot),
            [(State::Pending, State::Unresolved)]
        );
        if enabled {
            let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap();
            let csv = std::fs::read_to_string(file.path()).unwrap();
            assert_eq!(csv.lines().count(), 2);
            assert!(csv.contains(",PENDING,UNRESOLVED,"));
        } else {
            assert!(!dir.exists());
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn engine_thread_with_a_fake_backend() {
    let clock = FakeClock::new();
    let backend = FakeBackend::new(clock.clone());
    let net = backend.state.clone();
    let engine = Engine::start_with(
        backend,
        clock,
        Settings::default(),
        vec![config(A)],
        Box::new(|| {}),
    )
    .unwrap();
    let start = Instant::now();
    while net.lock().unwrap().sent.is_empty() || engine.snapshot().rows.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(engine.snapshot().rows[0].target.as_ref(), A);
    assert_eq!(engine.backend_info().to_string(), "ICMP datagram socket");
    engine.send(Command::PauseAll);
    engine.shutdown();
}

/// The full engine with the backend of the operating system and the loopback interface.
#[cfg(target_os = "linux")]
#[test]
fn engine_pings_the_loopback_interface() {
    let hosts = vec![
        config("127.0.0.1"),
        config("localhost"),
        config("127.0.0.9"),
    ];
    let engine = match Engine::start(Settings::default(), hosts, Box::new(|| {})) {
        Ok(engine) => engine,
        Err(err) => {
            eprintln!("SKIPPED: {err}");
            return;
        }
    };
    let start = Instant::now();
    loop {
        let snapshot = engine.snapshot();
        if snapshot.rows.len() == 3 && snapshot.rows.iter().all(|r| r.state == State::Up) {
            for row in &snapshot.rows {
                assert!(row.last_rtt_us.unwrap() < 5000, "{row:?}");
                assert_eq!(row.reply_ttl, Some(64));
            }
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3), "{snapshot:?}");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(engine.loop_age() < Duration::from_millis(500));
    engine.shutdown();
}

#[test]
fn counts_equal_the_rows_for_each_state() {
    let mut rig = rig(&[A, B, "192.0.2.3", "nohost.cyberdyne.example"]);
    rig.settle(|s| s.rows[3].state == State::Unresolved);
    rig.send(Command::Pause(vec![rig.core.order[2]]));
    rig.answered = 0;
    // Only the first host replies. The second goes down.
    for _ in 0..350 {
        rig.clock.advance(Duration::from_millis(10));
        let sent = rig.sent();
        let a: IpAddr = A.parse().unwrap();
        let new: Vec<usize> = (rig.answered..sent.len())
            .filter(|&index| sent[index].0.addr == a)
            .collect();
        for index in new {
            rig.reply(index, 300);
        }
        rig.answered = sent.len();
        rig.step();
    }
    let snapshot = rig.snap();
    let states: Vec<State> = snapshot.rows.iter().map(|r| r.state).collect();
    assert_eq!(
        states,
        [State::Up, State::Down, State::Paused, State::Unresolved]
    );
    for state in State::ALL {
        let rows = snapshot.rows.iter().filter(|r| r.state == state).count() as u32;
        assert_eq!(snapshot.counts[state.index()], rows, "{state}");
    }
}

#[test]
fn events_file_has_the_events_of_the_snapshot() {
    let dir = std::env::temp_dir().join(format!("pingtool-engine-events-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rig = rig(&[A]);
    rig.send(Command::SetEventDir(Some(dir.clone())));
    // UP, then a pause and a resume, then DOWN without replies, then a recovery.
    rig.run_replying(1000, 300);
    let id = rig.id(0);
    rig.send(Command::Pause(vec![id]));
    rig.send(Command::Resume(vec![id]));
    rig.answered = rig.sent().len();
    rig.run(3500);
    assert_eq!(rig.row(0).state, State::Down);
    rig.answered = rig.sent().len();
    rig.run_replying(1000, 300);
    let snapshot = rig.snap();
    let expected: Vec<(State, State)> = vec![
        (State::Pending, State::Up),
        (State::Up, State::Paused),
        (State::Paused, State::Up),
        // One lost probe of a few is above the loss threshold of 5 %.
        (State::Up, State::Degraded),
        (State::Degraded, State::Down),
        (State::Down, State::Degraded),
    ];
    assert_eq!(transitions(&snapshot), expected);
    // The end of the engine writes the queued events.
    drop(rig);

    let mut lines = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        lines.extend(text.lines().skip(1).map(str::to_owned));
    }
    let from_panel: Vec<String> = snapshot
        .events
        .iter()
        .map(|event| {
            let secs = event.time.duration_since(UNIX_EPOCH).unwrap().as_secs() as i64;
            crate::events::csv_fields(event, crate::format::utc_offset_s(secs)).join(",")
        })
        .collect();
    assert_eq!(lines, from_panel);
    assert!(
        lines[4].ends_with(",DEGRADED,DOWN,no reply"),
        "{}",
        lines[4]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_events_file_if_log_csv_is_false() {
    let dir = std::env::temp_dir().join(format!("pingtool-engine-nolog-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut settings = Settings::default();
    settings.resolve.reverse = false;
    settings.log.csv = false;
    let mut rig = rig_with(&[A], settings.clone(), |_| {});
    rig.send(Command::SetEventDir(Some(dir.clone())));
    rig.run_replying(100, 300);
    assert!(!dir.exists());
    // The setting can start the writing later.
    settings.log.csv = true;
    rig.send(Command::SetSettings(settings));
    rig.send(Command::PauseAll);
    drop(rig);
    assert!(dir.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

fn continuous(refresh_s: u32, retry_s: u32) -> Settings {
    let mut settings = Settings::default();
    settings.resolve.reverse = false;
    settings.resolve.mode = crate::model::ResolveMode::Continuous;
    settings.resolve.refresh_s = refresh_s;
    settings.resolve.retry_s = retry_s;
    settings
}

#[test]
fn continuous_resolve_follows_an_address_change() {
    let mut rig = rig_with(&[NAME], continuous(5, 30), |_| {});
    rig.settle(|s| s.rows[0].addr.is_some());
    rig.run_replying(3000, 300);
    let before = rig.row(0);
    assert_eq!(before.addr, Some(A.parse().unwrap()));
    assert_eq!(before.state, State::Up);

    rig.names.set(NAME, Some(B));
    rig.run_replying(2500, 300);
    let snapshot = rig.settle(|s| s.rows[0].addr == Some(B.parse().unwrap()));
    let row = &snapshot.rows[0];
    assert!(
        row.sent > before.sent && row.received >= before.received,
        "the counters stay"
    );
    let event = snapshot.events.last().unwrap();
    assert_eq!((event.from, event.to), (State::Up, State::Up));
    assert_eq!(
        event.reason.as_deref(),
        Some("Address changed from 192.0.2.1 to 192.0.2.2")
    );

    // The next probes go to the new address.
    let sent = rig.sent().len();
    rig.run_replying(1100, 300);
    let new: Vec<IpAddr> = rig.sent()[sent..].iter().map(|(r, _)| r.addr).collect();
    assert!(
        !new.is_empty() && new.iter().all(|a| *a == B.parse::<IpAddr>().unwrap()),
        "{new:?}"
    );
    assert_eq!(rig.row(0).state, State::Up);
}

#[test]
fn once_mode_does_not_look_up_again() {
    let mut settings = continuous(5, 30);
    settings.resolve.mode = crate::model::ResolveMode::Once;
    let mut rig = rig_with(&[NAME], settings, |_| {});
    rig.settle(|s| s.rows[0].addr.is_some());
    rig.names.set(NAME, Some(B));
    rig.run_replying(12_000, 300);
    std::thread::sleep(Duration::from_millis(50));
    rig.step();
    assert_eq!(rig.row(0).addr, Some(A.parse().unwrap()));
    assert!(rig.core.hosts[&HostId(1)].next_resolve.is_none());
}

#[test]
fn failed_lookup_is_tried_again_after_retry_s() {
    let mut settings = Settings::default();
    settings.resolve.reverse = false;
    settings.resolve.retry_s = 3;
    let name = "later.cyberdyne.example";
    let mut rig = rig_with(&[name], settings, |_| {});
    rig.settle(|s| s.rows[0].state == State::Unresolved);
    rig.names.set(name, Some(A));
    rig.run(2900);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(rig.row(0).state, State::Unresolved, "not before retry_s");
    rig.run(200);
    let snapshot = rig.settle(|s| s.rows[0].addr.is_some());
    assert_eq!(snapshot.rows[0].state, State::Pending);
    rig.step();
    assert_eq!(rig.sent().len(), 1, "the first probe goes out at once");
}

#[test]
fn failed_lookup_again_keeps_the_address() {
    let mut rig = rig_with(&[NAME], continuous(2, 3), |_| {});
    rig.settle(|s| s.rows[0].addr.is_some());
    rig.names.set(NAME, None);
    rig.run_replying(2100, 300);
    std::thread::sleep(Duration::from_millis(50));
    rig.run_replying(300, 300);
    let host = &rig.core.hosts[&HostId(1)];
    assert_eq!(host.resolve, Resolve::Ok);
    assert!(host.next_resolve.is_some(), "a new lookup after retry_s");
    let row = rig.row(0);
    assert_eq!(row.addr, Some(A.parse().unwrap()));
    assert_eq!(row.state, State::Up);
}

#[test]
fn set_settings_to_continuous_plans_the_lookups() {
    let mut settings = continuous(5, 30);
    settings.resolve.mode = crate::model::ResolveMode::Once;
    let mut rig = rig_with(&[NAME, A], settings.clone(), |_| {});
    rig.settle(|s| s.rows[0].addr.is_some());
    settings.resolve.mode = crate::model::ResolveMode::Continuous;
    rig.send(Command::SetSettings(settings));
    assert!(rig.core.hosts[&HostId(1)].next_resolve.is_some());
    assert!(
        rig.core.hosts[&HostId(2)].next_resolve.is_none(),
        "an address needs no lookup"
    );
}
